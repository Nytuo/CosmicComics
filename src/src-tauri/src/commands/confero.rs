//! CosmicComics' link to Confero, through Confero's Rust SDK (`confero-sync`, see Confero's docs/sync-api.md).
//!
//! The user creates a connection in Confero (Account, Security, Sync apps) and pastes its token in the settings. The
//! token only opens the Sync API, can be limited to some shelves, and is revoked from Confero at any time. Nothing about
//! the Confero account itself (email, password) is ever asked for or stored.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use confero_sync::{
    shelves, CatalogRef, ConferoSync, Error, Outcome, Permission, Progress, PullOptions,
    PulledItem, PushOptions, Status, SyncItem,
};
use futures_util::TryStreamExt;
use serde_json::{json, Value};
use tauri::State;
use tracing::info;

use crate::commands::state::AppState;
use crate::models::book::BookRecord;
use crate::models::series::SeriesRecord;
use crate::providers::ProviderKind;
use crate::repositories::surreal_repo::SurrealRepo;

const DEFAULT_URL: &str = "https://confero.nytuo.fr";
const PULL_PAGE: u32 = 500;

// ---------------------------------------------------------------------------------------------------------------------
// Connection

async fn repo_of(state: &AppState) -> Result<SurrealRepo, String> {
    let base_path = state.config.lock().await.base_path.clone();
    let global = state.global_vars.lock().await;
    global
        .get_surreal_db(&base_path)
        .await
        .map_err(|e| e.to_string())
}

async fn connect(repo: &SurrealRepo) -> Result<ConferoSync, String> {
    let all = repo
        .get_all_api_credentials()
        .await
        .map_err(|e| e.to_string())?;
    let token = all
        .get("confero_token")
        .map(|t| t.trim().to_string())
        .unwrap_or_default();
    if token.is_empty() {
        return Err("Confero is not set up. In Confero, open Account, Security, Sync apps, connect an app named CosmicComics, and paste its token in Settings → Confero Sync.".to_string());
    }
    let base = all
        .get("confero_url")
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_string());
    ConferoSync::builder(format!("{}/api", base), token)
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(explain)
}

fn explain(error: Error) -> String {
    match &error {
        Error::InvalidToken => "That is not a connection token. It starts with cfo_ext_ and comes from Confero under Account, Security, Sync apps.".to_string(),
        Error::Api(e) if e.status == 401 => "Confero refused the token. It may have been disconnected: create a new connection in Confero and paste its token.".to_string(),
        Error::Api(e) if e.status == 403 => format!("This connection is not allowed to do that ({}). Check its permissions in Confero.", e.message),
        Error::Api(e) if e.status != 0 => format!("Confero answered {}: {}", e.status, e.message),
        _ => error.to_string(),
    }
}

#[tauri::command]
pub async fn confero_test_connection(state: State<'_, AppState>) -> Result<String, String> {
    let repo = repo_of(&state).await?;
    let manifest = connect(&repo).await?.manifest().await.map_err(explain)?;
    if !manifest.can(Permission::LibraryRead) || !manifest.can(Permission::LibraryWrite) {
        return Err("This connection cannot read and write the library. Create a new one with both permissions.".to_string());
    }
    Ok("Connected successfully".to_string())
}

// ---------------------------------------------------------------------------------------------------------------------
// Mapping

/// Where a provider's entries live in Confero: its catalog id and the shelf they belong on. Providers Confero does not
/// know (publisher stores, manual entries) have no catalog entry to match, so those items are not synced.
fn confero_target(provider_name: &str) -> Option<(&'static str, &'static str)> {
    match provider_name.trim() {
        "MangaDex" => Some(("mangadex", shelves::MANGA)),
        "Anilist" => Some(("anilist-manga", shelves::MANGA)),
        "OpenLibrary" => Some(("openlibrary", shelves::BOOKS)),
        "Google Books" => Some(("google-books", shelves::BOOKS)),
        "Metron" => Some(("metron", shelves::COMICS)),
        _ => None,
    }
}

