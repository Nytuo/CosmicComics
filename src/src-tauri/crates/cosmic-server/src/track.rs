//! Tells AniList what the readers of this server have finished.

use crate::state::{AppState, Shared};
use cosmic_core::models::SeriesRecord;
use cosmic_core::services::tracker_service::{TrackedBook, Waiting};
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// Reading statuses often change several at a time.
const QUIET: Duration = Duration::from_secs(5);
/// When to try again what could not be sent.
const RETRY: Duration = Duration::from_secs(15 * 60);

pub async fn keep_telling(state: Shared) {
    loop {
        if let Err(e) = send(&state).await {
            tracing::warn!("Reading progress could not be sent: {e:#}");
        }
        let _ = timeout(RETRY, state.trackers.bell.notified()).await;
        sleep(QUIET).await;
    }
}

pub async fn send(state: &AppState) -> anyhow::Result<()> {
    let load = |waiting| load(state, waiting);
    state.trackers.send_all(load).await
}

async fn load(state: &AppState, waiting: Waiting) -> Option<(SeriesRecord, Vec<TrackedBook>)> {
    let user = state.accounts.get(&waiting.reader).await.ok()?;
    let books = state.catalog.books(&user).await.ok()?;
    let id = if waiting.item.starts_with("series:") {
        waiting.item.clone()
    } else {
        let book = books.iter().find(|b| b.id == waiting.item)?;
        book.series_id.clone()?
    };
    let series = state.catalog.stored_series(&user, &id).await.ok()?;
    let books = books
        .into_iter()
        .filter(|b| b.series_id.as_ref() == Some(&id))
        .map(|b| TrackedBook {
            name: b.path.rsplit('/').next().unwrap_or_default().to_string(),
            number: b.issue_number,
            pages: b.page_count,
            read: b.read,
        })
        .collect();
    Some((series, books))
}
