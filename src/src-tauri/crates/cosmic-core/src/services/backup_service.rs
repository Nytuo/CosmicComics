//! Saves the whole database to a file, and puts it back.
//!
//! A backup is a compressed text: a first line that describes it, then one line
//! per record. Passwords and keys of other services stay out of it, so that a
//! copy left in a shared folder gives nothing away.

use anyhow::{bail, Context, Result};
use cosmic_protocol::backup::{Backup, MovedFolder};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

use super::moved_folder_service::followed;

const FORMAT: u32 = 1;
const EXTENSION: &str = ".cosmicbackup";
/// Accounts elsewhere and sessions: neither saved nor touched.
const SECRETS: &[&str] = &[
    "api_credential",
    "reader_tracker",
    "reader_tracker_pending",
    "server_session",
    "server_key",
    "kobo_device",
];
const USERS: &str = "server_user";
/// Where the preferences go, which are a file of their own in the app.
const PREFERENCES: &str = "@preferences";

#[derive(Serialize, Deserialize)]
struct Header {
    cosmic_backup: u32,
    /// `app` or `server`: they do not keep reading in the same place.
    kind: String,
    made_at: String,
    version: String,
    counts: BTreeMap<String, u64>,
    folders: Vec<String>,
    data_dir: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Row {
    pub(super) table: String,
    pub(super) key: Value,
    pub(super) data: Value,
}

pub struct Backups {
    db: Surreal<Db>,
    kind: &'static str,
    data_dir: PathBuf,
    folder: PathBuf,
    /// The file of the reader's preferences, in the app.
    preferences: Option<PathBuf>,
}

impl Backups {
    pub fn of_app(db: Surreal<Db>, data_dir: &Path) -> Self {
        Self {
            preferences: Some(data_dir.join("config.json")),
            ..Self::new(db, "app", data_dir)
        }
    }

    pub fn of_server(db: Surreal<Db>, data_dir: &Path) -> Self {
        Self::new(db, "server", data_dir)
    }

    fn new(db: Surreal<Db>, kind: &'static str, data_dir: &Path) -> Self {
        Self {
            db,
            kind,
            data_dir: data_dir.to_path_buf(),
            folder: data_dir.join("backups"),
            preferences: None,
        }
    }

    pub async fn create(&self) -> Result<Backup> {
        self.save("cosmic").await
    }

    /// Every record that a backup holds.
    pub(super) async fn all_rows(&self) -> Result<Vec<Row>> {
        let mut rows = Vec::new();
        for table in self.tables().await? {
            rows.extend(self.rows(&table).await?);
        }
        Ok(rows)
    }

    pub(super) async fn save(&self, prefix: &str) -> Result<Backup> {
        let mut rows = self.all_rows().await?;
        if let Some(file) = &self.preferences {
            if let Ok(text) = fs::read_to_string(file) {
                rows.push(Row {
                    table: PREFERENCES.into(),
                    key: json!(""),
                    data: serde_json::from_str(&text).unwrap_or(Value::Null),
                });
            }
        }
        let mut counts = BTreeMap::new();
        for row in &rows {
            *counts.entry(row.table.clone()).or_default() += 1;
        }
        let now = chrono::Utc::now();
        let header = Header {
            cosmic_backup: FORMAT,
            kind: self.kind.into(),
            made_at: now.to_rfc3339(),
            version: env!("CARGO_PKG_VERSION").into(),
            counts,
            folders: rows
                .iter()
                .filter(|r| r.table == "scan_path")
                .filter_map(|r| Some(r.data.get("path")?.as_str()?.to_string()))
                .collect(),
            data_dir: self.data_dir.to_string_lossy().into(),
        };
        let name = format!("{prefix}-{}{EXTENSION}", now.format("%Y-%m-%d-%H%M%S%3f"));
        fs::create_dir_all(&self.folder)?;
        // Under its final name only once whole.
        let draft = self.folder.join(format!(".{name}"));
        let mut out = GzEncoder::new(File::create(&draft)?, flate2::Compression::default());
        writeln!(out, "{}", serde_json::to_string(&header)?)?;
        for row in &rows {
            writeln!(out, "{}", serde_json::to_string(row)?)?;
        }
        out.finish()?.sync_all()?;
        fs::rename(&draft, self.folder.join(&name))?;
        self.describe(&name)
    }

    /// The most recent first. Files that are not backups are left out.
    pub fn list(&self) -> Vec<Backup> {
        let mut found: Vec<Backup> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| self.describe(&file.file_name().to_string_lossy()).ok())
            .collect();
        found.sort_by(|a, b| b.made_at.cmp(&a.made_at));
        found
    }

