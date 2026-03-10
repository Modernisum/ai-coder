use anyhow::{Context, Result};
use deadpool_redis::{Config, Pool, Runtime};

pub fn create_pool() -> Result<Pool> {
    let redis_url = std::env::var("REDIS_URL")
        .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string());

    let cfg = Config::from_url(redis_url);
    cfg.create_pool(Some(Runtime::Tokio1))
        .context("Failed to create Redis connection pool")
}
