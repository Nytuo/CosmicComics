//! Highlights and notes in the books of this device, and in the files opened
//! without being in a library.

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use cosmic_core::services::annotation_service::Annotations;
use cosmic_protocol::annotation::Annotation;
use tauri::State;

/// The app has a single reader.
const READER: &str = "";

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn open(state: &State<'_, AppState>) -> Result<Annotations, String> {
    let repo = get_repo(state).await?;
    Annotations::open(repo.db().clone()).await.map_err(err)
}

#[tauri::command]
pub async fn get_annotations(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<Vec<Annotation>, String> {
    let store = open(&state).await?;
    store.all(READER, book_id.as_deref()).await.map_err(err)
}

#[tauri::command]
pub async fn save_annotation(
    state: State<'_, AppState>,
    annotation: Annotation,
) -> Result<Annotation, String> {
    open(&state).await?.save(READER, annotation).await.map_err(err)
}

#[tauri::command]
pub async fn delete_annotation(
    state: State<'_, AppState>,
    annotation_id: String,
) -> Result<(), String> {
    open(&state).await?.delete(READER, &annotation_id).await.map_err(err)
}
