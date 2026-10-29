//! Opt-in browsing on the existing paired cc-sync server.
use crate::commands::{state::AppState, sync};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, State};

static OWNED_SYNC: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamingServerStatus {
    pub running: bool,
    pub port: u16,
    pub lan_addresses: Vec<String>,
    pub client_count: usize,
}

fn from_sync(status: Option<sync::SyncStatus>) -> StreamingServerStatus {
    match status {
        Some(status) => StreamingServerStatus {
            running: sync::streaming_enabled(),
            port: status.port,
            lan_addresses: status.addresses.into_iter().map(|a| format!("http://{a}")).collect(),
            client_count: 0,
        },
        None => StreamingServerStatus { running: false, port: 0, lan_addresses: vec![], client_count: 0 },
    }
}

#[tauri::command]
pub async fn streaming_server_start(
    state: State<'_, AppState>,
    app: AppHandle,
    _port: Option<u16>,
    _pin: Option<String>,
) -> Result<StreamingServerStatus, String> {
    if sync::sync_status().await?.is_none() {
        sync::sync_start(state, app).await?;
        OWNED_SYNC.store(true, Ordering::SeqCst);
    }
    sync::set_streaming_enabled(true);
    streaming_server_status().await
}

#[tauri::command]
pub async fn streaming_server_stop() -> Result<(), String> {
    sync::set_streaming_enabled(false);
    if OWNED_SYNC.swap(false, Ordering::SeqCst) {
        sync::sync_stop().await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn streaming_server_status() -> Result<StreamingServerStatus, String> {
    Ok(from_sync(sync::sync_status().await?))
}

#[tauri::command]
pub async fn streaming_server_get_ips(_port: Option<u16>) -> Result<Vec<String>, String> {
    Ok(streaming_server_status().await?.lan_addresses)
}
