use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::mpsc;
use tokio::sync::Mutex;
use uuid::Uuid;

use std::path::PathBuf;
use std::sync::Arc;

use super::{embedder::Embedder, parser, IndexerJob};

const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2MB guard; avoids huge binary/log files.

async fn read_text_file(abs_path: &PathBuf) -> Result<Option<String>> {
    let meta = tokio::fs::metadata(abs_path)
        .await
        .with_context(|| format!("metadata {:?}", abs_path))?;

    if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
        return Ok(None);
    }

    let bytes = tokio::fs::read(abs_path)
        .await
        .with_context(|| format!("read {:?}", abs_path))?;

    match String::from_utf8(bytes) {
        Ok(s) => Ok(Some(s)),
        Err(_) => Ok(None), // non-utf8 => treat as binary
    }
}

fn sha256_hex(s: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    hex::encode(hasher.finalize())
}

async fn fetch_existing_hash(pg: &PgPool, project_id: Uuid, file_path: &str) -> Result<Option<String>> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT file_hash FROM documents WHERE project_id = $1 AND file_path = $2"#,
    )
    .bind(project_id)
    .bind(file_path)
    .fetch_optional(pg)
    .await
    .context("select existing document hash")
}

async fn upsert_document(
    tx: &mut Transaction<'_, Postgres>,
    project_id: Uuid,
    file_path: &str,
    file_hash: &str,
) -> Result<Uuid> {
    let id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO documents (project_id, file_path, file_hash, updated_at)
        VALUES ($1, $2, $3, NOW())
        ON CONFLICT (project_id, file_path) DO UPDATE
            SET file_hash = EXCLUDED.file_hash,
                updated_at = NOW()
        RETURNING id
        "#,
    )
    .bind(project_id)
    .bind(file_path)
    .bind(file_hash)
    .fetch_one(&mut **tx)
    .await
    .context("upsert document")?;

    Ok(id)
}

async fn replace_chunks(
    tx: &mut Transaction<'_, Postgres>,
    document_id: Uuid,
    chunks: Vec<parser::ParsedChunk>,
    embeddings: Vec<Vec<f32>>,
) -> Result<usize> {
    sqlx::query(r#"DELETE FROM chunks WHERE document_id = $1"#)
        .bind(document_id)
        .execute(&mut **tx)
        .await
        .context("delete old chunks")?;

    let mut inserted = 0usize;
    for (idx, (chunk, emb)) in chunks.into_iter().zip(embeddings.into_iter()).enumerate() {
        if emb.len() != 384 {
            continue;
        }

        sqlx::query(
            r#"
            INSERT INTO chunks (document_id, content, ast_node_type, chunk_index, embedding)
            VALUES ($1, $2, $3, $4, $5)
            "#,
        )
        .bind(document_id)
        .bind(chunk.content)
        .bind(chunk.ast_node_type)
        .bind(idx as i32)
        .bind(emb)
        .execute(&mut **tx)
        .await
        .context("insert chunk")?;
        inserted += 1;
    }

    Ok(inserted)
}

async fn process_job(pg: &PgPool, embedder: &Embedder, batch_size: usize, job: IndexerJob) -> Result<()> {
    let (project_id, file_path, content) = match job {
        IndexerJob::IndexContent {
            project_id,
            file_path,
            content,
        } => (project_id, file_path, content),
        IndexerJob::IndexPath {
            project_id,
            abs_path,
            file_path,
        } => {
            let Some(text) = read_text_file(&abs_path).await? else {
                return Ok(());
            };
            (project_id, file_path, text)
        }
    };

    let new_hash = sha256_hex(&content);
    if let Some(existing) = fetch_existing_hash(pg, project_id, &file_path).await? {
        if existing == new_hash {
            return Ok(());
        }
    }

    let chunks = parser::chunk_source(&file_path, &content);
    if chunks.is_empty() {
        return Ok(());
    }

    let texts = chunks.iter().map(|c| c.content.clone()).collect::<Vec<_>>();
    let embeddings = embedder
        .embed_passages(texts, batch_size)
        .await
        .context("embed chunks")?;

    let mut tx = pg.begin().await.context("begin tx")?;
    let document_id = upsert_document(&mut tx, project_id, &file_path, &new_hash).await?;
    let inserted = replace_chunks(&mut tx, document_id, chunks, embeddings).await?;
    tx.commit().await.context("commit tx")?;

    tracing::info!(
        "indexed file={} project={} doc={} chunks={}",
        file_path,
        project_id,
        document_id,
        inserted
    );

    Ok(())
}

pub async fn run_worker_loop(
    worker_id: usize,
    pg: PgPool,
    embed_batch_size: usize,
    rx: Arc<Mutex<mpsc::Receiver<IndexerJob>>>,
) -> Result<()> {
    let embedder = Embedder::new_default().context("init embedder")?;
    tracing::info!("indexer worker {worker_id} ready");

    loop {
        let job = {
            let mut guard = rx.lock().await;
            guard.recv().await
        };

        let Some(job) = job else {
            break;
        };

        if let Err(err) = process_job(&pg, &embedder, embed_batch_size, job).await {
            tracing::warn!("indexer worker {worker_id} job failed: {err:#}");
        }
    }

    Ok(())
}