fn provider_name_to_kind(name: &str) -> ProviderKind {
    match name.trim() {
        "MangaDex" => ProviderKind::MangaDex,
        "Anilist" => ProviderKind::Anilist,
        "OpenLibrary" => ProviderKind::OpenLibrary,
        "Google Books" => ProviderKind::GoogleBooks,
        "Metron" => ProviderKind::Metron,
        "Marvel" => ProviderKind::Marvel,
        "Marvel Unlimited" => ProviderKind::MarvelUnlimited,
        "GetComics" => ProviderKind::GetComics,
        "DC Comics Infinite" => ProviderKind::DCInfinite,
        "VIZ Media" => ProviderKind::VIZ,
        _ => ProviderKind::Manual,
    }
}

fn provider_name_of_confero(provider_id: &str) -> &'static str {
    match provider_id {
        "mangadex" => "MangaDex",
        "anilist-manga" => "Anilist",
        "openlibrary" => "OpenLibrary",
        "google-books" => "Google Books",
        "metron" => "Metron",
        _ => "",
    }
}

pub fn status_of(read: bool, reading: bool) -> Status {
    if read {
        Status::Done
    } else if reading {
        Status::Doing
    } else {
        Status::Todo
    }
}

fn http(url: Option<&String>) -> Option<String> {
    url.filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .cloned()
}

fn rating_of(note: Option<i64>) -> Option<f64> {
    note.map(|n| n.clamp(0, 5) as f64)
}

/// Confero rates in half stars, CosmicComics in whole ones.
fn note_of(rating: f64) -> i64 {
    rating.round().clamp(0.0, 5.0) as i64
}

fn parse_time(text: Option<&str>) -> Option<DateTime<Utc>> {
    text.and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|d| d.with_timezone(&Utc))
}

/// Without a date of its own an item counts as the oldest, so it never replaces what was edited in Confero.
fn sent_at(updated_at: Option<&str>) -> Option<DateTime<Utc>> {
    Some(parse_time(updated_at).unwrap_or(DateTime::UNIX_EPOCH))
}

fn local_id(id: &Option<impl ToString>) -> Option<String> {
    id.as_ref()
        .map(|v| v.to_string().trim_matches('"').to_string())
}

/// A book (an issue, a volume) as a Sync API item. `None` when Confero has no catalog entry for it.
fn book_item(id: &str, b: &BookRecord) -> Option<SyncItem> {
    let (provider, shelf) = confero_target(&b.provider_name)?;
    let api_id = b.external_id.trim();
    if api_id.is_empty() || api_id.starts_with("manual_") {
        return None;
    }
    Some(SyncItem {
        catalog: Some(CatalogRef {
            provider_id: provider.to_string(),
            external_id: api_id.to_string(),
        }),
        title: Some(b.title.chars().take(300).collect()),
        status: Some(status_of(b.read, b.reading)),
        rating: rating_of(b.note),
        favorite: Some(b.favorite),
        cover_url: http(b.cover_url.as_ref()),
        progress: (b.page_count > 0 || b.last_page > 0).then(|| Progress {
            current: b.last_page as f64,
            total: (b.page_count > 0).then_some(b.page_count as f64),
            unit: Some("page".to_string()),
        }),
        updated_at: sent_at(b.updated_at.as_deref()),
        ..SyncItem::new(id, shelf)
    })
}

