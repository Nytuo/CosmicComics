//! Keeps the library in step with the folders.
//!
//! A scan only ever adds, moves or hides: books that disappear are marked as
//! missing and come back, with everyone's progress, if their file does.

use crate::catalog::{libraries, record_id, Library, FILE_SIZE, MISSING};
use crate::error::Result;
use crate::pages::Pages;
use cosmic_core::models::{BookRecord, SeriesRecord};
use cosmic_core::providers::{ApiCredentials, ProviderKind};
use cosmic_core::repositories::surreal_repo::SurrealRepo;
use cosmic_core::services::archive_service::download_image_to_disk;
use cosmic_core::services::scan_service;
use cosmic_core::utils::{is_image_file, VALID_BOOK_EXTENSION};
use cosmic_protocol::command::ScanStatus;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::Notify;

/// A folder needs this many images to be a book: one is usually its cover.
const MIN_FOLDER_PAGES: usize = 2;
const MAX_REPORTED_ERRORS: usize = 20;
/// Created by NAS systems and archivers next to real files.
const SKIPPED_FOLDERS: &[&str] = &[
    "@eadir",
    "#recycle",
    "$recycle.bin",
    "__macosx",
    "lost+found",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    path: PathBuf,
    /// Folder of its series. `None` for a book on its own.
    series: Option<PathBuf>,
    size: u64,
}

#[derive(Debug, Default)]
struct Walk {
    books: Vec<Found>,
    errors: Vec<String>,
}

/// "Volume 3", "Ch. 12", "Tome 4": a part of a series, not a series.
fn is_part_folder(name: &str) -> bool {
    const WORDS: &[&str] = &[
        "volume", "vol", "v", "tome", "t", "chapter", "chap", "ch", "c", "chapitre", "issue",
        "book", "part", "season", "arc", "band", "tomo",
    ];
    let name = name.trim().to_lowercase();
    let word: String = name.chars().take_while(|c| c.is_alphabetic()).collect();
    let rest = name[word.len()..].trim_start_matches([' ', '.', '-', '_', '#']);
    let number: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    !number.is_empty()
        && (word.is_empty() && rest.len() == number.len() || WORDS.contains(&word.as_str()))
}

/// The folder that names the series of a book kept in `folder`.
fn series_folder(root: &Path, folder: &Path) -> Option<PathBuf> {
    let mut current = folder;
    if current == root {
        return None;
    }
    while let Some(parent) = current.parent().filter(|p| *p != root) {
        let name = current.file_name().unwrap_or_default().to_string_lossy();
        if !is_part_folder(&name) {
            break;
        }
        current = parent;
    }
    Some(current.to_path_buf())
}

fn is_book_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        let ext = ext.to_string_lossy();
        VALID_BOOK_EXTENSION
            .iter()
            .any(|valid| valid.eq_ignore_ascii_case(&ext))
    })
}

fn walk(root: &Path) -> std::io::Result<Walk> {
    let mut walk = Walk::default();
    let mut seen = HashSet::new();
    // The root itself has to be readable, or the library is not there.
    fs::read_dir(root)?;
    visit(root, root, &mut seen, &mut walk);
    Ok(walk)
}

/// Returns whether anything was found in `dir`.
fn visit(root: &Path, dir: &Path, seen: &mut HashSet<PathBuf>, walk: &mut Walk) -> bool {
    // Links may lead back to a parent.
    if !fs::canonicalize(dir).is_ok_and(|real| seen.insert(real)) {
        return false;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            walk.errors.push(format!("{}: {e}", dir.display()));
            return false;
        }
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    let mut images = Vec::new();
    let mut files = Vec::new();
    let mut found = false;
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') || SKIPPED_FOLDERS.contains(&name.to_lowercase().as_str()) {
            continue;
        }
        if path.is_dir() {
            found |= visit(root, &path, seen, walk);
        } else if is_book_file(&path) {
            files.push(path);
        } else if is_image_file(&name) {
            images.push(path);
        }
    }

    let size = |path: &Path| fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    // "Author/Title/title.epub": the folder is the book's own, not a series.
    let lone_ebook = !found
        && files.len() == 1
        && files[0]
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("epub"));
    let holder = if lone_ebook && dir != root {
        dir.parent().unwrap_or(root)
    } else {
        dir
    };
    let series = series_folder(root, holder);
    for path in &files {
        walk.books.push(Found {
            size: size(path),
            path: path.clone(),
            series: series.clone(),
        });
    }
    if files.is_empty() && !found && images.len() >= MIN_FOLDER_PAGES && dir != root {
        walk.books.push(Found {
            path: dir.to_path_buf(),
            series: series_folder(root, dir.parent().unwrap_or(root)),
            size: images.iter().map(|p| size(p)).sum(),
        });
        return true;
    }
    found || !files.is_empty()
}

