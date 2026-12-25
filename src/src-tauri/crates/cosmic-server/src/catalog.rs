//! The library as one reader sees it: only what they may open, with their own
//! progress, and with virtual paths in place of the server's.

use crate::error::{Error, Result};
use crate::reading::{ItemState, Reading};
use cosmic_core::models::{BookRecord, DisplayBook, DisplaySeries, ScanPathRecord, SeriesRecord};
use cosmic_core::repositories::surreal_repo::SurrealRepo;
use cosmic_protocol::account::User;
use cosmic_protocol::path::{display_file_name, Target, VirtualPath, NO_LIBRARY};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Set on books whose file disappeared.
pub const MISSING: &str = "missing";
pub const FILE_SIZE: &str = "file_size";

pub struct Catalog {
    repo: SurrealRepo,
    reading: Arc<Reading>,
}

#[derive(Debug, Clone)]
pub struct Library {
    pub id: String,
    pub root: PathBuf,
    pub record: ScanPathRecord,
}

/// The libraries a reader can open.
pub struct Scope {
    libraries: Vec<Library>,
    unrestricted: bool,
}

impl Scope {
    fn library_of(&self, path: &str) -> Option<&Library> {
        let path = Path::new(path);
        if path.components().any(|c| c == Component::ParentDir) {
            return None;
        }
        self.libraries
            .iter()
            .filter(|l| path.starts_with(&l.root))
            .max_by_key(|l| l.root.components().count())
    }

    /// Library holding an item, or `None` when the reader may not see it.
    /// `series_path` places books that have no file of their own.
    fn place(&self, path: &str, series_path: &str) -> Option<String> {
        let path = if path.is_empty() { series_path } else { path };
        if path.is_empty() {
            // Added by hand: in no library, so only shown to those who see all.
            return self.unrestricted.then(|| NO_LIBRARY.to_string());
        }
        self.library_of(path).map(|l| l.id.clone())
    }
}

fn is_missing(book: &BookRecord) -> bool {
    book.extra.get(MISSING).and_then(Value::as_bool) == Some(true)
}

pub fn record_id(id: &Option<surrealdb::RecordId>) -> String {
    id.as_ref().map(|id| id.to_string()).unwrap_or_default()
}

fn short_id(id: &str) -> String {
    id.split_once(':').map_or(id, |(_, id)| id).to_string()
}

pub async fn libraries(repo: &SurrealRepo) -> Result<Vec<Library>> {
    Ok(repo
        .get_all_scan_paths()
        .await?
        .into_iter()
        .map(|record| Library {
            id: short_id(&record_id(&record.id)),
            root: PathBuf::from(&record.path),
            record,
        })
        .collect())
}

impl Catalog {
    pub fn new(repo: SurrealRepo, reading: Arc<Reading>) -> Self {
        Self { repo, reading }
    }

    pub async fn scope(&self, user: &User) -> Result<Scope> {
        let libraries = libraries(&self.repo).await?;
        Ok(Scope {
            libraries: match &user.libraries {
                None => libraries,
                Some(allowed) => libraries
                    .into_iter()
                    .filter(|l| allowed.contains(&l.id))
                    .collect(),
            },
            unrestricted: user.libraries.is_none(),
        })
    }

    /// Covers saved by the server become virtual paths. Links to a provider's
    /// site are left as they are.
    fn cover(&self, url: Option<String>) -> Option<String> {
        let url = url?;
        let path = Path::new(&url);
        if path.is_absolute() || path.starts_with(&self.repo.covers_dir) {
            let file = path.file_name()?.to_str()?.to_string();
            return Some(VirtualPath::own(Target::Cover { file }).to_string());
        }
        Some(url)
    }

