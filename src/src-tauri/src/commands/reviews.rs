//! Reviews of the books and series of this device.

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use cosmic_core::services::review_service::Reviews;
use cosmic_protocol::review::Review;
use tauri::State;

/// The app has a single reader.
const READER: &str = "";

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn open(state: &State<'_, AppState>) -> Result<Reviews, String> {
    let repo = get_repo(state).await?;
    Reviews::open(repo.db().clone()).await.map_err(err)
}

#[tauri::command]
pub async fn get_reviews(
    state: State<'_, AppState>,
    item: Option<String>,
) -> Result<Vec<Review>, String> {
    let store = open(&state).await?;
    store.all(READER, item.as_deref()).await.map_err(err)
}

#[tauri::command]
pub async fn save_review(state: State<'_, AppState>, review: Review) -> Result<Review, String> {
    open(&state).await?.save(READER, review).await.map_err(err)
}
