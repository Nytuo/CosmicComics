//! Collections, reading lists and saved filters of the app's own library.

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use cosmic_core::repositories::surreal_repo::SurrealRepo;
use cosmic_core::services::list_service::{read_cbl, write_cbl, Lists, Shelf};
use cosmic_protocol::list::{BookList, ListDraft};
use tauri::State;

/// The app has a single reader.
const READER: &str = "";

fn err(e: impl ToString) -> String {
    e.to_string()
}

async fn open(repo: &SurrealRepo) -> Result<Lists, String> {
    Lists::open(repo.db().clone()).await.map_err(err)
}

async fn shelf(repo: &SurrealRepo) -> Result<Shelf, String> {
    let books = repo.get_all_books().await.map_err(err)?;
    let series = repo.get_all_series().await.map_err(err)?;
    Ok(Shelf::new(&books, &series))
}

#[tauri::command]
pub async fn get_lists(state: State<'_, AppState>) -> Result<Vec<BookList>, String> {
    let repo = get_repo(&state).await?;
    let mut lists = open(&repo).await?.all(READER, false).await.map_err(err)?;
    if lists.iter().flat_map(|l| &l.entries).any(|e| e.item.is_none()) {
        let shelf = shelf(&repo).await?;
        lists.iter_mut().for_each(|l| shelf.complete(&mut l.entries));
    }
    Ok(lists)
}

#[tauri::command]
pub async fn save_list(state: State<'_, AppState>, list: ListDraft) -> Result<BookList, String> {
    let repo = get_repo(&state).await?;
    open(&repo).await?.save(READER, false, list).await.map_err(err)
}

#[tauri::command]
pub async fn delete_list(state: State<'_, AppState>, list_id: String) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    open(&repo).await?.delete(READER, false, &list_id).await.map_err(err)
}

#[tauri::command]
pub async fn import_cbl(state: State<'_, AppState>, content: String) -> Result<BookList, String> {
    let repo = get_repo(&state).await?;
    let draft = read_cbl(&content).map_err(err)?;
    let mut list = open(&repo).await?.save(READER, false, draft).await.map_err(err)?;
    shelf(&repo).await?.complete(&mut list.entries);
    Ok(list)
}

#[tauri::command]
pub async fn export_cbl(state: State<'_, AppState>, list_id: String) -> Result<String, String> {
    let repo = get_repo(&state).await?;
    let lists = open(&repo).await?.all(READER, false).await.map_err(err)?;
    let list = lists.into_iter().find(|l| l.id == list_id);
    let list = list.ok_or("This list does not exist")?;
    Ok(write_cbl(&list.name, &list.entries))
}

/// Lets the user choose where a reading list goes. The dialog decides on the
/// path, so that the screens cannot write anywhere else.
#[tauri::command]
pub async fn save_cbl_file(app: tauri::AppHandle, name: String, content: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' })
        .collect();
    let (send, chosen) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("ComicRack reading list", &["cbl"])
        .set_file_name(format!("{safe}.cbl"))
        .save_file(move |path| {
            let _ = send.send(path);
        });
    let Some(path) = chosen.await.map_err(err)? else {
        return Ok(false);
    };
    let path = path.into_path().map_err(err)?;
    std::fs::write(path, content).map_err(err)?;
    Ok(true)
}
