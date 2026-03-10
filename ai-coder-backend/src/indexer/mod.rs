use std::path::PathBuf;

use anyhow::{Context, Result};
use sqlx::PgPool;
use tokio::sync::mpsc;
use tokio::sync::Mutex;
use uuid::Uuid;
use std::sync::Arc;

pub mod embedder;
pub mod parser;
pub mod scanner;
pub mod worker;

#[derive(Debug, Clone)]
pub enum IndexerJob {
    /// Index a file by reading it from disk.
    IndexPath {
        project_id: Uuid,
        /// Absolute path used for reading the file from disk.
        abs_path: PathBuf,
        /// Workspace-relative (forward-slash) path stored in Postgres + used in metadata.
        file_path: String,
    },
    /// Index a file from provided content (e.g. editor sync).
    IndexContent {
        project_id: Uuid,
        file_path: String,
        content: String,
    },
}

#[derive(Clone)]
pub struct IndexerHandle {
    tx: mpsc::Sender<IndexerJob>,
}

impl IndexerHandle {
    pub fn new(tx: mpsc::Sender<IndexerJob>) -> Self {
        Self { tx }
    }

    pub fn scan_workspace(&self, project_id: Uuid, root_path: String) {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let Err(err) = scanner::scan_workspace(root_path.into(), project_id, tx).await {
                tracing::error!("workspace scan failed: {err:#}");
            }
        });
    }

    pub async fn enqueue_path(&self, project_id: Uuid, file_path: PathBuf) -> Result<()> {
        let abs_path = file_path.clone();
        let db_path = file_path.to_string_lossy().replace('\\', "/");
        self.tx
            .send(IndexerJob::IndexPath {
                project_id,
                abs_path,
                file_path: db_path,
            })
            .await
            .context("indexer queue closed")
    }

    pub async fn enqueue_content(
        &self,
        project_id: Uuid,
        file_path: String,
        content: String,
    ) -> Result<()> {
        self.tx
            .send(IndexerJob::IndexContent {
                project_id,
                file_path,
                content,
            })
            .await
            .context("indexer queue closed")
    }
}

pub struct IndexerConfig {
    pub worker_count: usize,
    pub embed_batch_size: usize,
}

pub fn start_indexer(pg: PgPool, cfg: IndexerConfig) -> IndexerHandle {
    let (tx, rx) = mpsc::channel::<IndexerJob>(2048);
    let rx = Arc::new(Mutex::new(rx));

    // Spawn workers. Each worker owns its embedder instance.
    for i in 0..cfg.worker_count {
        let pg = pg.clone();
        let rx = rx.clone();
        let batch_size = cfg.embed_batch_size;
        tokio::spawn(async move {
            if let Err(err) = worker::run_worker_loop(i, pg, batch_size, rx).await {
                tracing::error!("indexer worker {i} loop exited: {err:#}");
            }
        });
    }

    IndexerHandle::new(tx)
}