pub struct Scanner {
    repo: SurrealRepo,
    pages: Arc<Pages>,
    status: Mutex<ScanStatus>,
    running: AsyncMutex<()>,
    /// Rung at the end of each scan.
    pub finished: Arc<Notify>,
}

impl Scanner {
    pub async fn open(repo: SurrealRepo, pages: Arc<Pages>) -> Result<Self> {
        repo.db()
            .query("DEFINE TABLE IF NOT EXISTS ignored_path SCHEMALESS")
            .await?
            .check()?;
        Ok(Self {
            repo,
            pages,
            status: Mutex::default(),
            running: AsyncMutex::default(),
            finished: Arc::default(),
        })
    }

    pub fn status(&self) -> ScanStatus {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn report(&self, change: impl FnOnce(&mut ScanStatus)) {
        change(&mut self.status.lock().unwrap_or_else(|e| e.into_inner()));
    }

    fn problem(&self, message: String) {
        tracing::warn!("[scan] {message}");
        self.report(|s| {
            if s.errors.len() < MAX_REPORTED_ERRORS {
                s.errors.push(message);
            }
        });
    }

    /// Starts a scan in the background. A scan asked for during another one runs
    /// after it, as the first may already be past the new files.
    pub fn start(self: &Arc<Self>) {
        self.report(|s| s.running = true);
        let scanner = self.clone();
        tokio::spawn(async move { scanner.run().await });
    }

    pub async fn run(&self) {
        let _running = self.running.lock().await;
        self.report(|s| {
            *s = ScanStatus {
                running: true,
                ..Default::default()
            }
        });
        if let Err(e) = self.scan().await {
            tracing::error!("[scan] {e:?}");
            self.problem("The scan stopped early. The server log has the details".into());
        }
        self.report(|s| {
            s.running = false;
            s.current.clear();
            s.finished_at = Some(chrono::Utc::now().to_rfc3339());
        });
        let status = self.status();
        tracing::info!(
            "[scan] {} new series, {} new books, {} missing",
            status.added_series,
            status.added_books,
            status.missing_books
        );
        self.finished.notify_one();
    }

    async fn scan(&self) -> Result<()> {
        let stored = self.repo.get_all_api_credentials().await?;
        let creds = ApiCredentials::from_stored(&stored);
        let all = libraries(&self.repo).await?;
        for library in &all {
            // A library inside another one keeps its own books.
            let inner: Vec<&PathBuf> = all
                .iter()
                .map(|l| &l.root)
                .filter(|r| **r != library.root && r.starts_with(&library.root))
                .collect();
            let root = library.root.clone();
            let walk = match tokio::task::spawn_blocking(move || walk(&root)).await? {
                Ok(walk) => walk,
                Err(e) => {
                    self.problem(format!("{}: {e}", library.record.name));
                    continue;
                }
            };
            walk.errors.iter().cloned().for_each(|e| self.problem(e));
            let complete = walk.errors.is_empty();
            let books = walk
                .books
                .into_iter()
                .filter(|b| !inner.iter().any(|r| b.path.starts_with(r)))
                .collect();
            self.sync_library(library, &inner, books, complete, &creds)
                .await?;
        }
        Ok(())
    }

    async fn sync_library(
        &self,
        library: &Library,
        inner: &[&PathBuf],
        found: Vec<Found>,
        complete: bool,
        creds: &ApiCredentials,
    ) -> Result<()> {
        let ignored = self.ignored().await?;
        let mut known: HashMap<PathBuf, BookRecord> = self
            .repo
            .get_all_books()
            .await?
            .into_iter()
            .filter(|b| !b.path.is_empty())
            .map(|b| (PathBuf::from(&b.path), b))
            .filter(|(path, _)| {
                path.starts_with(&library.root) && !inner.iter().any(|r| path.starts_with(r))
            })
            .collect();
        if found.is_empty() && !known.is_empty() {
            // More likely a disk that is not mounted than an emptied library.
            self.problem(format!(
                "{}: the folder is empty, so nothing was changed",
                library.record.name
            ));
            return Ok(());
        }
        self.report(|s| s.total += found.len() as u64);

        let mut new = Vec::new();
        for book in found {
            match known.remove(&book.path) {
                Some(record) => {
                    self.refresh_known(&record, &book).await?;
                    self.report(|s| s.done += 1);
                }
                None if ignored.iter().any(|i| book.path.starts_with(i)) => {
                    self.report(|s| s.done += 1)
                }
                None => new.push(book),
            }
        }

        // What is left in `known` has no file any more.
        let mut series = HashMap::new();
        for book in new {
            self.report(|s| s.current = book.path.display().to_string());
            if let Err(e) = self
                .add_book(library, &book, &mut known, &mut series, creds)
                .await
            {
                tracing::error!("[scan] {}: {e:?}", book.path.display());
                self.problem(format!("{}: could not be added", book.path.display()));
            }
            self.report(|s| s.done += 1);
        }

        for (path, record) in known {
            // A folder that could not be read is not a deleted one.
            if !complete && !path.parent().is_some_and(Path::exists) {
                continue;
            }
            self.report(|s| s.missing_books += 1);
            if record.extra.get(MISSING) != Some(&Value::Bool(true)) {
                self.set(&record_id(&record.id), [("extra.missing", json!(true))])
                    .await?;
            }
        }
        Ok(())
    }

    async fn set<const N: usize>(&self, book: &str, fields: [(&str, Value); N]) -> Result<()> {
        let fields = fields.map(|(k, v)| (k.to_string(), v)).into();
        Ok(self.repo.update_book_fields(book, fields).await?)
    }

    async fn page_count(&self, path: &Path) -> i64 {
        self.pages.count(path).await.unwrap_or(0) as i64
    }

    async fn refresh_known(&self, record: &BookRecord, found: &Found) -> Result<()> {
        let id = record_id(&record.id);
        let same_size = record.extra.get(FILE_SIZE).and_then(Value::as_u64) == Some(found.size);
        if !same_size {
            self.set(
                &id,
                [
                    ("extra.file_size", json!(found.size)),
                    ("page_count", json!(self.page_count(&found.path).await)),
                ],
            )
            .await?;
        }
        if record.extra.get(MISSING) == Some(&Value::Bool(true)) {
            self.set(&id, [("extra.missing", json!(false))]).await?;
        }
        Ok(())
    }

    async fn add_book(
        &self,
        library: &Library,
        found: &Found,
        gone: &mut HashMap<PathBuf, BookRecord>,
        series: &mut HashMap<PathBuf, SeriesRecord>,
        creds: &ApiCredentials,
    ) -> Result<()> {
        // The same file under another folder: it moved, and keeps its history.
        let old = gone
            .iter()
            .find(|(path, record)| {
                path.file_name() == found.path.file_name()
                    && record.extra.get(FILE_SIZE).and_then(Value::as_u64) == Some(found.size)
            })
            .map(|(path, _)| path.clone());
        let moved = old.and_then(|path| gone.remove(&path));

        let parent = match &found.series {
            None => None,
            Some(folder) => {
                if !series.contains_key(folder) {
                    let previous = moved.as_ref().and_then(|b| b.series_id.clone());
                    let record = self
                        .series_for(folder, previous, library.record.local_only, creds)
                        .await?;
                    series.insert(folder.clone(), record);
                }
                series.get(folder)
            }
        };

        if let Some(record) = moved {
            return self
                .set(
                    &record_id(&record.id),
                    [
                        ("path", json!(found.path.to_string_lossy())),
                        ("series_id", json!(parent.map(|s| record_id(&s.id)))),
                        ("extra.missing", json!(false)),
                    ],
                )
                .await;
        }

        let created = scan_service::import_book(&self.repo, &found.path, parent).await?;
        if found
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            if let Ok(page) = self.pages.page(&found.path, 0).await {
                scan_service::save_book_cover(&created, &page.bytes, &self.repo).await;
            }
        }
        let pages = match self.page_count(&found.path).await {
            0 => created.page_count,
            pages => pages,
        };
        self.set(
            &record_id(&created.id),
            [
                ("extra.file_size", json!(found.size)),
                ("page_count", json!(pages)),
                ("created_at", json!(chrono::Utc::now().to_rfc3339())),
            ],
        )
        .await?;
        self.report(|s| s.added_books += 1);
        Ok(())
    }

