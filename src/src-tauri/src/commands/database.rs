// Database-related Tauri commands — now using SurrealDB
use crate::commands::state::AppState;
use crate::models::{build_field_schema, DisplayBook, DisplaySeries, FieldSchema, SeriesRecord};
use crate::providers::ProviderKind;
use crate::repositories::surreal_repo::SurrealRepo;
use crate::services::{metadata_service, scan_service};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::State;
use tokio::sync::Mutex;
use tracing::{debug, error, info};

pub(crate) async fn get_repo(state: &State<'_, AppState>) -> Result<SurrealRepo, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);
    debug!("[get_repo] base_path={}", base_path);

    let global = state.global_vars.lock().await;
    let result = global.get_surreal_db(&base_path).await.map_err(|e| {
        error!("[get_repo] Error getting SurrealDB: {}", e);
        format!("Error getting SurrealDB: {}", e)
    });
    debug!("[get_repo] get_surreal_db result ok={}", result.is_ok());
    result
}

/// Get all books as display-ready objects.
#[tauri::command]
pub async fn get_all_books(state: State<'_, AppState>) -> Result<Vec<DisplayBook>, String> {
    let repo = get_repo(&state).await?;
    repo.get_all_display_books().await.map_err(|e| {
        error!("Error getting all books: {}", e);
        format!("Error getting all books: {}", e)
    })
}