    /// The file of a backup, which is always one of ours.
    pub fn file(&self, name: &str) -> Result<PathBuf> {
        let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        let file = self.folder.join(name);
        if name.starts_with('.') || !name.chars().all(plain) || !file.is_file() {
            bail!("This backup does not exist");
        }
        Ok(file)
    }

    /// Takes in a backup made elsewhere.
    pub fn import(&self, bytes: &[u8]) -> Result<Backup> {
        fs::create_dir_all(&self.folder)?;
        let now = chrono::Utc::now().format("%Y-%m-%d-%H%M%S%3f");
        let name = format!("imported-{now}{EXTENSION}");
        let file = self.folder.join(&name);
        fs::write(&file, bytes)?;
        self.describe(&name).inspect_err(|_| {
            let _ = fs::remove_file(&file);
        })
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        Ok(fs::remove_file(self.file(name)?)?)
    }

    fn describe(&self, name: &str) -> Result<Backup> {
        let file = self.file(name)?;
        let (header, _) = self.open(&file)?;
        Ok(Backup {
            name: name.into(),
            made_at: header.made_at,
            version: header.version,
            size: fs::metadata(&file)?.len(),
            counts: header.counts,
            folders: header.folders,
        })
    }

    fn open(&self, file: &Path) -> Result<(Header, impl Iterator<Item = Result<Row>>)> {
        let mut lines = BufReader::new(GzDecoder::new(File::open(file)?)).lines();
        let header = lines.next().and_then(Result::ok).unwrap_or_default();
        let header: Header =
            serde_json::from_str(&header).context("This file is not a Cosmic Comics backup")?;
        if header.cosmic_backup > FORMAT {
            bail!("This backup was made by a newer version of Cosmic Comics");
        }
        if header.kind != self.kind {
            bail!(
                "This is a backup of {}, which cannot be restored here",
                if header.kind == "app" {
                    "the app"
                } else {
                    "a server"
                }
            );
        }
        let rows = lines.map(|line| {
            serde_json::from_str(&line.context("This backup is damaged")?)
                .context("This backup is damaged")
        });
        Ok((header, rows))
    }

    /// Puts a backup back, in place of everything or on top of it. What was
    /// there is saved first, and nothing changes if any of it fails.
    pub async fn restore(
        &self,
        name: &str,
        replace: bool,
        moved: &[MovedFolder],
    ) -> Result<Backup> {
        let (header, rows) = self.open(&self.file(name)?)?;
        let mut rows = rows.collect::<Result<Vec<Row>>>()?;
        if self.kind == "server" {
            let admin = |r: &Row| r.table == USERS && r.data["role"] == json!("admin");
            if !replace || !rows.iter().any(admin) {
                bail!("This backup has no administrator: nobody could sign in after it");
            }
        }

        let mut moves: Vec<(String, String)> = moved
            .iter()
            .filter(|m| !m.from.is_empty() && !m.to.is_empty())
            .map(|m| (trimmed(&m.from), trimmed(&m.to)))
            .collect();
        moves.push((
            trimmed(&header.data_dir),
            trimmed(&self.data_dir.to_string_lossy()),
        ));
        moves.retain(|(from, to)| from != to && !from.is_empty());
        // The deepest first: a library may be inside another.
        moves.sort_by_key(|(from, _)| std::cmp::Reverse(from.len()));
        let data_dir = self.data_dir.to_string_lossy();
        // A backup may itself hold paths from before a move of the app.
        let now = |s: &str| relocated(s, &moves).or_else(|| followed(s, &data_dir));
        for row in &mut rows {
            change_strings(&mut row.data, &now);
            change_strings(&mut row.key, &now);
        }
        if !replace {
            self.adopt(&mut rows).await?;
        }
        rows.retain(|r| !SECRETS.contains(&r.table.as_str()));

        let before = self.save("before-restore").await?;
        let preferences = rows.iter().position(|r| r.table == PREFERENCES);
        let preferences = preferences.map(|at| rows.swap_remove(at).data);
        let mut tables: BTreeSet<String> = self.tables().await?.into_iter().collect();
        tables.extend(rows.iter().map(|r| r.table.clone()));
        if let Some(odd) = tables.iter().find(|t| !is_name(t)) {
            bail!("This backup has a record of an unknown kind: {odd}");
        }
        let emptied: String = tables
            .iter()
            .filter(|_| replace)
            .map(|t| format!("DELETE {t};"))
            .collect();
        self.db
            .query(format!(
                "BEGIN; {emptied}
                 FOR $row IN $rows {{
                     UPSERT type::thing($row.table, $row.key) CONTENT $row.data RETURN NONE;
                 }};
                 COMMIT;"
            ))
            .bind(("rows", serde_json::to_value(&rows)?))
            .await?
            .check()
            .context("Nothing was restored")?;
        if let (Some(file), Some(data)) = (&self.preferences, preferences) {
            if data.is_object() {
                fs::write(file, serde_json::to_string_pretty(&data)?)?;
            }
        }
        Ok(before)
    }