    /// The series of a folder: the one already there, the one that moved there,
    /// or a new one described by the best provider match.
    async fn series_for(
        &self,
        folder: &Path,
        previous: Option<String>,
        local_only: bool,
        creds: &ApiCredentials,
    ) -> Result<SeriesRecord> {
        let path = folder.to_string_lossy().to_string();
        if let Some(series) = self.repo.get_series_by_path(&path).await? {
            return Ok(series);
        }
        if let Some(id) = previous {
            if let Some(mut series) = self.repo.get_series_by_id(&id).await? {
                if !Path::new(&series.path).exists() {
                    let fields = HashMap::from([("path".to_string(), json!(path))]);
                    self.repo.update_series_fields(&id, fields).await?;
                    series.path = path;
                    return Ok(series);
                }
            }
        }

        let mut record =
            match scan_service::build_series_for_folder(folder, local_only, creds).await {
                Ok(record) => record,
                Err(e) => {
                    tracing::warn!("[scan] No metadata for {path}: {e}");
                    scan_service::local_series(folder).await
                }
            };
        self.save_images(&mut record).await;
        let created = self.repo.create_series(record).await?;
        self.report(|s| s.added_series += 1);
        Ok(created)
    }

    /// Keeps a copy of the cover, so that it outlives the provider's link and
    /// readers do not have to contact its site.
    async fn save_images(&self, record: &mut SeriesRecord) {
        if record.provider_id == ProviderKind::Manual.id() {
            return;
        }
        let Some(url) = record.cover_url.clone().filter(|u| u.starts_with("http")) else {
            return;
        };
        let name = format!("{}_s_{}", record.provider_id, record.external_id);
        match download_image_to_disk(&url, &self.repo.covers_dir, &name).await {
            Ok(saved) => {
                if record.bg_url.as_ref() == Some(&url) {
                    record.bg_url = Some(saved.clone());
                }
                record.cover_url = Some(saved);
            }
            Err(e) => tracing::warn!("[scan] Cover of {}: {e}", record.title),
        }
    }