/// Get a single book by its SurrealDB ID.
#[tauri::command]
pub async fn get_book_by_id(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<DisplayBook, String> {
    let repo = get_repo(&state).await?;
    let book = repo
        .get_book_by_id(&book_id)
        .await
        .map_err(|e| format!("Error getting book: {}", e))?
        .ok_or_else(|| "Book not found".to_string())?;
    Ok(DisplayBook::from(book))
}

/// Search books by title.
#[tauri::command]
pub async fn search_books(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<DisplayBook>, String> {
    let repo = get_repo(&state).await?;
    let books = repo.search_books(&query).await.map_err(|e| {
        error!("Error searching books: {}", e);
        format!("Error searching books: {}", e)
    })?;
    Ok(books.into_iter().map(DisplayBook::from).collect())
}

/// Get books in a series.
#[tauri::command]
pub async fn get_books_by_series(
    state: State<'_, AppState>,
    series_id: String,
) -> Result<Vec<DisplayBook>, String> {
    let repo = get_repo(&state).await?;
    let books = repo.get_books_by_series(&series_id).await.map_err(|e| {
        error!("Error getting books by series: {}", e);
        format!("Error getting books by series: {}", e)
    })?;

    if !books.is_empty() {
        return Ok(books.into_iter().map(DisplayBook::from).collect());
    }

    info!(
        "[get_books_by_series] No books found for series '{}', attempting folder scan",
        series_id
    );

    let series_lock = {
        let mut locks = state.scan_locks.lock().await;
        locks
            .entry(series_id.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    };
    let _series_guard = series_lock.lock().await;

    let books = repo.get_books_by_series(&series_id).await.map_err(|e| {
        error!("Error re-checking books after acquiring scan lock: {}", e);
        format!("Error re-checking books after acquiring scan lock: {}", e)
    })?;

    if !books.is_empty() {
        info!(
            "[get_books_by_series] Books found after waiting for scan lock ({} books) – skipping duplicate scan",
            books.len()
        );
        return Ok(books.into_iter().map(DisplayBook::from).collect());
    }

    if let Ok(Some(series)) = repo.get_series_by_id(&series_id).await {
        if !series.path.is_empty() {
            info!("[get_books_by_series] Scanning folder: {}", series.path);
            scan_service::scan_books_in_folder(&series.path, &series, &repo).await;

            let books = repo.get_books_by_series(&series_id).await.map_err(|e| {
                error!("Error getting books after scan: {}", e);
                format!("Error getting books after scan: {}", e)
            })?;
            info!(
                "[get_books_by_series] After scan: {} books found",
                books.len()
            );
            return Ok(books.into_iter().map(DisplayBook::from).collect());
        } else {
            info!("[get_books_by_series] Series has no path, cannot scan");
        }
    }

    Ok(Vec::new())
}

/// Get books by path (folder).
#[tauri::command]
pub async fn get_books_by_path(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<DisplayBook>, String> {
    debug!("[get_books_by_path] Querying for path: '{}'", path);
    let repo = get_repo(&state).await?;
    let books = repo.get_books_by_path(&path).await.map_err(|e| {
        error!("Error getting books by path: {}", e);
        format!("Error getting books by path: {}", e)
    })?;
    debug!("[get_books_by_path] Found {} books", books.len());
    Ok(books.into_iter().map(DisplayBook::from).collect())
}

/// Delete a book by ID.
#[tauri::command]
pub async fn delete_book(state: State<'_, AppState>, book_id: String) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    repo.delete_book(&book_id).await.map_err(|e| {
        error!("Error deleting book: {}", e);
        format!("Error deleting book: {}", e)
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateBookStatusPayload {
    pub set_to: String,
    pub title: String,
}

/// Update reading status for all books with a given title.
#[tauri::command]
pub async fn update_book_status_all(
    state: State<'_, AppState>,
    payload: UpdateBookStatusPayload,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    let (read, reading, unread) = match payload.set_to.as_str() {
        "read" => (true, false, false),
        "reading" => (false, true, false),
        "unread" => (false, false, true),
        _ => return Err("Invalid status".to_string()),
    };

    let books = repo
        .search_books(&payload.title)
        .await
        .map_err(|e| format!("{}", e))?;
    for book in books {
        if book.title == payload.title {
            let id = book.id.as_ref().map(|v| v.to_string()).unwrap_or_default();
            repo.update_reading_status(&id, read, reading, unread)
                .await
                .map_err(|e| format!("{}", e))?;
            if read {
                super::trackers::finished(&repo, &id).await;
            }
        }
    }
    Ok(())
}

/// Update reading status for a single book by ID.
#[tauri::command]
pub async fn update_book_status_one(
    state: State<'_, AppState>,
    set_to: String,
    book_id: String,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    let (read, reading, unread) = match set_to.as_str() {
        "read" => (true, false, false),
        "reading" => (false, true, false),
        "unread" => (false, false, true),
        _ => return Err("Invalid status".to_string()),
    };
    repo.update_reading_status(&book_id, read, reading, unread)
        .await
        .map_err(|e| format!("{}", e))?;
    if read {
        super::trackers::finished(&repo, &book_id).await;
    }
    super::sync::changed();
    Ok(())
}

/// Update specific fields on a book or series.
#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateFieldsPayload {
    pub item_type: String,
    pub id: String,
    pub fields: HashMap<String, Value>,
}

#[tauri::command]
pub async fn update_fields(
    state: State<'_, AppState>,
    payload: UpdateFieldsPayload,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    match payload.item_type.as_str() {
        "book" => repo
            .update_book_fields(&payload.id, payload.fields)
            .await
            .map_err(|e| format!("{}", e)),
        "series" => repo
            .update_series_fields(&payload.id, payload.fields)
            .await
            .map_err(|e| format!("{}", e)),
        _ => Err("Invalid item_type, must be 'book' or 'series'".into()),
    }
}

/// Toggle favorite status for a book.
#[tauri::command]
pub async fn toggle_favorite(
    state: State<'_, AppState>,
    item_type: String,
    id: String,
) -> Result<bool, String> {
    let repo = get_repo(&state).await?;
    match item_type.as_str() {
        "book" => {
            let book = repo
                .get_book_by_id(&id)
                .await
                .map_err(|e| format!("{}", e))?
                .ok_or("Book not found")?;
            let new_fav = !book.favorite;
            let mut fields = HashMap::new();
            fields.insert("favorite".into(), Value::Bool(new_fav));
            repo.update_book_fields(&id, fields)
                .await
                .map_err(|e| format!("{}", e))?;
            Ok(new_fav)
        }
        "series" => {
            let series = repo
                .get_series_by_id(&id)
                .await
                .map_err(|e| format!("{}", e))?
                .ok_or("Series not found")?;
            let new_fav = !series.favorite;
            let mut fields = HashMap::new();
            fields.insert("favorite".into(), Value::Bool(new_fav));
            repo.update_series_fields(&id, fields)
                .await
                .map_err(|e| format!("{}", e))?;
            Ok(new_fav)
        }
        _ => Err("Invalid item_type".into()),
    }
}

/// Update the user rating (note) for a book or series.
#[tauri::command]
pub async fn update_rating(
    state: State<'_, AppState>,
    item_type: String,
    id: String,
    rating: i64,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    let mut fields = HashMap::new();
    fields.insert("note".into(), Value::Number(rating.into()));
    match item_type.as_str() {
        "book" => repo
            .update_book_fields(&id, fields)
            .await
            .map_err(|e| format!("{}", e)),
        "series" => repo
            .update_series_fields(&id, fields)
            .await
            .map_err(|e| format!("{}", e)),
        _ => Err("Invalid item_type".into()),
    }
}

/// Get all series as display-ready objects (with computed read counts).
#[tauri::command]
pub async fn get_all_series(state: State<'_, AppState>) -> Result<Vec<DisplaySeries>, String> {
    let repo = get_repo(&state).await?;
    repo.get_all_display_series().await.map_err(|e| {
        error!("Error getting all series: {}", e);
        format!("Error getting all series: {}", e)
    })
}

/// Get a single series by ID.
#[tauri::command]
pub async fn get_series_by_id(
    state: State<'_, AppState>,
    series_id: String,
) -> Result<DisplaySeries, String> {
    let repo = get_repo(&state).await?;
    let series = repo
        .get_series_by_id(&series_id)
        .await
        .map_err(|e| format!("Error getting series: {}", e))?
        .ok_or_else(|| "Series not found".to_string())?;

    let id_str = series
        .id
        .as_ref()
        .map(|v| v.to_string())
        .unwrap_or_default();
    let book_count = repo.count_books_in_series(&id_str).await.unwrap_or(0);
    let read_count = repo.count_read_books_in_series(&id_str).await.unwrap_or(0);
    Ok(series.into_display(book_count, read_count))
}

/// Delete a series (and all its books) by ID.
#[tauri::command]
pub async fn delete_series(state: State<'_, AppState>, series_id: String) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    repo.delete_series(&series_id).await.map_err(|e| {
        error!("Error deleting series: {}", e);
        format!("Error deleting series: {}", e)
    })
}

/// Create a new scan path.
#[tauri::command]
pub async fn create_scan_path(
    state: State<'_, AppState>,
    name: String,
    path: String,
    local_only: bool,
) -> Result<(), String> {
    info!(
        "[create_scan_path] called with name='{}', path='{}', local_only={}",
        name, path, local_only
    );
    let repo = get_repo(&state).await?;
    info!("[create_scan_path] got repo, calling repo.create_scan_path");
    let result = repo
        .create_scan_path(&name, &path, local_only)
        .await
        .map_err(|e| {
            error!("[create_scan_path] repo.create_scan_path FAILED: {}", e);
            format!("{}", e)
        });
    info!("[create_scan_path] result ok={}", result.is_ok());

    match repo.get_all_scan_paths().await {
        Ok(paths) => info!(
            "[create_scan_path] verify: scan_path count={}, data={:?}",
            paths.len(),
            paths
        ),
        Err(e) => error!(
            "[create_scan_path] verify: failed to read back scan_paths: {}",
            e
        ),
    }

    result
}

/// Get all scan paths.
#[tauri::command]
pub async fn get_all_scan_paths(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    info!("[get_all_scan_paths] called");
    let repo = get_repo(&state).await?;
    let paths = repo.get_all_scan_paths().await.map_err(|e| {
        error!("[get_all_scan_paths] FAILED: {}", e);
        format!("{}", e)
    })?;
    info!(
        "[get_all_scan_paths] got {} scan paths: {:?}",
        paths.len(),
        paths
    );
    Ok(paths
        .into_iter()
        .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
        .collect())
}

/// Delete a scan path.
#[tauri::command]
pub async fn delete_scan_path(
    state: State<'_, AppState>,
    scan_path_id: String,
) -> Result<(), String> {
    debug!(
        "[delete_scan_path] received scan_path_id: '{}'",
        scan_path_id
    );
    let repo = get_repo(&state).await?;
    repo.delete_scan_path(&scan_path_id).await.map_err(|e| {
        error!("[delete_scan_path] Error: {}", e);
        format!("{}", e)
    })?;
    debug!("[delete_scan_path] Successfully deleted scan path");
    Ok(())
}

/// Update an existing scan path (name, path, and local-only flag).
#[tauri::command]
pub async fn update_scan_path(
    state: State<'_, AppState>,
    scan_path_id: String,
    name: String,
    path: String,
    local_only: bool,
) -> Result<(), String> {
    info!(
        "[update_scan_path] id='{}', name='{}', path='{}', local_only={}",
        scan_path_id, name, path, local_only
    );
    let repo = get_repo(&state).await?;
    repo.update_scan_path(&scan_path_id, &name, &path, local_only)
        .await
        .map_err(|e| {
            error!("[update_scan_path] Error: {}", e);
            format!("{}", e)
        })?;
    info!("[update_scan_path] Successfully updated scan path");
    Ok(())
}

/// Create a new manual book from form fields.
#[tauri::command]
pub async fn create_manual_book(
    state: State<'_, AppState>,
    fields: HashMap<String, Value>,
) -> Result<DisplayBook, String> {
    use crate::models::book::BookRecord;

    let repo = get_repo(&state).await?;
    let book = BookRecord::from_form(&fields);

    let created = repo.create_book(book).await.map_err(|e| {
        error!("Error creating manual book: {}", e);
        format!("Error creating manual book: {}", e)
    })?;

    info!("Manual book created: {:?}", created.id);
    Ok(DisplayBook::from(created))
}

/// Create a new manual series from form fields.
#[tauri::command]
pub async fn create_manual_series(
    state: State<'_, AppState>,
    fields: HashMap<String, Value>,
) -> Result<DisplaySeries, String> {
    let repo = get_repo(&state).await?;
    let series = SeriesRecord::from_form(&fields);

    let created = repo.create_series(series).await.map_err(|e| {
        error!("Error creating manual series: {}", e);
        format!("Error creating manual series: {}", e)
    })?;

    let id_str = created
        .id
        .as_ref()
        .map(|v| v.to_string())
        .unwrap_or_default();
    info!("Manual series created: {}", id_str);
    Ok(created.into_display(0, 0))
}

#[tauri::command]
pub async fn insert_new_book_by_provider(
    state: State<'_, AppState>,
    external_id: String,
    provider_id: u8,
) -> Result<DisplayBook, String> {
    let repo = get_repo(&state).await?;
    let creds_lock = state.creds.lock().await;
    let creds = crate::providers::ApiCredentials {
        marvel_public_key: creds_lock.marvel_public_key.clone(),
        marvel_private_key: creds_lock.marvel_private_key.clone(),
        google_books_api_key: creds_lock.google_books_api_key.clone(),
        open_library_api_key: creds_lock.open_library_api_key.clone(),
        metron_api_key: creds_lock.metron_api_key.clone(),
        metron_username: creds_lock.metron_username.clone(),
        metron_password: creds_lock.metron_password.clone(),
    };
    drop(creds_lock);

    let kind = ProviderKind::from_id(provider_id)
        .ok_or_else(|| format!("Unknown provider ID: {}", provider_id))?;

    let created = metadata_service::insert_book(&repo, kind, &external_id, &creds)
        .await
        .map_err(|e| {
            error!("Error inserting book via provider {}: {}", kind.name(), e);
            format!("Error inserting book via provider {}: {}", kind.name(), e)
        })?;

    info!(
        "Book inserted via provider {}: {:?}",
        kind.name(),
        created.id
    );
    Ok(DisplayBook::from(created))
}

#[tauri::command]
pub async fn get_bookmarks(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<Vec<Value>, String> {
    let repo = get_repo(&state).await?;
    let bms = if let Some(ref id) = book_id {
        repo.get_bookmarks_by_book(id)
            .await
            .map_err(|e| format!("{}", e))?
    } else {
        repo.get_all_bookmarks()
            .await
            .map_err(|e| format!("{}", e))?
    };
    Ok(bms
        .into_iter()
        .map(|b| serde_json::to_value(b).unwrap_or(Value::Null))
        .collect())
}

#[tauri::command]
pub async fn create_bookmark(
    state: State<'_, AppState>,
    book_id: String,
    page: i64,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    let book = repo
        .get_book_by_id(&book_id)
        .await
        .map_err(|e| format!("Error fetching book: {}", e))?
        .ok_or_else(|| format!("Book not found: {}", book_id))?;
    repo.create_bookmark(&book_id, &book.path, page)
        .await
        .map_err(|e| format!("{}", e))
}

#[tauri::command]
pub async fn delete_bookmark(
    state: State<'_, AppState>,
    bookmark_id: String,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    repo.delete_bookmark(&bookmark_id)
        .await
        .map_err(|e| format!("{}", e))
}

#[tauri::command]
pub async fn get_field_schema(provider_id: u8, item_type: String) -> Result<FieldSchema, String> {
    let kind = ProviderKind::from_id(provider_id).unwrap_or(ProviderKind::Manual);
    let provider_name = kind.name().to_string();
    Ok(build_field_schema(kind, &provider_name, &item_type))
}

/// Scan all library paths and match books to series.
#[tauri::command]
pub async fn scan_all_libraries(
    state: State<'_, AppState>,
    _app: tauri::AppHandle,
) -> Result<Value, String> {
    let config = state.config.lock().await;
    let creds = state.creds.lock().await;
    let _base_path = config.base_path.clone();
    let marvel_pub = creds.marvel_public_key.clone();
    let marvel_priv = creds.marvel_private_key.clone();
    let google_key = creds.google_books_api_key.clone();
    let metron_key = creds.metron_api_key.clone();
    let metron_user = creds.metron_username.clone();
    let metron_pass = creds.metron_password.clone();
    drop(config);
    drop(creds);

    let repo = get_repo(&state).await?;

    let scan_paths = repo
        .get_all_scan_paths()
        .await
        .map_err(|e| format!("{}", e))?;

    let creds = crate::providers::ApiCredentials {
        marvel_public_key: marvel_pub,
        marvel_private_key: marvel_priv,
        google_books_api_key: google_key,
        open_library_api_key: String::new(),
        metron_api_key: metron_key,
        metron_username: metron_user,
        metron_password: metron_pass,
    };

    let mut added_count = 0i64;

    for sp in &scan_paths {
        let path = sp.path.as_str();
        if path.is_empty() {
            continue;
        }

        let entries = match std::fs::read_dir(path) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            let entry_path = entry.path();
            if !entry_path.is_dir() {
                continue;
            }
            let folder_name = entry_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let folder_path = entry_path.to_string_lossy().to_string();

            if let Ok(Some(_)) = repo.get_series_by_path(&folder_path).await {
                continue;
            }

            let record = match scan_service::build_series_for_folder(
                &entry_path,
                sp.local_only,
                &creds,
            )
            .await
            {
                Ok(record) => record,
                Err(e) => {
                    error!("Failed to build series record {}: {}", folder_name, e);
                    continue;
                }
            };
            let manual = record.provider_id == ProviderKind::Manual.id();
            let saved = if manual {
                repo.create_series(record).await
            } else {
                repo.upsert_series(record).await
            };
            match saved {
                Ok(created) => {
                    added_count += 1;
                    if sp.local_only {
                        scan_service::scan_books_in_folder(&folder_path, &created, &repo).await;
                    }
                }
                Err(e) => error!("Failed to insert series {}: {}", folder_name, e),
            }
        }
    }

    Ok(serde_json::json!({
        "added_count": added_count,
        "scan_paths_count": scan_paths.len(),
    }))
}