    /// The same books may have been found again under other ids since: what the
    /// backup says of them goes to those.
    async fn adopt(&self, rows: &mut [Row]) -> Result<()> {
        let mut ids: HashMap<String, String> = HashMap::new();
        for table in ["series", "book"] {
            let known: HashMap<String, String> = self
                .rows(table)
                .await?
                .into_iter()
                .filter_map(|r| Some((path_of(&r)?, r.key.as_str()?.to_string())))
                .collect();
            for row in rows.iter().filter(|r| r.table == table) {
                let same = path_of(row).and_then(|path| known.get(&path));
                if let (Some(old), Some(new)) = (row.key.as_str(), same) {
                    if old != new {
                        ids.insert(format!("{table}:{old}"), format!("{table}:{new}"));
                    }
                }
            }
        }
        let wanted: HashSet<String> = self
            .rows("book_list")
            .await?
            .into_iter()
            .filter(|r| r.data["want"] == json!(true))
            .filter_map(|r| Some(r.key.as_str()?.to_string()))
            .collect();
        for row in rows {
            let table = row.table.clone();
            change_strings(&mut row.data, &|s| ids.get(s).cloned());
            change_strings(&mut row.key, &|s| {
                if let Some(new) = ids.get(s).or_else(|| ids.get(&format!("{table}:{s}"))) {
                    let own = !s.contains(':');
                    return Some(match new.split_once(':') {
                        Some((_, id)) if own => id.to_string(),
                        _ => new.clone(),
                    });
                }
                // Words of a page: `<book>_<page>`.
                let (book, page) = s.rsplit_once('_')?;
                let new = ids.get(&format!("book:{book}"))?;
                Some(format!("{}_{page}", new.trim_start_matches("book:")))
            });
            // One list of what to read next is enough.
            let own = row.key.as_str().is_some_and(|k| wanted.contains(k));
            if table == "book_list" && !wanted.is_empty() && !own {
                if let Some(want) = row.data.get_mut("want") {
                    *want = json!(false);
                }
            }
        }
        Ok(())
    }

    async fn tables(&self) -> Result<Vec<String>> {
        let info: Option<Value> = self.db.query("INFO FOR DB").await?.check()?.take(0)?;
        let tables = info.as_ref().and_then(|i| i["tables"].as_object());
        Ok(tables
            .into_iter()
            .flat_map(|t| t.keys())
            .filter(|t| !SECRETS.contains(&t.as_str()) && is_name(t))
            .cloned()
            .collect())
    }

