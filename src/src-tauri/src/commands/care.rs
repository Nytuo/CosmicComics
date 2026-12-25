//! Looking after the library of this device: backups and duplicates.

use crate::commands::database::get_repo;
use crate::commands::state::AppState;
use crate::repositories::surreal_repo::SurrealRepo;
use cosmic_core::services::backup_service::Backups;
use cosmic_core::services::duplicate_service::{remove_pages, Discard};
use cosmic_protocol::backup::{Backup, MovedFolder};
use cosmic_protocol::duplicate::{Cleaned, Duplicates};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tauri::State;

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

async fn data_dir(state: &State<'_, AppState>) -> PathBuf {
    PathBuf::from(&state.config.lock().await.base_path)
}

async fn backups(state: &State<'_, AppState>) -> Result<Backups, String> {
    let repo = get_repo(state).await?;
    Ok(Backups::of_app(repo.db().clone(), &data_dir(state).await))
}

#[tauri::command]
pub async fn list_backups(state: State<'_, AppState>) -> Result<Vec<Backup>, String> {
    Ok(backups(&state).await?.list())
}

#[tauri::command]
pub async fn create_backup(state: State<'_, AppState>) -> Result<Backup, String> {
    backups(&state).await?.create().await.map_err(err)
}

#[tauri::command]
pub async fn restore_backup(
    state: State<'_, AppState>,
    name: String,
    replace: bool,
    moved: Vec<MovedFolder>,
) -> Result<Backup, String> {
    let backups = backups(&state).await?;
    backups.restore(&name, replace, &moved).await.map_err(err)
}

#[tauri::command]
pub async fn delete_backup(state: State<'_, AppState>, name: String) -> Result<(), String> {
    backups(&state).await?.delete(&name).map_err(err)
}

/// Copies a backup where the user wants it. Answers false when they gave up.
#[tauri::command]
pub async fn save_backup_as(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    use tauri_plugin_fs::{FsExt, OpenOptions};
    let bytes = std::fs::read(backups(&state).await?.file(&name).map_err(err)?).map_err(err)?;
    let (send, chosen) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(&name)
        .save_file(move |path| {
            let _ = send.send(path);
        });
    let Some(target) = chosen.await.map_err(err)? else {
        return Ok(false);
    };
    // Phones give an address rather than a path.
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    let mut file = app.fs().open(target, options).map_err(err)?;
    std::io::Write::write_all(&mut file, &bytes).map_err(err)?;
    Ok(true)
}

/// Takes in the backup sent as the body of the call.
#[tauri::command]
pub async fn import_backup(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<Backup, String> {
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => bytes.clone(),
        // Where raw bodies are not supported, bytes come as numbers.
        tauri::ipc::InvokeBody::Json(value) => {
            serde_json::from_value(value.clone()).map_err(err)?
        }
    };
    backups(&state).await?.import(&bytes).map_err(err)
}

/// The trash of the system, or one of our own on phones.
fn trash(data_dir: PathBuf) -> Box<Discard> {
    #[cfg(desktop)]
    {
        let _ = data_dir;
        Box::new(|file| Ok(trash::delete(file)?))
    }
    #[cfg(not(desktop))]
    cosmic_core::services::duplicate_service::trash_folder(data_dir.join("trash"))
}

#[tauri::command]
pub async fn find_duplicates(state: State<'_, AppState>) -> Result<(), String> {
    let books = get_repo(&state).await?.get_all_books().await.map_err(err)?;
    state.duplicates.start(books);
    Ok(())
}

#[tauri::command]
pub async fn get_duplicates(state: State<'_, AppState>) -> Result<Duplicates, String> {
    Ok(state.duplicates.status())
}

#[tauri::command]
pub async fn remove_duplicates(
    state: State<'_, AppState>,
    keep: String,
    remove: Vec<String>,
) -> Result<Cleaned, String> {
    state.duplicates.check(&keep, &remove).map_err(err)?;
    let repo = get_repo(&state).await?;
    let mut cleaned = Cleaned::default();
    for id in remove {
        let Some(book) = repo.get_book_by_id(&id).await.map_err(err)? else {
            continue;
        };
        let (path, discard) = (book.path.clone(), trash(data_dir(&state).await));
        let moved = tokio::task::spawn_blocking(move || discard(Path::new(&path)));
        if let Err(e) = moved.await.map_err(err)? {
            cleaned.errors.push(format!("{}: {e:#}", book.title));
            continue;
        }
        merge(&repo, &id, &keep).await?;
        repo.delete_book(&id).await.map_err(err)?;
        state.duplicates.forget_book(&id);
        cleaned.changed += 1;
    }
    Ok(cleaned)
}

/// The copy that stays takes over what was done with the one that goes, unless
/// it has a history of its own.
async fn merge(repo: &SurrealRepo, from: &str, into: &str) -> Result<(), String> {
    let gone = repo.get_book_by_id(from).await.map_err(err)?;
    let kept = repo.get_book_by_id(into).await.map_err(err)?;
    let (Some(gone), Some(kept)) = (gone, kept) else {
        return Ok(());
    };
    let mut fields: HashMap<String, Value> = HashMap::new();
    if !kept.read && !kept.reading && (gone.read || gone.reading) {
        fields.insert("read".into(), json!(gone.read));
        fields.insert("reading".into(), json!(gone.reading));
        fields.insert("unread".into(), json!(false));
        fields.insert("last_page".into(), json!(gone.last_page));
    }
    if gone.favorite && !kept.favorite {
        fields.insert("favorite".into(), json!(true));
    }
    if kept.note.is_none() && gone.note.is_some() {
        fields.insert("note".into(), json!(gone.note));
    }
    if !fields.is_empty() {
        repo.update_book_fields(into, fields).await.map_err(err)?;
    }
    for bookmark in repo.get_bookmarks_by_book(from).await.map_err(err)? {
        repo.create_bookmark(into, &kept.path, bookmark.page)
            .await
            .map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn remove_repeated_pages(
    state: State<'_, AppState>,
    keys: Vec<String>,
) -> Result<Cleaned, String> {
    let keys: HashSet<String> = keys.into_iter().collect();
    let repo = get_repo(&state).await?;
    let mut cleaned = Cleaned::default();
    for id in state.duplicates.books_with(&keys) {
        let Some(book) = repo.get_book_by_id(&id).await.map_err(err)? else {
            continue;
        };
        let (path, gone) = (book.path.clone(), keys.clone());
        let discard = trash(data_dir(&state).await);
        let removed =
            tokio::task::spawn_blocking(move || remove_pages(Path::new(&path), &gone, &*discard));
        match removed.await.map_err(err)? {
            Ok((removed, left)) => {
                repo.renumber_pages(&id, &removed, left)
                    .await
                    .map_err(err)?;
                state.duplicates.pages_removed(&id, &keys, &removed);
                cleaned.changed += 1;
            }
            Err(e) => cleaned.errors.push(format!("{}: {e:#}", book.title)),
        }
    }
    Ok(cleaned)
}
