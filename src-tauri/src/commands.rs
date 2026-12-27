use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use tauri::{AppHandle, Emitter, State};

use crate::backup::{self, BackupOptions};
use crate::db::Db;
use crate::github;
use crate::gitinfo;
use crate::models::{
    AppInfo, BackupProgress, BackupRepo, BackupReport, BackupSource, BackupSourceReport,
    BackupTargetKind, DoctorReport, GitServerStatus, IgnoredPath, Repo, RepoDetail, RepoPage,
    RepoQuery, Root, ScanSummary, Stats,
};
use crate::server::{self, ServerRuntime};
use crate::tools;
use crate::{now_ms, scanner};

pub struct AppState {
    pub db: Arc<Db>,
    pub data_dir: PathBuf,
    pub(crate) index_work: IndexWork,
    pub github: Arc<github::Service>,
    pub server: Mutex<Option<ServerRuntime>>,
}

enum IndexTask {
    Scan(Arc<AtomicBool>),
    Backup(Arc<AtomicBool>),
    Edit,
}

/// A scan or refresh must not publish stale rows after removal or reset.
/// The worker owns the task until it exits, including on errors. Ordinary
/// queries, notes and favorites can continue while it is doing filesystem I/O.
#[derive(Default)]
pub(crate) struct IndexWork(Mutex<Weak<IndexTask>>);

impl IndexWork {
    fn begin(&self, task: IndexTask) -> Result<Arc<IndexTask>, String> {
        let mut active = self.0.lock().map_err(|e| e.to_string())?;
        if let Some(current) = active.upgrade() {
            return Err(match *current {
                IndexTask::Scan(_) => "正在扫描，请先取消扫描或等待扫描结束",
                IndexTask::Backup(_) => "正在备份，请先停止备份或等待备份结束",
                IndexTask::Edit => "正在更新索引，请稍后重试",
            }
            .into());
        }
        let task = Arc::new(task);
        *active = Arc::downgrade(&task);
        Ok(task)
    }

