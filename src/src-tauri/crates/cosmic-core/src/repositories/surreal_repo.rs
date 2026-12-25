use anyhow::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::Surreal;
use tracing::{debug, error, info};

use crate::models::stats::ReadingSessionRecord;
use crate::models::{
    BookRecord, BookmarkRecord, DisplayBook, DisplaySeries, ScanPathRecord, SeriesRecord,
};
use crate::providers::ProviderKind;

/// Field names are written into the query text, so anything that is not a plain
/// (optionally dotted) identifier is refused.
fn ensure_field_name(name: &str) -> Result<()> {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with(|c: char| c.is_ascii_digit())
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    if name.split('.').all(plain) {
        Ok(())
    } else {
        Err(anyhow::anyhow!("Invalid field name: {name:?}"))
    }
}

/// What a provider knows about an item that is already in the library. The rest
/// belongs to the reader or to the scan, and must survive an update.
fn provider_fields(record: &impl serde::Serialize) -> Result<Value> {
    const KEPT: &[&str] = &[
        "id",
        "read",
        "reading",
        "unread",
        "favorite",
        "last_page",
        "note",
        "lock",
        "created_at",
    ];
    let mut data = serde_json::to_value(record)?;
    if let Some(map) = data.as_object_mut() {
        map.retain(|key, value| {
            !KEPT.contains(&key.as_str())
                && !(key == "path" && value.as_str().is_some_and(str::is_empty))
        });
    }
    Ok(data)
}

