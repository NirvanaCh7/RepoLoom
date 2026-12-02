pub mod appearance;
pub mod backup;
pub mod commands;
pub mod db;
pub mod gitinfo;
pub mod models;
pub mod repoicon;
pub mod scanner;
pub mod server;
pub mod tools;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tauri::Manager;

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
                scanning: Arc::new(AtomicBool::new(false)),
                cancel: Arc::new(AtomicBool::new(false)),
                server: std::sync::Mutex::new(None),
            };
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_roots,
            commands::reset_data,
            commands::add_roots,
            commands::remove_root,
            commands::set_root_enabled,
            commands::list_repos,
            commands::repo_icon,
            commands::list_backup_sources,
            commands::add_backup_source,
            commands::remove_backup_source,
            commands::backup_source_report,
            commands::apply_backup,
            commands::clone_from_source,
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