    fn cancel_scan(&self) -> Result<(), String> {
        let active = self.0.lock().map_err(|e| e.to_string())?.upgrade();
        if let Some(IndexTask::Scan(cancel)) = active.as_deref() {
            cancel.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn cancel_backup(&self) -> Result<bool, String> {
        let active = self.0.lock().map_err(|e| e.to_string())?.upgrade();
        if let Some(IndexTask::Backup(cancel)) = active.as_deref() {
            cancel.store(true, Ordering::Relaxed);
            return Ok(true);
        }
        Ok(false)
    }
}

#[tauri::command]
pub async fn github_request(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
    request: github::Request,
) -> Result<serde_json::Value, String> {
    let edit = if matches!(request, github::Request::Clone { .. }) {
        Some(state.index_work.begin(IndexTask::Edit)?)
    } else {
        None
    };
    let db = state.db.clone();
    let service = state.github.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _edit = edit;
        service.execute(&db, account_id, request, &|status| {
            let _ = app.emit("github:progress", status);
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn github_cancel(state: State<'_, AppState>) -> Result<bool, String> {
    state.github.cancel()
}

#[tauri::command]
pub fn list_roots(state: State<'_, AppState>) -> Result<Vec<Root>, String> {
    state.db.list_roots()
}

#[tauri::command]
pub fn reset_data(state: State<'_, AppState>) -> Result<(), String> {
    let _edit = state.index_work.begin(IndexTask::Edit)?;
    let _github = state.github.begin()?;
    state.github.clear_session()?;
    state.db.reset_all()
}

#[tauri::command]
pub fn add_roots(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<Root>, String> {
    let _edit = state.index_work.begin(IndexTask::Edit)?;
    let mut added = Vec::new();
    let mut existing: HashSet<String> =
        state.db.list_roots()?.into_iter().map(|r| r.path).collect();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let canonical =
            std::fs::canonicalize(trimmed).unwrap_or_else(|_| Path::new(trimmed).to_path_buf());
        if !canonical.is_dir() {
            continue;
        }
        let value = canonical.to_string_lossy().into_owned();
        if !existing.insert(value.clone()) {
            continue;
        }
        added.push(state.db.add_root(&value, now_ms())?);
    }
    Ok(added)
}

#[tauri::command]
pub fn remove_root(state: State<'_, AppState>, id: i64, purge: bool) -> Result<(), String> {
    let _edit = state.index_work.begin(IndexTask::Edit)?;
    state.db.remove_root(id, purge)
}

#[tauri::command]
pub fn set_root_enabled(state: State<'_, AppState>, id: i64, enabled: bool) -> Result<(), String> {
    let _edit = state.index_work.begin(IndexTask::Edit)?;
    state.db.set_root_enabled(id, enabled)
}

#[tauri::command]
pub fn list_repos(
    state: State<'_, AppState>,
    query: Option<RepoQuery>,
) -> Result<Vec<Repo>, String> {
    state.db.list_repos(&query.unwrap_or_default())
}

#[tauri::command]
pub async fn list_repo_page(
    state: State<'_, AppState>,
    query: RepoQuery,
) -> Result<RepoPage, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.list_repo_page(&query))
        .await
        .map_err(|e| format!("读取仓库列表异常: {e}"))?
}

#[tauri::command]
pub async fn repo_icon(path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::repoicon::data_url_for(Path::new(&path)))
        .await
        .map_err(|e| format!("读取仓库图标异常: {e}"))
}

#[tauri::command]
pub async fn list_backup_repos(state: State<'_, AppState>) -> Result<Vec<BackupRepo>, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.list_backup_repos())
        .await
        .map_err(|e| format!("读取备份列表失败，{e}"))?
}

#[tauri::command]
pub fn list_backup_sources(state: State<'_, AppState>) -> Result<Vec<BackupSource>, String> {
    state.db.list_backup_sources()
}

#[tauri::command]
pub fn add_backup_source(
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<BackupSource, String> {
    let _job = state.index_work.begin(IndexTask::Edit)?;
    let original = Path::new(&path);
    if !original.is_dir() {
        return Err("备份目录不存在或不是文件夹".into());
    }
    let canonical = fs::canonicalize(original).unwrap_or_else(|_| original.to_path_buf());
    fs::read_dir(&canonical).map_err(|e| format!("无法读取备份目录，{e}"))?;

    let trimmed = name.trim();
    let name = if trimmed.is_empty() {
        canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "备份位置".into())
    } else {
        trimmed.to_string()
    };
    state
        .db
        .add_backup_source(&name, &canonical.to_string_lossy(), now_ms())
}

#[tauri::command]
pub fn remove_backup_source(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let _job = state.index_work.begin(IndexTask::Edit)?;
    state.db.remove_backup_source(id)
}

#[tauri::command]
pub async fn backup_source_report(
    state: State<'_, AppState>,
    id: i64,
) -> Result<BackupSourceReport, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let source = db
            .get_backup_source(id)?
            .ok_or_else(|| "备份位置不存在".to_string())?;
        backup::source_report(&db, &source)
    })
    .await
    .map_err(|e| format!("读取备份位置异常: {e}"))?
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn apply_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    source_id: i64,
    repo_ids: Option<Vec<i64>>,
    remote_name: String,
    target_kind: Option<BackupTargetKind>,
    push_mode: String,
    push_tags: bool,
    update_existing: bool,
    convert_non_bare: bool,
    adopt_existing: bool,
) -> Result<BackupReport, String> {
    let trimmed = backup::validate_remote_name(remote_name.trim())?;
    if !matches!(push_mode.as_str(), "all" | "current" | "none") {
        return Err("未知的推送模式".into());
    }

    let cancel = Arc::new(AtomicBool::new(false));
    let job = state.index_work.begin(IndexTask::Backup(cancel.clone()))?;
    if convert_non_bare {
        check_conversion_idle(&state)?;
    }
    let db = state.db.clone();
    let options = BackupOptions {
        remote_name: trimmed.to_string(),
        target_kind: target_kind.unwrap_or_default(),
        push_mode,
        push_tags,
        update_existing,
        convert_non_bare,
        adopt_existing,
    };

    tauri::async_runtime::spawn_blocking(move || {
        let _job = job;
        let source = db
            .get_backup_source(source_id)?
            .ok_or_else(|| "备份位置不存在".to_string())?;
        let mut repos = db.list_backup_repos()?;
        if let Some(ids) = repo_ids {
            let selected: HashSet<_> = ids.into_iter().collect();
            repos.retain(|repo| selected.contains(&repo.id));
            if repos.len() != selected.len() {
                return Err("所选仓库已变化，请重新打开备份面板核对".to_string());
            }
        }
        if repos.is_empty() {
            return Err("至少选择一个在管仓库".to_string());
        }
        let report = backup::apply_backup_until_cancelled(
            &db,
            &source,
            &repos,
            &options,
            &cancel,
            |index, total, result| {
                let _ = app.emit(
                    "backup:progress",
                    BackupProgress {
                        index,
                        total,
                        repo_name: result.repo_name.clone(),
                        status: result.status.clone(),
                        message: result.message.clone(),
                    },
                );
            },
        );
        Ok(report)
    })
    .await
    .map_err(|e| format!("备份线程异常: {e}"))?
}

