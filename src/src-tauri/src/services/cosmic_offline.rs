//! Books of Cosmic Comics servers kept on the device.
//!
//! The screens never learn that a server is out of reach: `cosmic_call` asks
//! [`Offline`] for the answer instead, and what the reader does meanwhile waits
//! in `pending.json` until [`Offline::flush`] can send it, with the time it
//! happened so that it does not undo something newer.
//!
//! `cosmic/offline/<server>/books/<id>/` holds `book.json` next to the pages (or
//! the whole file, for the formats the reader opens itself).

use cosmic_client::{ClientError, ServerClient};
use cosmic_core::services::panel_service;
use cosmic_protocol::path::{page_name, Target, VirtualPath, SELF};
use cosmic_protocol::scope;
use futures::{StreamExt, TryStreamExt};
use once_cell::sync::Lazy;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const BOOK_JSON: &str = "book.json";
/// The whole book, when it is not kept page by page.
const BOOK_FILE: &str = "book.bin";
const PARALLEL_PAGES: usize = 4;
/// How long a server that did not answer is left alone.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// What a reader may change without editing the library.
const READER_FIELDS: &[&str] = &["read", "reading", "unread", "favorite", "note", "last_page"];

static FILES: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));
static FLUSHING: Lazy<tokio::sync::Mutex<()>> = Lazy::new(|| tokio::sync::Mutex::new(()));
static DOWN: Lazy<Mutex<HashMap<String, Instant>>> = Lazy::new(Mutex::default);

fn down() -> std::sync::MutexGuard<'static, HashMap<String, Instant>> {
    DOWN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_down(server: &str) -> bool {
    down().get(server).is_some_and(|until| *until > Instant::now())
}

pub fn mark_down(server: &str) {
    down().insert(server.into(), Instant::now() + RETRY_AFTER);
}

pub fn mark_up(server: &str) {
    down().remove(server);
}