    fn present_book(&self, mut book: BookRecord, library: &str, state: &ItemState) -> BookRecord {
        state.apply_to_book(&mut book);
        if !book.path.is_empty() {
            let name = Path::new(&book.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            book.path = VirtualPath::own(Target::Book {
                library: library.into(),
                id: short_id(&record_id(&book.id)),
                file: display_file_name(&name),
            })
            .to_string();
        }
        book.cover_url = self.cover(book.cover_url.take());
        book.extra.remove(MISSING);
        if let Some(size) = book.extra.remove(FILE_SIZE) {
            book.extra.insert("size".into(), size);
        }
        book
    }

    /// Every book the reader can open, with their own progress.
    pub async fn records(&self, user: &User) -> Result<(Vec<BookRecord>, Vec<SeriesRecord>)> {
        let scope = self.scope(user).await?;
        let states = self.reading.states(&user.id).await?;
        let nothing = ItemState::default();
        let state = |id: &str| states.get(id).unwrap_or(&nothing);

        let series = self.repo.get_all_series().await?;
        let series_paths: HashMap<String, String> = series
            .iter()
            .map(|s| (record_id(&s.id), s.path.clone()))
            .collect();
        // For each series: how many books it has, and how many are visible.
        let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
        let mut books = Vec::new();
        for book in self.repo.get_all_books().await? {
            let series_path = book
                .series_id
                .as_ref()
                .and_then(|id| series_paths.get(id))
                .map_or("", String::as_str);
            let library = scope
                .place(&book.path, series_path)
                .filter(|_| !is_missing(&book));
            if let Some(id) = &book.series_id {
                let count = counts.entry(id.clone()).or_default();
                count.0 += 1;
                count.1 += usize::from(library.is_some());
            }
            if let Some(library) = library {
                let state = state(&record_id(&book.id));
                books.push(self.present_book(book, &library, state));
            }
        }

        let series = series
            .into_iter()
            .filter_map(|mut s| {
                let id = record_id(&s.id);
                // A series whose books are all gone goes with them.
                if matches!(counts.get(&id), Some((total, 0)) if *total > 0) {
                    return None;
                }
                let library = scope.place(&s.path, "")?;
                state(&id).apply_to_series(&mut s);
                if !s.path.is_empty() {
                    s.path = VirtualPath::own(Target::Series {
                        library,
                        id: short_id(&id),
                    })
                    .to_string();
                }
                s.cover_url = self.cover(s.cover_url.take());
                s.bg_url = self.cover(s.bg_url.take());
                Some(s)
            })
            .collect();
        Ok((books, series))
    }

    pub async fn books(&self, user: &User) -> Result<Vec<DisplayBook>> {
        let (books, _) = self.records(user).await?;
        Ok(books.into_iter().map(DisplayBook::from).collect())
    }

    pub async fn series(&self, user: &User) -> Result<Vec<DisplaySeries>> {
        let (books, series) = self.records(user).await?;
        let mut counts: HashMap<&str, (i64, i64)> = HashMap::new();
        for book in &books {
            if let Some(id) = &book.series_id {
                let count = counts.entry(id).or_default();
                count.0 += 1;
                count.1 += i64::from(book.read);
            }
        }
        Ok(series
            .into_iter()
            .map(|s| {
                let (total, read) = counts
                    .get(record_id(&s.id).as_str())
                    .copied()
                    .unwrap_or_default();
                s.into_display(total, read)
            })
            .collect())
    }

    /// The stored book, once it is known that the reader may open it.
    pub async fn stored_book(&self, user: &User, id: &str) -> Result<(BookRecord, String)> {
        let missing = Error::NotFound("Book");
        let Some(book) = self.repo.get_book_by_id(id).await? else {
            return Err(missing);
        };
        let series_path = match &book.series_id {
            Some(id) if book.path.is_empty() => self
                .repo
                .get_series_by_id(id)
                .await?
                .map(|s| s.path)
                .unwrap_or_default(),
            _ => String::new(),
        };
        let library = self.scope(user).await?.place(&book.path, &series_path);
        library.map(|library| (book, library)).ok_or(missing)
    }

    pub async fn stored_series(&self, user: &User, id: &str) -> Result<SeriesRecord> {
        let missing = Error::NotFound("Series");
        let Some(series) = self.repo.get_series_by_id(id).await? else {
            return Err(missing);
        };
        let visible = self.scope(user).await?.place(&series.path, "").is_some();
        visible.then_some(series).ok_or(missing)
    }

    pub async fn book(&self, user: &User, id: &str) -> Result<DisplayBook> {
        let (book, library) = self.stored_book(user, id).await?;
        let state = self.reading.state(&user.id, &record_id(&book.id)).await?;
        Ok(self.present_book(book, &library, &state).into())
    }

    /// The file or folder of a book the reader may open.
    pub async fn file_of(&self, user: &User, id: &str) -> Result<PathBuf> {
        let (book, _) = self.stored_book(user, id).await?;
        let path = PathBuf::from(&book.path);
        if book.path.is_empty() || !path.exists() {
            return Err(Error::NotFound("The file of this book was"));
        }
        Ok(path)
    }

    /// Libraries in the shape of the app's own. Only administrators learn where
    /// the folders are.
    pub async fn scan_paths(&self, user: &User) -> Result<Vec<Value>> {
        let scope = self.scope(user).await?;
        Ok(scope
            .libraries
            .iter()
            .map(|library| {
                let path = VirtualPath::own(Target::Library {
                    library: library.id.clone(),
                });
                let mut value = json!({
                    "id": record_id(&library.record.id),
                    "name": library.record.name,
                    "path": path.to_string(),
                    "local_only": library.record.local_only,
                });
                if user.is_admin() {
                    value["folder"] = json!(library.record.path);
                }
                value
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(roots: &[(&str, &str)], unrestricted: bool) -> Scope {
        Scope {
            libraries: roots
                .iter()
                .map(|(id, root)| Library {
                    id: id.to_string(),
                    root: root.into(),
                    record: ScanPathRecord {
                        id: None,
                        name: id.to_string(),
                        path: root.to_string(),
                        local_only: false,
                    },
                })
                .collect(),
            unrestricted,
        }
    }

    #[test]
    fn items_belong_to_the_closest_library() {
        let scope = scope(&[("all", "/books"), ("manga", "/books/manga")], true);
        assert_eq!(scope.place("/books/a.cbz", "").as_deref(), Some("all"));
        assert_eq!(
            scope.place("/books/manga/a.cbz", "").as_deref(),
            Some("manga")
        );
        assert_eq!(scope.place("/bookshelf/a.cbz", ""), None);
        assert_eq!(scope.place("/books/../etc/passwd", ""), None);
        assert_eq!(scope.place("", "/books/x").as_deref(), Some("all"));
        assert_eq!(scope.place("", "").as_deref(), Some(NO_LIBRARY));
    }

    #[test]
    fn a_restricted_reader_does_not_see_loose_items() {
        let scope = scope(&[("kids", "/kids")], false);
        assert_eq!(scope.place("", ""), None);
        assert_eq!(scope.place("/books/a.cbz", ""), None);
    }
}
