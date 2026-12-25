use crate::commands::state::AppState;
use crate::providers::{ApiCredentials, ProviderKind};
use tauri::State;
use tracing::info;

async fn get_repo(
    state: &State<'_, AppState>,
) -> Result<crate::repositories::surreal_repo::SurrealRepo, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);
    let global = state.global_vars.lock().await;
    global
        .get_surreal_db(&base_path)
        .await
        .map_err(|e| format!("Error getting SurrealDB: {}", e))
}

/// Refresh metadata for a book or series.
#[tauri::command]
pub async fn refresh_metadata_by_provider(
    state: State<'_, AppState>,
    id: String,
    provider: i32,
    item_type: String,
) -> Result<(), String> {
    let repo = get_repo(&state).await?;
    let creds_lock = state.creds.lock().await;
    let creds = ApiCredentials {
        marvel_public_key: creds_lock.marvel_public_key.clone(),
        marvel_private_key: creds_lock.marvel_private_key.clone(),
        google_books_api_key: creds_lock.google_books_api_key.clone(),
        open_library_api_key: creds_lock.open_library_api_key.clone(),
        metron_api_key: creds_lock.metron_api_key.clone(),
        metron_username: creds_lock.metron_username.clone(),
        metron_password: creds_lock.metron_password.clone(),
    };
    drop(creds_lock);

    let sanitized_id = id.trim().replace("'", "");

    info!(
        "Refresh Metadata for {} {} for provider {}",
        sanitized_id, item_type, provider
    );

    let kind = ProviderKind::from_id(provider as u8)
        .ok_or_else(|| format!("Unsupported provider: {}", provider))?;

    crate::services::metadata_service::refresh(&repo, kind, &item_type, &sanitized_id, &creds)
        .await
        .map_err(|e| format!("Error refreshing {} metadata: {}", item_type, e))?;

    info!(
        "Metadata refreshed for {} (provider: {})",
        sanitized_id, provider
    );
    Ok(())
}