/// Runs a write, again if another one touched the same record meanwhile: the
/// database refuses the second of two writes made at once.
pub async fn write(
    db: &Surreal<Db>,
    sql: &str,
    vars: &[(&str, Value)],
) -> std::result::Result<(), surrealdb::Error> {
    const ATTEMPTS: u64 = 10;
    let mut attempt = 1;
    loop {
        let mut query = db.query(sql);
        for (name, value) in vars {
            query = query.bind((name.to_string(), value.clone()));
        }
        match query.await.and_then(|response| response.check()) {
            Ok(_) => return Ok(()),
            Err(e) if attempt < ATTEMPTS && e.to_string().contains("can be retried") => {
                let wait = attempt * 5 + rand::random::<u64>() % 10;
                tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// `SET` list and values for a change of some fields.
fn assignments(
    id: &str,
    mut fields: HashMap<String, Value>,
) -> Result<(String, Vec<(String, Value)>)> {
    // A rematch only sends the provider's number.
    let kind = fields
        .get("provider_id")
        .and_then(Value::as_u64)
        .and_then(|id| ProviderKind::from_id(id as u8));
    if let Some(kind) = kind {
        fields.insert("provider_name".into(), kind.name().into());
    }
    let id = id.split_once(':').map_or(id, |(_, id)| id);
    let mut set = String::new();
    let mut vars = vec![("id".to_string(), Value::from(id))];
    for (key, value) in fields {
        ensure_field_name(&key)?;
        let var = format!("f_{}", key.replace('.', "_"));
        set.push_str(&format!("{key} = ${var}, "));
        vars.push((var, value));
    }
    set.push_str("updated_at = time::now()");
    Ok((set, vars))
}

/// Wrapper around the SurrealDB embedded instance.
#[derive(Clone)]
pub struct SurrealRepo {
    db: Surreal<Db>,
    pub covers_dir: String,
}

impl SurrealRepo {
    pub async fn open(base_path: &str) -> Result<Self> {
        let base_path = base_path.replace('\\', "/");
        let base_path = base_path.as_str();
        let db_path = format!("{}/cosmiccomics_surreal", base_path);
        debug!("[SurrealRepo::open] creating dir at {}", db_path);
        std::fs::create_dir_all(Path::new(&db_path))?;

        debug!("[SurrealRepo::open] connecting to SurrealKv at {}", db_path);
        let db = Surreal::new::<SurrealKv>(&db_path).await?;
        debug!("[SurrealRepo::open] connected, selecting ns=cosmiccomics db=main");
        db.use_ns("cosmiccomics").use_db("main").await?;
        info!("[SurrealRepo::open] SurrealDB opened at {}", db_path);

        let covers_dir = format!("{}/covers", base_path);
        std::fs::create_dir_all(&covers_dir)?;

        let repo = SurrealRepo { db, covers_dir };
        debug!("[SurrealRepo::open] calling ensure_schema");
        repo.ensure_schema().await?;
        info!("[SurrealRepo::open] schema ensured, repo ready");
        Ok(repo)
    }

    /// The underlying connection, for stores that keep their own tables next to
    /// the library (the server's users, sessions and reading states).
    pub fn db(&self) -> &Surreal<Db> {
        &self.db
    }

    async fn ensure_schema(&self) -> Result<()> {
        debug!("[ensure_schema] defining tables...");
        self.db
            .query("DEFINE TABLE IF NOT EXISTS book SCHEMALESS")
            .await?
            .check()
            .map_err(|e| {
                error!("[ensure_schema] DEFINE TABLE book failed: {}", e);
                e
            })?;
        debug!("[ensure_schema] table 'book' OK");
        self.db
            .query("DEFINE TABLE IF NOT EXISTS series SCHEMALESS")
            .await?
            .check()
            .map_err(|e| {
                error!("[ensure_schema] DEFINE TABLE series failed: {}", e);
                e
            })?;
        debug!("[ensure_schema] table 'series' OK");
        self.db
            .query("DEFINE TABLE IF NOT EXISTS scan_path SCHEMALESS")
            .await?
            .check()
            .map_err(|e| {
                error!("[ensure_schema] DEFINE TABLE scan_path failed: {}", e);
                e
            })?;
        debug!("[ensure_schema] table 'scan_path' OK");
        self.db
            .query("DEFINE TABLE IF NOT EXISTS bookmark SCHEMALESS")
            .await?
            .check()
            .map_err(|e| {
                error!("[ensure_schema] DEFINE TABLE bookmark failed: {}", e);
                e
            })?;
        debug!("[ensure_schema] table 'bookmark' OK");

        self.db
            .query("DEFINE TABLE IF NOT EXISTS reading_session SCHEMALESS")
            .await?
            .check()
            .map_err(|e| {
                error!("[ensure_schema] DEFINE TABLE reading_session failed: {}", e);
                e
            })?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_session_book ON TABLE reading_session COLUMNS book_ref")
            .await?
            .check()?;

        info!("[ensure_schema] all tables defined");

        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_book_provider ON TABLE book COLUMNS provider_id")
            .await?
            .check()?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_book_path ON TABLE book COLUMNS path")
            .await?
            .check()?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_book_title ON TABLE book COLUMNS title")
            .await?
            .check()?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_book_series ON TABLE book COLUMNS series_id")
            .await?
            .check()?;

        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_series_provider ON TABLE series COLUMNS provider_id")
            .await?
            .check()?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_series_path ON TABLE series COLUMNS path")
            .await?
            .check()?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_series_title ON TABLE series COLUMNS title")
            .await?
            .check()?;

        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_scanpath_path ON TABLE scan_path COLUMNS path")
            .await?
            .check()?;

        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_bookmark_book ON TABLE bookmark COLUMNS book_id")
            .await?
            .check()?;

        self.db
            .query("DEFINE TABLE IF NOT EXISTS api_credential SCHEMALESS")
            .await?
            .check()
            .map_err(|e| {
                error!("[ensure_schema] DEFINE TABLE api_credential failed: {}", e);
                e
            })?;
        self.db
            .query("DEFINE INDEX IF NOT EXISTS idx_api_cred_key ON TABLE api_credential COLUMNS key UNIQUE")
            .await?
            .check()?;

        info!("SurrealDB indexes ensured");
        Ok(())
    }

    /// Insert a new book. Returns the created record.
    pub async fn create_book(&self, book: BookRecord) -> Result<BookRecord> {
        debug!(
            "[SurrealRepo::create_book] Creating book: title='{}', characters={}, creators={}",
            book.title,
            book.characters.len(),
            book.creators.len()
        );
        let result: Option<BookRecord> = self.db.create("book").content(book).await?;
        let created = result.ok_or_else(|| anyhow::anyhow!("Failed to create book"))?;
        debug!(
            "[SurrealRepo::create_book] Created book with id={:?}, characters={}, creators={}",
            created.id,
            created.characters.len(),
            created.creators.len()
        );
        Ok(created)
    }

    /// Upsert a book by external_id + provider_id. If it exists and is not locked, update it.
    pub async fn upsert_book(&self, book: BookRecord) -> Result<BookRecord> {
        let eid = book.external_id.clone();
        let pid = book.provider_id;
        let existing: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM book WHERE external_id = $eid AND provider_id = $pid LIMIT 1")
            .bind(("eid", eid.clone()))
            .bind(("pid", pid))
            .await?
            .check()?
            .take(0)?;

        if let Some(existing_book) = existing.into_iter().next() {
            if existing_book.lock {
                info!("Book {} is locked, skipping update", eid);
                return Ok(existing_book);
            }
            let id = existing_book
                .id
                .clone()
                .ok_or_else(|| anyhow::anyhow!("Book {} has no id", eid))?;
            let updated: Option<BookRecord> = self
                .db
                .query("UPDATE $id MERGE $data")
                .bind(("id", id))
                .bind(("data", provider_fields(&book)?))
                .await?
                .check()?
                .take(0)?;
            updated.ok_or_else(|| anyhow::anyhow!("Failed to update book"))
        } else {
            self.create_book(book).await
        }
    }

    /// Get all books, ordered by title.
    pub async fn get_all_books(&self) -> Result<Vec<BookRecord>> {
        let books: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM book ORDER BY title ASC")
            .await?
            .check()?
            .take(0)?;
        Ok(books)
    }

    /// Get all books as display-ready objects.
    pub async fn get_all_display_books(&self) -> Result<Vec<DisplayBook>> {
        let books = self.get_all_books().await?;
        Ok(books.into_iter().map(DisplayBook::from).collect())
    }

    /// Get a single book by its SurrealDB record ID string.
    pub async fn get_book_by_id(&self, id: &str) -> Result<Option<BookRecord>> {
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        let books: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM type::thing('book', $id)")
            .bind(("id", id_part.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(books.into_iter().next())
    }

    /// Get a book by external_id + provider_id.
    pub async fn get_book_by_external_id(
        &self,
        external_id: &str,
        provider_id: u8,
    ) -> Result<Option<BookRecord>> {
        let books: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM book WHERE external_id = $eid AND provider_id = $pid LIMIT 1")
            .bind(("eid", external_id.to_string()))
            .bind(("pid", provider_id))
            .await?
            .check()?
            .take(0)?;
        Ok(books.into_iter().next())
    }

    /// Get books by path prefix (all books in a given folder).
    pub async fn get_books_by_path(&self, path: &str) -> Result<Vec<BookRecord>> {
        debug!(
            "[SurrealRepo::get_books_by_path] Querying for path: '{}'",
            path
        );

        let all_books: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM book LIMIT 10")
            .await?
            .check()?
            .take(0)?;
        if !all_books.is_empty() {
            debug!("[SurrealRepo::get_books_by_path] Sample of paths in DB:");
            for (i, book) in all_books.iter().take(5).enumerate() {
                debug!("  [{}] path='{}', title='{}'", i, book.path, book.title);
            }
        } else {
            debug!("[SurrealRepo::get_books_by_path] WARNING: Database is empty!");
        }

        let books: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM book WHERE path = $path OR string::starts_with(path, $prefix) ORDER BY title ASC")
            .bind(("path", path.to_string()))
            .bind(("prefix", format!("{}/", path)))
            .await?
            .check()?
            .take(0)?;
        debug!(
            "[SurrealRepo::get_books_by_path] Query returned {} books for path '{}'",
            books.len(),
            path
        );
        if !books.is_empty() {
            debug!("[SurrealRepo::get_books_by_path] First book: title='{}', characters={}, creators={}",
                books[0].title, books[0].characters.len(), books[0].creators.len());
        }
        Ok(books)
    }

    /// Get books linked to a series.
    pub async fn get_books_by_series(&self, series_id: &str) -> Result<Vec<BookRecord>> {
        let books: Vec<BookRecord> = self
            .db
            .query("SELECT * FROM book WHERE series_id = $sid ORDER BY title ASC")
            .bind(("sid", series_id.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(books)
    }

    /// Search books by title (partial match).
    pub async fn search_books(&self, query: &str) -> Result<Vec<BookRecord>> {
        let books: Vec<BookRecord> = self
            .db
            .query(
                "SELECT * FROM book WHERE string::lowercase(title) CONTAINS string::lowercase($q) ORDER BY title ASC",
            )
            .bind(("q", query.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(books)
    }

    /// Update specific fields on a book.
    pub async fn update_book_fields(&self, id: &str, fields: HashMap<String, Value>) -> Result<()> {
        let (set, vars) = assignments(id, fields)?;
        let vars: Vec<_> = vars.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let sql = format!("UPDATE type::thing('book', $id) SET {set}");
        Ok(write(&self.db, &sql, &vars).await?)
    }

    /// Update reading status for a book.
    pub async fn update_reading_status(
        &self,
        id: &str,
        read: bool,
        reading: bool,
        unread: bool,
    ) -> Result<()> {
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        self.db
            .query("UPDATE type::thing('book', $id) SET read = $read, reading = $reading, unread = $unread, updated_at = time::now()")
            .bind(("id", id_part.to_string()))
            .bind(("read", read))
            .bind(("reading", reading))
            .bind(("unread", unread))
            .await?
            .check()?;
        Ok(())
    }

    /// Where the reader is: the page and, in guided view, its panel.
    pub async fn update_reading_progress(
        &self,
        id: &str,
        last_page: i64,
        last_panel: Option<i64>,
    ) -> Result<()> {
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        self.db
            .query("UPDATE type::thing('book', $id) SET last_page = $lp, last_panel = $panel, updated_at = time::now()")
            .bind(("id", id_part.to_string()))
            .bind(("lp", last_page))
            .bind(("panel", last_panel))
            .await?
            .check()?;
        Ok(())
    }

    /// Keeps the number of pages found when a book was opened: catalogs count
    /// the printed ones, and a scan does not count any.
    pub async fn set_page_count(&self, id: &str, count: i64) -> Result<()> {
        if count <= 0 {
            return Ok(());
        }
        let key = id.split_once(':').map_or(id, |(_, key)| key);
        self.db
            .query("UPDATE type::thing('book', $id) SET page_count = $count WHERE page_count != $count")
            .bind(("id", key.to_string()))
            .bind(("count", count))
            .await?
            .check()?;
        Ok(())
    }

    /// Delete a book by ID.
    pub async fn delete_book(&self, id: &str) -> Result<()> {
        debug!("[SurrealRepo::delete_book] input id='{}'", id);
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        self.db
            .query("DELETE FROM book WHERE id = type::thing('book', $id)")
            .bind(("id", id_part.to_string()))
            .await?
            .check()?;
        debug!("[SurrealRepo::delete_book] Successfully deleted book");
        Ok(())
    }

    /// Delete a book by external_id + provider_id.
    pub async fn delete_book_by_external(&self, external_id: &str, provider_id: u8) -> Result<()> {
        self.db
            .query("DELETE FROM book WHERE external_id = $eid AND provider_id = $pid")
            .bind(("eid", external_id.to_string()))
            .bind(("pid", provider_id))
            .await?
            .check()?;
        Ok(())
    }

    /// Count books.
    pub async fn count_books(&self) -> Result<i64> {
        let result: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM book GROUP ALL")
            .await?
            .check()?
            .take(0)?;
        let count = result
            .first()
            .and_then(|r| r.get("total"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        Ok(count)
    }

    pub async fn create_series(&self, series: SeriesRecord) -> Result<SeriesRecord> {
        debug!("[SurrealRepo::create_series] Creating series: title='{}', volumes={:?}, chapters={:?}, characters={}, staff={}",
            series.title, series.volumes, series.chapters, series.characters.len(), series.staff.len());
        let result: Option<SeriesRecord> = self.db.create("series").content(series).await?;
        let created = result.ok_or_else(|| anyhow::anyhow!("Failed to create series"))?;
        debug!("[SurrealRepo::create_series] Created series with id={:?}, volumes={:?}, characters={}, staff={}",
            created.id, created.volumes, created.characters.len(), created.staff.len());
        Ok(created)
    }

    pub async fn upsert_series(&self, series: SeriesRecord) -> Result<SeriesRecord> {
        let eid = series.external_id.clone();
        let pid = series.provider_id;
        let existing: Vec<SeriesRecord> = self
            .db
            .query("SELECT * FROM series WHERE external_id = $eid AND provider_id = $pid LIMIT 1")
            .bind(("eid", eid.clone()))
            .bind(("pid", pid))
            .await?
            .check()?
            .take(0)?;

        if let Some(existing_series) = existing.into_iter().next() {
            if existing_series.lock {
                info!("Series {} is locked, skipping update", eid);
                return Ok(existing_series);
            }
            let id = existing_series
                .id
                .clone()
                .ok_or_else(|| anyhow::anyhow!("Series {} has no id", eid))?;
            let updated: Option<SeriesRecord> = self
                .db
                .query("UPDATE $id MERGE $data")
                .bind(("id", id))
                .bind(("data", provider_fields(&series)?))
                .await?
                .check()?
                .take(0)?;
            updated.ok_or_else(|| anyhow::anyhow!("Failed to update series"))
        } else {
            self.create_series(series).await
        }
    }

    pub async fn get_all_series(&self) -> Result<Vec<SeriesRecord>> {
        let series: Vec<SeriesRecord> = self
            .db
            .query("SELECT * FROM series ORDER BY title ASC")
            .await?
            .check()?
            .take(0)?;
        Ok(series)
    }

    /// Get all series as display-ready objects (with computed book/read counts).
    pub async fn get_all_display_series(&self) -> Result<Vec<DisplaySeries>> {
        let all_series = self.get_all_series().await?;
        let mut result = Vec::with_capacity(all_series.len());

        for s in all_series {
            let series_id =
                s.id.as_ref()
                    .map(|v| v.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();

            let book_count = self.count_books_in_series(&series_id).await.unwrap_or(0);
            let read_count = self
                .count_read_books_in_series(&series_id)
                .await
                .unwrap_or(0);
            result.push(s.into_display(book_count, read_count));
        }

        Ok(result)
    }

    pub async fn get_series_by_id(&self, id: &str) -> Result<Option<SeriesRecord>> {
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        let series: Vec<SeriesRecord> = self
            .db
            .query("SELECT * FROM type::thing('series', $id)")
            .bind(("id", id_part.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(series.into_iter().next())
    }

    pub async fn get_series_by_external_id(
        &self,
        external_id: &str,
        provider_id: u8,
    ) -> Result<Option<SeriesRecord>> {
        let series: Vec<SeriesRecord> = self
            .db
            .query("SELECT * FROM series WHERE external_id = $eid AND provider_id = $pid LIMIT 1")
            .bind(("eid", external_id.to_string()))
            .bind(("pid", provider_id))
            .await?
            .check()?
            .take(0)?;
        Ok(series.into_iter().next())
    }

    pub async fn get_series_by_path(&self, path: &str) -> Result<Option<SeriesRecord>> {
        let series: Vec<SeriesRecord> = self
            .db
            .query("SELECT * FROM series WHERE path = $path LIMIT 1")
            .bind(("path", path.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(series.into_iter().next())
    }

    pub async fn search_series(&self, query: &str) -> Result<Vec<SeriesRecord>> {
        let series: Vec<SeriesRecord> = self
            .db
            .query(
                "SELECT * FROM series WHERE string::lowercase(title) CONTAINS string::lowercase($q) ORDER BY title ASC",
            )
            .bind(("q", query.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(series)
    }

    pub async fn update_series_fields(
        &self,
        id: &str,
        fields: HashMap<String, Value>,
    ) -> Result<()> {
        let (set, vars) = assignments(id, fields)?;
        let vars: Vec<_> = vars.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let sql = format!("UPDATE type::thing('series', $id) SET {set}");
        Ok(write(&self.db, &sql, &vars).await?)
    }

    pub async fn delete_series(&self, id: &str) -> Result<()> {
        debug!("[SurrealRepo::delete_series] input id='{}'", id);
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        self.db
            .query("DELETE FROM book WHERE series_id = $sid")
            .bind(("sid", id.to_string()))
            .await?
            .check()?;
        self.db
            .query("DELETE FROM series WHERE id = type::thing('series', $id)")
            .bind(("id", id_part.to_string()))
            .await?
            .check()?;
        debug!("[SurrealRepo::delete_series] Successfully deleted series");
        Ok(())
    }

    pub async fn count_series(&self) -> Result<i64> {
        let result: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM series GROUP ALL")
            .await?
            .check()?
            .take(0)?;
        Ok(result
            .first()
            .and_then(|r| r.get("total"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0))
    }

    pub async fn count_books_in_series(&self, series_id: &str) -> Result<i64> {
        let result: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM book WHERE series_id = $sid GROUP ALL")
            .bind(("sid", series_id.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(result
            .first()
            .and_then(|r| r.get("total"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0))
    }

    /// Count books in a series that have a non-empty file path (i.e., real downloaded files).
    /// Used to decide whether a series rollback is safe: if this returns 0, all books are
    /// placeholders and the series can be safely deleted on failure.
    pub async fn count_books_with_real_path_in_series(&self, series_id: &str) -> Result<i64> {
        let result: Vec<HashMap<String, Value>> = self
            .db
            .query(
                "SELECT count() AS total FROM book \
                 WHERE series_id = $sid AND path != '' AND path != null GROUP ALL",
            )
            .bind(("sid", series_id.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(result
            .first()
            .and_then(|r| r.get("total"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0))
    }

    pub async fn count_read_books_in_series(&self, series_id: &str) -> Result<i64> {
        let result: Vec<HashMap<String, Value>> = self
            .db
            .query(
                "SELECT count() AS total FROM book WHERE series_id = $sid AND read = true GROUP ALL",
            )
            .bind(("sid", series_id.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(result
            .first()
            .and_then(|r| r.get("total"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0))
    }

    pub async fn create_scan_path(&self, name: &str, path: &str, local_only: bool) -> Result<()> {
        debug!(
            "[SurrealRepo::create_scan_path] name='{}', path='{}', local_only={}",
            name, path, local_only
        );
        let response = self
            .db
            .query("CREATE scan_path SET name = $name, path = $path, local_only = $local_only")
            .bind(("name", name.to_string()))
            .bind(("path", path.to_string()))
            .bind(("local_only", local_only))
            .await;
        debug!(
            "[SurrealRepo::create_scan_path] query .await result ok={}",
            response.is_ok()
        );
        let response = response?;
        debug!("[SurrealRepo::create_scan_path] calling .check()");
        let checked = response.check();
        debug!(
            "[SurrealRepo::create_scan_path] .check() result ok={}",
            checked.is_ok()
        );
        let mut response = checked?;

        let created: Result<Vec<ScanPathRecord>, _> = response.take(0);
        debug!(
            "[SurrealRepo::create_scan_path] created result: {:?}",
            created
        );

        Ok(())
    }

    pub async fn get_all_scan_paths(&self) -> Result<Vec<ScanPathRecord>> {
        debug!("[SurrealRepo::get_all_scan_paths] querying SELECT * FROM scan_path");
        let paths: Vec<ScanPathRecord> = self
            .db
            .query("SELECT * FROM scan_path")
            .await?
            .check()?
            .take(0)?;
        debug!(
            "[SurrealRepo::get_all_scan_paths] got {} results: {:?}",
            paths.len(),
            paths
        );
        Ok(paths)
    }

    pub async fn delete_scan_path(&self, id: &str) -> Result<()> {
        debug!("[SurrealRepo::delete_scan_path] input id='{}'", id);
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            debug!(
                "[SurrealRepo::delete_scan_path] extracted id_part='{}' from full record ID",
                id
            );
            id
        } else {
            debug!("[SurrealRepo::delete_scan_path] using full input as id_part");
            id
        };

        let result = self
            .db
            .query("DELETE FROM scan_path WHERE id = type::thing('scan_path', $id)")
            .bind(("id", id_part.to_string()))
            .await?;
        debug!("[SurrealRepo::delete_scan_path] DELETE query executed");

        let _checked = result.check()?;
        debug!("[SurrealRepo::delete_scan_path] DELETE query checked successfully");

        Ok(())
    }

    /// Update an existing scan path's name, path, and local-only flag.
    pub async fn update_scan_path(
        &self,
        id: &str,
        name: &str,
        path: &str,
        local_only: bool,
    ) -> Result<()> {
        debug!(
            "[SurrealRepo::update_scan_path] id='{}', name='{}', path='{}', local_only={}",
            id, name, path, local_only
        );
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };

        self.db
            .query(
                "UPDATE type::thing('scan_path', $id) SET name = $name, path = $path, local_only = $local_only",
            )
            .bind(("id", id_part.to_string()))
            .bind(("name", name.to_string()))
            .bind(("path", path.to_string()))
            .bind(("local_only", local_only))
            .await?
            .check()?;

        debug!("[SurrealRepo::update_scan_path] UPDATE query executed successfully");
        Ok(())
    }

    pub async fn create_bookmark(&self, book_id: &str, path: &str, page: i64) -> Result<()> {
        self.db
            .query("CREATE bookmark SET book_id = $book_id, path = $path, page = $page")
            .bind(("book_id", book_id.to_string()))
            .bind(("path", path.to_string()))
            .bind(("page", page))
            .await?
            .check()?;
        Ok(())
    }

    pub async fn upsert_reading_session(&self, session: &ReadingSessionRecord) -> Result<()> {
        self.db
            .query("UPSERT type::thing('reading_session', $id) CONTENT $rec")
            .bind(("id", session.session_id.clone()))
            .bind(("rec", session.clone()))
            .await?
            .check()?;
        Ok(())
    }

    pub async fn get_reading_sessions(&self) -> Result<Vec<ReadingSessionRecord>> {
        let sessions: Vec<ReadingSessionRecord> = self
            .db
            .query("SELECT * OMIT id FROM reading_session")
            .await?
            .check()?
            .take(0)?;
        Ok(sessions)
    }

    pub async fn clear_reading_sessions(&self) -> Result<()> {
        self.db.query("DELETE reading_session").await?.check()?;
        Ok(())
    }

    pub async fn get_all_bookmarks(&self) -> Result<Vec<BookmarkRecord>> {
        let bookmarks: Vec<BookmarkRecord> = self
            .db
            .query("SELECT * FROM bookmark")
            .await?
            .check()?
            .take(0)?;
        Ok(bookmarks)
    }

    pub async fn get_bookmarks_by_book(&self, book_id: &str) -> Result<Vec<BookmarkRecord>> {
        let bookmarks: Vec<BookmarkRecord> = self
            .db
            .query("SELECT * FROM bookmark WHERE book_id = $book_id")
            .bind(("book_id", book_id.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(bookmarks)
    }

    pub async fn delete_bookmark(&self, id: &str) -> Result<()> {
        debug!("[SurrealRepo::delete_bookmark] input id='{}'", id);
        let id_part = if let Some((_table, id)) = id.split_once(':') {
            id
        } else {
            id
        };
        self.db
            .query("DELETE FROM bookmark WHERE id = type::thing('bookmark', $id)")
            .bind(("id", id_part.to_string()))
            .await?
            .check()?;
        debug!("[SurrealRepo::delete_bookmark] Successfully deleted bookmark");
        Ok(())
    }

    pub async fn get_database_stats(&self) -> Result<Value> {
        let book_count = self.count_books().await?;
        let series_count = self.count_series().await?;

        let read_count: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM book WHERE read = true GROUP ALL")
            .await?
            .check()?
            .take(0)?;
        let reading_count: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM book WHERE reading = true GROUP ALL")
            .await?
            .check()?
            .take(0)?;
        let unread_count: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM book WHERE unread = true GROUP ALL")
            .await?
            .check()?
            .take(0)?;
        let favorite_count: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT count() AS total FROM book WHERE favorite = true GROUP ALL")
            .await?
            .check()?
            .take(0)?;

        let extract = |v: Vec<HashMap<String, Value>>| -> i64 {
            v.first()
                .and_then(|r| r.get("total"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
        };

        let pages_result: Vec<HashMap<String, Value>> = self
            .db
            .query("SELECT math::sum(last_page) AS total FROM book GROUP ALL")
            .await?
            .check()?
            .take(0)?;
        let total_pages_read = extract(pages_result);

        Ok(serde_json::json!({
            "book_count": book_count,
            "series_count": series_count,
            "read_count": extract(read_count),
            "reading_count": extract(reading_count),
            "unread_count": extract(unread_count),
            "favorite_count": extract(favorite_count),
            "total_pages_read": total_pages_read,
        }))
    }

    /// Follows the pages of a book after some were taken out of its file:
    /// bookmarks, the words read on them and where one stopped.
    pub async fn renumber_pages(&self, id: &str, removed: &[usize], left: usize) -> Result<()> {
        let mut sql = String::from("BEGIN;");
        // From the end, so that each number still means the same page.
        for page in removed.iter().rev() {
            sql.push_str(&format!(
                "DELETE page_text WHERE book_id = $book AND page = {page};
                 UPDATE page_text SET page -= 1 WHERE book_id = $book AND page > {page};
                 UPDATE bookmark, reader_bookmark SET page -= 1 WHERE book_id = $book AND page > {page};
                 UPDATE reader_item SET last_page -= 1 WHERE item = $book AND last_page > {page};
                 UPDATE type::thing('book', $key) SET last_page -= 1 WHERE last_page > {page};"
            ));
        }
        sql.push_str(
            "UPDATE reader_item SET page_count = $left, last_panel = NONE WHERE item = $book;
             UPDATE type::thing('book', $key) SET page_count = $left, last_panel = NONE;
             COMMIT;",
        );
        let key = id.split_once(':').map_or(id, |(_, key)| key);
        let vars = [
            ("book", Value::from(id)),
            ("key", Value::from(key)),
            ("left", Value::from(left)),
        ];
        write(&self.db, &sql, &vars).await?;
        Ok(())
    }

    /// Return all stored credentials as a key → value map.
    pub async fn get_all_api_credentials(&self) -> Result<HashMap<String, String>> {
        #[derive(serde::Deserialize)]
        struct Row {
            key: String,
            value: String,
        }
        let rows: Vec<Row> = self.db.select("api_credential").await?;
        Ok(rows.into_iter().map(|r| (r.key, r.value)).collect())
    }

    /// Run an arbitrary SurrealQL query and return the first result set as JSON values.
    /// Used by legacy command passthrough.
    pub async fn raw_query(&self, query: &str) -> Result<Vec<Value>> {
        let mut response = self.db.query(query).await?;
        let result: Vec<Value> = response.take(0).unwrap_or_default();
        Ok(result)
    }

    /// Run a parameterised SurrealQL query and deserialise the first result set to `T`.
    pub async fn raw_query_typed<T: serde::de::DeserializeOwned>(
        &self,
        query: &str,
        bindings: Vec<(&str, Value)>,
    ) -> Result<Vec<T>> {
        let mut q = self.db.query(query);
        for (k, v) in bindings {
            // Convert the borrowed key to owned String to satisfy the 'static bound
            // required by the SurrealDB query builder before it is awaited.
            q = q.bind((k.to_owned(), v));
        }
        let mut response = q.await?;
        let result: Vec<T> = response.take(0).unwrap_or_default();
        Ok(result)
    }

    /// Insert or update a single credential by key.
    pub async fn upsert_api_credential(&self, key: &str, value: &str) -> Result<()> {
        let key_owned = key.to_string();
        let value_owned = value.to_string();
        self.db
            .query("UPSERT type::thing('api_credential', $key) MERGE { key: $key, value: $value }")
            .bind(("key", key_owned))
            .bind(("value", value_owned))
            .await?
            .check()?;
        Ok(())
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;

    fn session(id: &str, secs: i64) -> ReadingSessionRecord {
        ReadingSessionRecord {
            session_id: id.into(),
            source: "local".into(),
            server_id: None,
            book_ref: "book:abc".into(),
            title: "Saga 01".into(),
            series_title: Some("Saga".into()),
            format: Some("cbz".into()),
            started_at: "2026-09-20T10:00:00Z".into(),
            ended_at: "2026-09-20T10:10:00Z".into(),
            duration_secs: secs,
            pages_read: 4,
            page_count: 20,
            completed: false,
        }
    }

    #[tokio::test]
    async fn a_session_is_updated_in_place_then_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(dir.path().to_str().unwrap())
            .await
            .unwrap();

        repo.upsert_reading_session(&session("s-1", 30))
            .await
            .unwrap();
        repo.upsert_reading_session(&session("s-1", 90))
            .await
            .unwrap();
        repo.upsert_reading_session(&session("s-2", 10))
            .await
            .unwrap();

        let mut sessions = repo.get_reading_sessions().await.unwrap();
        sessions.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        assert_eq!(sessions.len(), 2, "the same session id is one record");
        assert_eq!(sessions[0].duration_secs, 90, "the heartbeat overwrites");
        assert_eq!(sessions[0].series_title.as_deref(), Some("Saga"));
        assert_eq!(sessions[1].session_id, "s-2");

        repo.clear_reading_sessions().await.unwrap();
        assert!(repo.get_reading_sessions().await.unwrap().is_empty());
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    use serde_json::json;

    async fn repo() -> (tempfile::TempDir, SurrealRepo) {
        let dir = tempfile::tempdir().unwrap();
        let repo = SurrealRepo::open(dir.path().to_str().unwrap())
            .await
            .unwrap();
        (dir, repo)
    }

    #[tokio::test]
    async fn a_known_book_is_updated_without_losing_the_reading_state() {
        let (_dir, repo) = repo().await;
        let book = |title: &str, path: &str| BookRecord {
            external_id: "42".into(),
            provider_id: 6,
            title: title.into(),
            path: path.into(),
            ..Default::default()
        };
        let first = repo.upsert_book(book("Old", "/a.cbz")).await.unwrap();
        let id = first.id.unwrap().to_string();
        repo.update_reading_progress(&id, 7, None).await.unwrap();

        let second = repo.upsert_book(book("New", "")).await.unwrap();
        assert_eq!(second.id.unwrap().to_string(), id);
        assert_eq!(second.title, "New");
        assert_eq!(second.path, "/a.cbz");
        assert_eq!(second.last_page, 7);
        assert_eq!(repo.get_all_books().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_book_read_to_its_middle_is_half_done() {
        let (_dir, repo) = repo().await;
        let book = repo.create_book(BookRecord::default()).await.unwrap();
        let id = book.id.unwrap().to_string();
        repo.update_reading_progress(&id, 4, None).await.unwrap();
        repo.set_page_count(&id, 8).await.unwrap();
        repo.set_page_count(&id, 0).await.unwrap();

        let book: DisplayBook = repo.get_book_by_id(&id).await.unwrap().unwrap().into();
        assert_eq!(book.reading_progress.page_count, 8);
        assert_eq!(book.reading_progress.percentage, 50.0);
    }

    #[tokio::test]
    async fn field_names_cannot_carry_a_query() {
        let (_dir, repo) = repo().await;
        let id = repo
            .create_book(BookRecord::default())
            .await
            .unwrap()
            .id
            .unwrap()
            .to_string();
        let patch = |key: &str| HashMap::from([(key.to_string(), json!("x"))]);
        assert!(repo.update_book_fields(&id, patch("title")).await.is_ok());
        assert!(repo
            .update_book_fields(&id, patch("extra.publisher"))
            .await
            .is_ok());
        for key in ["title = 'x'; DELETE book; --", "", "a..b", "1a", "a b"] {
            assert!(
                repo.update_book_fields(&id, patch(key)).await.is_err(),
                "{key}"
            );
        }
    }
}