#[tauri::command]
pub fn cancel_backup(state: State<'_, AppState>) -> Result<bool, String> {
    state.index_work.cancel_backup()
}

#[tauri::command]
pub fn start_git_server(
    state: State<'_, AppState>,
    source_id: i64,
    name: String,
    bind: String,
    port: u16,
    allow_write: bool,
) -> Result<GitServerStatus, String> {
    let source = state
        .db
        .get_backup_source(source_id)?
        .ok_or_else(|| "备份位置不存在".to_string())?;
    let mut guard = state.server.lock().map_err(|e| e.to_string())?;
    if guard.is_some() {
        return Err("已有 Git 服务在运行，请先停止".into());
    }
    let _job = state.index_work.begin(IndexTask::Edit)?;
    let runtime = server::start(&source, &name, &bind, port, allow_write)?;
    let status = runtime.status.clone();
    *guard = Some(runtime);
    Ok(status)
}

#[tauri::command]
pub fn stop_git_server(state: State<'_, AppState>) -> Result<GitServerStatus, String> {
    let mut guard = state.server.lock().map_err(|e| e.to_string())?;
    let status = match guard.take() {
        Some(runtime) => server::stop(runtime),
        None => GitServerStatus::default(),
    };
    Ok(status)
}

#[tauri::command]
pub fn git_server_status(state: State<'_, AppState>) -> Result<GitServerStatus, String> {
    let mut guard = state.server.lock().map_err(|e| e.to_string())?;
    if let Some(runtime) = guard.as_mut() {
        if runtime.has_exited() {
            guard.take();
            return Ok(GitServerStatus::default());
        }
        return Ok(runtime.status.clone());
    }
    Ok(GitServerStatus::default())
}

#[tauri::command]
pub async fn backup_receive_setting(
    state: State<'_, AppState>,
    source_id: i64,
    repo_path: String,
) -> Result<Option<String>, String> {
    let source = state
        .db
        .get_backup_source(source_id)?
        .ok_or_else(|| "备份位置不存在".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        backup::receive_setting(&source, Path::new(&repo_path))
    })
    .await
    .map_err(|e| format!("读取接收设置失败，{e}"))?
}

fn check_conversion_idle(state: &AppState) -> Result<(), String> {
    if state
        .server
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .is_some()
    {
        return Err("转换前请先停止内置 Git 服务".into());
    }
    Ok(())
}

async fn location_job<T: Send + 'static>(
    state: &AppState,
    source_id: i64,
    converting: bool,
    operation: impl FnOnce(&Db, &BackupSource) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let job = state.index_work.begin(IndexTask::Edit)?;
    if converting {
        check_conversion_idle(state)?;
    }
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _job = job;
        let source = db.get_backup_source(source_id)?.ok_or("备份位置不存在")?;
        operation(&db, &source)
    })
    .await
    .map_err(|e| format!("备份位置操作异常，{e}"))?
}

#[tauri::command]
pub async fn preview_backup_manifest(
    state: State<'_, AppState>,
    source_id: i64,
    options: backup::manifest::Options,
) -> Result<backup::manifest::Preview, String> {
    location_job(&state, source_id, false, move |db, source| {
        backup::manifest::preview(db, source, options)
    })
    .await
}

#[tauri::command]
pub async fn save_backup_manifest(
    state: State<'_, AppState>,
    source_id: i64,
    options: backup::manifest::Options,
    fingerprint: String,
) -> Result<(), String> {
    location_job(&state, source_id, false, move |db, source| {
        backup::manifest::save(db, source, options, &fingerprint)
    })
    .await
}

