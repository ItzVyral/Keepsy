//! Keepsy — Ultimate Media Manager (backend).

pub mod automations;
pub mod background;
pub mod database;
pub mod downloads;
pub mod error;
pub mod events;
pub mod filesystem;
pub mod integrations;
pub mod library;
pub mod logging;
pub mod metadata;
pub mod search;
pub mod settings;
pub mod state;
pub mod stats;
pub mod subtitles;

use tauri::Manager;

use crate::state::AppState;

#[tauri::command]
fn app_info(state: tauri::State<'_, AppState>) -> serde_json::Value {
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "dataDir": state.data_dir.to_string_lossy(),
        "logDir": state.log_dir.to_string_lossy(),
    })
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let log_dir = app.path().app_log_dir().unwrap_or_else(|_| data_dir.join("logs"));
            std::fs::create_dir_all(&data_dir)?;
            if let Some(guard) = logging::init(&log_dir) {
                // keep the non-blocking writer alive for the whole process
                app.manage(guard);
            }
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "Keepsy starting");

            let db_path = data_dir.join("keepsy.db");
            let (pool, settings) = tauri::async_runtime::block_on(async {
                let pool = database::connect(&db_path).await?;
                let settings = settings::load(&pool).await?;
                error::AppResult::Ok((pool, settings))
            })
            .map_err(|e| Box::new(std::io::Error::other(e.to_string())))?;

            app.manage(AppState::new(pool, settings, data_dir, log_dir).map_err(|e| Box::new(std::io::Error::other(e.to_string())))?);

            let handle = app.handle().clone();
            downloads::manager::spawn(handle.clone());
            automations::spawn_scheduler(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            // settings
            settings::settings_get,
            settings::settings_update,
            settings::settings_reset,
            // logs & files
            logging::logs_get,
            logging::logs_clear,
            filesystem::fs_disks,
            filesystem::fs_reveal,
            filesystem::fs_open_file,
            filesystem::fs_open_logs,
            // metadata & search
            metadata::media_details,
            metadata::media_season,
            metadata::media_toggle_favorite,
            metadata::media_favorites,
            metadata::media_history,
            metadata::media_history_clear,
            metadata::explore_sections,
            metadata::metadata_genres,
            search::search_media,
            search::search_suggest,
            // integrations
            integrations::integrations_list,
            integrations::integration_save,
            integrations::integration_test,
            integrations::arr::arr_options,
            integrations::arr::arr_add,
            integrations::local::extensions_local_status,
            integrations::local::extension_setup,
            // downloads
            downloads::releases::releases_search,
            downloads::releases::indexers_list,
            downloads::releases::indexers_test_all,
            downloads::releases::indexers_catalog,
            downloads::releases::indexer_add,
            downloads::releases::indexer_remove,
            downloads::releases::indexer_test,
            downloads::downloads_list,
            downloads::download_enqueue,
            downloads::download_action,
            downloads::download_set_limit,
            downloads::downloads_clear_history,
            downloads::downloads_client_status,
            // library
            library::library_roots,
            library::library_root_add,
            library::library_root_remove,
            library::library_scan,
            library::library_items,
            library::library_files,
            library::library_files_for,
            library::library_unmatched,
            library::library_missing_files,
            library::library_forget_missing,
            library::library_duplicates,
            library::library_missing_episodes,
            library::library_match,
            library::library_unmatch,
            library::library_set_episode,
            library::library_probe,
            library::library_probe_available,
            library::library_rename_preview,
            library::library_rename_apply,
            library::library_trash_file,
            // subtitles
            subtitles::subtitles_overview,
            subtitles::subtitles_search,
            subtitles::subtitles_download,
            // automations, stats, background
            automations::automations_refresh_servers,
            automations::calendar_upcoming,
            stats::stats_dashboard,
            stats::stats_detailed,
            background::background_next,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Keepsy");
}
