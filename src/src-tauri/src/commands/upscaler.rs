use crate::commands::state::AppState;
use crate::services::upscaler_service;
use futures::StreamExt;
use std::path::PathBuf;
use tauri::{Emitter, State};

#[tauri::command]
pub async fn check_upscaler_model(state: State<'_, AppState>) -> Result<bool, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    Ok(upscaler_service::check_model_exists(&base_path))
}

#[tauri::command]
pub async fn download_upscaler_model(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    url: Option<String>,
) -> Result<(), String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let mut urls_to_try = Vec::new();
    if let Some(custom_url) = url {
        let trimmed = custom_url.trim();
        if !trimmed.is_empty() && !trimmed.contains("download.nytuo.fr/CosmicComics/model/upscaler.onnx") {
            urls_to_try.push(trimmed.to_string());
        }
    }
    // High-speed CDN mirror 1: Hugging Face (RealESRGAN_x4plus_anime_6B.onnx, ~17.9 MB)
    urls_to_try.push("https://huggingface.co/deepghs/imgutils-models/resolve/main/real_esrgan/RealESRGAN_x4plus_anime_6B.onnx".to_string());
    // Fallback mirror 2: GitHub Releases CDN
    urls_to_try.push("https://github.com/baki2222/printscale-studio/releases/download/models-v1/RealESRGAN_x4plus_anime_6B.onnx".to_string());

    let model_path = PathBuf::from(&base_path).join("upscaler.onnx");

    let client = reqwest::Client::builder()
        .user_agent("CosmicComics/3.0.0 (Macintosh; Intel Mac OS X)")
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {e}"))?;

    let mut last_error = String::new();
    let mut downloaded_bytes: Option<Vec<u8>> = None;

    for target_url in &urls_to_try {
        tracing::info!("Downloading Real-ESRGAN upscaler model from: {}", target_url);

        let response_res = client.get(target_url).send().await;

        let response = match response_res {
            Ok(res) => {
                if !res.status().is_success() {
                    last_error = format!("HTTP error: status {} from {}", res.status(), target_url);
                    tracing::warn!("{}", last_error);
                    continue;
                }
                res
            }
            Err(e) => {
                last_error = format!("Request failed: {e} ({target_url})");
                tracing::warn!("{}", last_error);
                continue;
            }
        };

        let total = response.content_length().unwrap_or(0);
        let mut downloaded: u64 = 0;
        let mut file_bytes: Vec<u8> = if total > 0 {
            Vec::with_capacity(total as usize)
        } else {
            Vec::new()
        };

        let _ = app.emit(
            "upscaler-download-progress",
            serde_json::json!({ "downloaded": 0, "total": total, "percentage": 0 }),
        );

        let mut stream = response.bytes_stream();
        let mut stream_error = false;

        while let Some(chunk_res) = stream.next().await {
            match chunk_res {
                Ok(chunk) => {
                    downloaded += chunk.len() as u64;
                    file_bytes.extend_from_slice(&chunk);

                    let percentage = if total > 0 {
                        (downloaded * 100 / total) as u32
                    } else {
                        0
                    };
                    let _ = app.emit(
                        "upscaler-download-progress",
                        serde_json::json!({
                            "downloaded": downloaded,
                            "total": total,
                            "percentage": percentage,
                        }),
                    );
                }
                Err(e) => {
                    last_error = format!("Stream error: {e}");
                    stream_error = true;
                    break;
                }
            }
        }

        if stream_error || file_bytes.is_empty() {
            continue;
        }

        downloaded_bytes = Some(file_bytes);
        break;
    }

    let file_bytes = downloaded_bytes.ok_or_else(|| {
        format!("Failed to download Real-ESRGAN model from all mirrors. Last error: {}", last_error)
    })?;

    let temp_path = model_path.with_extension("onnx.download");
    std::fs::write(&temp_path, file_bytes)
        .map_err(|e| format!("Failed to save upscaler model to disk: {e}"))?;

    let model_path_str = temp_path
        .to_str()
        .ok_or("Model path contains invalid UTF-8")?;

    if let Err(e) = upscaler_service::init_upscaler(model_path_str) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("Failed to initialise Upscaler AI model: {e}"));
    }
    if let Err(e) = upscaler_service::verify_or_cpu() {
        upscaler_service::unload_model();
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("Upscaler model is incompatible: {e}"));
    }
    std::fs::rename(&temp_path, &model_path)
        .map_err(|e| format!("Failed to install upscaler model: {e}"))?;

    tracing::info!("Upscaler AI model downloaded and initialised.");
    Ok(())
}

#[tauri::command]
pub async fn upscale_page(
    state: State<'_, AppState>,
    book_path: String,
    page_index: usize,
    scale: Option<f32>,
) -> Result<String, String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    let scale_factor = scale.unwrap_or(2.0);
    tokio::task::spawn_blocking(move || {
        if !upscaler_service::is_model_loaded() {
            let model = PathBuf::from(&base_path).join("upscaler.onnx");
            upscaler_service::init_upscaler(model.to_str().ok_or("Invalid model path")?)
                .map_err(|e| e.to_string())?;
            upscaler_service::verify_or_cpu().map_err(|e| e.to_string())?;
        }
        upscaler_service::upscale_comic_page(&base_path, &book_path, page_index, scale_factor)
            .map_err(|e| format!("Upscale failed: {e}"))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn clear_upscale_cache(state: State<'_, AppState>) -> Result<(), String> {
    let config = state.config.lock().await;
    let base_path = config.base_path.clone();
    drop(config);

    upscaler_service::clear_upscale_cache(&base_path)
        .map_err(|e| format!("Failed to clear cache: {e}"))
}
