//! Finds the panels and reads the words of pages before anyone asks.
//!
//! One page at a time, in the background: readers come first. What is done is
//! noted per book, so that the work goes on where it stopped, and starts over
//! for a file that was replaced.

use crate::catalog::{libraries, record_id, MISSING};
use crate::error::{Error, Result};
use crate::pages::{is_ebook, Pages};
use crate::state::{AppState, Shared};
use cosmic_core::models::BookRecord;
use cosmic_core::services::{ocr_service, panel_model};
use cosmic_protocol::command::{AnalysisSettings, AnalysisStatus, PanelEngine, PanelModelStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;
use tokio::sync::{Mutex as AsyncMutex, Notify};

const MAX_ERRORS: usize = 20;
const MODEL_FILE: &str = "model.onnx";

/// What was last done with a book.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Done {
    /// Size and date of the file.
    file: String,
    /// How its panels were found, once all of them were.
    panels: Option<PanelEngine>,
    /// The language it was read in, once all of it was.
    text: Option<String>,
}

pub struct Analyzer {
    /// One file per book.
    dir: PathBuf,
    settings_file: PathBuf,
    model: PathBuf,
    tesseract: PathBuf,
    /// What Tesseract can read, found at start.
    languages: Vec<String>,
    settings: Mutex<AnalysisSettings>,
    /// Goes up when the settings change: the work under way starts over.
    changes: AtomicU64,
    status: Mutex<AnalysisStatus>,
    download: Arc<Mutex<PanelModelStatus>>,
    /// There may be something to do.
    wake: Arc<Notify>,
    running: AsyncMutex<()>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn fingerprint(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", meta.len(), modified.as_nanos()))
}

fn is_language(name: &str) -> bool {
    name.len() <= 20 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Analyzer {
    /// `wake` is rung by others when books may have appeared.
    pub fn open(data_dir: &Path, tesseract: &Path, pages: &Pages, wake: Arc<Notify>) -> Self {
        let settings_file = data_dir.join("analysis.json");
        let settings: AnalysisSettings = fs::read(&settings_file)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        pages.use_panel_model(settings.engine == PanelEngine::Ai);
        let languages = ocr_service::languages(tesseract).unwrap_or_else(|e| {
            tracing::info!("Words are not read by the server: {e}");
            Vec::new()
        });
        Self {
            dir: data_dir.join("analysis"),
            settings_file,
            model: data_dir.join(MODEL_FILE),
            tesseract: tesseract.to_path_buf(),
            languages,
            settings: Mutex::new(settings),
            changes: AtomicU64::new(0),
            status: Mutex::default(),
            download: Arc::default(),
            wake,
            running: AsyncMutex::default(),
        }
    }

    pub fn settings(&self) -> AnalysisSettings {
        locked(&self.settings).clone()
    }

    pub fn status(&self) -> AnalysisStatus {
        let mut status = locked(&self.status).clone();
        status.languages = self.languages.clone();
        status.model = locked(&self.download).clone();
        status.model.installed = self.model.exists();
        status
    }

    pub fn save(&self, settings: AnalysisSettings, pages: &Pages) -> Result<()> {
        let mut names = std::iter::once(&settings.language).chain(settings.libraries.values());
        if !names.all(|n| is_language(n)) || settings.libraries.len() > 1000 {
            return Err(Error::invalid("Unknown language"));
        }
        if settings.text && self.languages.is_empty() {
            return Err(Error::invalid("Tesseract is not installed on this server"));
        }
        let tmp = self.settings_file.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&settings)?)?;
        fs::rename(tmp, &self.settings_file)?;
        pages.use_panel_model(settings.engine == PanelEngine::Ai);
        *locked(&self.settings) = settings;
        self.changes.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_one();
        Ok(())
    }

    /// Reads the model from disk when it is wanted and there.
    async fn load_model(&self) {
        if self.settings().engine != PanelEngine::Ai || panel_model::ready() || !self.model.exists()
        {
            return;
        }
        let file = self.model.clone();
        let loaded = tokio::task::spawn_blocking(move || panel_model::init_model(&file)).await;
        let failed = match loaded {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(e) => Some(e.to_string()),
        };
        if let Some(e) = &failed {
            tracing::warn!("The panel model cannot be used: {e}");
        }
        locked(&self.download).error = failed;
    }

