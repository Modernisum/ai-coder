use axum::{
    extract::{State, WebSocketUpgrade},
    response::IntoResponse,
    routing::{get, post},
    Router,
};
#[allow(unused_imports)]
use std::sync::Arc;

use crate::db::AppState;
use crate::handlers;

pub fn create_router(state: Arc<AppState>) -> Router {
    Router::new()
        // REST endpoints
        .route("/api/init-workspace", post(handlers::init_workspace))
        .route("/api/scan-workspace", post(handlers::scan_workspace))
        .route("/api/sync-file", post(handlers::sync_file))
        .route("/api/sync-state", post(handlers::sync_state))
        .route("/api/chat", post(handlers::chat))
        .route("/api/fim", post(handlers::fim))
        // WebSocket endpoint for real-time streaming (Cursor-style)
        .route("/ws/stream", get(ws_stream_handler))
        .with_state(state)
}

/// WebSocket handler — upgrades HTTP to WS connection for streaming AI output
async fn ws_stream_handler(
    ws: WebSocketUpgrade,
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(|mut socket| async move {
        use axum::extract::ws::Message;
        // TODO Phase 2: real streaming from DeepSeek API will go here
        let placeholder = "Phase 1: WebSocket connection established. Streaming pipeline wired in Phase 2.";
        if socket.send(Message::Text(placeholder.to_string())).await.is_err() {
            tracing::warn!("WebSocket client disconnected before message sent.");
        }
    })
}
