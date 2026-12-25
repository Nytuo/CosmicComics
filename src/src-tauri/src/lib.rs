mod commands;
#[cfg(desktop)]
mod downloaders;
#[cfg(desktop)]
mod plugins;
pub mod services;

// The library engine is shared with the server (crates/cosmic-core).
pub use cosmic_core::{models, providers, repositories, utils};

use commands::state::AppState;
#[cfg(all(feature = "ai", desktop))]
use services::panel_detection_service;
use std::{env, fs, path::PathBuf};
#[cfg(desktop)]
use tauri::Emitter;
use tauri::Manager;
use tracing_subscriber::fmt::time::ChronoLocal;

fn setup_directories(base_path: &str) {
    fs::create_dir_all(PathBuf::from(base_path).join("current_book")).ok();
    fs::create_dir_all(PathBuf::from(base_path).join("FirstImagesOfAll")).ok();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    dotenv::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(env::var("LOG").unwrap_or_else(|_| "debug".into()))
        .with_timer(ChronoLocal::new("%Y-%m-%d %H:%M:%S".to_string()))
        .with_target(true)
        .with_thread_names(false)
        .init();

    let builder = tauri::Builder::default();

    // Must come first: a second launch (double click on a book while the app
    // is open) hands its arguments to this instance and quits.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        match commands::open_file::from_args(&args, std::path::Path::new(&cwd)) {
            Some(path) => commands::open_file::open(app, &path),
            None => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
        }
    }));

    let builder = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init());

    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    builder
        .register_asynchronous_uri_scheme_protocol("jfimg", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let uri = request.uri().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(commands::jellyfin::serve_cover(&app, &uri).await);
            });
        })
        .register_asynchronous_uri_scheme_protocol(commands::opds::SCHEME, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let uri = request.uri().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(commands::opds::serve_image(&app, &uri).await);
            });
        })
        .register_asynchronous_uri_scheme_protocol(commands::cosmic::SCHEME, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let uri = request.uri().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(commands::cosmic::serve_media(&app, &uri).await);
            });
        })
        .setup(move |app| {
            let dev_mode = env::var("DEV_MODE").unwrap_or_else(|_| "false".to_string());
            let base_path: String = if dev_mode == "true" {
                env::current_dir().unwrap().to_str().unwrap().to_string()
            } else if PathBuf::from("portable.txt").exists() {
                PathBuf::from("./..")
                    .join("CosmicData")
                    .to_str()
                    .unwrap()
                    .to_string()
            } else {
                app.path()
                    .app_data_dir()
                    .expect("failed to resolve app data dir")
                    .to_str()
                    .unwrap()
                    .to_string()
            };

            setup_directories(&base_path);
            commands::analytics::init(app.handle(), &base_path);

            let app_state = AppState::new(base_path.clone(), app.handle().clone());
            app.manage(app_state);

            let init_base_path = base_path.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = services::profile_service::ensure_initialized(&init_base_path).await
                {
                    tracing::error!("Failed to auto-initialize app data: {}", e);
                }
            });

            let cred_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                for attempt in 0..5u8 {
                    tokio::time::sleep(std::time::Duration::from_millis(
                        500 + attempt as u64 * 500,
                    ))
                    .await;
                    let state = cred_handle.state::<AppState>();
                    match commands::settings::load_credentials_into_state(&state).await {
                        Ok(_) => break,
                        Err(e) => tracing::warn!(
                            "[startup] load_credentials attempt {}: {}",
                            attempt + 1,
                            e
                        ),
                    }
                }
            });

            #[cfg(desktop)]
            let update_handle = app.handle().clone();
            #[cfg(desktop)]
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(3000)).await;
                match commands::updater::check_for_update(update_handle.clone()).await {
                    Ok(Some(info)) => {
                        tracing::info!("Update available: {}", info.version);
                        let _ = update_handle.emit("updater-update-available", &info);
                    }
                    Ok(None) => tracing::info!("App is up to date."),
                    Err(e) => tracing::warn!("Update check failed: {}", e),
                }
            });

            #[cfg(desktop)]
            if let Some(path) = commands::open_file::from_args(
                &env::args().collect::<Vec<_>>(),
                &env::current_dir().unwrap_or_default(),
            ) {
                commands::open_file::open(app.handle(), &path);
            }

            #[cfg(all(feature = "ai", desktop))]
            {
                let model_path = PathBuf::from(&base_path).join("model.onnx");
                let upscaler_path = PathBuf::from(&base_path).join("upscaler.onnx");
                if model_path.exists() {
                    let model_path_str = model_path.to_str().unwrap();
                    match panel_detection_service::init_model(model_path.as_ref()) {
                        Ok(_) => tracing::info!("AI Model initialized from: {:?}", model_path_str),
                        Err(e) => tracing::warn!("Failed to init AI Model: {}", e),
                    }
                } else {
                    tracing::info!(
                        "AI Model not found at {:?} – will prompt user to download.",
                        model_path
                    );
                }

                if upscaler_path.exists() {
                    let upscaler_path_str = upscaler_path.to_str().unwrap();
                    match services::upscaler_service::init_upscaler(upscaler_path_str) {
                        Ok(_) => tracing::info!("AI Upscaler initialized from: {:?}", upscaler_path_str),
                        Err(e) => tracing::warn!("Failed to init AI Upscaler: {}", e),
                    }
                }
            }

            tauri::async_runtime::spawn(commands::sync::keep_in_step(app.handle().clone()));

            #[cfg(not(all(feature = "ai", desktop)))]
            {
                let model_path = PathBuf::from(&base_path).join("model.onnx");
                if model_path.exists() {
                    tracing::warn!(
                        "AI Model found at {:?} but application was compiled without AI support.",
                        model_path
                    );
                } else {
                    tracing::info!(
                        "AI Model not found at {:?} – AI support is disabled at compile time.",
                        model_path
                    );
                }
            }

            #[cfg(desktop)]
            {
                if services::pdfium_service::exists_in(&base_path) {
                    match services::pdfium_service::init(&base_path) {
                        Ok(_) => tracing::info!(
                            "pdfium library initialised from: {:?}",
                            services::pdfium_service::lib_path_in(&base_path)
                        ),
                        Err(e) => tracing::warn!("Failed to init pdfium: {}", e),
                    }
                } else {
                    tracing::info!(
                        "pdfium library not found in base_path – will prompt user to download."
                    );
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::analytics::get_analytics_consent,
            commands::analytics::set_analytics_consent,
            commands::stats::stats_record_session,
            commands::stats::stats_get_overview,
            commands::stats::stats_get_year,
            commands::stats::stats_clear_history,
            commands::platform::get_platform_capabilities,
            commands::platform::import_local_files,
            commands::cosmic::cosmic_find_server,
            commands::cosmic::cosmic_login,
            commands::cosmic::cosmic_oidc_begin,
            commands::cosmic::cosmic_oidc_poll,
            commands::cosmic::cosmic_list_servers,
            commands::cosmic::cosmic_refresh_server,
            commands::cosmic::cosmic_remove_server,
            commands::cosmic::cosmic_call,
            commands::cosmic::cosmic_offline_list,
            commands::cosmic::cosmic_offline_download,
            commands::cosmic::cosmic_offline_remove,
            commands::widget::set_widget,
            commands::opds::opds_list,
            commands::opds::opds_add,
            commands::opds::remote_add,
            commands::opds::remote_begin,
            commands::opds::remote_connect,
            commands::opds::remote_icloud,
            commands::opds::opds_remove,
            commands::opds::opds_browse,
            commands::opds::opds_download,
            commands::opds::opds_forget,
            commands::reviews::get_reviews,
            commands::care::list_backups,
            commands::care::create_backup,
            commands::care::restore_backup,
            commands::care::delete_backup,
            commands::care::save_backup_as,
            commands::care::import_backup,
            commands::care::find_duplicates,
            commands::care::get_duplicates,
            commands::care::remove_duplicates,
            commands::care::remove_repeated_pages,
            commands::reviews::save_review,
            commands::annotations::get_annotations,
            commands::annotations::save_annotation,
            commands::annotations::delete_annotation,
            commands::texts::get_page_text,
            commands::texts::save_page_text,
            commands::texts::get_text_coverage,
            commands::texts::search_text,
            commands::texts::translate_text,
            commands::texts::count_book_pages,
            commands::texts::get_book_page,
            commands::trackers::tracker_status,
            commands::trackers::tracker_begin,
            commands::trackers::tracker_links,
            commands::trackers::tracker_search,
            commands::trackers::tracker_link,
            commands::trackers::tracker_connect,
            commands::trackers::tracker_disconnect,
            commands::trackers::tracker_send_everything,
            commands::lists::get_lists,
            commands::lists::save_list,
            commands::lists::delete_list,
            commands::lists::import_cbl,
            commands::lists::export_cbl,
            commands::lists::save_cbl_file,
            commands::jellyfin::jellyfin_discover_server,
            commands::jellyfin::jellyfin_login,
            commands::jellyfin::jellyfin_quick_connect_start,
            commands::jellyfin::jellyfin_quick_connect_poll,
            commands::jellyfin::jellyfin_list_servers,
            commands::jellyfin::jellyfin_remove_server,
            commands::jellyfin::jellyfin_get_views,
            commands::jellyfin::jellyfin_get_items,
            commands::jellyfin::jellyfin_get_item,
            commands::jellyfin::jellyfin_get_resume,
            commands::jellyfin::jellyfin_set_played,
            commands::jellyfin::jellyfin_set_favorite,
            commands::jellyfin::jellyfin_report_progress,
            commands::jellyfin::jellyfin_report_fraction,
            commands::jellyfin::jellyfin_prepare_book,
            commands::jellyfin::jellyfin_clear_cache,
            commands::jellyfin::jellyfin_refresh_server,
            commands::open_file::take_pending_open_file,
            commands::jellyfin::jellyfin_offline_download,
            commands::jellyfin::jellyfin_offline_list,
            commands::jellyfin::jellyfin_offline_remove,
            commands::jellyfin::jellyfin_offline_flush,
            commands::sync::sync_start,
            commands::sync::sync_stop,
            commands::sync::sync_now,
            commands::sync::sync_auto,
            commands::sync::sync_status,
            commands::sync::sync_set_device_name,
            commands::sync::sync_peers,
            commands::sync::sync_probe,
            commands::sync::sync_pair,
            commands::sync::sync_forget,
            commands::sync::sync_run,
            commands::sync::sync_transfer,
            commands::sync::streaming_remote_books,
            commands::sync::streaming_remote_page,
            commands::sync::streaming_remote_progress,
            commands::sync::streaming_remote_panels,
            commands::profile::refresh_metadata_by_provider,
            commands::collectionner::fill_blank_images,
            commands::collectionner::insert_anilist_book,
            commands::collectionner::insert_marvel_book,
            commands::collectionner::insert_googlebooks_book,
            commands::collectionner::insert_openlibrary_book,
            commands::collectionner::insert_book_by_provider,
            commands::collectionner::refresh_metadata,
            commands::collectionner::get_folders_list,
            commands::collectionner::get_files_and_folders_list,
            #[cfg(desktop)]
            commands::collectionner::download_book_from_url,
            commands::collectionner::list_downloaded_items,
            commands::collectionner::insert_marvel_book_by_name,
            commands::collectionner::insert_anilist_book_by_name,
            commands::collectionner::insert_googlebooks_book_by_name,
            commands::collectionner::insert_openlibrary_book_by_name,
            commands::collectionner::insert_metron_book_by_name,
            commands::viewer::update_reading_progress,
            commands::viewer::unzip_book,
            commands::viewer::begin_book_pages,
            commands::viewer::save_book_page,
            commands::viewer::list_extracted_images,
            commands::viewer::list_images_in_directory,
            commands::viewer::is_directory,
            commands::viewer::path_exists,
            commands::viewer::read_text_file,
            commands::viewer::get_panels,
            commands::database::get_all_books,
            commands::database::get_book_by_id,
            commands::database::search_books,
            commands::database::get_books_by_series,
            commands::database::get_books_by_path,
            commands::database::delete_book,
            commands::database::update_book_status_all,
            commands::database::update_book_status_one,
            commands::database::update_fields,
            commands::database::toggle_favorite,
            commands::database::update_rating,
            commands::database::scan_all_libraries,
            commands::database::get_all_series,
            commands::database::get_series_by_id,
            commands::database::delete_series,
            commands::database::create_scan_path,
            commands::database::get_all_scan_paths,
            commands::database::delete_scan_path,
            commands::database::update_scan_path,
            commands::database::create_manual_book,
            commands::database::create_manual_series,
            commands::database::insert_new_book_by_provider,
            commands::database::get_bookmarks,
            commands::database::create_bookmark,
            commands::database::delete_bookmark,
            commands::database::get_field_schema,
            commands::settings::get_app_version,
            commands::settings::get_base_path,
            commands::settings::get_user_config,
            commands::settings::write_user_config,
            commands::settings::get_credential_definitions,
            commands::settings::get_api_credentials,
            commands::settings::save_api_credentials,
            commands::ai_model::check_ai_model,
            commands::ai_model::download_ai_model,
            #[cfg(desktop)]
            commands::ai_model::get_ai_models_status,
            #[cfg(desktop)]
            commands::ai_model::delete_ai_model,
            #[cfg(desktop)]
            commands::ai_model::delete_upscaler_model,
            commands::pdfium::check_pdfium,
            commands::pdfium::get_pdfium_platform_info,
            commands::pdfium::download_pdfium,
            #[cfg(desktop)]
            commands::updater::check_for_update,
            #[cfg(desktop)]
            commands::updater::install_update,
            #[cfg(desktop)]
            commands::updater::open_releases_page,
            #[cfg(desktop)]
            commands::updater::restart_app,
            commands::common::get_progress,
            commands::common::ping,
            commands::confero::confero_test_connection,
            commands::confero::confero_full_sync,
            commands::api::search_anilist,
            commands::api::marvel_search_only,
            commands::api::marvel_get_comics,
            commands::api::add_series_by_provider,
            commands::api::anilist_search_only,
            commands::api::googlebooks_get_comics,
            commands::api::openlibrary_get_comics,
            commands::api::metron_search_issues,
            commands::api::metron_search_series,
            commands::api::metron_get_comics,
            commands::api::metron_link_placeholder_to_path,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::open_marvel_unlimited_auth,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::get_marvel_unlimited_cookies,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::close_marvel_unlimited_auth,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::load_saved_marvel_unlimited_cookies,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::clear_saved_marvel_unlimited_cookies,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::has_saved_marvel_unlimited_cookies,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::search_marvel_unlimited_comics,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::search_marvel_unlimited_series,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::get_marvel_series_comics,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::get_marvel_comic_details,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::download_marvel_unlimited_comic,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::save_marvel_images,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::get_marvel_unlimited_download_progress,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::get_marvel_unlimited_new_comics,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::save_new_comics_cache,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::load_new_comics_cache,
            #[cfg(desktop)]
            downloaders::marvel_unlimited::insert_marvel_unlimited_book_to_db,
            #[cfg(desktop)]
            plugins::plugin_list,
            #[cfg(desktop)]
            plugins::plugin_inspect,
            #[cfg(desktop)]
            plugins::plugin_install,
            #[cfg(desktop)]
            plugins::plugin_remove,
            #[cfg(desktop)]
            plugins::plugin_set_enabled,
            #[cfg(desktop)]
            plugins::plugin_save_settings,
            #[cfg(desktop)]
            plugins::plugin_catalog,
            #[cfg(desktop)]
            plugins::plugin_included,
            #[cfg(desktop)]
            plugins::plugin_set_catalog,
            #[cfg(desktop)]
            plugins::plugin_browse,
            #[cfg(desktop)]
            plugins::plugin_details,
            #[cfg(desktop)]
            plugins::plugin_download,
            #[cfg(desktop)]
            downloaders::getcomics::search_getcomics,
            #[cfg(desktop)]
            downloaders::getcomics::get_getcomics_latest,
            #[cfg(desktop)]
            downloaders::getcomics::get_getcomics_detail,
            #[cfg(desktop)]
            downloaders::getcomics::download_getcomics,
            #[cfg(desktop)]
            downloaders::getcomics::save_getcomics_latest_cache,
            #[cfg(desktop)]
            downloaders::getcomics::load_getcomics_latest_cache,
            #[cfg(desktop)]
            downloaders::getcomics::insert_getcomics_book_to_db,
            #[cfg(desktop)]
            downloaders::dc_infinite::open_dc_infinite_auth,
            #[cfg(desktop)]
            downloaders::dc_infinite::get_dc_infinite_cookies,
            #[cfg(desktop)]
            downloaders::dc_infinite::close_dc_infinite_auth,
            #[cfg(desktop)]
            downloaders::dc_infinite::load_saved_dc_infinite_cookies,
            #[cfg(desktop)]
            downloaders::dc_infinite::clear_saved_dc_infinite_cookies,
            #[cfg(desktop)]
            downloaders::dc_infinite::has_saved_dc_infinite_cookies,
            #[cfg(desktop)]
            downloaders::dc_infinite::search_dc_infinite_comics,
            #[cfg(desktop)]
            downloaders::dc_infinite::search_dc_infinite_series,
            #[cfg(desktop)]
            downloaders::dc_infinite::get_dc_series_comics,
            #[cfg(desktop)]
            downloaders::dc_infinite::get_dc_comic_details,
            #[cfg(desktop)]
            downloaders::dc_infinite::download_dc_infinite_comic,
            #[cfg(desktop)]
            downloaders::dc_infinite::get_dc_infinite_download_progress,
            #[cfg(desktop)]
            downloaders::dc_infinite::get_dc_infinite_new_comics,
            #[cfg(desktop)]
            downloaders::dc_infinite::save_dc_new_comics_cache,
            #[cfg(desktop)]
            downloaders::dc_infinite::load_dc_new_comics_cache,
            #[cfg(desktop)]
            downloaders::dc_infinite::insert_dc_infinite_book_to_db,
            #[cfg(desktop)]
            downloaders::viz::open_viz_auth,
            #[cfg(desktop)]
            downloaders::viz::get_viz_cookies,
            #[cfg(desktop)]
            downloaders::viz::close_viz_auth,
            #[cfg(desktop)]
            downloaders::viz::load_saved_viz_cookies,
            #[cfg(desktop)]
            downloaders::viz::clear_saved_viz_cookies,
            #[cfg(desktop)]
            downloaders::viz::has_saved_viz_cookies,
            #[cfg(desktop)]
            downloaders::viz::search_viz_manga,
            #[cfg(desktop)]
            downloaders::viz::search_viz_series,
            #[cfg(desktop)]
            downloaders::viz::get_viz_series_chapters,
            #[cfg(desktop)]
            downloaders::viz::get_viz_chapter_details,
            #[cfg(desktop)]
            downloaders::viz::download_viz_chapter,
            #[cfg(desktop)]
            downloaders::viz::get_viz_download_progress,
            #[cfg(desktop)]
            downloaders::viz::get_viz_latest_chapters,
            #[cfg(desktop)]
            downloaders::viz::save_viz_latest_cache,
            #[cfg(desktop)]
            downloaders::viz::load_viz_latest_cache,
            #[cfg(desktop)]
            downloaders::viz::insert_viz_book_to_db,
            #[cfg(desktop)]
            commands::upscaler::check_upscaler_model,
            #[cfg(desktop)]
            commands::upscaler::download_upscaler_model,
            #[cfg(desktop)]
            commands::upscaler::upscale_page,
            #[cfg(desktop)]
            commands::upscaler::clear_upscale_cache,
            #[cfg(desktop)]
            commands::streaming::streaming_server_start,
            #[cfg(desktop)]
            commands::streaming::streaming_server_stop,
            #[cfg(desktop)]
            commands::streaming::streaming_server_status,
            #[cfg(desktop)]
            commands::streaming::streaming_server_get_ips,
            #[cfg(desktop)]
            commands::organizer::organizer_scan_folder,
            #[cfg(desktop)]
            commands::organizer::organizer_apply,
            #[cfg(desktop)]
            commands::organizer::organizer_check_disk_space,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                commands::analytics::on_exit(app);
            }
            #[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
            if let tauri::RunEvent::Opened { urls } = event {
                #[cfg(mobile)]
                if let Some(link) = urls.iter().find(|url| url.scheme() == "cosmiccomics") {
                    commands::widget::opened(app, link);
                    return;
                }
                if let Some(path) = urls
                    .iter()
                    .filter_map(|url| url.to_file_path().ok())
                    .find(|p| commands::open_file::openable(p))
                {
                    commands::open_file::open(app, &path);
                }
            }
            #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android")))]
            let _ = event;
        });
}
