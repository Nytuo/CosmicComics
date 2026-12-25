//! When the library is scanned: at start, at regular times, and as soon as its
//! folders change.

use crate::catalog::libraries;
use crate::error::{Error, Result};
use crate::state::Shared;
use cosmic_protocol::command::ScanSettings;
use notify::event::{EventKind, ModifyKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep, timeout, Instant};

/// A file being copied changes again and again: wait for the folder to rest.
const QUIET: Duration = Duration::from_secs(3);
/// Something that never rests must not hold the scan back forever.
const MAX_WAIT: Duration = Duration::from_secs(10 * 60);
const MAX_INTERVAL: u64 = 60 * 24 * 30;

/// The administrator's choices. They start with the environment's and, once
/// changed from the app, are kept with the server's data.
pub struct Schedule {
    file: PathBuf,
    current: watch::Sender<ScanSettings>,
}

impl Schedule {
    pub fn open(data_dir: &Path, default: ScanSettings) -> Self {
        let file = data_dir.join("scan.json");
        let stored = std::fs::read(&file)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok());
        Self {
            file,
            current: watch::Sender::new(stored.unwrap_or(default)),
        }
    }

    pub fn settings(&self) -> ScanSettings {
        self.current.borrow().clone()
    }

    pub fn save(&self, settings: ScanSettings) -> Result<()> {
        if settings.interval_minutes > MAX_INTERVAL {
            return Err(Error::invalid("Choose at most 30 days between scans"));
        }
        let tmp = self.file.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&settings)?)?;
        std::fs::rename(tmp, &self.file)?;
        self.current.send_replace(settings);
        Ok(())
    }

    /// To call when the libraries change: other folders have to be watched.
    pub fn libraries_changed(&self) {
        self.current.send_modify(|_| {});
    }
}

/// Whether an event may add, change or remove a book. Reading one does not.
fn matters(kind: &EventKind) -> bool {
    !matches!(
        kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_))
    )
}

struct Watch {
    changes: mpsc::Receiver<()>,
    // Watching stops with it.
    _watcher: Option<RecommendedWatcher>,
}

impl Watch {
    fn new(roots: &[PathBuf]) -> Self {
        // One waiting signal is enough: a scan looks at everything.
        let (send, changes) = mpsc::channel(1);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_ok_and(|e| matters(&e.kind)) {
                let _ = send.try_send(());
            }
        });
        let mut watcher = match watcher {
            Ok(watcher) => watcher,
            Err(e) => {
                tracing::warn!("Folders cannot be watched: {e}");
                return Self {
                    changes,
                    _watcher: None,
                };
            }
        };
        for root in roots {
            if let Err(e) = watcher.watch(root, RecursiveMode::Recursive) {
                tracing::warn!(
                    "{} is not watched, only scanned at regular times: {e}",
                    root.display()
                );
            }
        }
        Self {
            changes,
            _watcher: Some(watcher),
        }
    }

    /// Returns once something changed and the folders are at rest again.
    async fn settled(&mut self) {
        if self.changes.recv().await.is_none() {
            // Nothing is watched.
            return std::future::pending().await;
        }
        let limit = Instant::now() + MAX_WAIT;
        while Instant::now() < limit {
            if !matches!(timeout(QUIET, self.changes.recv()).await, Ok(Some(()))) {
                break;
            }
        }
    }
}

/// Keeps the library in step with its folders, for as long as the server runs.
pub async fn keep_in_step(state: Shared) {
    let mut settings = state.schedule.current.subscribe();
    state.scanner.run().await;
    loop {
        let ScanSettings {
            interval_minutes,
            watch,
        } = settings.borrow_and_update().clone();
        let mut folders = if watch {
            let roots: Vec<PathBuf> = libraries(&state.repo)
                .await
                .map(|all| all.into_iter().map(|l| l.root).collect())
                .unwrap_or_default();
            Some(Watch::new(&roots))
        } else {
            None
        };
        loop {
            let pause = async {
                match interval_minutes {
                    0 => std::future::pending().await,
                    minutes => sleep(Duration::from_secs(minutes * 60)).await,
                }
            };
            let change = async {
                match &mut folders {
                    Some(folders) => folders.settled().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = pause => {}
                _ = change => tracing::info!("[scan] The folders changed"),
                changed = settings.changed() => match changed {
                    Ok(()) => break,
                    Err(_) => return,
                },
            }
            state.scanner.run().await;
        }
    }
}