/// A series. Its status follows its books: all read is done, any read or in progress is doing.
fn series_item(id: &str, s: &SeriesRecord, books: &[&BookRecord]) -> Option<SyncItem> {
    let (provider, shelf) = confero_target(&s.provider_name)?;
    let api_id = s.external_id.trim();
    if api_id.is_empty() || api_id.starts_with("manual_") {
        return None;
    }
    let read = books.iter().filter(|b| b.read).count();
    let status = status_of(
        !books.is_empty() && read == books.len(),
        read > 0 || books.iter().any(|b| b.reading),
    );
    let total = s.volumes.or(s.chapters).filter(|t| *t > 0);
    Some(SyncItem {
        catalog: Some(CatalogRef {
            provider_id: provider.to_string(),
            external_id: api_id.to_string(),
        }),
        title: Some(s.title.chars().take(300).collect()),
        status: Some(status),
        rating: rating_of(s.note),
        favorite: Some(s.favorite),
        cover_url: http(s.cover_url.as_ref()),
        progress: (read > 0 || total.is_some()).then(|| Progress {
            current: read as f64,
            total: total.map(|t| t as f64),
            unit: Some(
                if s.volumes.is_some() {
                    "volume"
                } else {
                    "chapter"
                }
                .to_string(),
            ),
        }),
        updated_at: sent_at(s.updated_at.as_deref()),
        ..SyncItem::new(id, shelf)
    })
}

/// The catalog entry of a pulled item that CosmicComics understands: its provider, and the id there.
fn known_ref(item: &PulledItem) -> Option<(&'static str, &str)> {
    item.catalog.iter().find_map(|c| {
        let name = provider_name_of_confero(&c.provider_id);
        (!name.is_empty()).then_some((name, c.external_id.as_str()))
    })
}