    async fn rows(&self, table: &str) -> Result<Vec<Row>> {
        let rows: Vec<Value> = self
            .db
            .query("SELECT *, record::id(id) AS id FROM type::table($table)")
            .bind(("table", table.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(rows
            .into_iter()
            .filter_map(|mut data| {
                let key = data.as_object_mut()?.remove("id")?;
                Some(Row {
                    table: table.to_string(),
                    key,
                    data,
                })
            })
            .collect())
    }
}

pub(super) fn path_of(row: &Row) -> Option<String> {
    let path = row.data.get("path")?.as_str()?;
    (!path.is_empty()).then(|| path.to_string())
}

fn is_name(table: &str) -> bool {
    !table.is_empty() && table.chars().all(|c| c.is_ascii_lowercase() || c == '_')
}

fn trimmed(folder: &str) -> String {
    folder.trim_end_matches(['/', '\\']).to_string()
}

/// `text` where it is now, if it is in a folder that moved. Paths from Windows
/// may land on another system, and the other way round.
fn relocated(text: &str, moves: &[(String, String)]) -> Option<String> {
    moves.iter().find_map(|(from, to)| {
        let rest = text.strip_prefix(from.as_str())?;
        if !rest.is_empty() && !rest.starts_with(['/', '\\']) {
            return None;
        }
        let rest = if to.contains('\\') {
            rest.replace('/', "\\")
        } else if from.contains('\\') {
            rest.replace('\\', "/")
        } else {
            rest.to_string()
        };
        Some(format!("{to}{rest}"))
    })
}

pub(super) fn change_strings(value: &mut Value, change: &impl Fn(&str) -> Option<String>) {
    match value {
        Value::String(text) => {
            if let Some(new) = change(text) {
                *text = new;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| change_strings(v, change)),
        Value::Object(map) => map.values_mut().for_each(|v| change_strings(v, change)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BookRecord, SeriesRecord};
    use crate::repositories::surreal_repo::SurrealRepo;

    async fn library(dir: &Path) -> (SurrealRepo, Backups) {
        let repo = SurrealRepo::open(&dir.to_string_lossy()).await.unwrap();
        let backups = Backups::of_app(repo.db().clone(), dir);
        (repo, backups)
    }

    async fn add_book(repo: &SurrealRepo, path: &str) -> String {
        let series = SeriesRecord {
            title: "Saga".into(),
            path: "/comics/Saga".into(),
            ..Default::default()
        };
        let series = repo.create_series(series).await.unwrap();
        let book = BookRecord {
            title: "Saga 1".into(),
            path: path.into(),
            series_id: series.id.map(|id| id.to_string()),
            ..Default::default()
        };
        repo.create_book(book)
            .await
            .unwrap()
            .id
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn a_backup_brings_back_what_was_there() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, backups) = library(dir.path()).await;
        fs::write(dir.path().join("config.json"), r#"{"theme":"dark"}"#).unwrap();
        let id = add_book(&repo, "/comics/Saga/1.cbz").await;
        repo.update_reading_progress(&id, 7, None).await.unwrap();
        repo.upsert_api_credential("key", "secret").await.unwrap();
        repo.db()
            .query("CREATE type::thing('reader_item', ['ann', $id]) SET item = $id")
            .bind(("id", id.clone()))
            .await
            .unwrap()
            .check()
            .unwrap();
        let made = backups.create().await.unwrap();
        assert_eq!(made.counts["book"], 1);
        assert!(!made.counts.contains_key("api_credential"));

        repo.delete_book(&id).await.unwrap();
        let newer = add_book(&repo, "/comics/Saga/2.cbz").await;
        fs::write(dir.path().join("config.json"), "{}").unwrap();
        backups.restore(&made.name, true, &[]).await.unwrap();

        let book = repo.get_book_by_id(&id).await.unwrap().unwrap();
        assert_eq!(book.last_page, 7);
        assert!(repo.get_book_by_id(&newer).await.unwrap().is_none());
        assert_eq!(repo.get_all_api_credentials().await.unwrap().len(), 1);
        let kept: Vec<String> = repo
            .db()
            .query("SELECT VALUE item FROM type::thing('reader_item', ['ann', $id])")
            .bind(("id", id))
            .await
            .unwrap()
            .take(0)
            .unwrap();
        assert_eq!(kept.len(), 1);
        let config = fs::read_to_string(dir.path().join("config.json")).unwrap();
        assert!(config.contains("dark"));
        // What the restore replaced can itself be brought back.
        assert_eq!(backups.list().len(), 2);
    }

    #[tokio::test]
    async fn books_scanned_again_get_their_history_back() {
        let old = tempfile::tempdir().unwrap();
        let (repo, backups) = library(old.path()).await;
        let id = add_book(&repo, "/comics/Saga/1.cbz").await;
        repo.update_reading_progress(&id, 7, None).await.unwrap();
        repo.create_bookmark(&id, "/comics/Saga/1.cbz", 3)
            .await
            .unwrap();
        let made = backups.create().await.unwrap();
        let bytes = fs::read(backups.file(&made.name).unwrap()).unwrap();

        let new = tempfile::tempdir().unwrap();
        let (repo, backups) = library(new.path()).await;
        let again = add_book(&repo, "/mnt/nas/Saga/1.cbz").await;
        let made = backups.import(&bytes).unwrap();
        let moved = MovedFolder {
            from: "/comics/".into(),
            to: "/mnt/nas".into(),
        };
        backups.restore(&made.name, false, &[moved]).await.unwrap();

        let books = repo.get_all_books().await.unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].id.as_ref().unwrap().to_string(), again);
        assert_eq!(books[0].last_page, 7);
        assert_eq!(repo.get_bookmarks_by_book(&again).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn other_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, backups) = library(dir.path()).await;
        assert!(backups.import(b"hello").is_err());
        assert!(backups.list().is_empty());
        for name in ["../config.json", "", ".hidden", "nothing.cosmicbackup"] {
            assert!(backups.file(name).is_err(), "{name}");
        }
        let server = Backups::of_server(repo.db().clone(), dir.path());
        let made = server.create().await.unwrap();
        assert!(backups.restore(&made.name, true, &[]).await.is_err());
        assert!(server.restore(&made.name, true, &[]).await.is_err());
    }

    #[test]
    fn folders_move_between_systems() {
        let moves = [("C:\\Comics".to_string(), "/mnt/comics".to_string())];
        assert_eq!(
            relocated("C:\\Comics\\Saga\\1.cbz", &moves).as_deref(),
            Some("/mnt/comics/Saga/1.cbz")
        );
        assert_eq!(relocated("C:\\Comics2\\1.cbz", &moves), None);
    }
}
