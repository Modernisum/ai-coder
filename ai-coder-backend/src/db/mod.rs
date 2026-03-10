use anyhow::Result;
use sqlx::PgPool;
use deadpool_redis::Pool as RedisPool;

pub mod postgres;
pub mod redis_client;

use crate::indexer::{start_indexer, IndexerConfig, IndexerHandle};

/// Shared application state injected into all Axum routes via Arc<AppState>
#[derive(Clone)]
pub struct AppState {
    pub pg: PgPool,
    pub redis: RedisPool,
    pub indexer: IndexerHandle,
}

impl AppState {
    pub async fn new() -> Result<Self> {
        let pg = postgres::create_pool().await?;
        let redis = redis_client::create_pool()?;
        let worker_count = std::env::var("INDEXER_WORKERS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(6);
        let embed_batch_size = std::env::var("INDEXER_EMBED_BATCH")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(64);

        let indexer = start_indexer(
            pg.clone(),
            IndexerConfig {
                worker_count,
                embed_batch_size,
            },
        );

        Ok(Self { pg, redis, indexer })
    }
}
