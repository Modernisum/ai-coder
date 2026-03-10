use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use redis::AsyncCommands;
use sha2::{Sha256, Digest};
use hex;
use serde_json::{json, Value};
use std::sync::Arc;
use std::convert::Infallible;
use axum::response::sse::{Event, Sse};
use futures::stream::{Stream, StreamExt};
use reqwest::Client;

use crate::db::AppState;
use crate::models::*;
use crate::context_engine::{
    ActiveEditorState,
    build_prompt,
    hybrid_search,
    load_active_file_chunks,
    load_active_state,
    load_chat_history,
    load_import_related_chunks,
};
use fastembed::{TextEmbedding, InitOptions};

const CHAT_HISTORY_TTL: i64 = 86400; // 24 hours in seconds
const ACTIVE_STATE_TTL: i64 = 86400;
const MAX_CHAT_MESSAGES: isize = 20;

// ─── POST /api/init-workspace ────────────────────────────────────────────────
pub async fn init_workspace(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<InitWorkspaceRequest>,
) -> impl IntoResponse {
    let result = sqlx::query_as::<_, Project>(
        r#"
        INSERT INTO projects (name, root_path)
        VALUES ($1, $2)
        ON CONFLICT (root_path) DO UPDATE SET name = EXCLUDED.name
        RETURNING id, name, root_path
        "#,
    )
    .bind(&payload.name)
    .bind(&payload.root_path)
    .fetch_one(&state.pg)
    .await;

    match result {
        Ok(project) => {
            // Kick off a background scan immediately (non-blocking).
            state
                .indexer
                .scan_workspace(project.id, project.root_path.clone());

            (
                StatusCode::OK,
                Json(json!({
                    "project_id": project.id,
                    "message": format!("Workspace '{}' initialized. Scan started.", project.name)
                })),
            )
        }
        Err(e) => {
            tracing::error!("init_workspace error: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to initialize workspace" })),
            )
        }
    }
}

// ─── POST /api/scan-workspace ────────────────────────────────────────────────
pub async fn scan_workspace(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<ScanWorkspaceRequest>,
) -> impl IntoResponse {
    let project = sqlx::query_as::<_, Project>(
        r#"SELECT id, name, root_path FROM projects WHERE id = $1"#,
    )
    .bind(payload.project_id)
    .fetch_optional(&state.pg)
    .await;

    match project {
        Ok(Some(p)) => {
            state.indexer.scan_workspace(p.id, p.root_path.clone());
            (
                StatusCode::OK,
                Json(json!({ "message": format!("Scan started for '{}'.", p.name) })),
            )
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Project not found" })),
        ),
        Err(e) => {
            tracing::error!("scan_workspace error: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to start scan" })),
            )
        }
    }
}

// ─── POST /api/sync-file ─────────────────────────────────────────────────────
pub async fn sync_file(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<SyncFileRequest>,
) -> impl IntoResponse {
    // Compute SHA-256 hash of current file content
    let mut hasher = Sha256::new();
    hasher.update(payload.content.as_bytes());
    let new_hash = hex::encode(hasher.finalize());

    // Check if file already exists with same hash (skip if unchanged)
    let existing = sqlx::query_as::<_, Document>(
        "SELECT id, project_id, file_path, file_hash FROM documents WHERE project_id = $1 AND file_path = $2"
    )
    .bind(payload.project_id)
    .bind(&payload.file_path)
    .fetch_optional(&state.pg)
    .await;

    match existing {
        Ok(Some(doc)) if doc.file_hash == new_hash => {
            // Hash unchanged — skip re-indexing entirely
            tracing::info!("File '{}' unchanged, skipping re-index.", payload.file_path);
            return (
                StatusCode::OK,
                Json(json!({ "skipped": true, "chunks_indexed": 0 })),
            );
        }
        Err(e) => {
            tracing::error!("sync_file DB query error: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Database error" })),
            );
        }
        _ => {}
    }

    // Enqueue indexing in background; workers will upsert document + chunks transactionally.
    if let Err(e) = state
        .indexer
        .enqueue_content(
            payload.project_id,
            payload.file_path.clone(),
            payload.content.clone(),
        )
        .await
    {
        tracing::error!("sync_file enqueue error: {e}");
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "Indexer unavailable" })),
        );
    }

    (
        StatusCode::ACCEPTED,
        Json(json!({ "skipped": false, "queued": true })),
    )
}

