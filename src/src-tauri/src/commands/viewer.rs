use crate::commands::state::AppState;
use crate::services::archive_service::unzip_and_process;
use crate::utils::{
    get_list_of_images, replace_html_address_path, VALID_BOOK_EXTENSION, VALID_IMAGE_EXTENSION,
};
use crate::services::panel_detection_service;
use cosmic_core::services::panel_service::{self, Panel, PanelStore};
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{Emitter, State};
use tracing::{error, info, warn};

async fn get_repo(
    state: &State<'_, AppState>,
) -> Result<crate::repositories::surreal_repo::SurrealRepo, String> {
    let t = std::time::Instant::now();
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);
    info!("[get_repo] config lock+clone in {:.2?}", t.elapsed());

    let t2 = std::time::Instant::now();
    let global = state.global_vars.lock().await;
    info!("[get_repo] global_vars lock in {:.2?}", t2.elapsed());

    let t3 = std::time::Instant::now();
    let result = global
        .get_surreal_db(&base_path)
        .await
        .map_err(|e| format!("Error getting SurrealDB: {}", e));
    info!("[get_repo] get_surreal_db in {:.2?}", t3.elapsed());
    result
}

#[tauri::command]
pub async fn update_reading_progress(
    state: State<'_, AppState>,
    book_id: String,
    page_number: i64,
    page_count: Option<i64>,
    panel: Option<i64>,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    if let Some(count) = page_count {
        // Only the progress bars need it: the place read is saved without it.
        if let Err(e) = repo.set_page_count(&book_id, count).await {
            error!("Cannot save the number of pages: {}", e);
        }
    }
    repo.update_reading_progress(&book_id, page_number, panel)
        .await
        .map_err(|e| {
            error!("Error updating reading progress: {}", e);
            format!("Error updating reading progress: {}", e)
        })?;
    super::sync::changed();
    Ok(())
}

#[tauri::command]
pub async fn unzip_book(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    path: String,
) -> Result<String, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let current_path = replace_html_address_path(&path);

    let output_dir = format!("{}/current_book", base_path);
    let ext_owned = std::path::Path::new(&current_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let ext = ext_owned.as_str();

    if !VALID_BOOK_EXTENSION.contains(&ext) {
        return Err("This extension is not (yet) supported".to_string());
    }

    let state_globals = crate::commands::state::AppGlobalVariables::new();

    let _ = app.emit(
        "unzip-progress",
        serde_json::json!({
            "status": "starting",
            "percentage": "0",
            "current_file": current_path,
        }),
    );

    unzip_and_process(
        &current_path,
        &output_dir,
        ext,
        &std::sync::Arc::new(tokio::sync::Mutex::new(state_globals)),
    )
    .await
    .map_err(|e| {
        error!("Error unzipping file: {}", e);
        format!("Failed to unzip file: {}", e)
    })?;

    let _ = app.emit(
        "unzip-progress",
        serde_json::json!({
            "status": "finish",
            "percentage": "100",
            "current_file": "",
        }),
    );

    info!("Unzipped {} to {}", current_path, output_dir);
    Ok(output_dir)
}

#[tauri::command]
pub async fn list_extracted_images(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let current_book_path = format!("{}/current_book", base_path);
    let mut images = get_list_of_images(current_book_path.as_ref(), VALID_IMAGE_EXTENSION);
    images.sort();
    Ok(images)
}

#[tauri::command]
pub async fn list_images_in_directory(path: String) -> Result<Vec<String>, String> {
    let sanitized = replace_html_address_path(&path);
    let mut images = get_list_of_images(sanitized.as_ref(), VALID_IMAGE_EXTENSION);
    images.sort_by(|a, b| crate::services::comic_archive::natural_cmp(a, b));
    Ok(images)
}

#[tauri::command]
pub async fn is_directory(path: String) -> Result<bool, String> {
    Ok(tokio::fs::metadata(&path)
        .await
        .map(|m| m.is_dir())
        .unwrap_or(false))
}

#[tauri::command]
pub async fn path_exists(path: String) -> Result<bool, String> {
    let sanitized = replace_html_address_path(&path);
    Ok(tokio::fs::metadata(&sanitized).await.is_ok())
}