    async fn ignored(&self) -> Result<Vec<PathBuf>> {
        let paths: Vec<String> = self
            .repo
            .db()
            .query("SELECT VALUE path FROM ignored_path")
            .await?
            .check()?
            .take(0)?;
        Ok(paths.into_iter().map(PathBuf::from).collect())
    }

    /// Remembers that something was removed on purpose: its files are still
    /// there, and the next scan must not bring it back.
    pub async fn ignore(&self, path: &str) -> Result<()> {
        if path.is_empty() {
            return Ok(());
        }
        self.repo
            .db()
            .query("UPSERT type::thing('ignored_path', $path) SET path = $path")
            .bind(("path", path.to_string()))
            .await?
            .check()?;
        Ok(())
    }

    /// Adding a library again brings back what had been removed from it.
    pub async fn stop_ignoring(&self, root: &Path) -> Result<()> {
        for path in self.ignored().await? {
            if path.starts_with(root) {
                self.repo
                    .db()
                    .query("DELETE type::thing('ignored_path', $path)")
                    .bind(("path", path.to_string_lossy().to_string()))
                    .await?
                    .check()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(root: &Path, files: &[&str]) {
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
    }

    fn layout(root: &Path) -> Vec<(String, Option<String>)> {
        let relative = |p: &Path| p.strip_prefix(root).unwrap().to_string_lossy().to_string();
        let mut books: Vec<_> = walk(root)
            .unwrap()
            .books
            .iter()
            .map(|b| (relative(&b.path), b.series.as_deref().map(relative)))
            .collect();
        books.sort();
        books
    }

    fn expect(list: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.map(str::to_string)))
            .collect()
    }

    #[test]
    fn usual_layouts_are_understood() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        touch(
            root,
            &[
                "One Shot.cbz",
                "Saga/Saga 01.cbz",
                "Saga/Saga 02.CBR",
                "Marvel/Spider-Man/01.cbz",
                "Berserk/Volume 1/ch1.cbz",
                "Berserk/Vol. 2/ch2.cbz",
                "Akira/Tome 1/001.jpg",
                "Akira/Tome 1/002.jpg",
                "Saga/cover.jpg",
                "Saga/.hidden/x.cbz",
                "Saga/@eaDir/Saga 01.cbz",
                "Books/Herbert/Dune/dune.epub",
                "Books/Herbert/Dune/cover.jpg",
                "Solo/solo.epub",
                "readme.txt",
            ],
        );
        assert_eq!(
            layout(root),
            expect(&[
                ("Akira/Tome 1", Some("Akira")),
                ("Berserk/Vol. 2/ch2.cbz", Some("Berserk")),
                ("Berserk/Volume 1/ch1.cbz", Some("Berserk")),
                ("Books/Herbert/Dune/dune.epub", Some("Books/Herbert")),
                ("Marvel/Spider-Man/01.cbz", Some("Marvel/Spider-Man")),
                ("One Shot.cbz", None),
                ("Saga/Saga 01.cbz", Some("Saga")),
                ("Saga/Saga 02.CBR", Some("Saga")),
                ("Solo/solo.epub", None),
            ])
        );
    }

    #[test]
    fn parts_are_told_from_titles() {
        for part in [
            "Volume 1",
            "vol.02",
            "T03",
            "Chapter 12 - The End",
            "7",
            "v1",
        ] {
            assert!(is_part_folder(part), "{part}");
        }
        for title in [
            "Saga",
            "100 Bullets",
            "V for Vendetta",
            "Volumes",
            "2001 Nights",
        ] {
            assert!(!is_part_folder(title), "{title}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_in_a_loop_do_not_hang_the_scan() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), &["Saga/01.cbz"]);
        std::os::unix::fs::symlink(dir.path(), dir.path().join("Saga/loop")).unwrap();
        assert_eq!(layout(dir.path()).len(), 1);
    }
}