// ─── POST /api/sync-state ────────────────────────────────────────────────────
pub async fn sync_state(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<SyncStateRequest>,
) -> impl IntoResponse {
    let state_key = format!("workspace:{}:active_state", payload.project_id);

    let mut conn = match state.redis.get().await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("sync_state Redis get error: {e}");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "State service unavailable" })),
            );
        }
    };

    if let Some(file) = &payload.current_file {
        let _: () = redis::pipe()
            .hset(&state_key, "current_file_path", file)
            .hset(
                &state_key,
                "cursor_line_number",
                payload.cursor_line.unwrap_or(0),
            )
            .hset(
                &state_key,
                "selected_text",
                payload.selected_text.as_deref().unwrap_or(""),
            )
            .expire(&state_key, ACTIVE_STATE_TTL)
            .query_async(&mut *conn)
            .await
            .unwrap_or(());
    }

    (StatusCode::NO_CONTENT, Json(json!({})))
}

// ─── POST /api/chat (Phase 5 ReAct + SSE Stream) ─────────────────────────────
pub async fn chat(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<ChatRequest>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let chat_key = format!("user:{}:chat:{}", payload.user_id, payload.session_id);
    let state_key = format!("workspace:{}:active_state", payload.project_id);
    let rate_key = format!("ratelimit:user:{}", payload.user_id);

    // Redis validation and state saving
    let mut conn = state.redis.get().await.expect("Redis connect failed");
    let _: () = conn.incr(&rate_key, 1).await.unwrap_or(());
    let _: () = conn.expire(&rate_key, 3600).await.unwrap_or(());

    if let Some(file) = &payload.current_file {
        let _: () = redis::pipe()
            .hset(&state_key, "current_file_path", file)
            .hset(&state_key, "cursor_line_number", payload.cursor_line.unwrap_or(0))
            .expire(&state_key, ACTIVE_STATE_TTL)
            .query_async(&mut *conn)
            .await.unwrap_or(());
    }

    let user_msg = format!("user: {}", payload.message);
    let _: () = conn.lpush(&chat_key, &user_msg).await.unwrap_or(());

    // Context Engine Execution
    let active_state_fut = load_active_state(&state.redis, payload.project_id);
    let history_fut = load_chat_history(&state.redis, payload.project_id, &payload.user_id, &payload.session_id);

    let (active_state_res, history_res) = tokio::join!(active_state_fut, history_fut);
    let active_state = active_state_res.unwrap_or(ActiveEditorState {
        current_file: payload.current_file.clone(),
        cursor_line: payload.cursor_line,
        selected_text: payload.selected_text.clone(),
    });
    let chat_history = history_res.unwrap_or_default();

    let mut embedder = TextEmbedding::try_new(InitOptions::default()).unwrap();
    let embeddings = embedder.embed(vec![format!("query: {}", payload.message)], Some(1)).unwrap();
    let q_emb = embeddings.first().unwrap().to_vec();

    let hybrid_fut = hybrid_search(&state.pg, payload.project_id, &payload.message, &q_emb);
    let active_chunks_fut = load_active_file_chunks(&state.pg, payload.project_id, &active_state);
    let import_chunks_fut = load_import_related_chunks(&state.pg, payload.project_id, &active_state);

    let (hybrid_res, act_res, imp_res) = tokio::join!(hybrid_fut, active_chunks_fut, import_chunks_fut);
    
    let prompt = build_prompt(
        &payload.message,
        &active_state,
        &act_res.unwrap_or_default(),
        &imp_res.unwrap_or_default(),
        &hybrid_res.unwrap_or(crate::context_engine::RetrievedContext { chunks: vec![] }),
        &chat_history,
    );

    // AI Messaging Format setup for DeepSeek/OpenAI compat
    let mut messages: Vec<Value> = vec![
        json!({"role": "system", "content": "You are a senior AI pairs programmer. Use provided tools when necessary."}),
        json!({"role": "user", "content": prompt})
    ];

    let tools = crate::agent::get_agent_tools();
    
    // Server-Sent Events (SSE) Stream Setup
    let (tx, rx) = tokio::sync::mpsc::channel(100);

    tokio::spawn(async move {
        let client = Client::new();
        let api_key = std::env::var("DEEPSEEK_API_KEY").unwrap_or_default();
        
        let mut loop_count = 0;
        let max_loops = 5;

        // ReAct Engine Loop
        while loop_count < max_loops {
            loop_count += 1;

            let request_body = json!({
                "model": "deepseek-coder",
                "messages": messages,
                "tools": tools,
                "tool_choice": "auto",
                "stream": true
            });

            // Perform Streaming API call
            let mut res = match client.post("https://api.deepseek.com/beta/completions")
                .bearer_auth(&api_key)
                .json(&request_body)
                .send()
                .await {
                    Ok(r) => r.bytes_stream(),
                    Err(_) => break,
            };

            let mut tool_invoked = false;
            let mut function_name = String::new();
            let mut function_args = String::new();
            let mut final_text = String::new();

            // Stream parsing
            while let Some(chunk) = res.next().await {
                if let Ok(bytes) = chunk {
                    let chunk_str = String::from_utf8_lossy(&bytes);
                    
                    // Basic chunk processor - checking for standard text or Tool Calls
                    // Extremely simplified for the architecture demo
                    if chunk_str.contains("\"name\": \"read_file\"") {
                        function_name = "read_file".to_string();
                        tool_invoked = true;
                        break;
                    }
                    if chunk_str.contains("\"name\": \"edit_file\"") {
                        function_name = "edit_file".to_string();
                        tool_invoked = true;
                        break;
                    }
                    if chunk_str.contains("\"name\": \"run_terminal_command\"") {
                        function_name = "run_terminal_command".to_string();
                        tool_invoked = true;
                        break;
                    }

                    // Otherwise emit generic text stream backward to VS Code
                    let _ = tx.send(Event::default().data(chunk_str.to_string())).await;
                    final_text.push_str(&chunk_str);
                }
            }

            if tool_invoked {
                // Execute Tool & inject response back into context
                let _ = tx.send(Event::default().data(format!("\n\n*Executing Tool: {}...*\n", function_name))).await;
                
                let tool_result = match function_name.as_str() {
                    "read_file" => crate::agent::tool_read_file("src/main.rs").await.unwrap_or_default(),
                    "edit_file" => crate::agent::tool_edit_file("src/main.rs", 1, 2, "// Edited").await.unwrap_or_default(),
                    "run_terminal_command" => crate::agent::tool_run_terminal("cargo check").await.unwrap_or_default(),
                    _ => "Unknown tool".to_string(),
                };

                messages.push(json!({
                    "role": "function",
                    "name": function_name,
                    "content": tool_result
                }));
                continue; // Think -> Act -> Observe Loop re-run
            }

            break; // Finished safely
        }
    });

    let stream = tokio_stream::wrappers::ReceiverStream::new(rx)
        .map(|event| Ok::<_, Infallible>(event));

    Sse::new(stream)
}

