//! The words on the pages of the books of this device, and their translation.

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use crate::commands::viewer::page_bytes;
use cosmic_core::services::comic_archive::ComicArchive;
use cosmic_core::services::text_service::Texts;
use cosmic_core::services::translate_service::Translator;
use cosmic_protocol::text::{Coverage, PageText, TextMatch};
use std::path::Path;
use tauri::State;

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn open(state: &State<'_, AppState>) -> Result<Texts, String> {
    let repo = get_repo(state).await?;
    Texts::open(repo.db().clone()).await.map_err(err)
}

#[tauri::command]
pub async fn get_page_text(
    state: State<'_, AppState>,
    book_id: String,
    page: usize,
) -> Result<Option<PageText>, String> {
    open(&state).await?.page(&book_id, page).await.map_err(err)
}

#[tauri::command]
pub async fn save_page_text(
    state: State<'_, AppState>,
    book_id: String,
    page: usize,
    text: PageText,
) -> Result<(), String> {
    open(&state).await?.save(&book_id, page, text).await.map_err(err)
}

#[tauri::command]
pub async fn get_text_coverage(state: State<'_, AppState>) -> Result<Vec<Coverage>, String> {
    open(&state).await?.coverage().await.map_err(err)
}

#[tauri::command]
pub async fn search_text(state: State<'_, AppState>, query: String) -> Result<Vec<TextMatch>, String> {
    open(&state).await?.search(&query, |_| true).await.map_err(err)
}

#[tauri::command]
pub async fn translate_text(
    state: State<'_, AppState>,
    texts: Vec<String>,
    to: String,
) -> Result<Vec<String>, String> {
    let stored = get_repo(&state).await?.get_all_api_credentials().await.map_err(err)?;
    Translator::from_stored(&stored).translate(&texts, &to).await.map_err(err)
}

/// Pages of a comic archive, to read it without opening it in the reader.
#[tauri::command]
pub async fn count_book_pages(path: String) -> Result<usize, String> {
    tokio::task::spawn_blocking(move || {
        ComicArchive::open(Path::new(&path)).and_then(|a| a.page_count()).map_err(err)
    })
    .await
    .map_err(err)?
}

/// The picture of a page, as it is in the file.
#[tauri::command]
pub async fn get_book_page(
    state: State<'_, AppState>,
    path: String,
    page: usize,
) -> Result<tauri::ipc::Response, String> {
    let base_path = state.config.lock().await.base_path.clone();
    page_bytes(&base_path, &path, page).await.map(tauri::ipc::Response::new)
}