#[tauri::command]
pub async fn read_text_file(path: String) -> Result<String, String> {
    let sanitized = replace_html_address_path(&path);
    tokio::fs::read_to_string(&sanitized)
        .await
        .map(|s| s.trim_end().to_string())
        .map_err(|e| format!("Failed to read file: {}", e))
}

/// Page `page` of a book: from the copy opened in the reader when it is that
/// book's, from its file otherwise.
pub(crate) async fn page_bytes(base_path: &str, book: &str, page: usize) -> Result<Vec<u8>, String> {
    let folder = PathBuf::from(book);
    if folder.is_dir() {
        let mut images = get_list_of_images(&folder, VALID_IMAGE_EXTENSION);
        images.sort_by(|a, b| crate::services::comic_archive::natural_cmp(a, b));
        let image = images.get(page).ok_or("No such page")?;
        return tokio::fs::read(folder.join(image)).await.map_err(|e| e.to_string());
    }
    let open = PathBuf::from(base_path).join("current_book");
    let opened = tokio::fs::read_to_string(open.join("path.txt")).await;
    if opened.is_ok_and(|path| path.trim_end() == book) {
        let mut images = get_list_of_images(&open, VALID_IMAGE_EXTENSION);
        images.sort();
        if let Some(image) = images.get(page) {
            return tokio::fs::read(open.join(image)).await.map_err(|e| e.to_string());
        }
    }
    crate::services::archive_service::get_page_from_path(book, page as i64)
        .await
        .map_err(|e| e.to_string())
}

/// Where the panels of a page are. Found once, then kept.
pub(crate) async fn panels_of(base_path: &str, book: &str, page: usize) -> Result<Vec<Panel>, String> {
    static STORE: OnceLock<PanelStore> = OnceLock::new();
    let store = STORE.get_or_init(|| PanelStore::new(PathBuf::from(base_path).join("panels")));
    let model = panel_detection_service::ready();
    let mut key = panel_service::version(book.as_ref()).map_err(|e| e.to_string())?;
    if model {
        key.push_str("-ai");
    }
    if let Some(known) = store.get(&key, page) {
        return Ok(known);
    }
    let bytes = page_bytes(base_path, book, page).await?;
    let found = tokio::task::spawn_blocking(move || {
        if model {
            match panel_detection_service::detect_panels(&bytes) {
                Ok(found) => return found,
                Err(e) => warn!("The panel model failed: {e}"),
            }
        }
        // Pages no one can decode are read whole.
        panel_service::detect(&bytes).unwrap_or_default()
    })
    .await
    .map_err(|e| e.to_string())?;
    store.put(&key, page, found.clone()).map_err(|e| e.to_string())?;
    Ok(found)
}

#[tauri::command]
pub async fn get_panels(
    state: State<'_, AppState>,
    path: String,
    page: usize,
    rtl: bool,
) -> Result<Vec<Panel>, String> {
    let base_path = state.config.lock().await.base_path.clone();
    let found = panels_of(&base_path, &replace_html_address_path(&path), page).await?;
    Ok(panel_service::in_order(&found, rtl))
}

#[tauri::command]
pub async fn begin_book_pages(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let base_path = state.config.lock().await.base_path.clone();
    let output_dir = PathBuf::from(&base_path).join("current_book");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&output_dir).map_err(|e| e.to_string())?;
    std::fs::write(
        output_dir.join("path.txt"),
        format!("{}\n", replace_html_address_path(&path)),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_book_page(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Expected the page image as the raw request body".into());
    };
    let index: usize = request
        .headers()
        .get("x-page-index")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or("Missing page index")?;
    if index >= 100_000 || bytes.is_empty() {
        return Err("Invalid page".into());
    }
    let base_path = state.config.lock().await.base_path.clone();
    let dir = PathBuf::from(base_path).join("current_book");
    tokio::fs::write(
        dir.join(crate::services::comic_archive::extracted_page_name(index)),
        bytes,
    )
    .await
    .map_err(|e| e.to_string())
}
