//! Catalog downloads that outlast one tool call. The engine downloads and verifies; this only
//! lets a client follow a transfer that takes longer than a request may.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use boxcraft_engine::catalog;
use serde_json::{Value, json};

/// How long one call waits for a transfer before it answers with the progress so far.
const WAIT: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Progress {
    phase: &'static str,
    done: u64,
    total: u64,
    result: Option<Result<PathBuf, String>>,
}

struct Transfer {
    progress: Arc<Mutex<Progress>>,
    worker: JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct Downloads {
    cancelled: Arc<AtomicBool>,
    running: Mutex<HashMap<(String, PathBuf), Transfer>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Downloads {
    /// Start the download of a catalog image into `directory`, or follow the one already running
    /// there. Answers when the verified ISO is in place, when it failed, or after [`WAIT`] with
    /// how far it is.
    pub(super) fn follow(&self, image: &str, directory: &Path) -> Result<Value, String> {
        let key = (image.to_owned(), directory.to_path_buf());
        let mut running = lock(&self.running);
        let progress = match running.get(&key) {
            Some(transfer) => transfer.progress.clone(),
            None => {
                let progress = Arc::new(Mutex::new(Progress::default()));
                let (shared, cancelled) = (progress.clone(), self.cancelled.clone());
                let (id, dir) = key.clone();
                let worker = std::thread::Builder::new()
                    .spawn(move || {
                        let result = catalog::download(&id, &dir, &mut |phase, done, total| {
                            let mut progress = lock(&shared);
                            (progress.phase, progress.done, progress.total) = (phase, done, total);
                            !cancelled.load(Ordering::Relaxed)
                        });
                        lock(&shared).result = Some(result.map_err(|error| error.to_string()));
                    })
                    .map_err(|error| error.to_string())?;
                running.insert(key.clone(), Transfer { progress: progress.clone(), worker });
                progress
            }
        };
        let deadline = Instant::now() + WAIT;
        loop {
            let state = lock(&progress);
            if let Some(result) = &state.result {
                let result = result.clone();
                drop(state);
                if let Some(transfer) = running.remove(&key) {
                    let _ = transfer.worker.join();
                }
                return result.map(|iso| json!({"id":image, "state":"ready", "iso":iso}));
            }
            if Instant::now() >= deadline {
                return Ok(json!({
                    "id":image,
                    "state":"running",
                    "phase":state.phase,
                    "bytes":state.done,
                    "total_bytes":state.total,
                    "next":"Call download_installer again with the same arguments to follow it."
                }));
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Stop every transfer and wait for each to remove its partial file.
    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        for (_, transfer) in lock(&self.running).drain() {
            let _ = transfer.worker.join();
        }
    }
}
