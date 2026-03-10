use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ─── Request / Response payloads ────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct InitWorkspaceRequest {
    pub name: String,
    pub root_path: String,
}

#[derive(Debug, Serialize)]
pub struct InitWorkspaceResponse {
    pub project_id: Uuid,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct SyncFileRequest {
    pub project_id: Uuid,
    pub file_path: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct SyncStateRequest {
    pub project_id: Uuid,
    pub current_file: Option<String>,
    pub cursor_line: Option<i32>,
    pub selected_text: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ScanWorkspaceRequest {
    pub project_id: Uuid,
}

#[derive(Debug, Serialize)]
pub struct SyncFileResponse {
    pub skipped: bool, // true if hash matched, nothing re-indexed
    pub chunks_indexed: usize,
}

#[derive(Debug, Deserialize)]
pub struct ChatRequest {
    pub project_id: Uuid,
    pub user_id: String,
    pub session_id: String,
    pub message: String,
    /// Optional: cursor context
    pub current_file: Option<String>,
    pub cursor_line: Option<i32>,
    pub selected_text: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ChatResponse {
    pub answer: String,
}

#[derive(Debug, Deserialize)]
pub struct FimRequest {
    pub prefix: String,
    pub suffix: String,
}

#[derive(Debug, Serialize)]
pub struct FimResponse {
    pub completion: String,
}

// ─── Database row structs ────────────────────────────────────────────────────

#[derive(Debug, sqlx::FromRow)]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    pub root_path: String,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Document {
    pub id: Uuid,
    pub project_id: Uuid,
    pub file_path: String,
    pub file_hash: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Chunk {
    pub id: Uuid,
    pub document_id: Uuid,
    pub content: String,
    pub ast_node_type: Option<String>,
    pub chunk_index: i32,
}
