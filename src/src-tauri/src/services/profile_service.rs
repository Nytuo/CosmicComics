use std::fs;
use std::path::Path;

use cosmic_core::preferences::default_preferences;

/// Ensure the app data directory is initialized with a config.json.
pub async fn ensure_initialized(base_path: &str) -> Result<(), String> {
    let book_path = format!("{}/current_book", base_path);
    fs::create_dir_all(&book_path)
        .map_err(|e| format!("Failed to create current_book dir: {}", e))?;

    let config_path = format!("{}/config.json", base_path);
    if !Path::new(&config_path).exists() {
        let default_config = default_preferences();
        fs::write(
            &config_path,
            serde_json::to_string_pretty(&default_config).unwrap(),
        )
        .map_err(|e| format!("Failed to write config: {}", e))?;
    }

    Ok(())
}