#[tauri::command]
pub async fn link_backup(
    state: State<'_, AppState>,
    source_id: i64,
    request: backup::Link,
) -> Result<(), String> {
    location_job(&state, source_id, false, move |db, source| {
        backup::link_repository(db, source, &request)
    })
    .await
}

#[tauri::command]
pub async fn clone_from_source(
    state: State<'_, AppState>,
    source_id: i64,
    request: backup::Restore,
) -> Result<String, String> {
    location_job(&state, source_id, false, move |_, source| {
        backup::restore_repository(source, &request)
    })
    .await
}

#[tauri::command]
pub async fn convert_backup(
    state: State<'_, AppState>,
    source_id: i64,
    request: backup::Convert,
) -> Result<backup::Converted, String> {
    location_job(&state, source_id, true, move |_, source| {
        backup::convert_repository(source, &request)
    })
    .await
}

#[tauri::command]
pub fn stats(state: State<'_, AppState>) -> Result<Stats, String> {
    state.db.stats()
}

#[tauri::command]
pub async fn doctor(state: State<'_, AppState>) -> Result<DoctorReport, String> {
    let db = state.db.clone();
    let data_dir = state.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || tools::run_checks(&db, &data_dir))
        .await
        .map_err(|e| format!("自检线程异常: {e}"))
}

#[tauri::command]
pub fn toggle_favorite(state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    state.db.toggle_favorite(id)
}

#[tauri::command]
pub fn set_notes(state: State<'_, AppState>, id: i64, notes: String) -> Result<(), String> {
    state.db.set_notes(id, &notes)
}

#[tauri::command]
pub fn list_ignored(state: State<'_, AppState>) -> Result<Vec<IgnoredPath>, String> {
    state.db.ignored_paths()
}

#[tauri::command]
pub fn unignore_path(state: State<'_, AppState>, path: String) -> Result<(), String> {
    state.db.unignore(&path)
}

fn path_inside_roots(path: &Path, roots: &[Root]) -> bool {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    roots.iter().any(|root| {
        let root_path = fs::canonicalize(&root.path).unwrap_or_else(|_| PathBuf::from(&root.path));
        target != root_path && target.starts_with(&root_path)
    })
}

fn remove_repo_blocking(db: &Db, id: i64, scope: &str) -> Result<(), String> {
    let repo = db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())?;
    let path = PathBuf::from(&repo.path);

    if scope != "index" {
        if !path.is_dir() {
            return Err("目录不存在，无法删除".to_string());
        }
        if !path_inside_roots(&path, &db.list_roots()?) {
            return Err("仓库不在任何已监控目录内，拒绝删除".to_string());
        }
    }

    match scope {
        "index" => {
            // Only drops RepoLoom's row; files on disk stay untouched.
        }
        "git" => {
            if repo.kind == "bare" {
                return Err("bare 仓库没有独立的 .git 目录，请使用“删除整个目录”".to_string());
            }
            let dot_git = path.join(".git");
            if dot_git.is_dir() {
                fs::remove_dir_all(&dot_git).map_err(|e| format!("删除 .git 失败: {e}"))?;
            } else if dot_git.is_file() {
                fs::remove_file(&dot_git).map_err(|e| format!("删除 .git 失败: {e}"))?;
            } else {
                return Err("没有找到 .git".to_string());
            }
        }
        "directory" => {
            fs::remove_dir_all(&path).map_err(|e| format!("删除目录失败: {e}"))?;
        }
        _ => return Err("未知的移除方式".to_string()),
    }

    db.forget_repo(id, scope, now_ms())
}

#[tauri::command]
pub async fn remove_repo(state: State<'_, AppState>, id: i64, scope: String) -> Result<(), String> {
    let edit = state.index_work.begin(IndexTask::Edit)?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _edit = edit;
        remove_repo_blocking(&db, id, &scope)
    })
    .await
    .map_err(|e| format!("移除线程异常: {e}"))?
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, AppState>) -> Result<(), String> {
    state.index_work.cancel_scan()
}

