use anyhow::Result;
use ignore::{WalkBuilder, WalkState};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::IndexerJob;

fn to_rel_forward_slash(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

fn is_supported_source_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()) else {
        return false;
    };
    matches!(
        ext.as_str(),
        "rs"
            | "py"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "md"
            | "txt"
            | "go"
            | "java"
            | "c"
            | "cc"
            | "cpp"
            | "h"
            | "hpp"
    )
}

/// Crawl workspace using `.gitignore` rules and enqueue index jobs.
///
/// This is intentionally fast and mostly synchronous (ignore's parallel walker).
/// Actual async file I/O + hashing + parsing + embedding happens in workers.
pub async fn scan_workspace(
    root_path: PathBuf,
    project_id: Uuid,
    tx: mpsc::Sender<IndexerJob>,
) -> Result<()> {
    let root = root_path;

    let walker = WalkBuilder::new(&root)
        .hidden(true)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .follow_links(false)
        .build_parallel();

    walker.run(|| {
        let tx = tx.clone();
        let root = root.clone();
        Box::new(move |result| {
            let Ok(entry) = result else {
                return WalkState::Continue;
            };

            let path = entry.path();
            if !path.is_file() {
                return WalkState::Continue;
            }

            if !is_supported_source_file(path) {
                return WalkState::Continue;
            }

            let file_path = to_rel_forward_slash(&root, path);
            let job = IndexerJob::IndexPath {
                project_id,
                abs_path: path.to_path_buf(),
                file_path,
            };

            if tx.blocking_send(job).is_err() {
                return WalkState::Quit;
            }

            WalkState::Continue
        })
    });

    Ok(())
}

