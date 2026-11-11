use crate::commands::state::AppState;
use crate::services::panel_detection_service;
use futures::StreamExt;
use std::path::PathBuf;
use tauri::{Emitter, State};

#[tauri::command]
pub async fn check_ai_model(state: State<'_, AppState>) -> Result<bool, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let model_path = PathBuf::from(&base_path).join("model.onnx");
    Ok(model_path.exists())
}

#[tauri::command]
pub async fn download_ai_model(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    url: String,
) -> Result<(), String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let model_path = PathBuf::from(&base_path).join("model.onnx");

    let client = reqwest::Client::new();
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Download request failed: {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Server returned error status: {}",
            response.status()
        ));
    }

    let total = response.content_length().unwrap_or(0);
    let mut downloaded: u64 = 0;
    let mut file_bytes: Vec<u8> = if total > 0 {
        Vec::with_capacity(total as usize)
    } else {
        Vec::new()
    };

    let _ = app.emit(
        "model-download-progress",
        serde_json::json!({ "downloaded": 0, "total": total, "percentage": 0 }),
    );

    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Stream error: {e}"))?;
        downloaded += chunk.len() as u64;
        file_bytes.extend_from_slice(&chunk);

        let percentage = if total > 0 {
            (downloaded * 100 / total) as u32
        } else {
            0
        };
        let _ = app.emit(
            "model-download-progress",
            serde_json::json!({
                "downloaded": downloaded,
                "total": total,
                "percentage": percentage,
            }),
        );
    }

    std::fs::write(&model_path, file_bytes)
        .map_err(|e| format!("Failed to save model to disk: {e}"))?;

    let model_path_str = model_path
        .to_str()
        .ok_or("Model path contains invalid UTF-8")?
        .to_string();

    if let Err(e) = panel_detection_service::init_model(&model_path_str) {
        return Err(format!("Failed to initialise AI model: {e}"));
    }

    tracing::info!(
        "AI model downloaded and initialised from: {}",
        model_path_str
    );
    Ok(())
}

#[cfg(desktop)]
#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct ModelInfo {
    pub installed: bool,
    pub path: String,
    pub size_bytes: u64,
}

#[cfg(desktop)]
#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct AiManagementStatus {
    pub hardware: String,
    pub panel_model: ModelInfo,
    pub upscaler_model: ModelInfo,
    pub upscale_cache_bytes: u64,
}

#[cfg(desktop)]
#[tauri::command]
pub async fn get_ai_models_status(state: State<'_, AppState>) -> Result<AiManagementStatus, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let panel_path = PathBuf::from(&base_path).join("model.onnx");
    let upscaler_path = PathBuf::from(&base_path).join("upscaler.onnx");
    let cache_dir = PathBuf::from(&base_path).join("cache").join("upscaled");

    let panel_size = std::fs::metadata(&panel_path).map(|m| m.len()).unwrap_or(0);
    let upscaler_size = std::fs::metadata(&upscaler_path).map(|m| m.len()).unwrap_or(0);

    let mut cache_bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(&cache_dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                cache_bytes += meta.len();
            }
        }
    }

    #[cfg(target_os = "macos")]
    let hardware = "Apple Metal when available; CPU fallback".to_string();
    #[cfg(all(not(target_os = "macos"), feature = "cuda"))]
    let hardware = "NVIDIA CUDA when available; CPU fallback".to_string();
    #[cfg(all(not(target_os = "macos"), not(feature = "cuda")))]
    let hardware = "CPU (Multi-Threaded)".to_string();

    Ok(AiManagementStatus {
        hardware,
        panel_model: ModelInfo {
            installed: panel_path.exists(),
            path: panel_path.to_string_lossy().to_string(),
            size_bytes: panel_size,
        },
        upscaler_model: ModelInfo {
            installed: upscaler_path.exists(),
            path: upscaler_path.to_string_lossy().to_string(),
            size_bytes: upscaler_size,
        },
        upscale_cache_bytes: cache_bytes,
    })
}

#[cfg(desktop)]
#[tauri::command]
pub async fn delete_ai_model(state: State<'_, AppState>) -> Result<(), String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let model_path = PathBuf::from(&base_path).join("model.onnx");
    if model_path.exists() {
        std::fs::remove_file(model_path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(desktop)]
#[tauri::command]
pub async fn delete_upscaler_model(state: State<'_, AppState>) -> Result<(), String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let model_path = PathBuf::from(&base_path).join("upscaler.onnx");
    if model_path.exists() {
        std::fs::remove_file(model_path).map_err(|e| e.to_string())?;
    }
    crate::services::upscaler_service::unload_model();
    Ok(())
}