fn refresh_for(db: &Db, id: i64) -> Result<Repo, String> {
    let repo = db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())?;
    let path = Path::new(&repo.path);
    if let Some(root) = &repo.root_path
        && !Path::new(root).is_dir()
    {
        return Err("监控目录当前不可用，已保留原索引".into());
    }
    if let Some(probe) = gitinfo::probe(path) {
        db.upsert_many(&[(probe, repo.root_id)], now_ms())?;
    } else {
        let marker = if repo.kind == "bare" { "HEAD" } else { ".git" };
        if path.join(marker).try_exists().unwrap_or(true) {
            return Err("无法读取 Git 仓库，已保留原索引".into());
        }
        db.set_status(id, "missing")?;
    }
    db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())
}

#[tauri::command]
pub async fn refresh_repo(state: State<'_, AppState>, id: i64) -> Result<Repo, String> {
    let edit = state.index_work.begin(IndexTask::Edit)?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _edit = edit;
        refresh_for(&db, id)
    })
    .await
    .map_err(|e| format!("刷新线程异常: {e}"))?
}

fn detail_for(db: &Db, id: i64) -> Result<RepoDetail, String> {
    let mut repo = db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())?;
    let path = Path::new(&repo.path);
    let (remotes, branches, commits) = match gitinfo::resolve_git_dir(path) {
        Some((gitdir, kind)) => {
            let remotes = gitinfo::remotes(&gitdir);
            let branches = gitinfo::branches(path, &gitdir, &kind, repo.branch.as_deref());
            let commits = gitinfo::commits(path, &gitdir, &kind, 12);
            repo.branch_count = branches.len() as i64;
            repo.tag_count = gitinfo::tag_count(&gitdir, path, &kind);
            (remotes, branches, commits)
        }
        None => (Vec::new(), Vec::new(), Vec::new()),
    };

    Ok(RepoDetail {
        // Keep all four sizes from the same scan. Refresh explicitly to remeasure.
        disk_size: repo.git_bytes,
        repo,
        remotes,
        branches,
        commits,
    })
}

#[tauri::command]
pub async fn get_repo_detail(state: State<'_, AppState>, id: i64) -> Result<RepoDetail, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || detail_for(&db, id))
        .await
        .map_err(|e| format!("读取详情线程异常: {e}"))?
}

#[tauri::command]
pub fn open_repo(state: State<'_, AppState>, id: i64, mode: String) -> Result<(), String> {
    let repo = state
        .db
        .get_repo(id)?
        .ok_or_else(|| "仓库不存在".to_string())?;
    let path = Path::new(&repo.path);
    if !path.exists() {
        return Err("路径已不存在于磁盘上".to_string());
    }
    let path_str = repo.path.clone();
    open_repo_target(mode.as_str(), path, &path_str)
}

#[cfg(not(target_os = "windows"))]
fn open_repo_target(mode: &str, _path: &Path, path_str: &str) -> Result<(), String> {
    match mode {
        "finder" => {
            let status = tools::command("open")
                .arg("-R")
                .arg(path_str)
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                return Ok(());
            }
            Err("无法在 Finder 中打开".to_string())
        }
        "terminal" => {
            let status = tools::command("open")
                .args(["-a", "Terminal", path_str])
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                return Ok(());
            }
            Err("无法打开终端".to_string())
        }
        "editor" => {
            for app in ["Visual Studio Code", "Cursor", "Zed", "Sublime Text"] {
                let status = tools::command("open").args(["-a", app, path_str]).status();
                if let Ok(s) = status
                    && s.success()
                {
                    return Ok(());
                }
            }
            tools::command("open")
                .arg(path_str)
                .status()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Err("未知的打开方式".to_string()),
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn explorer_exe() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .map(|root| root.join("explorer.exe"))
        .unwrap_or_else(|| PathBuf::from("explorer.exe"))
}