/// Whether the server gave an answer of its own, rather than being out of reach.
pub fn answered(error: &ClientError) -> bool {
    matches!(error, ClientError::Refused(_))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kept {
    /// The book as the screens know it, id and paths marked with the server.
    pub book: Value,
    pub series: Option<Value>,
    pub pages: usize,
    /// Kept as one file rather than page by page.
    pub whole: bool,
    pub size: u64,
    pub downloaded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    uid: String,
    command: String,
    args: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub key: String,
    pub title: String,
    pub index: usize,
    pub count: usize,
    pub done: usize,
    pub total: usize,
}

pub struct Media {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

/// The kept books of one server.
pub struct Offline {
    dir: PathBuf,
    server: String,
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// Folder name of a book, from its path: the only part checked to be harmless.
fn short_id(path: &str) -> Option<String> {
    match VirtualPath::parse(path)?.target {
        Target::Book { id, .. } | Target::Page { id, .. } => Some(id),
        _ => None,
    }
}

fn uid() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = chrono::Utc::now().timestamp_micros();
    format!("offline{now}x{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value)?)?;
    fs::rename(tmp, path)
}

fn content_type(bytes: &[u8]) -> &'static str {
    if let Ok(format) = image::guess_format(bytes) {
        return format.to_mime_type();
    }
    match bytes {
        b if b.starts_with(b"PK") => "application/epub+zip",
        b if b.starts_with(b"<svg") || b.starts_with(b"<?xml") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn set_status(book: &mut Value, status: &str) {
    for name in ["read", "reading", "unread"] {
        book[name] = json!(name == status);
    }
    if status == "unread" {
        book["reading_progress"]["last_page"] = json!(0);
        book["reading_progress"]["last_panel"] = Value::Null;
        book["reading_progress"]["percentage"] = json!(0);
    }
}

/// Mirrors what the server does with a change, so that the copy shows the state
/// the server will have.
fn apply(book: &mut Value, command: &str, args: &Value) {
    let (id, series) = (text(book, "id").to_string(), text(book, "series_id").to_string());
    match command {
        "update_reading_progress" if text(args, "bookId") == id => {
            let page = args["pageNumber"].as_i64().unwrap_or(0).max(0);
            let count = match book["page_count"].as_i64() {
                Some(count) if count > 0 => count,
                _ => args["pageCount"].as_i64().unwrap_or(0),
            };
            let percentage = if count > 0 {
                (page as f64 * 100.0 / count as f64).min(100.0).round()
            } else {
                0.0
            };
            book["page_count"] = json!(count);
            book["reading_progress"] =
                json!({ "last_page": page, "last_panel": args["panel"], "page_count": count, "percentage": percentage });
            if page > 0 && book["read"] != json!(true) {
                book["reading"] = json!(true);
                book["unread"] = json!(false);
            }
        }
        "update_book_status_one" if text(args, "bookId") == id => set_status(book, text(args, "setTo")),
        "update_series_status" if text(args, "seriesId") == series => set_status(book, text(args, "setTo")),
        "update_rating" if text(args, "id") == id => book["note"] = args["rating"].clone(),
        "update_fields" if text(&args["payload"], "id") == id => {
            for (key, value) in args["payload"]["fields"].as_object().into_iter().flatten() {
                match key.as_str() {
                    "last_page" => book["reading_progress"]["last_page"] = value.clone(),
                    key if READER_FIELDS.contains(&key) => book[key] = value.clone(),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Two changes with the same slot: the later one says it all.
fn slot(command: &str, args: &Value) -> Option<String> {
    let id = match command {
        "update_reading_progress" | "update_book_status_one" => text(args, "bookId"),
        "update_series_status" => text(args, "seriesId"),
        "update_rating" => text(args, "id"),
        "stats_record_session" => text(&args["session"], "session_id"),
        "save_annotation" => text(&args["annotation"], "id"),
        "delete_annotation" => text(args, "annotationId"),
        "update_fields" => {
            let fields = args["payload"]["fields"].as_object()?;
            let keys: Vec<&str> = fields.keys().map(String::as_str).collect();
            return Some(format!(
                "{command} {} {}",
                text(&args["payload"], "id"),
                keys.join(",")
            ));
        }
        _ => return None,
    };
    // Deleting makes saving pointless, and the other way round.
    let command = command.replace("delete_annotation", "save_annotation");
    Some(format!("{command} {id}"))
}

impl Offline {
    pub fn new(base_path: &str, server: &str) -> Self {
        Self {
            dir: Path::new(base_path).join("cosmic/offline").join(server),
            server: server.into(),
        }
    }

    fn book_dir(&self, id: &str) -> PathBuf {
        self.dir.join("books").join(id)
    }

    fn covers(&self) -> PathBuf {
        self.dir.join("covers")
    }

    pub fn kept(&self) -> Vec<Kept> {
        let mut kept: Vec<Kept> = fs::read_dir(self.dir.join("books"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().ends_with(".part"))
            .filter_map(|e| read_json(&e.path().join(BOOK_JSON)))
            .collect();
        kept.sort_by(|a, b| a.downloaded_at.cmp(&b.downloaded_at));
        kept
    }

    fn change_kept(&self, change: impl Fn(&mut Kept)) {
        let _guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
        for mut kept in self.kept() {
            let before = kept.book.clone();
            let series = kept.series.clone();
            change(&mut kept);
            if kept.book == before && kept.series == series {
                continue;
            }
            if let Some(id) = short_id(text(&kept.book, "path")) {
                if let Err(e) = write_json(&self.book_dir(&id).join(BOOK_JSON), &kept) {
                    tracing::warn!("[cosmic] could not update an offline copy: {e}");
                }
            }
        }
    }

    // --- Answering in place of the server ---

    fn find(&self, id: &str) -> Option<Kept> {
        self.kept().into_iter().find(|k| text(&k.book, "id") == id)
    }

    fn books(&self, keep: impl Fn(&Value) -> bool) -> Value {
        let books = self.kept().into_iter().map(|k| k.book);
        books.filter(|b| keep(b)).collect()
    }

    fn series(&self) -> Vec<Value> {
        let mut seen = HashSet::new();
        self.kept()
            .into_iter()
            .filter_map(|k| k.series)
            .filter(|s| seen.insert(text(s, "id").to_string()))
            .collect()
    }

    fn bookmarks(&self) -> Vec<Value> {
        read_json(&self.dir.join("bookmarks.json")).unwrap_or_default()
    }

    /// What the server would say, as far as the copies tell.
    pub fn answer(&self, command: &str, args: &Value) -> Option<Value> {
        let path = text(args, "path");
        let at_path = || {
            let id = short_id(path)?;
            read_json::<Kept>(&self.book_dir(&id).join(BOOK_JSON))
        };
        match command {
            "get_all_books" => Some(self.books(|_| true)),
            "get_all_series" => Some(self.series().into()),
            "get_book_by_id" => self.find(text(args, "bookId")).map(|k| k.book),
            "get_series_by_id" => {
                let id = text(args, "seriesId");
                self.series().into_iter().find(|s| text(s, "id") == id)
            }
            "get_books_by_series" => {
                Some(self.books(|b| text(b, "series_id") == text(args, "seriesId")))
            }
            "search_books" => {
                let query = text(args, "query").to_lowercase();
                Some(self.books(|b| text(b, "title").to_lowercase().contains(&query)))
            }
            "get_books_by_path" => Some(match VirtualPath::parse(path)?.target {
                Target::Series { id, .. } => {
                    let id = format!("series:{id}@{}", self.server);
                    self.books(|b| text(b, "series_id") == id)
                }
                Target::Book { .. } | Target::Page { .. } => {
                    at_path().map(|k| k.book).into_iter().collect()
                }
                _ => self.books(|b| text(b, "path").starts_with(path)),
            }),
            "is_directory" => match VirtualPath::parse(path)?.target {
                Target::Book { .. } => at_path().map(|k| json!(!k.whole)),
                Target::Series { .. } | Target::Library { .. } => Some(json!(true)),
                _ => Some(json!(false)),
            },
            "path_exists" => Some(json!(match VirtualPath::parse(path)?.target {
                Target::Book { .. } => at_path().is_some(),
                _ => true,
            })),
            "list_images_in_directory" => {
                at_path().map(|k| (0..k.pages).map(page_name).collect::<Vec<_>>().into())
            }
            "get_panels" => {
                let page = args["page"].as_u64()?;
                let file = self.book_dir(&short_id(path)?).join(format!("{page:05}"));
                let found = panel_service::detect(&fs::read(file).ok()?).unwrap_or_default();
                Some(json!(panel_service::in_order(&found, args["rtl"] == json!(true))))
            }
            "get_files_and_folders_list" => {
                let Target::Series { id, .. } = VirtualPath::parse(path)?.target else {
                    return Some(json!([]));
                };
                let id = format!("series:{id}@{}", self.server);
                let books = self.kept().into_iter().map(|k| k.book);
                Some(
                    books
                        .filter(|b| text(b, "series_id") == id)
                        .map(|b| {
                            let path = text(&b, "path");
                            let name = path.rsplit('/').next().unwrap_or_default();
                            json!({ "name": name, "path": path, "is_dir": false })
                        })
                        .collect(),
                )
            }
            "get_lists" => {
                Some(read_json(&self.dir.join("lists.json")).unwrap_or_else(|| json!([])))
            }
            "get_bookmarks" => {
                let book = args["bookId"].as_str();
                let marks = self.bookmarks().into_iter();
                Some(
                    marks
                        .filter(|b| book.is_none_or(|id| text(b, "book_id") == id))
                        .collect(),
                )
            }
            "get_annotations" => {
                let book = args["bookId"].as_str();
                let notes = self.annotations().into_iter();
                Some(notes.filter(|a| book.is_none_or(|id| text(a, "book_id") == id)).collect())
            }
            _ => self.record(command, args),
        }
    }

    fn annotations(&self) -> Vec<Value> {
        read_json(&self.dir.join("annotations.json")).unwrap_or_default()
    }

    /// Replaces the annotations `gone` points at by `new` ones.
    fn change_annotations(&self, gone: impl Fn(&Value) -> bool, new: Vec<Value>) -> io::Result<()> {
        let _guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let mut known = self.annotations();
        known.retain(|a| !gone(a));
        known.extend(new);
        write_json(&self.dir.join("annotations.json"), &known)
    }

    /// The page, cover or file behind a path, if it is here.
    pub fn media(&self, path: &VirtualPath) -> Option<Media> {
        let file = match &path.target {
            Target::Cover { file } => self.covers().join(file),
            Target::Page { id, index, .. } => self.book_dir(id).join(format!("{index:05}")),
            Target::Book { id, .. } => self.book_dir(id).join(BOOK_FILE),
            _ => return None,
        };
        let bytes = fs::read(file).ok()?;
        Some(Media {
            content_type: content_type(&bytes),
            bytes,
        })
    }

    // --- Keeping changes for later ---

    fn pending(&self) -> Vec<Pending> {
        read_json(&self.dir.join("pending.json")).unwrap_or_default()
    }

    fn change_pending(&self, change: impl FnOnce(&mut Vec<Pending>)) -> io::Result<()> {
        let _guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let mut pending = self.pending();
        change(&mut pending);
        write_json(&self.dir.join("pending.json"), &pending)
    }

    pub fn has_pending(&self) -> bool {
        !self.pending().is_empty()
    }

    fn change_bookmarks(&self, change: impl FnOnce(&mut Vec<Value>)) -> io::Result<()> {
        let _guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let mut marks = self.bookmarks();
        change(&mut marks);
        write_json(&self.dir.join("bookmarks.json"), &marks)
    }

    /// Takes note of a change the server cannot hear about yet. `None` when it
    /// is not one that can wait.
    fn record(&self, command: &str, args: &Value) -> Option<Value> {
        let mut command = command.to_string();
        let mut args = args.clone();
        let mut answer = Value::Null;
        let uid = uid();
        match command.as_str() {
            "update_reading_progress" | "update_book_status_one" => {
                args["at"] = json!(chrono::Utc::now().to_rfc3339());
            }
            "update_series_status" | "update_rating" | "stats_record_session" => {}
            "save_annotation" => {
                answer = args["annotation"].clone();
                self.find(text(&answer, "book_id"))?;
                self.applied_annotation(&command, &args).ok()?;
            }
            "delete_annotation" => self.applied_annotation(&command, &args).ok()?,
            "update_fields" => {
                let fields = args["payload"]["fields"].as_object()?;
                if !fields.keys().all(|k| READER_FIELDS.contains(&k.as_str())) {
                    return None;
                }
            }
            "toggle_favorite" => {
                // Sent as the value wanted: toggling twice, or after another
                // device did, would give the opposite.
                let id = text(&args, "id").to_string();
                let current = match text(&args, "itemType") {
                    "book" => self.find(&id)?.book,
                    _ => self.series().into_iter().find(|s| text(s, "id") == id)?,
                };
                let favorite = current["favorite"] != json!(true);
                answer = json!(favorite);
                command = "update_fields".into();
                args = json!({ "payload": {
                    "item_type": args["itemType"], "id": id, "fields": { "favorite": favorite }
                }});
            }
            "create_bookmark" => {
                let book = self.find(text(&args, "bookId"))?.book;
                let mark = json!({
                    "id": format!("bookmark:{uid}@{}", self.server),
                    "book_id": book["id"], "path": book["path"], "page": args["page"],
                });
                self.change_bookmarks(|marks| marks.push(mark)).ok()?;
            }
            "delete_bookmark" => {
                let id = text(&args, "bookmarkId").to_string();
                self.change_bookmarks(|marks| marks.retain(|m| text(m, "id") != id))
                    .ok()?;
                let own = self
                    .pending()
                    .into_iter()
                    .find(|p| id == format!("bookmark:{}@{}", p.uid, self.server));
                if let Some(own) = own {
                    self.change_pending(|p| p.retain(|p| p.uid != own.uid)).ok()?;
                    return Some(answer);
                }
            }
            _ => return None,
        }
        self.applied(&command, &args);
        let same = slot(&command, &args);
        self.change_pending(|pending| {
            pending.retain(|p| same.is_none() || slot(&p.command, &p.args) != same);
            pending.push(Pending { uid, command, args });
        })
        .ok()?;
        Some(answer)
    }

    fn applied_annotation(&self, command: &str, args: &Value) -> io::Result<()> {
        let saved = &args["annotation"];
        let (id, new) = match command {
            "save_annotation" => (text(saved, "id"), vec![saved.clone()]),
            _ => (text(args, "annotationId"), Vec::new()),
        };
        self.change_annotations(|a| text(a, "id") == id, new)
    }

    /// Repeats on the copies a change made to the books.
    pub fn applied(&self, command: &str, args: &Value) {
        self.change_kept(|kept| {
            apply(&mut kept.book, command, args);
            let payload = &args["payload"];
            if let Some(series) = &mut kept.series {
                if command == "update_fields" && text(payload, "id") == text(series, "id") {
                    if let Some(favorite) = payload["fields"].get("favorite") {
                        series["favorite"] = favorite.clone();
                    }
                }
            }
        });
    }

    /// Updates the copies with what the server just said.
    pub fn learn(&self, command: &str, args: &Value, answer: &Value) {
        let items: HashMap<&str, &Value> = match command {
            "get_all_books" | "get_all_series" => answer
                .as_array()
                .into_iter()
                .flatten()
                .map(|i| (text(i, "id"), i))
                .collect(),
            "get_lists" => {
                if self.dir.exists() {
                    let _ = write_json(&self.dir.join("lists.json"), answer);
                }
                return;
            }
            "get_bookmarks" if args["bookId"].is_null() => {
                if self.dir.exists() {
                    let marks = answer.as_array().cloned().unwrap_or_default();
                    let _ = self.change_bookmarks(|known| *known = marks);
                }
                return;
            }
            "get_annotations" if self.dir.exists() => {
                let book = args["bookId"].as_str();
                let known = answer.as_array().cloned().unwrap_or_default();
                let gone = |a: &Value| book.is_none_or(|id| text(a, "book_id") == id);
                let _ = self.change_annotations(gone, known);
                return;
            }
            "save_annotation" | "delete_annotation" if self.dir.exists() => {
                let _ = self.applied_annotation(command, args);
                return;
            }
            _ => return self.applied(command, args),
        };
        self.change_kept(|kept| {
            let slot = match command {
                "get_all_books" => &mut kept.book,
                _ => match &mut kept.series {
                    Some(series) => series,
                    None => return,
                },
            };
            if let Some(fresh) = items.get(text(slot, "id")) {
                *slot = (*fresh).clone();
            }
        });
    }

    /// Sends what was waiting, oldest first. Stops where the server does.
    pub async fn flush(&self, client: &ServerClient) -> Result<(), ClientError> {
        let _one = FLUSHING.lock().await;
        for change in self.pending() {
            let mut args = change.args.clone();
            scope::unmark(&mut args, &self.server);
            match client.call(&change.command, args).await {
                Ok(_) => {}
                // The book may be gone by now: asking again will not help.
                Err(e) if answered(&e) => {
                    tracing::warn!("[cosmic] {} was refused: {e}", change.command);
                }
                Err(e) => return Err(e),
            }
            // Something may have been added meanwhile, so only this one goes.
            let _ = self.change_pending(|p| p.retain(|p| p.uid != change.uid));
        }
        Ok(())
    }

    // --- Downloading ---

    /// Keeps books on the device, replacing the copies already there.
    pub async fn download(
        &self,
        client: &ServerClient,
        ids: &[String],
        report: impl Fn(&str, usize, usize, usize),
    ) -> Result<(), String> {
        for (index, id) in ids.iter().enumerate() {
            self.download_book(client, id, |title, done, total| {
                report(title, index, done, total)
            })
            .await?;
        }
        Ok(())
    }

    async fn ask(&self, client: &ServerClient, command: &str, mut args: Value) -> Result<Value, String> {
        scope::unmark(&mut args, &self.server);
        let mut answer = client.call(command, args).await.map_err(|e| e.to_string())?;
        scope::mark(&mut answer, &self.server);
        Ok(answer)
    }

    async fn download_book(
        &self,
        client: &ServerClient,
        id: &str,
        report: impl Fn(&str, usize, usize),
    ) -> Result<(), String> {
        let io = |e: io::Error| format!("This device cannot keep the book: {e}");
        let book = self.ask(client, "get_book_by_id", json!({ "bookId": id })).await?;
        let title = text(&book, "title").to_string();
        let path = VirtualPath::parse(text(&book, "path"))
            .ok_or_else(|| format!("{title} has no file to download"))?;
        let Target::Book { library, id: short, file } = path.target.clone() else {
            return Err(format!("{title} has no file to download"));
        };
        let series = match book["series_id"].as_str() {
            Some(id) => self
                .ask(client, "get_series_by_id", json!({ "seriesId": id }))
                .await
                .ok(),
            None => None,
        };
        let by_page = self.ask(client, "is_directory", json!({ "path": book["path"] })).await?;
        let whole = by_page != json!(true);

        let part = self.book_dir(&format!("{short}.part"));
        let _ = fs::remove_dir_all(&part);
        fs::create_dir_all(&part).map_err(io)?;
        let mut pages = 0;
        let mut size = 0;
        report(&title, 0, 0);
        if whole {
            let media = client.media(&path, None).await.map_err(|e| e.to_string())?;
            size = media.bytes.len() as u64;
            fs::write(part.join(BOOK_FILE), media.bytes).map_err(io)?;
        } else {
            let listed = self
                .ask(client, "list_images_in_directory", json!({ "path": book["path"] }))
                .await?;
            pages = listed.as_array().map_or(0, Vec::len);
            let part = &part;
            let mut written = futures::stream::iter((0..pages).map(|index| {
                let page = VirtualPath {
                    server: SELF.into(),
                    target: Target::Page {
                        library: library.clone(),
                        id: short.clone(),
                        file: file.clone(),
                        index,
                    },
                };
                async move {
                    let media = client.media(&page, None).await.map_err(|e| e.to_string())?;
                    fs::write(part.join(format!("{index:05}")), &media.bytes).map_err(io)?;
                    Ok::<_, String>(media.bytes.len() as u64)
                }
            }))
            .buffer_unordered(PARALLEL_PAGES);
            let mut done = 0;
            while let Some(bytes) = written.try_next().await? {
                size += bytes;
                done += 1;
                report(&title, done, pages);
            }
        }
        if whole && size == 0 || !whole && pages == 0 {
            return Err(format!("{title} is empty"));
        }

        let covers = [&book["cover_url"]]
            .into_iter()
            .chain(series.iter().flat_map(|s| [&s["cover_url"], &s["bg_url"]]));
        for cover in covers.filter_map(Value::as_str).filter_map(VirtualPath::parse) {
            let Target::Cover { file } = &cover.target else { continue };
            // A book without its cover is still worth keeping.
            if let Ok(media) = client.media(&cover, None).await {
                fs::create_dir_all(self.covers()).map_err(io)?;
                fs::write(self.covers().join(file), media.bytes).map_err(io)?;
            }
        }

        let kept = Kept {
            book,
            series,
            pages,
            whole,
            size,
            downloaded_at: chrono::Utc::now().to_rfc3339(),
        };
        write_json(&part.join(BOOK_JSON), &kept).map_err(io)?;
        let _guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let target = self.book_dir(&short);
        let _ = fs::remove_dir_all(&target);
        fs::rename(&part, &target).map_err(io)
    }

    pub fn remove(&self, ids: &[String]) -> io::Result<()> {
        let _guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
        for kept in self.kept() {
            if ids.iter().any(|id| id == text(&kept.book, "id")) {
                if let Some(id) = short_id(text(&kept.book, "path")) {
                    fs::remove_dir_all(self.book_dir(&id))?;
                }
            }
        }
        // Covers are shared by the books of a series.
        let used: HashSet<String> = self
            .kept()
            .iter()
            .flat_map(|k| {
                let series = k.series.clone().unwrap_or_default();
                [&k.book["cover_url"], &series["cover_url"], &series["bg_url"]]
                    .into_iter()
                    .filter_map(|url| url.as_str()?.rsplit('/').next().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .collect();
        for cover in fs::read_dir(self.covers()).into_iter().flatten().flatten() {
            if !used.contains(cover.file_name().to_string_lossy().as_ref()) {
                let _ = fs::remove_file(cover.path());
            }
        }
        Ok(())
    }

    /// Forgets the server, copies and waiting changes included.
    pub fn remove_all(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_partial_json, method, path as at};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const PATH: &str = "/@cosmic/self/library/l1/book/b1/Saga 01.cbz";

    fn png(shade: u8) -> Vec<u8> {
        let mut bytes = io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 2, image::Rgb([shade; 3]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    async fn on(server: &MockServer, command: &str, answer: Value) {
        Mock::given(method("POST"))
            .and(at("/api/v1/command"))
            .and(body_partial_json(json!({ "command": command })))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(server)
            .await;
    }

    async fn library() -> (MockServer, ServerClient) {
        let server = MockServer::start().await;
        on(&server, "get_book_by_id", json!({
            "id": "book:b1", "title": "Saga 01", "path": PATH, "series_id": "series:s1",
            "cover_url": "/@cosmic/self/cover/c1.jpg", "page_count": 3,
            "read": false, "reading": false, "unread": true, "favorite": false,
            "reading_progress": { "last_page": 0, "page_count": 3, "percentage": 0 },
        }))
        .await;
        let series = json!({ "id": "series:s1", "title": "Saga", "favorite": false,
            "path": "/@cosmic/self/library/l1/series/s1", "cover_url": "", "bg_url": "" });
        on(&server, "get_series_by_id", series).await;
        on(&server, "is_directory", json!(true)).await;
        let pages = json!(["00000.jpg", "00001.jpg", "00002.jpg"]);
        on(&server, "list_images_in_directory", pages).await;
        for index in 0..3 {
            Mock::given(at(format!("/api/v1/media/book/b1/page/{index}")))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(png(index)))
                .mount(&server)
                .await;
        }
        Mock::given(at("/api/v1/media/cover/c1.jpg"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png(9)))
            .mount(&server)
            .await;
        let client = ServerClient::new(reqwest::Client::new(), server.uri(), None);
        (server, client)
    }

    async fn downloaded() -> (tempfile::TempDir, MockServer, ServerClient, Offline) {
        let dir = tempfile::tempdir().unwrap();
        let (server, client) = library().await;
        let offline = Offline::new(dir.path().to_str().unwrap(), "srv");
        let ids = ["book:b1@srv".to_string()];
        offline.download(&client, &ids, |_, _, _, _| {}).await.unwrap();
        (dir, server, client, offline)
    }

    #[tokio::test]
    async fn notes_written_offline_are_sent_once() {
        let (_dir, _server, _client, offline) = downloaded().await;
        let note = |text: &str| {
            json!({ "annotation": { "id": "annotation:n1@srv", "book_id": "book:b1@srv", "text": text } })
        };
        offline.answer("save_annotation", &note("first")).unwrap();
        offline.answer("save_annotation", &note("second")).unwrap();
        let all = json!({ "bookId": "book:b1@srv" });
        let kept = offline.answer("get_annotations", &all).unwrap();
        assert_eq!(kept.as_array().unwrap().len(), 1);
        assert_eq!(kept[0]["text"], "second");
        assert_eq!(offline.pending().len(), 1);
        let gone = json!({ "annotationId": "annotation:n1@srv" });
        offline.answer("delete_annotation", &gone).unwrap();
        assert_eq!(offline.answer("get_annotations", &all).unwrap(), json!([]));
        assert_eq!(offline.pending()[0].command, "delete_annotation");
        assert_eq!(offline.pending().len(), 1);
    }

    #[tokio::test]
    async fn a_kept_book_opens_without_its_server() {
        let (_dir, _server, _client, offline) = downloaded().await;
        let books = offline.answer("get_all_books", &json!({})).unwrap();
        assert_eq!(books[0]["id"], "book:b1@srv");
        let path = text(&books[0], "path").to_string();
        let ask = |command| offline.answer(command, &json!({ "path": path })).unwrap();
        assert_eq!(ask("is_directory"), json!(true));
        let pages = ask("list_images_in_directory");
        assert_eq!(pages.as_array().unwrap().len(), 3);
        let page = format!("{path}/{}", pages[2].as_str().unwrap());
        let media = offline.media(&VirtualPath::parse(&page).unwrap()).unwrap();
        assert_eq!((media.content_type, media.bytes), ("image/png", png(2)));
        let cover = VirtualPath::parse(text(&books[0], "cover_url")).unwrap();
        assert!(offline.media(&cover).is_some());
        let series = offline.answer("get_all_series", &json!({})).unwrap();
        assert_eq!(series[0]["id"], "series:s1@srv");
        // Editing the library cannot wait.
        assert!(offline.answer("delete_book", &json!({ "bookId": "book:b1@srv" })).is_none());

        offline.remove(&["book:b1@srv".into()]).unwrap();
        assert_eq!(offline.answer("get_all_books", &json!({})), Some(json!([])));
        assert!(offline.media(&cover).is_none());
    }

    #[tokio::test]
    async fn changes_wait_for_the_server() {
        let (_dir, server, client, offline) = downloaded().await;
        let id = "book:b1@srv";
        let read = |page| {
            let args = json!({ "bookId": id, "pageNumber": page, "pageCount": 3 });
            offline.answer("update_reading_progress", &args).unwrap()
        };
        read(1);
        read(2);
        let fav = json!({ "itemType": "book", "id": id });
        assert_eq!(offline.answer("toggle_favorite", &fav), Some(json!(true)));
        let mark = json!({ "bookId": id, "page": 1 });
        offline.answer("create_bookmark", &mark).unwrap();
        offline.answer("create_bookmark", &mark).unwrap();
        let marks = offline.answer("get_bookmarks", &json!({ "bookId": id })).unwrap();
        offline
            .answer("delete_bookmark", &json!({ "bookmarkId": marks[0]["id"] }))
            .unwrap();

        let book = offline.answer("get_book_by_id", &json!({ "bookId": id })).unwrap();
        assert_eq!(book["reading_progress"]["last_page"], 2);
        assert_eq!((&book["reading"], &book["favorite"]), (&json!(true), &json!(true)));
        // One position, one favorite, and the bookmark that was not removed.
        assert_eq!(offline.pending().len(), 3);

        // Out of reach: nothing is lost.
        let nowhere = ServerClient::new(reqwest::Client::new(), "http://127.0.0.1:1", None);
        assert!(offline.flush(&nowhere).await.is_err());
        assert_eq!(offline.pending().len(), 3);

        on(&server, "update_reading_progress", Value::Null).await;
        on(&server, "create_bookmark", Value::Null).await;
        // A refusal is final, and does not hold back the rest.
        Mock::given(body_partial_json(json!({ "command": "update_fields" })))
            .respond_with(ResponseTemplate::new(404)
                .set_body_json(json!({ "code": "not_found", "message": "gone" })))
            .mount(&server)
            .await;
        offline.flush(&client).await.unwrap();
        assert!(!offline.has_pending());
        let sent = server.received_requests().await.unwrap();
        let sent = sent
            .iter()
            .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
            .find(|b| b["command"] == "update_reading_progress")
            .unwrap();
        assert_eq!(sent["args"]["bookId"], "book:b1");
        assert_eq!(sent["args"]["pageNumber"], 2);
        assert!(sent["args"]["at"].is_string());
    }
}