// ─── POST /api/fim (Phase 5 Ghost Text Autocomplete) ──────────────────────────
pub async fn fim(
    Json(payload): Json<FimRequest>,
) -> impl IntoResponse {
    let api_key = std::env::var("DEEPSEEK_API_KEY").unwrap_or_default();
    let client = Client::new();

    // DeepSeek FIM special prompt format.
    // Example format: "<｜fim hole｜>" for center depending on exact model spec.
    // For universal FIM completion:
    let fim_prompt = format!("<｜fim begin｜>{}<｜fim hole｜>{}<｜fim end｜>", payload.prefix, payload.suffix);

    let request_body = json!({
        "model": "deepseek-coder",
        "prompt": fim_prompt,
        "max_tokens": 128,
        "temperature": 0.2,
        "stream": false
    });

    let res = client.post("https://api.deepseek.com/beta/completions")
        .bearer_auth(&api_key)
        .json(&request_body)
        .send()
        .await;

    match res {
        Ok(r) => {
            if let Ok(json_res) = r.json::<Value>().await {
                let completion = json_res["choices"][0]["text"].as_str().unwrap_or_default();
                return (StatusCode::OK, Json(json!({ "completion": completion })));
            }
        }
        Err(e) => tracing::error!("FIM API Error: {}", e),
    }

    (StatusCode::OK, Json(json!({ "completion": "" }))) // Fail silently for ghost text
}
