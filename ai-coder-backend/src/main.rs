use std::sync::Arc;
use std::net::SocketAddr;

use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

mod db;
mod handlers;
mod models;
mod routes;
mod indexer;
mod context_engine;
pub mod agent;

#[tokio::main]
async fn main() {
    // Load .env file
    dotenvy::dotenv().ok();

    // Initialize structured tracing/logging
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ai_coder_backend=debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Starting AI Coder Backend...");

    // Initialize shared AppState (PgPool + Redis pool)
    let state = Arc::new(
        db::AppState::new()
            .await
            .expect("Failed to initialize AppState. Check DATABASE_URL and REDIS_URL in .env"),
    );

    // Run SQLx migrations automatically on startup
    tracing::info!("Running database migrations...");
    sqlx::migrate!("./migrations")
        .run(&state.pg)
        .await
        .expect("Migration failed");
    tracing::info!("Migrations applied successfully.");

    // CORS: allow requests from VS Code webviews (vscode-webview:// origin)
    // In development, also allow localhost
    let cors = CorsLayer::new()
        .allow_origin(Any) // Tighten in production with explicit origins
        .allow_methods(Any)
        .allow_headers(Any);

    // Build the full Axum router
    let app = routes::create_router(state)
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("Server listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");

    axum::serve(listener, app)
        .await
        .expect("Server crashed unexpectedly");
}