#[cfg(target_os = "windows")]
fn open_repo_target(mode: &str, path: &Path, path_str: &str) -> Result<(), String> {
    match mode {
        "finder" => tools::command(explorer_exe())
            .arg(format!("/select,{path_str}"))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开资源管理器: {e}")),
        "terminal" => {
            if tools::command("wt")
                .args(["-d", path_str])
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
            {
                return Ok(());
            }
            tools::command("cmd")
                .args(["/C", "start", "", "cmd.exe", "/K"])
                .current_dir(path)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("无法打开终端: {e}"))
        }
        "editor" => {
            for app in ["code", "cursor", "zed"] {
                if tools::command("cmd")
                    .args(["/C", app, path_str])
                    .status()
                    .map(|status| status.success())
                    .unwrap_or(false)
                {
                    return Ok(());
                }
            }
            tools::command(explorer_exe())
                .arg(path_str)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("无法打开编辑器或资源管理器: {e}"))
        }
        _ => Err("未知的打开方式".to_string()),
    }
}

#[tauri::command]
pub async fn scan(
    app: AppHandle,
    state: State<'_, AppState>,
    root_ids: Option<Vec<i64>>,
    startup: Option<bool>,
) -> Result<ScanSummary, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let scan = state.index_work.begin(IndexTask::Scan(cancel.clone()))?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _scan = scan;
        let summary = scanner::scan_with_mode(
            &db,
            root_ids.as_deref(),
            &cancel,
            startup.unwrap_or(false),
            |progress| {
                let _ = app.emit("scan:progress", progress);
            },
        )?;
        let _ = app.emit("scan:finished", &summary);
        Ok(summary)
    })
    .await
    .map_err(|e| format!("扫描线程异常: {e}"))?
}

#[tauri::command]
pub fn suggest_roots() -> Vec<String> {
    let Some(home) = tools::home_dir() else {
        return Vec::new();
    };
    [
        "Documents",
        "Projects",
        "Developer",
        "code",
        "src",
        "repos",
        "work",
        "Desktop",
    ]
    .iter()
    .map(|name| home.join(name))
    .filter(|path| path.is_dir())
    .map(|path| path.to_string_lossy().into_owned())
    .collect()
}

#[tauri::command]
pub fn onboarding_done(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.db.get_setting("onboarded")?.as_deref() == Some("1"))
}

#[tauri::command]
pub fn complete_onboarding(state: State<'_, AppState>) -> Result<(), String> {
    state.db.set_setting("onboarded", "1")
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        home: tools::home_dir()
            .map(|home| home.to_string_lossy().into_owned())
            .unwrap_or_default(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_backup_is_isolated_and_keeps_exclusivity_until_the_worker_finishes() {
        let work = IndexWork::default();
        assert!(!work.cancel_backup().unwrap());
        let flag = Arc::new(AtomicBool::new(false));
        let job = work.begin(IndexTask::Backup(flag.clone())).unwrap();
        work.cancel_scan().unwrap();
        assert!(!flag.load(Ordering::Relaxed));
        assert!(work.cancel_backup().unwrap());
        assert!(flag.load(Ordering::Relaxed));
        assert!(work.begin(IndexTask::Edit).is_err());
        assert!(work.begin(IndexTask::Backup(Default::default())).is_err());
        drop(job);
        let next = Arc::new(AtomicBool::new(false));
        let _scan = work.begin(IndexTask::Scan(next.clone())).unwrap();
        assert!(!work.cancel_backup().unwrap());
        assert!(!next.load(Ordering::Relaxed));
    }

    #[test]
    fn index_writes_are_exclusive_until_the_last_worker_exits() {
        let work = IndexWork::default();
        let edit = work.begin(IndexTask::Edit).unwrap();
        let worker = edit.clone();
        drop(edit);
        assert!(work.begin(IndexTask::Edit).is_err());
        assert!(work.begin(IndexTask::Scan(Default::default())).is_err());
        work.cancel_scan().unwrap();
        assert!(work.begin(IndexTask::Edit).is_err());
        drop(worker);

        let flag = Arc::new(AtomicBool::new(false));
        let scan = work.begin(IndexTask::Scan(flag.clone())).unwrap();
        assert!(work.begin(IndexTask::Edit).is_err());
        assert!(work.begin(IndexTask::Scan(Default::default())).is_err());
        work.cancel_scan().unwrap();
        assert!(flag.load(Ordering::Relaxed));
        assert!(work.begin(IndexTask::Edit).is_err());
        drop(scan);

        work.cancel_scan().unwrap();
        let next = Arc::new(AtomicBool::new(false));
        let _scan = work.begin(IndexTask::Scan(next.clone())).unwrap();
        assert!(!next.load(Ordering::Relaxed));
    }
}