/// Whether Confero's version of an item is newer than ours. Ours without a date always gives way.
fn remote_is_newer(remote: Option<DateTime<Utc>>, local: Option<&str>) -> bool {
    match (remote, parse_time(local)) {
        (_, None) => true,
        (Some(remote), Some(local)) => remote > local,
        (None, Some(_)) => false,
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Transport

#[derive(Default, Debug)]
struct PushOutcome {
    /// Local ids Confero took, or already had exactly like this.
    accepted: HashSet<String>,
    kept_from_confero: usize,
    unmatched: usize,
    errors: Vec<String>,
}

async fn push_items(confero: &ConferoSync, items: &[SyncItem]) -> Result<PushOutcome, String> {
    let options = PushOptions {
        match_by_title: Some(false),
        ..Default::default()
    };
    let pushed = confero.push_with(items, options).await.map_err(explain)?;
    let mut outcome = PushOutcome::default();
    for r in pushed.results {
        match r.result {
            Outcome::Created | Outcome::Updated | Outcome::Unchanged => {
                outcome.accepted.insert(r.external_id);
            }
            Outcome::SkippedOlder => outcome.kept_from_confero += 1,
            Outcome::Unmatched => outcome.unmatched += 1,
            _ => outcome.errors.push(format!(
                "{}: {}",
                r.external_id,
                r.message.as_deref().unwrap_or("not accepted")
            )),
        }
    }
    Ok(outcome)
}

/// Everything that changed since `cursor` (none: everything), page by page. `shelf` narrows it; `linked_only` keeps only
/// the items this connection already knows.
async fn pull_items(
    confero: &ConferoSync,
    shelf: Option<&str>,
    linked_only: bool,
    cursor: Option<String>,
) -> Result<(Vec<PulledItem>, Option<String>), String> {
    let options = PullOptions {
        since: cursor.clone(),
        shelf: shelf.map(str::to_string),
        limit: Some(PULL_PAGE),
        linked_only,
    };
    let mut pages = confero.pull_all(options);
    let (mut items, mut next) = (Vec::new(), cursor);
    while let Some(page) = pages.try_next().await.map_err(explain)? {
        items.extend(page.items);
        next = Some(page.next_cursor);
    }
    Ok((items, next))
}

// ---------------------------------------------------------------------------------------------------------------------
// The sync

/// Sends the library to Confero, then brings back what changed there.
///
/// Confero settles conflicts itself: an item you edited in Confero since the last sync is left alone by the push, and the
/// pull then brings that version down.
#[tauri::command]
pub async fn confero_full_sync(state: State<'_, AppState>) -> Result<String, String> {
    let repo = repo_of(&state).await?;
    let confero = connect(&repo).await?;
    // Also tells the client the batch size this server accepts.
    confero.manifest().await.map_err(explain)?;

    let books: Vec<BookRecord> = repo.get_all_books().await.unwrap_or_default();
    let series: Vec<SeriesRecord> = repo.get_all_series().await.unwrap_or_default();

    let mut books_of_series: HashMap<String, Vec<&BookRecord>> = HashMap::new();
    for b in &books {
        if let Some(sid) = b.series_id.as_ref().filter(|s| !s.is_empty()) {
            books_of_series.entry(sid.clone()).or_default().push(b);
        }
    }

    let mut skipped_unmapped = 0usize;
    let mut items: Vec<SyncItem> = Vec::new();
    for b in &books {
        match local_id(&b.id).and_then(|id| book_item(&id, b)) {
            Some(item) => items.push(item),
            None => skipped_unmapped += 1,
        }
    }
    for s in &series {
        let Some(id) = local_id(&s.id) else { continue };
        let children = books_of_series.get(&id).cloned().unwrap_or_default();
        match series_item(&id, s, &children) {
            Some(item) => items.push(item),
            None => skipped_unmapped += 1,
        }
    }
    let pushed = items.len();
    let outcome = push_items(&confero, &items).await?;
    info!(
        pushed,
        accepted = outcome.accepted.len(),
        kept = outcome.kept_from_confero,
        "Confero: push done"
    );

    // ---- pull. Linked items first (what you changed in Confero), then new series from the shelves CosmicComics reads.
    let by_local_book: HashMap<String, &BookRecord> = books
        .iter()
        .filter_map(|b| Some((local_id(&b.id)?, b)))
        .collect();
    let by_local_series: HashMap<String, &SeriesRecord> = series
        .iter()
        .filter_map(|s| Some((local_id(&s.id)?, s)))
        .collect();
    let series_by_api: HashMap<&str, String> = series
        .iter()
        .filter_map(|s| Some((s.external_id.as_str(), local_id(&s.id)?)))
        .collect();

    let saved = repo.get_all_api_credentials().await.unwrap_or_default();
    let cursor_of = |key: &str| saved.get(key).cloned().filter(|c| !c.is_empty());

    let (mut updated_books, mut updated_series, mut inserted_series) = (0usize, 0usize, 0usize);
    let mut errors = outcome.errors.clone();

    let (linked, linked_cursor) =
        pull_items(&confero, None, true, cursor_of("confero_cursor_linked")).await?;
    for item in &linked {
        let Some(ext) = item.external_id.as_deref() else {
            continue;
        };
        // What we just sent is what Confero holds, so there is nothing to bring back.
        if outcome.accepted.contains(ext) {
            continue;
        }
        let remote_at = item.updated_at.map(|d| d.to_rfc3339()).unwrap_or_default();
        let (confero_read, confero_reading) = (
            item.status == Some(Status::Done),
            item.status == Some(Status::Doing),
        );
        if let Some(b) = by_local_book.get(ext) {
            if !remote_is_newer(item.updated_at, b.updated_at.as_deref()) {
                continue;
            }
            let mut fields: HashMap<String, Value> = HashMap::new();
            fields.insert("read".into(), Value::Bool(confero_read));
            fields.insert("reading".into(), Value::Bool(confero_reading));
            fields.insert(
                "unread".into(),
                Value::Bool(!confero_read && !confero_reading),
            );
            fields.insert("favorite".into(), Value::Bool(item.favorite));
            fields.insert("note".into(), json!(note_of(item.rating)));
            fields.insert("updated_at".into(), Value::String(remote_at));
            match repo.update_book_fields(ext, fields).await {
                Ok(()) => updated_books += 1,
                Err(e) => errors.push(format!("{}: {}", item.title, e)),
            }
        } else if let Some(s) = by_local_series.get(ext) {
            if !remote_is_newer(item.updated_at, s.updated_at.as_deref()) {
                continue;
            }
            // A series' status is derived from its books here, so only the user's own marks come back.
            let mut fields: HashMap<String, Value> = HashMap::new();
            fields.insert("favorite".into(), Value::Bool(item.favorite));
            fields.insert("note".into(), json!(note_of(item.rating)));
            fields.insert("updated_at".into(), Value::String(remote_at));
            match repo.update_series_fields(ext, fields).await {
                Ok(()) => updated_series += 1,
                Err(e) => errors.push(format!("{}: {}", item.title, e)),
            }
        }
    }
    // A position is saved only when all it covers was applied, so what failed is fetched again next time.
    if errors.len() == outcome.errors.len() {
        if let Some(c) = &linked_cursor {
            let _ = repo.upsert_api_credential("confero_cursor_linked", c).await;
        }
    }

    for shelf in [shelves::MANGA, shelves::COMICS] {
        let key = format!("confero_cursor_{}", shelf);
        let (found, cursor) = pull_items(&confero, Some(shelf), false, cursor_of(&key)).await?;
        let mut failed = false;
        for item in found {
            // Only what CosmicComics can open: a catalog entry from one of its providers, not already in the library.
            let Some((provider_name, api_id)) = known_ref(&item) else {
                continue;
            };
            if series_by_api.contains_key(api_id)
                || item.external_id.as_deref().is_some_and(|e| {
                    by_local_series.contains_key(e) || by_local_book.contains_key(e)
                })
            {
                continue;
            }
            let kind = provider_name_to_kind(provider_name);
            let new_series = SeriesRecord {
                external_id: api_id.to_string(),
                provider_id: kind.id(),
                provider_name: kind.name().to_string(),
                title: item.title.clone(),
                cover_url: http(item.cover_url.as_ref()),
                note: (item.rating > 0.0).then(|| note_of(item.rating)),
                favorite: item.favorite,
                updated_at: item.updated_at.map(|d| d.to_rfc3339()),
                ..Default::default()
            };
            match repo.upsert_series(new_series).await {
                Ok(_) => inserted_series += 1,
                Err(e) => {
                    failed = true;
                    errors.push(format!("{}: {}", item.title, e));
                }
            }
        }
        if let Some(c) = cursor.filter(|_| !failed) {
            let _ = repo.upsert_api_credential(&key, &c).await;
        }
    }

    Ok(json!({
        "pushed": pushed,
        "kept_from_confero": outcome.kept_from_confero,
        "unmatched": outcome.unmatched,
        "skipped_unmapped": skipped_unmapped,
        "updated_books": updated_books,
        "updated_series": updated_series,
        "inserted_series": inserted_series,
        "errors": errors,
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(provider: &str, api: &str, read: bool, reading: bool) -> BookRecord {
        BookRecord {
            external_id: api.into(),
            provider_name: provider.into(),
            title: "Issue 1".into(),
            read,
            reading,
            note: Some(9),
            page_count: 24,
            last_page: 12,
            updated_at: Some("2026-01-01T00:00:00Z".into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_book_from_a_known_provider_becomes_an_item() {
        let item = book_item("book:1", &book("Metron", "555", false, true)).unwrap();
        let catalog = item.catalog.clone().unwrap();
        assert_eq!(
            (
                item.shelf.as_str(),
                catalog.provider_id.as_str(),
                catalog.external_id.as_str(),
                item.status.clone()
            ),
            ("comics", "metron", "555", Some(Status::Doing))
        );
        assert_eq!(item.rating, Some(5.0));
        let sent = serde_json::to_value(&item).unwrap();
        assert_eq!(sent["progress"]["unit"], "page");
        assert_eq!(sent["progress"]["total"], 24.0);
    }

    #[test]
    fn manual_and_unknown_books_are_left_out() {
        assert!(book_item("1", &book("Metron", "manual_ab12", false, false)).is_none());
        assert!(book_item("1", &book("Marvel Unlimited", "77", false, false)).is_none());
        assert!(book_item("1", &book("Metron", " ", false, false)).is_none());
    }

    #[test]
    fn a_series_status_follows_its_books() {
        let s = SeriesRecord {
            external_id: "md-1".into(),
            provider_name: "MangaDex".into(),
            title: "Berserk".into(),
            volumes: Some(41),
            ..Default::default()
        };
        let (a, b) = (
            book("MangaDex", "1", true, false),
            book("MangaDex", "2", false, false),
        );
        assert_eq!(
            series_item("s", &s, &[&a, &b]).unwrap().status,
            Some(Status::Doing)
        );
        assert_eq!(
            series_item("s", &s, &[&a, &a]).unwrap().status,
            Some(Status::Done)
        );
        assert_eq!(
            series_item("s", &s, &[&b]).unwrap().status,
            Some(Status::Todo)
        );
        assert_eq!(
            series_item("s", &s, &[]).unwrap().status,
            Some(Status::Todo)
        );
        assert_eq!(series_item("s", &s, &[&a]).unwrap().shelf, "manga");
    }

    #[test]
    fn newer_wins_by_clock_time_not_by_text() {
        let at = |t: &str| parse_time(Some(t));
        assert!(remote_is_newer(
            at("2026-01-02T00:00:00+00:00"),
            Some("2026-01-01T23:00:00Z")
        ));
        assert!(!remote_is_newer(
            at("2026-01-01T00:00:00Z"),
            Some("2026-01-01T00:00:00+00:00")
        ));
        assert!(remote_is_newer(at("2026-01-01T00:00:00Z"), None));
    }

    #[test]
    fn a_half_star_from_confero_is_read_and_rounded() {
        let item: PulledItem = serde_json::from_value(json!({
            "id": "abc", "external_id": "book:1", "shelf": "manga", "title": "Berserk", "status": "done", "rating": 3.5, "favorite": true,
            "catalog": [{ "provider_id": "mangadex", "external_id": "md-1" }, { "provider_id": "other", "external_id": "x" }],
            "updated_at": "2026-01-02T00:00:00+00:00", "playtime_hours": null
        }))
        .unwrap();
        assert_eq!(known_ref(&item), Some(("MangaDex", "md-1")));
        assert_eq!(note_of(item.rating), 4);
    }

    /// Against a real Confero: `CONFERO_URL=http://127.0.0.1:8090 CONFERO_TEST_TOKEN=cfo_ext_... cargo test live -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn live_round_trip() {
        let base = std::env::var("CONFERO_URL").unwrap();
        let confero = ConferoSync::new(
            format!("{}/api", base),
            std::env::var("CONFERO_TEST_TOKEN").unwrap(),
        )
        .unwrap();
        let mut b = book("OpenLibrary", "OL45804W", false, true);
        b.title = "Fantastic Mr Fox".into();
        b.updated_at = Some(Utc::now().to_rfc3339());
        let item = book_item("book:1", &b).unwrap();
        let outcome = push_items(&confero, std::slice::from_ref(&item))
            .await
            .expect("push");
        assert!(outcome.accepted.contains("book:1"), "{:?}", outcome);
        let again = push_items(&confero, &[item]).await.expect("push again");
        assert!(again.accepted.contains("book:1"), "{:?}", again);
        let (linked, cursor) = pull_items(&confero, None, true, None).await.expect("pull");
        assert!(
            linked
                .iter()
                .any(|i| i.external_id.as_deref() == Some("book:1")
                    && i.status == Some(Status::Doing)),
            "{:?}",
            linked
        );
        assert!(cursor.is_some());
        let (none, _) = pull_items(&confero, None, true, cursor)
            .await
            .expect("pull since");
        assert!(none.is_empty(), "{:?}", none);
    }
}