    /// Fetches the model in the background.
    pub fn download_model(&self, url: &str) {
        {
            let mut download = locked(&self.download);
            if download.downloading {
                return;
            }
            *download = PanelModelStatus {
                downloading: true,
                ..Default::default()
            };
        }
        let (url, file) = (url.to_string(), self.model.clone());
        let (download, wake) = (self.download.clone(), self.wake.clone());
        tokio::spawn(async move {
            let fetched = fetch(&url, &file, &download).await;
            let mut status = locked(&download);
            status.downloading = false;
            if let Err(e) = fetched {
                tracing::warn!("The panel model could not be downloaded: {e}");
                status.error = Some(e.to_string());
            }
            wake.notify_one();
        });
    }

    fn problem(&self, message: String) {
        tracing::warn!("[pages] {message}");
        let mut status = locked(&self.status);
        if status.errors.len() < MAX_ERRORS {
            status.errors.push(message);
        }
    }

    fn done_of(&self, book: &str) -> Done {
        fs::read(self.file_of(book))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    fn file_of(&self, book: &str) -> PathBuf {
        let name = book.replace(|c: char| !c.is_ascii_alphanumeric(), "_");
        self.dir.join(format!("{name}.json"))
    }

    fn note(&self, book: &str, done: &Done) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::write(self.file_of(book), serde_json::to_vec(done)?)?;
        Ok(())
    }

    /// Does what is left to do. Returns early when the settings change.
    pub async fn run(&self, state: &AppState) {
        let _running = self.running.lock().await;
        self.load_model().await;
        let started = self.changes.load(Ordering::SeqCst);
        let settings = self.settings();
        if !settings.panels && !settings.text {
            return;
        }
        *locked(&self.status) = AnalysisStatus {
            running: true,
            ..Default::default()
        };
        if let Err(e) = self.go_through(state, &settings, started).await {
            tracing::error!("[pages] {e:?}");
            self.problem("The work on pages stopped early. The server log has the details".into());
        }
        let mut status = locked(&self.status);
        status.running = false;
        status.current.clear();
        status.finished_at = Some(chrono::Utc::now().to_rfc3339());
    }

    async fn go_through(
        &self,
        state: &AppState,
        settings: &AnalysisSettings,
        started: u64,
    ) -> Result<()> {
        let libraries = libraries(&state.repo).await?;
        let mut books: Vec<BookRecord> = state.repo.get_all_books().await?;
        books.retain(|b| {
            !b.path.is_empty()
                && b.extra.get(MISSING) != Some(&Value::Bool(true))
                && !is_ebook(Path::new(&b.path))
        });
        books.sort_by(|a, b| a.path.cmp(&b.path));
        locked(&self.status).total = books.len() as u64;

        // Without its model, the other way is used, and noted as such.
        let engine = match settings.engine {
            PanelEngine::Ai if panel_model::ready() => PanelEngine::Ai,
            _ => PanelEngine::Simple,
        };
        let mut unread = Vec::new();
        for book in books {
            if self.changes.load(Ordering::SeqCst) != started {
                return Ok(());
            }
            let path = PathBuf::from(&book.path);
            let id = record_id(&book.id);
            // The closest library, when one is inside another.
            let library = libraries
                .iter()
                .filter(|l| path.starts_with(&l.root))
                .max_by_key(|l| l.root.as_os_str().len());
            let language = library
                .and_then(|l| settings.libraries.get(&record_id(&l.record.id)))
                .unwrap_or(&settings.language);
            let mut language = Some(language.clone()).filter(|l| settings.text && !l.is_empty());
            if let Some(wanted) = language.clone().filter(|l| !self.languages.contains(l)) {
                if !unread.contains(&wanted) {
                    self.problem(format!("Tesseract has no data for the language '{wanted}'"));
                    unread.push(wanted);
                }
                language = None;
            }

            let Some(file) = fingerprint(&path) else {
                locked(&self.status).done += 1;
                continue;
            };
            let mut done = self.done_of(&id);
            if done.file != file {
                // The words of the file it replaces say nothing about this one.
                if !done.file.is_empty() {
                    state.texts.delete_book(&id).await?;
                }
                done = Done {
                    file,
                    ..Default::default()
                };
                self.note(&id, &done)?;
            }
            let panels = settings.panels && done.panels != Some(engine);
            let language = language.filter(|l| done.text.as_ref() != Some(l));
            if panels || language.is_some() {
                let whole = self
                    .book(state, &id, &book, panels, language.as_deref(), started)
                    .await;
                match whole {
                    Ok(true) => {
                        if panels {
                            done.panels = Some(engine);
                        }
                        if language.is_some() {
                            done.text = language;
                        }
                        self.note(&id, &done)?;
                    }
                    Ok(false) => {}
                    // What failed is tried again next time.
                    Err(Error::Internal(e)) => self.problem(format!("{}: {e:#}", book.title)),
                    Err(e) => self.problem(format!("{}: {}", book.title, e.parts().2)),
                }
            }
            locked(&self.status).done += 1;
        }
        Ok(())
    }

