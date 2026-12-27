pub mod appearance;
pub mod backup;
pub mod commands;
pub mod db;
pub mod github;
pub mod gitinfo;
pub mod models;
pub mod repoicon;
pub mod scanner;
pub mod server;
pub mod tools;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::Manager;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            appearance::init();
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("repoloom.db");
            let db = db::Db::open(&db_path).map_err(std::io::Error::other)?;
            let state = commands::AppState {
                db: Arc::new(db),
                data_dir: data_dir.clone(),
                index_work: Default::default(),
                github: Default::default(),
                server: std::sync::Mutex::new(None),
            };
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_roots,
            commands::github_request,
            commands::github_cancel,
            commands::reset_data,
            commands::add_roots,
            commands::remove_root,
            commands::set_root_enabled,
            commands::list_repos,
            commands::list_repo_page,
            commands::repo_icon,
            commands::list_backup_repos,
            commands::list_backup_sources,
            commands::add_backup_source,
            commands::remove_backup_source,
            commands::backup_source_report,
            commands::backup_receive_setting,
            commands::apply_backup,
            commands::cancel_backup,
            commands::clone_from_source,
            commands::preview_backup_manifest,
            commands::save_backup_manifest,
            commands::link_backup,
            commands::convert_backup,
            commands::start_git_server,
            commands::stop_git_server,
            commands::git_server_status,
            commands::stats,
            commands::toggle_favorite,
            commands::set_notes,
            commands::remove_repo,
            commands::list_ignored,
            commands::unignore_path,
            commands::cancel_scan,
            commands::refresh_repo,
            commands::get_repo_detail,
            commands::open_repo,
            commands::scan,
            commands::doctor,
            commands::suggest_roots,
            commands::onboarding_done,
            commands::complete_onboarding,
            commands::app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
