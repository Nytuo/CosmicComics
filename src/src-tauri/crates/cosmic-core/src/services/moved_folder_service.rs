//! Follows the app's folder when the system moves it.
//!
//! iOS may give an app another folder at each update. What is inside moves with
//! it, but the paths kept in the database still lead to the old place, so books
//! no longer open and covers are gone.

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;

use super::backup_service::{change_strings, path_of, Backups, Row};

const CONTAINERS: &str = "/Containers/Data/Application/";
const ID_LENGTH: usize = 36;
/// Where the folder was the last time, so that the database is only gone
/// through after a move.
const SEEN: &str = "data_dir.txt";
const BACKUP: &str = "before-move";

/// `path` in the pieces around the name that iOS changes.
fn pieces(path: &str) -> Option<(&str, &str)> {
    // The same folder goes by both names.
    let path = path.strip_prefix("/private").unwrap_or(path);
    let start = path.find(CONTAINERS)? + CONTAINERS.len();
    let id = path.get(start..start + ID_LENGTH)?;
    let named = id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    named.then(|| (&path[..start], &path[start + ID_LENGTH..]))
}

/// Where `path` is now, if it was in the data folder of this app before a move.
pub(super) fn followed(path: &str, data_dir: &str) -> Option<String> {
    let (root, own) = pieces(data_dir)?;
    let (old_root, rest) = pieces(path)?;
    let rest = rest.strip_prefix(own)?;
    if old_root != root || !(rest.is_empty() || rest.starts_with('/')) {
        return None;
    }
    let now = format!("{data_dir}{rest}");
    (now != path).then_some(now)
}

/// Corrects the paths kept in the database after a move, and says how many
/// records changed. A backup is made first, and nothing changes if it fails.
pub async fn follow(db: &Surreal<Db>, data_dir: &str) -> Result<usize> {
    let data_dir = data_dir.trim_end_matches('/');
    let seen = Path::new(data_dir).join(SEEN);
    if pieces(data_dir).is_none() || fs::read_to_string(&seen).is_ok_and(|s| s == data_dir) {
        return Ok(0);
    }
    let backups = Backups::of_app(db.clone(), Path::new(data_dir));
    let before = backups.all_rows().await?;
    let mut after = before.clone();
    for row in &mut after {
        change_strings(&mut row.data, &|s| followed(s, data_dir));
    }
    if before != after {
        let made = backups.save(BACKUP).await?;
        let dropped = join_doubles(&before, &mut after);
        let changed: Vec<Value> = before
            .iter()
            .zip(&after)
            .filter(|(_, new)| !dropped.contains(&(new.table.clone(), new.key.to_string())))
            .filter_map(|(old, new)| {
                let data = changed_fields(&old.data, &new.data);
                (!data.is_empty())
                    .then(|| json!({ "table": new.table, "key": new.key, "data": data }))
            })
            .collect();
        let dropped: Vec<&Row> = after
            .iter()
            .filter(|r| dropped.contains(&(r.table.clone(), r.key.to_string())))
            .collect();
        let count = changed.len();
        db.query(
            "BEGIN;
             FOR $row IN $changed {
                 UPDATE type::thing($row.table, $row.key) MERGE $row.data RETURN NONE;
             };
             FOR $row IN $dropped {
                 DELETE type::thing($row.table, $row.key) RETURN NONE;
             };
             COMMIT;",
        )
        .bind(("changed", changed))
        .bind(("dropped", serde_json::to_value(dropped)?))
        .await?
        .check()
        .context("The paths of the library were not corrected")?;
        // One is enough: there may be a move at every update.
        for old in backups.list() {
            if old.name.starts_with(BACKUP) && old.name != made.name {
                let _ = backups.delete(&old.name);
            }
        }
        fs::write(&seen, data_dir)?;
        return Ok(count);
    }
    fs::write(&seen, data_dir)?;
    Ok(0)
}

