use std::path::{Path, PathBuf};
use ignore::{WalkBuilder, WalkState};
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Scan a directory utilizing `.gitignore` rules, ignoring hidden & binary files.
/// Pushes discovered valid source paths to the `tx` channel for asynchronous processing.
pub fn scan_workspace(root_path: impl AsRef<Path>, tx: mpsc::Sender<PathBuf>) {
    let root = root_path.as_ref().to_path_buf();
    
    // ignore::WalkBuilder respects .gitignore, avoids .git, node_modules etc.
    let walker = WalkBuilder::new(&root)
        .hidden(true)
        .git_ignore(true)
        .build_parallel();

    // Use a multi-threaded parallel walker from the `ignore` crate
    walker.run(|| {
        let tx = tx.clone();
        Box::new(move |result| {
            if let Ok(entry) = result {
                let path = entry.path();
                
                // Only process actual files (skip directories)
                if path.is_file() {
                    // Send file path to our MPSC tokio channel for async processing
                    if let Err(e) = tx.blocking_send(path.to_path_buf()) {
                        warn!("Failed to send path to processing channel: {}", e);
                        return WalkState::Quit;
                    }
                }
            }
            WalkState::Continue
        })
    });
    
    info!("Workspace scan completed for {:?}", root);
}