    /// The pages of one book. False when interrupted.
    async fn book(
        &self,
        state: &AppState,
        id: &str,
        book: &BookRecord,
        panels: bool,
        language: Option<&str>,
        started: u64,
    ) -> Result<bool> {
        let path = Path::new(&book.path);
        {
            let mut status = locked(&self.status);
            status.current = book.title.clone();
            status.page = 0;
            status.pages = 0;
        }
        let count = state.pages.count(path).await?;
        locked(&self.status).pages = count as u64;
        let read = state.texts.languages(id).await?;
        let mut failed = None;
        for page in 0..count {
            if self.changes.load(Ordering::SeqCst) != started {
                return Ok(false);
            }
            locked(&self.status).page = page as u64;
            if panels {
                if let Err(e) = state.pages.panels(path, page).await {
                    failed.get_or_insert(e);
                }
            }
            if let Some(language) = language {
                if read.get(&page).map(String::as_str) != Some(language) {
                    if let Err(e) = self.read(state, id, path, page, language).await {
                        failed.get_or_insert(e);
                    }
                }
            }
        }
        match failed {
            Some(e) => Err(e),
            None => Ok(true),
        }
    }

    async fn read(
        &self,
        state: &AppState,
        id: &str,
        path: &Path,
        page: usize,
        language: &str,
    ) -> Result<()> {
        let picture = state.pages.page(path, page).await?.bytes;
        let (tesseract, lang) = (self.tesseract.clone(), language.to_string());
        let found = tokio::task::spawn_blocking(move || {
            ocr_service::read_page(&tesseract, &picture, &lang)
        })
        .await??;
        Ok(state.texts.save(id, page, found).await?)
    }
}

/// Saves the model aside, then puts it in place.
async fn fetch(url: &str, file: &Path, status: &Mutex<PanelModelStatus>) -> anyhow::Result<()> {
    let mut response = reqwest::get(url).await?.error_for_status()?;
    let total = response.content_length().unwrap_or(0);
    let partial = file.with_extension("part");
    let mut out = tokio::fs::File::create(&partial).await?;
    let mut fetched = 0u64;
    while let Some(chunk) = response.chunk().await? {
        tokio::io::AsyncWriteExt::write_all(&mut out, &chunk).await?;
        fetched += chunk.len() as u64;
        if let Some(percent) = (fetched * 100).checked_div(total) {
            locked(status).percent = percent.min(100) as u8;
        }
    }
    tokio::io::AsyncWriteExt::flush(&mut out).await?;
    drop(out);
    // Only a file the engine can open is kept.
    let checked = partial.clone();
    let loaded = tokio::task::spawn_blocking(move || panel_model::init_model(&checked)).await?;
    if let Err(e) = loaded {
        let _ = tokio::fs::remove_file(&partial).await;
        anyhow::bail!("This is not a usable model: {e}");
    }
    tokio::fs::rename(&partial, file).await?;
    Ok(())
}

/// Works through the library after each scan and change of the settings.
pub async fn keep_analyzing(state: Shared) {
    loop {
        state.analysis.run(&state).await;
        state.scanner.finished.notified().await;
    }
}