fn changed_fields(old: &Value, new: &Value) -> Map<String, Value> {
    let fields = new.as_object().into_iter().flatten();
    fields
        .filter(|(name, value)| old.get(name.as_str()) != Some(value))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// Someone whose books were lost may have imported them again since: both
/// records now lead to the same file. Those that hold nothing of the reader go,
/// and the table and key of each is given back.
fn join_doubles(before: &[Row], after: &mut [Row]) -> HashSet<(String, String)> {
    let mut mentioned = HashSet::new();
    for row in after.iter() {
        // The words of pages are found again by themselves.
        if !["book", "series", "scan_path", "page_text"].contains(&row.table.as_str()) {
            texts(&row.data, &mut mentioned);
            texts(&row.key, &mut mentioned);
        }
    }
    let used = |row: &Row| {
        let key = row.key.as_str().unwrap_or_default();
        let data = &row.data;
        mentioned.contains(key)
            || mentioned.contains(&format!("{}:{key}", row.table))
            || ["read", "reading", "favorite", "lock"]
                .iter()
                .any(|flag| data[*flag] == json!(true))
            || data["last_page"].as_i64().unwrap_or(0) > 0
            || !data["note"].is_null()
    };

    let mut same: HashMap<(&str, String), Vec<usize>> = HashMap::new();
    for (at, row) in after.iter().enumerate() {
        if ["book", "series", "scan_path"].contains(&row.table.as_str()) {
            if let Some(path) = path_of(row) {
                same.entry((&row.table, path)).or_default().push(at);
            }
        }
    }
    let mut dropped = HashSet::new();
    let mut series: HashMap<String, String> = HashMap::new();
    for rows in same.into_values() {
        let places: HashSet<_> = rows.iter().map(|at| path_of(&before[*at])).collect();
        if places.len() < 2 {
            continue;
        }
        let keeps = |at: &usize| after[*at].table != "scan_path" && used(&after[*at]);
        let moved = |at: &&usize| before[**at] != after[**at];
        let kept = rows
            .iter()
            .find(|at| keeps(at))
            .or_else(|| rows.iter().find(moved))
            .unwrap_or(&rows[0]);
        for at in rows.iter().filter(|at| *at != kept && !keeps(at)) {
            let row = &after[*at];
            dropped.insert((row.table.clone(), row.key.to_string()));
            if let ("series", Some(old), Some(new)) = (
                row.table.as_str(),
                row.key.as_str(),
                after[*kept].key.as_str(),
            ) {
                series.insert(format!("series:{old}"), format!("series:{new}"));
            }
        }
    }
    for row in after.iter_mut().filter(|r| r.table == "book") {
        let new = row.data["series_id"].as_str().and_then(|s| series.get(s));
        if let Some(new) = new {
            row.data["series_id"] = json!(new);
        }
    }
    dropped
}

fn texts(value: &Value, found: &mut HashSet<String>) {
    match value {
        Value::String(text) => {
            found.insert(text.clone());
        }
        Value::Array(items) => items.iter().for_each(|v| texts(v, found)),
        Value::Object(map) => map.values().for_each(|v| texts(v, found)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BookRecord, SeriesRecord};
    use crate::repositories::surreal_repo::SurrealRepo;
    use std::path::PathBuf;

    const OLD: &str = "0A1B2C3D-0000-4000-8000-000000000001";
    const OLDER: &str = "0A1B2C3D-0000-4000-8000-000000000002";
    const NOW: &str = "0A1B2C3D-0000-4000-8000-000000000003";
    const OWN: &str = "Library/Application Support/app";

    fn folder(phone: &Path, id: &str) -> String {
        let root = phone.to_string_lossy();
        let root = root.strip_prefix("/private").unwrap_or(&root);
        format!("{root}{CONTAINERS}{id}/{OWN}")
    }

    /// The database is opened where the folder is now, as after an update.
    async fn phone() -> (tempfile::TempDir, String, SurrealRepo) {
        let dir = tempfile::tempdir().unwrap();
        let now = folder(dir.path(), NOW);
        fs::create_dir_all(&now).unwrap();
        let repo = SurrealRepo::open(&now).await.unwrap();
        (dir, now, repo)
    }

    async fn add(repo: &SurrealRepo, base: &str, file: &str) -> (String, String) {
        let series = SeriesRecord {
            title: "Saga".into(),
            path: format!("{base}/Library/Saga"),
            ..Default::default()
        };
        let series = repo.create_series(series).await.unwrap().id.unwrap();
        let book = BookRecord {
            title: "Saga 1".into(),
            path: format!("{base}/Library/Saga/{file}"),
            cover_url: Some(format!("{base}/covers/1.jpg")),
            series_id: Some(series.to_string()),
            ..Default::default()
        };
        let book = repo.create_book(book).await.unwrap().id.unwrap();
        (series.to_string(), book.to_string())
    }

    #[test]
    fn only_paths_of_the_app_are_followed() {
        let base = format!("/var/mobile{CONTAINERS}{NOW}/{OWN}");
        let old = format!("/var/mobile{CONTAINERS}{OLD}");
        let there = Some(format!("{base}/covers/1.jpg"));
        assert_eq!(followed(&format!("{old}/{OWN}/covers/1.jpg"), &base), there);
        let private = format!("/private{old}/{OWN}/covers/1.jpg");
        assert_eq!(followed(&private, &base), there);
        for other in [
            format!("{base}/covers/1.jpg"),
            format!("{old}/{OWN}lication/1.jpg"),
            format!("{old}/Documents/1.cbz"),
            "/var/mobile/Containers/Shared/AppGroup/x/1.cbz".to_string(),
            "https://covers.example/1.jpg".to_string(),
            format!("See {old}/{OWN}/covers/1.jpg"),
        ] {
            assert_eq!(followed(&other, &base), None, "{other}");
        }
        assert_eq!(followed(&format!("{old}/{OWN}/1"), "/home/ann/app"), None);
    }

    #[tokio::test]
    async fn books_covers_and_libraries_follow_the_folder() {
        let (dir, now, repo) = phone().await;
        // Two updates happened without anything being corrected.
        let (old, older) = (folder(dir.path(), OLD), folder(dir.path(), OLDER));
        let (_, first) = add(&repo, &older, "1.cbz").await;
        let (series, second) = add(&repo, &old, "2.cbz").await;
        repo.update_reading_progress(&first, 7, None).await.unwrap();
        repo.create_bookmark(&first, &format!("{older}/Library/Saga/1.cbz"), 3)
            .await
            .unwrap();
        repo.create_scan_path("On this device", &format!("{old}/Library"), true)
            .await
            .unwrap();
        repo.create_scan_path("iCloud", "/var/mobile/Library/Mobile Documents/x", true)
            .await
            .unwrap();
        let written = repo.get_book_by_id(&second).await.unwrap().unwrap();

        assert!(follow(repo.db(), &now).await.unwrap() > 0);

        let book = repo.get_book_by_id(&first).await.unwrap().unwrap();
        assert_eq!(book.path, format!("{now}/Library/Saga/1.cbz"));
        assert_eq!(book.cover_url, Some(format!("{now}/covers/1.jpg")));
        assert_eq!(book.last_page, 7);
        let same = repo.get_book_by_id(&second).await.unwrap().unwrap();
        assert_eq!(same.title, written.title);
        assert_eq!(same.updated_at, written.updated_at);
        // Both series records led to the same folder: one is left.
        let all = repo.get_all_series().await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].path, format!("{now}/Library/Saga"));
        assert_eq!(book.series_id, same.series_id);
        assert_eq!(book.series_id, all[0].id.as_ref().map(|i| i.to_string()));
        assert!(!series.is_empty());
        let marks = repo.get_all_bookmarks().await.unwrap();
        assert_eq!(marks[0].path, format!("{now}/Library/Saga/1.cbz"));
        let mut places: Vec<String> = repo
            .get_all_scan_paths()
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.path)
            .collect();
        places.sort();
        let mut wanted = vec![
            "/var/mobile/Library/Mobile Documents/x".to_string(),
            format!("{now}/Library"),
        ];
        wanted.sort();
        assert_eq!(places, wanted);
        assert_eq!(
            fs::read_dir(PathBuf::from(&now).join("backups"))
                .unwrap()
                .count(),
            1
        );

        assert_eq!(follow(repo.db(), &now).await.unwrap(), 0);
        assert_eq!(
            fs::read_dir(PathBuf::from(&now).join("backups"))
                .unwrap()
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn a_book_imported_again_does_not_stay_twice() {
        let (dir, now, repo) = phone().await;
        let old = folder(dir.path(), OLD);
        let (_, read) = add(&repo, &old, "1.cbz").await;
        repo.update_reading_progress(&read, 7, None).await.unwrap();
        add(&repo, &now, "1.cbz").await;
        let library = format!("{now}/Library");
        repo.create_scan_path("Mine", &format!("{old}/Library"), true)
            .await
            .unwrap();
        repo.create_scan_path("On this device", &library, true)
            .await
            .unwrap();

        follow(repo.db(), &now).await.unwrap();

        let books = repo.get_all_books().await.unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].id.as_ref().unwrap().to_string(), read);
        let series = repo.get_all_series().await.unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(
            books[0].series_id,
            series[0].id.as_ref().map(|i| i.to_string())
        );
        let places = repo.get_all_scan_paths().await.unwrap();
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].name, "Mine");
    }

    #[tokio::test]
    async fn a_book_read_in_both_places_loses_nothing() {
        let (dir, now, repo) = phone().await;
        let (_, before) = add(&repo, &folder(dir.path(), OLD), "1.cbz").await;
        let (_, since) = add(&repo, &now, "1.cbz").await;
        repo.update_reading_progress(&before, 7, None)
            .await
            .unwrap();
        repo.create_bookmark(&since, &format!("{now}/Library/Saga/1.cbz"), 2)
            .await
            .unwrap();

        follow(repo.db(), &now).await.unwrap();

        assert_eq!(repo.get_all_books().await.unwrap().len(), 2);
        assert_eq!(repo.get_all_bookmarks().await.unwrap().len(), 1);
    }
}
