use crate::commands::state::AppState;
use crate::services::anilist_service;
use crate::services::comicvine_service::ComicVineService;
use crate::services::metron_service::{self, MetronCredentials};
use crate::services::organizer_service::{
    create_library_backup, format_destination_path, has_enough_disk_space,
    parse_comic_filename, resolve_collision_path, save_rollback_manifest, write_comic_info_to_cbz,
    ComicInfoXml, OrganizeOptions, OrganizePlanItem,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::collections::HashSet;
use tauri::{Emitter, State};
use tracing::info;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ScraperConfig {
    pub use_anilist: bool,
    pub use_metron: bool,
    pub use_comicvine: bool,
}

#[tauri::command]
pub async fn organizer_scan_folder(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    folder_path: String,
    naming_pattern: Option<String>,
    scrapers: Option<ScraperConfig>,
) -> Result<Vec<OrganizePlanItem>, String> {
    let root = Path::new(&folder_path);
    if !root.exists() || !root.is_dir() {
        return Err(format!("Directory does not exist: {}", folder_path));
    }

    let pattern = naming_pattern.unwrap_or_else(|| "{series}/{volume}/{series} - V{volume} #{issue}".to_string());
    let scrapers = scrapers.unwrap_or(ScraperConfig {
        use_anilist: true,
        use_metron: true,
        use_comicvine: true,
    });

    let creds = state.creds.lock().await;
    let metron_creds = if scrapers.use_metron && (!creds.metron_api_key.is_empty() || !creds.metron_username.is_empty()) {
        Some(MetronCredentials {
            api_key: creds.metron_api_key.clone(),
            username: creds.metron_username.clone(),
            password: creds.metron_password.clone(),
        })
    } else {
        None
    };

    let base_path = state.config.lock().await.base_path.clone();
    let global = state.global_vars.lock().await;
    let comicvine_key = match global.get_surreal_db(&base_path).await {
        Ok(repo) => repo.get_all_api_credentials().await.ok()
            .and_then(|all| all.get("comicvine_api_key").cloned())
            .unwrap_or_default(),
        Err(_) => String::new(),
    };
    drop(global);
    let comicvine_service = if scrapers.use_comicvine && !comicvine_key.is_empty() {
        Some(ComicVineService::new(comicvine_key))
    } else {
        None
    };
    drop(creds);

    let use_anilist = scrapers.use_anilist;

    // Collect comic files
    let mut files = Vec::new();
    collect_comic_files(root, &mut files);
    files.sort();

    let total = files.len();
    let mut items = Vec::new();

    for (index, file_path) in files.iter().enumerate() {
        let filename = file_path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let parsed = parse_comic_filename(&filename);
        let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("cbz");

        let _ = app.emit(
            "organizer-scan-progress",
            serde_json::json!({
                "current": index + 1,
                "total": total,
                "file": filename,
            }),
        );

        let mut meta = ComicInfoXml {
            series: Some(parsed.series.clone()),
            volume: parsed.volume.clone(),
            number: parsed.issue.clone(),
            year: parsed.year,
            manga: if parsed.is_manga { Some("YesAndRightToLeft".into()) } else { Some("No".into()) },
            ..Default::default()
        };

        let mut confidence = 0.5f32;
        let mut source = "Local Filename Parser".to_string();

        // 1. If Manga and AniList enabled: search AniList
        if parsed.is_manga && use_anilist {
            if let Ok(Some(map)) = anilist_service::api_anilist_get_search(&parsed.series).await {
                if let Some(base) = map.get("base").and_then(|v| v.as_array()) {
                    if let Some(first) = base.first() {
                        let english = first["title"]["english"].as_str();
                        let romaji = first["title"]["romaji"].as_str();
                        let title_str = english.or(romaji).unwrap_or(&parsed.series);

                        meta.series = Some(title_str.to_string());
                        if let Some(desc) = first["description"].as_str() {
                            meta.summary = Some(desc.to_string());
                        }
                        if let Some(genres) = first["genres"].as_array() {
                            let g_str = genres.iter().filter_map(|g| g.as_str()).collect::<Vec<_>>().join(", ");
                            if !g_str.is_empty() {
                                meta.genre = Some(g_str);
                            }
                        }
                        confidence = 0.90;
                        source = "AniList".to_string();
                    }
                }
            }
        }

        // 2. If Comic and Metron enabled: search Metron
        if !parsed.is_manga && metron_creds.is_some() && confidence < 0.8 {
            let m_creds = metron_creds.as_ref().unwrap();
            if let Ok(series_list) = metron_service::search_series(&parsed.series, m_creds).await {
                if let Some(first_series) = series_list.results.first() {
                    meta.series = Some(first_series.series.clone());
                    meta.year = first_series.year_began.map(|y| y as i32);
                    meta.publisher = first_series.publisher.as_ref().map(|p| p.name.clone());
                    if let Some(vol) = first_series.volume {
                        meta.volume = Some(vol.to_string());
                    }
                    confidence = 0.88;
                    source = "Metron".to_string();
                }
            }
        }

        // 3. ComicVine fallback
        if !parsed.is_manga && comicvine_service.is_some() && confidence < 0.8 {
            if let Ok(vols) = comicvine_service.as_ref().unwrap().search_volumes(&parsed.series).await {
                if let Some(first_vol) = vols.first() {
                    meta.series = Some(first_vol.name.clone());
                    meta.publisher = first_vol.publisher.as_ref().map(|p| p.name.clone());
                    meta.summary = first_vol.description.clone();
                    confidence = 0.85;
                    source = "ComicVine".to_string();
                }
            }
        }

        let relative_dest = format_destination_path(&meta, &pattern, ext);
        let proposed = root.join(&relative_dest);
        if proposed == *file_path { continue; }

        items.push(OrganizePlanItem {
            original_path: file_path.to_string_lossy().to_string(),
            proposed_path: proposed.to_string_lossy().to_string(),
            relative_target: relative_dest,
            parsed,
            metadata: meta,
            confidence,
            scraper_source: source,
            status: "pending".to_string(),
        });
    }

    Ok(items)
}

#[tauri::command]
pub async fn organizer_apply(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    mut items: Vec<OrganizePlanItem>,
    options: OrganizeOptions,
) -> Result<serde_json::Value, String> {
    if items.is_empty() {
        return Ok(serde_json::json!({ "processed": 0, "success": 0, "backup_path": null }));
    }
    if !options.copy_instead_of_move && !options.make_backup_copy {
        return Err("Moving files requires a full backup".into());
    }

    let root = Path::new(&options.source_root).canonicalize()
        .map_err(|e| format!("Source folder is unavailable: {e}"))?;
    if !root.is_dir() {
        return Err("Source folder is not a directory".into());
    }
    let mut seen = HashSet::new();
    for item in &items {
        let source = Path::new(&item.original_path).canonicalize()
            .map_err(|e| format!("Source file is unavailable: {e}"))?;
        if !source.starts_with(&root) || !source.is_file() || !seen.insert(source.clone()) {
            return Err("Plan contains a duplicate or a file outside the source folder".into());
        }
        if fs::symlink_metadata(&item.original_path).map(|m| m.file_type().is_symlink()).unwrap_or(true) {
            return Err("Plan contains a symbolic link".into());
        }
        let ext = source.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let expected = format_destination_path(&item.metadata, &options.naming_pattern, ext);
        let target = root.join(&expected);
        if target != Path::new(&item.proposed_path) || target == source || expected != item.relative_target {
            return Err("Plan is stale or contains an invalid destination".into());
        }
        let relative = Path::new(&expected);
        if relative.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
            return Err("Plan contains an unsafe destination".into());
        }
    }

    let config = state.config.lock().await;
    let base_path = PathBuf::from(&config.base_path);
    drop(config);

    // Step 1: Backup if requested
    let mut backup_dir_path = None;
    if options.make_backup_copy {
        {
            let root_dir = root.as_path();
            let custom_backup = options.backup_destination.as_ref().map(Path::new);

            let _ = app.emit("organizer-status", "Creating full library backup before applying changes...");
            match create_library_backup(root_dir, custom_backup) {
                Ok(b) => {
                    info!("Backup created at: {}", b.display());
                    backup_dir_path = Some(b.to_string_lossy().to_string());
                }
                Err(e) => return Err(format!("Backup failed: {}. Aborting reorganization for data safety.", e)),
            }
        }
    }

    let total = items.len();
    let mut success_count = 0;

    // Step 2: Apply tagging and relocation
    for (idx, item) in items.iter_mut().enumerate() {
        let orig = Path::new(&item.original_path);
        let prop = Path::new(&item.proposed_path);

        let _ = app.emit(
            "organizer-apply-progress",
            serde_json::json!({
                "current": idx + 1,
                "total": total,
                "file": item.original_path,
            }),
        );

        if !orig.exists() {
            item.status = "error: file not found".to_string();
            continue;
        }

        // Copy to a fresh destination first, then remove the original only for moves.
        let final_prop = resolve_collision_path(prop, orig);
        item.proposed_path = final_prop.to_string_lossy().to_string();

        let res = (|| -> std::io::Result<()> {
            if let Some(parent) = final_prop.parent() { fs::create_dir_all(parent)?; }
            let mut source = fs::File::open(orig)?;
            let mut destination = fs::OpenOptions::new().write(true).create_new(true).open(&final_prop)?;
            if let Err(e) = std::io::copy(&mut source, &mut destination) {
                let _ = fs::remove_file(&final_prop);
                return Err(e);
            }
            destination.sync_all()?;
            drop(destination);
            if options.write_comic_info && item.original_path.to_lowercase().ends_with(".cbz") {
                if let Ok(xml) = item.metadata.to_xml() {
                    if let Err(e) = write_comic_info_to_cbz(&final_prop, &xml) {
                        let _ = fs::remove_file(&final_prop);
                        return Err(std::io::Error::other(e));
                    }
                }
            }
            if !options.copy_instead_of_move { fs::remove_file(orig)?; }
            Ok(())
        })();

        match res {
            Ok(_) => {
                item.status = "success".to_string();
                success_count += 1;
            }
            Err(e) => {
                item.status = format!("error: {}", e);
            }
        }
    }

    // Step 3: Save rollback manifest
    let manifest_path = save_rollback_manifest(&base_path, &items)
        .map(|p| p.to_string_lossy().to_string())
        .ok();

    Ok(serde_json::json!({
        "processed": total,
        "success": success_count,
        "failures": items.iter().filter(|item| item.status.starts_with("error"))
            .map(|item| serde_json::json!({ "path": item.original_path, "error": item.status }))
            .collect::<Vec<_>>(),
        "backup_path": backup_dir_path,
        "manifest_path": manifest_path,
    }))
}

#[tauri::command]
pub async fn organizer_check_disk_space(path: String) -> Result<bool, String> {
    has_enough_disk_space(Path::new(&path), 1024 * 1024 * 100)
        .map_err(|e| e.to_string())
}

fn collect_comic_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let valid_exts = ["cbz", "cbr", "cb7", "cbt", "zip"];
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().map(|kind| kind.is_symlink()).unwrap_or(true) { continue; }
            if path.is_dir() {
                collect_comic_files(&path, out);
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if valid_exts.contains(&ext.to_lowercase().as_str()) {
                    out.push(path);
                }
            }
        }
    }
}
