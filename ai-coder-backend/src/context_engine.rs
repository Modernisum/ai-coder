use anyhow::{Context, Result};
use deadpool_redis::Pool as RedisPool;
use redis::AsyncCommands;
use sqlx::PgPool;
use tiktoken_rs::o200k_base;
use uuid::Uuid;

use crate::models::Chunk;

const MAX_CONTEXT_TOKENS: usize = 80_000;
const SYSTEM_TOKENS_BUDGET: usize = 2_000;
const ACTIVE_STATE_BUDGET: usize = 10_000;
const CHAT_HISTORY_BUDGET: usize = 5_000;

#[derive(Debug, Clone)]
pub struct ActiveEditorState {
    pub current_file: Option<String>,
    pub cursor_line: Option<i32>,
    pub selected_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RetrievedContext {
    pub chunks: Vec<ChunkWithScore>,
}

#[derive(Debug, Clone)]
pub struct ChunkWithScore {
    pub chunk: Chunk,
    pub score: f32,
}

fn token_count(encoding: &tiktoken_rs::CoreBPE, text: &str) -> usize {
    encoding.encode_with_special_tokens(text).len()
}

pub async fn load_active_state(
    redis: &RedisPool,
    project_id: Uuid,
) -> Result<ActiveEditorState> {
    let mut conn = redis.get().await.context("redis get in load_active_state")?;
    let state_key = format!("workspace:{}:active_state", project_id);
    let map: redis::RedisResult<redis::Value> =
        redis::cmd("HGETALL").arg(&state_key).query_async(&mut conn).await;

    let mut current_file = None;
    let mut cursor_line = None;
    let mut selected_text = None;

    if let Ok(redis::Value::Bulk(values)) = map {
        let mut iter = values.into_iter();
        while let (Some(field), Some(value)) = (iter.next(), iter.next()) {
            if let (redis::Value::Data(f), redis::Value::Data(v)) = (field, value) {
                let key = String::from_utf8_lossy(&f);
                let val = String::from_utf8_lossy(&v).to_string();
                match key.as_ref() {
                    "current_file_path" => current_file = Some(val),
                    "cursor_line_number" => {
                        cursor_line = val.parse::<i32>().ok();
                    }
                    "selected_text" => {
                        if !val.is_empty() {
                            selected_text = Some(val);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(ActiveEditorState {
        current_file,
        cursor_line,
        selected_text,
    })
}

pub async fn hybrid_search(
    pg: &PgPool,
    project_id: Uuid,
    question: &str,
    embedding: &[f32],
) -> Result<RetrievedContext> {

    let emb = embedding.to_vec();

    // 1. Fetch all vectors for this project to calculate semantic distance in Rust
    // Using `sqlx::query` to bypass compile-time struct checking and map manually
    let vector_rows = sqlx::query(
        r#"
        SELECT c.id, c.document_id, c.content, c.ast_node_type, c.chunk_index, c.embedding
        FROM chunks c
        JOIN documents d ON d.id = c.document_id
        WHERE d.project_id = $1
        "#,
    )
    .bind(project_id)
    .fetch_all(pg);

    let keyword_fut = sqlx::query_as::<_, Chunk>(
        r#"
        SELECT c.id, c.document_id, c.content, c.ast_node_type, c.chunk_index
        FROM chunks c
        JOIN documents d ON d.id = c.document_id
        WHERE d.project_id = $1
        ORDER BY ts_rank_cd(c.fts_vector, plainto_tsquery('english', $2)) DESC
        LIMIT 10
        "#,
    )
    .bind(project_id)
    .bind(question)
    .fetch_all(pg);

    let (vector_rows_res, keyword_rows_res) = tokio::join!(vector_rows, keyword_fut);
    let vector_raw = vector_rows_res.context("vector search query")?;
    let keyword_rows = keyword_rows_res.context("keyword search query")?;

    use sqlx::Row;
    
    // Pure Rust Cosine Similarity mathematically computed
    let mut scored_chunks: Vec<(Chunk, f32)> = vector_raw.into_iter().filter_map(|r| {
        let e: Option<Vec<f32>> = r.try_get("embedding").unwrap_or(None);
        let e_vec = e?;
        if e_vec.is_empty() { return None; }
        
        let dot: f32 = e_vec.iter().zip(embedding).map(|(a, b)| a * b).sum();
        let mag_a: f32 = e_vec.iter().map(|a| a * a).sum::<f32>().sqrt();
        let mag_b: f32 = embedding.iter().map(|b| b * b).sum::<f32>().sqrt();
        
        let sim = if mag_a == 0.0 || mag_b == 0.0 { 0.0 } else { dot / (mag_a * mag_b) };
        
        let c = Chunk {
            id: r.get("id"),
            document_id: r.get("document_id"),
            content: r.get("content"),
            ast_node_type: r.get("ast_node_type"),
            chunk_index: r.get("chunk_index"),
        };
        Some((c, sim))
    }).collect();

    // Sort descending by similarity
    scored_chunks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored_chunks.truncate(10);
    
    let vector_top_10: Vec<Chunk> = scored_chunks.into_iter().map(|(c, _)| c).collect();

    // Reciprocal Rank Fusion
    let mut scores = std::collections::HashMap::<Uuid, (Chunk, f32)>::new();
    let k: f32 = 60.0;

    for (rank, row) in vector_top_10.into_iter().enumerate() {
        let r = rank as f32 + 1.0;
        let delta = 1.0 / (k + r);
        scores
            .entry(row.id)
            .and_modify(|(_, s)| *s += delta)
            .or_insert((row, delta));
    }

    for (rank, row) in keyword_rows.into_iter().enumerate() {
        let r = rank as f32 + 1.0;
        let delta = 1.0 / (k + r);
        scores
            .entry(row.id)
            .and_modify(|(_, s)| *s += delta)
            .or_insert((row, delta));
    }

    let mut combined: Vec<ChunkWithScore> = scores
        .into_iter()
        .map(|(_, (chunk, score))| ChunkWithScore { chunk, score })
        .collect();

    combined.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    combined.truncate(5);

    Ok(RetrievedContext { chunks: combined })
}

pub async fn load_active_file_chunks(
    pg: &PgPool,
    project_id: Uuid,
    active: &ActiveEditorState,
) -> Result<Vec<Chunk>> {
    let Some(ref path) = active.current_file else {
        return Ok(vec![]);
    };

    let rows = sqlx::query_as::<_, Chunk>(
        r#"
        SELECT c.id, c.document_id, c.content, c.ast_node_type, c.chunk_index
        FROM chunks c
        JOIN documents d ON d.id = c.document_id
        WHERE d.project_id = $1
          AND d.file_path = $2
        ORDER BY c.chunk_index
        "#,
    )
    .bind(project_id)
    .bind(path)
    .fetch_all(pg)
    .await
    .context("load_active_file_chunks")?;

    Ok(rows)
}

pub async fn load_import_related_chunks(
    pg: &PgPool,
    project_id: Uuid,
    active: &ActiveEditorState,
) -> Result<Vec<Chunk>> {
    let Some(ref path) = active.current_file else {
        return Ok(vec![]);
    };

    // Get all chunks for the active file, then scan imports from their content.
    let rows = sqlx::query(
        r#"
        SELECT c.id, c.document_id, c.content, c.ast_node_type, c.chunk_index, d.file_path
        FROM chunks c
        JOIN documents d ON d.id = c.document_id
        WHERE d.project_id = $1
          AND d.file_path = $2
        ORDER BY c.chunk_index
        "#,
    )
    .bind(project_id)
    .bind(path)
    .fetch_all(pg)
    .await
    .context("load_import_related_chunks base")?;

    use sqlx::Row;

    let mut imported_modules = Vec::<String>::new();
    for row in &rows {
        let content: &str = row.get("content");
        if let Some(first_line) = content.lines().next() {
            let l = first_line.trim();
            if l.starts_with("use ") || l.starts_with("import ") {
                imported_modules.push(l.to_string());
            }
        }
    }

    if imported_modules.is_empty() {
        return Ok(vec![]);
    }

    // Very lightweight heuristic: fetch chunks whose content mentions imported module symbols.
    let pattern = imported_modules.join(" ");
    let related = sqlx::query_as::<_, Chunk>(
        r#"
        SELECT c.id, c.document_id, c.content, c.ast_node_type, c.chunk_index
        FROM chunks c
        JOIN documents d ON d.id = c.document_id
        WHERE d.project_id = $1
          AND c.fts_vector @@ plainto_tsquery('english', $2)
        ORDER BY c.chunk_index
        LIMIT 20
        "#,
    )
    .bind(project_id)
    .bind(pattern)
    .fetch_all(pg)
    .await
    .context("load_import_related_chunks related")?;

    Ok(related)
}

pub async fn load_chat_history(
    redis: &RedisPool,
    project_id: Uuid,
    user_id: &str,
    session_id: &str,
) -> Result<Vec<String>> {
    let mut conn = redis.get().await.context("redis get in load_chat_history")?;
    let chat_key = format!("user:{}:chat:{}", user_id, session_id);
    let items: Vec<String> = conn.lrange(&chat_key, 0, 20).await.unwrap_or_default();

    // Stored newest-first; reverse to oldest-first
    let mut items = items;
    items.reverse();

    Ok(items)
}

pub fn build_prompt(
    question: &str,
    active: &ActiveEditorState,
    active_chunks: &[Chunk],
    import_chunks: &[Chunk],
    retrieved: &RetrievedContext,
    chat_history: &[String],
) -> String {
    let encoding = o200k_base().expect("o200k_base encoding");

    let mut total_tokens = 0usize;
    let mut sections = Vec::<String>::new();

    // Bucket 1: System prompt
    let system = r#"
You are "AI Coder", an expert AI pair programmer working inside a code editor.
You see only the code and metadata provided in this prompt.
Be precise, avoid hallucinating symbols that are not present.
Prefer small, local changes over big rewrites unless explicitly requested.
"#;
    let system_tokens = token_count(&encoding, system);
    total_tokens += system_tokens.min(SYSTEM_TOKENS_BUDGET);
    sections.push(format!("<system>\n{}\n</system>", system.trim()));

    // Bucket 2: Active editor state
    let mut active_section = String::new();
    if let Some(ref file) = active.current_file {
        active_section.push_str(&format!(
            "File: {}\n",
            file
        ));
    }
    if let Some(line) = active.cursor_line {
        active_section.push_str(&format!("Cursor line: {}\n", line));
    }
    if let Some(ref sel) = active.selected_text {
        active_section.push_str("Selected code:\n");
        active_section.push_str(sel);
        active_section.push('\n');
    }

    if !active_chunks.is_empty() {
        active_section.push_str("\nActive file chunks:\n");
        for chunk in active_chunks {
            active_section.push_str("-----\n");
            active_section.push_str(&chunk.content);
            active_section.push('\n');
        }
    }

    let active_tokens = token_count(&encoding, &active_section);
    if total_tokens + active_tokens <= SYSTEM_TOKENS_BUDGET + ACTIVE_STATE_BUDGET {
        total_tokens += active_tokens;
        sections.push(format!("<active_state>\n{}\n</active_state>", active_section.trim()));
    }

    // Bucket 3: Chat history
    let mut history_section = String::new();
    for msg in chat_history {
        history_section.push_str(msg);
        history_section.push('\n');
    }
    let history_tokens = token_count(&encoding, &history_section);
    if total_tokens + history_tokens <= SYSTEM_TOKENS_BUDGET + ACTIVE_STATE_BUDGET + CHAT_HISTORY_BUDGET {
        total_tokens += history_tokens;
        sections.push(format!("<chat_history>\n{}\n</chat_history>", history_section.trim()));
    }

    // Bucket 4: Retrieved + import-related context
    let mut context_section = String::new();

    if !import_chunks.is_empty() {
        context_section.push_str("Import-related definitions:\n");
        for chunk in import_chunks {
            context_section.push_str("-----\n");
            context_section.push_str(&chunk.content);
            context_section.push('\n');
        }
    }

    if !retrieved.chunks.is_empty() {
        context_section.push_str("\nHybrid search context:\n");
        for cw in &retrieved.chunks {
            context_section.push_str("-----\n");
            context_section.push_str(&cw.chunk.content);
            context_section.push('\n');
        }
    }

    let mut context_tokens = token_count(&encoding, &context_section);
    if total_tokens + context_tokens > MAX_CONTEXT_TOKENS {
        // If overflowing, aggressively trim by dropping from the end.
        let lines: Vec<String> = context_section.lines().map(|s| s.to_owned()).collect();
        let mut kept: Vec<String> = Vec::new();
        for line in &lines {
            kept.push(line.clone());
            let candidate = kept.join("\n");
            let tokens = token_count(&encoding, &candidate);
            if total_tokens + tokens > MAX_CONTEXT_TOKENS {
                kept.pop();
                break;
            }
            context_tokens = tokens;
        }
        context_section = kept.join("\n");
    }
    if !context_section.is_empty() {
        total_tokens += context_tokens;
        sections.push(format!("<retrieved_context>\n{}\n</retrieved_context>", context_section.trim()));
    }

    // Final: user question
    let user_section = format!("<user_question>\n{}\n</user_question>", question.trim());
    sections.push(user_section);

    sections.join("\n\n")
}

