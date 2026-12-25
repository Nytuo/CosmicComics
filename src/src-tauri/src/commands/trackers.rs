//! The services that follow what is read on this device.

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use cosmic_core::models::{BookRecord, SeriesRecord};
use cosmic_core::repositories::surreal_repo::SurrealRepo;
use cosmic_core::services::tracker_service::{TrackedBook, Trackers, Waiting};
use cosmic_protocol::tracker::{TrackerAccount, TrackerLink, TrackerMatch, TrackerService};
use tauri::State;
use tracing::warn;

/// The app has a single reader.
const READER: &str = "";

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn open(repo: &SurrealRepo) -> Result<Trackers, String> {
    Trackers::open(repo.db().clone()).await.map_err(err)
}

fn tracked(book: BookRecord) -> TrackedBook {
    let name = book.path.rsplit(['/', '\\']).next().unwrap_or_default();
    TrackedBook {
        name: name.to_string(),
        number: book.issue_number.unwrap_or_default(),
        pages: book.page_count,
        read: book.read,
    }
}

async fn load(repo: &SurrealRepo, waiting: Waiting) -> Option<(SeriesRecord, Vec<TrackedBook>)> {
    let id = if waiting.item.starts_with("series:") {
        waiting.item.clone()
    } else {
        repo.get_book_by_id(&waiting.item).await.ok()??.series_id?
    };
    let series = repo.get_series_by_id(&id).await.ok()??;
    let books = repo.get_books_by_series(&id).await.ok()?;
    Some((series, books.into_iter().map(tracked).collect()))
}

/// Sends what waits, without keeping the reader waiting.
fn send(repo: SurrealRepo) {
    static SENDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    tauri::async_runtime::spawn(async move {
        // The next book read sends what this one leaves.
        let Ok(_one) = SENDING.try_lock() else { return };
        let sent = async {
            let trackers = open(&repo).await?;
            let load = |waiting| load(&repo, waiting);
            trackers.send_all(load).await.map_err(err)
        };
        if let Err(e) = sent.await {
            warn!("[tracker] {e}");
        }
    });
}

/// To call when a book, or a series, was just read.
pub async fn finished(repo: &SurrealRepo, item: &str) {
    let noted = async { open(repo).await?.finished(READER, item).await.map_err(err) };
    match noted.await {
        Ok(()) => send(repo.clone()),
        Err(e) => warn!("[tracker] {e}"),
    }
}

#[tauri::command]
pub async fn tracker_status(state: State<'_, AppState>) -> Result<Vec<TrackerAccount>, String> {
    let repo = get_repo(&state).await?;
    let status = open(&repo).await?.status(READER).await.map_err(err)?;
    if !status.is_empty() {
        send(repo);
    }
    Ok(status)
}

#[tauri::command]
pub async fn tracker_begin(
    state: State<'_, AppState>,
    service: TrackerService,
    client: String,
) -> Result<String, String> {
    let trackers = open(&get_repo(&state).await?).await?;
    trackers.begin(READER, service, &client).await.map_err(err)
}

#[tauri::command]
pub async fn tracker_connect(
    state: State<'_, AppState>,
    service: TrackerService,
    name: String,
    secret: String,
) -> Result<TrackerAccount, String> {
    let trackers = open(&get_repo(&state).await?).await?;
    let connected = trackers.connect(READER, service, &name, &secret);
    connected.await.map_err(err)
}

#[tauri::command]
pub async fn tracker_disconnect(
    state: State<'_, AppState>,
    service: TrackerService,
) -> Result<(), String> {
    let trackers = open(&get_repo(&state).await?).await?;
    trackers.disconnect(READER, service).await.map_err(err)
}

async fn series_of(repo: &SurrealRepo, id: &str) -> Result<SeriesRecord, String> {
    let series = repo.get_series_by_id(id).await.map_err(err)?;
    series.ok_or_else(|| "Series not found".to_string())
}

#[tauri::command]
pub async fn tracker_links(
    state: State<'_, AppState>,
    series_id: String,
) -> Result<Vec<TrackerLink>, String> {
    let repo = get_repo(&state).await?;
    let series = series_of(&repo, &series_id).await?;
    let trackers = open(&repo).await?;
    trackers.linked(READER, &series).await.map_err(err)
}

#[tauri::command]
pub async fn tracker_search(
    state: State<'_, AppState>,
    service: TrackerService,
    query: String,
) -> Result<Vec<TrackerMatch>, String> {
    let trackers = open(&get_repo(&state).await?).await?;
    trackers.search(READER, service, &query).await.map_err(err)
}

/// Chooses what a series is on a service, then sends what was read of it.
#[tauri::command]
pub async fn tracker_link(
    state: State<'_, AppState>,
    series_id: String,
    service: TrackerService,
    found: Option<TrackerMatch>,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    let trackers = open(&repo).await?;
    let linked = trackers.link(READER, &series_id, service, found.as_ref());
    linked.await.map_err(err)?;
    finished(&repo, &series_id).await;
    Ok(())
}

/// Sends everything read so far. Returns how many series that is.
#[tauri::command]
pub async fn tracker_send_everything(state: State<'_, AppState>) -> Result<usize, String> {
    let repo = get_repo(&state).await?;
    let trackers = open(&repo).await?;
    let books = repo.get_all_books().await.map_err(err)?;
    let mut series: Vec<String> = books
        .into_iter()
        .filter(|b| b.read)
        .filter_map(|b| b.series_id)
        .collect();
    series.sort();
    series.dedup();
    for id in &series {
        trackers.finished(READER, id).await.map_err(err)?;
    }
    send(repo);
    Ok(series.len())
}
