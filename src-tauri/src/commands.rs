use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use tauri::{AppHandle, Emitter, State};

use crate::backup::{self, BackupOptions};
use crate::db::Db;
use crate::gitinfo::{self, Probe};
use crate::models::{
    AppInfo, BackupProgress, BackupReport, BackupSource, BackupSourceReport, BranchInfo,
    CommitInfo, DoctorReport, GitServerStatus, IgnoredPath, Remote, Repo, RepoDetail, RepoQuery,
    Root, ScanProgress, ScanSummary, Stats,
};
use crate::scanner;
use crate::server::{self, ServerRuntime};
use crate::tools;

pub struct AppState {
    pub db: Arc<Db>,
    pub data_dir: PathBuf,
    pub scanning: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub server: Mutex<Option<ServerRuntime>>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub fn list_roots(state: State<'_, AppState>) -> Result<Vec<Root>, String> {
    state.db.list_roots()
}

#[tauri::command]
pub fn reset_data(state: State<'_, AppState>) -> Result<(), String> {
    if state.scanning.load(Ordering::SeqCst) {
        return Err("正在扫描，请先停止扫描再清空数据".into());
    }
    state.db.reset_all()
}

#[tauri::command]
pub fn add_roots(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<Root>, String> {
    let mut added = Vec::new();
    let existing: Vec<String> = state.db.list_roots()?.into_iter().map(|r| r.path).collect();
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
        if existing.iter().any(|p| p == &value) {
            continue;
        }
        added.push(state.db.add_root(&value, now_ms())?);
    }
    Ok(added)
}

#[tauri::command]
pub fn remove_root(state: State<'_, AppState>, id: i64, purge: bool) -> Result<(), String> {
    state.db.remove_root(id, purge)
}

#[tauri::command]
pub fn set_root_enabled(state: State<'_, AppState>, id: i64, enabled: bool) -> Result<(), String> {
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
pub fn repo_icon(path: String) -> Result<Option<String>, String> {
    let repo = Path::new(&path);
    if !repo.is_dir() {
        return Ok(None);
    }
    Ok(crate::repoicon::data_url_for(repo))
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
    let original = Path::new(&path);
    if !original.is_dir() {
        return Err("备份目录不存在或不是文件夹".into());
    }
    let canonical = fs::canonicalize(original).unwrap_or_else(|_| original.to_path_buf());
    let probe = canonical.join(".repoloom-write-test");
    fs::write(&probe, b"ok").map_err(|e| format!("目录不可写: {e}"))?;
    let _ = fs::remove_file(&probe);

    let trimmed = name.trim();
    let name = if trimmed.is_empty() {
        canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "备份源".into())
    } else {
        trimmed.to_string()
    };
    state
        .db
        .add_backup_source(&name, &canonical.to_string_lossy(), now_ms())
}

#[tauri::command]
pub fn remove_backup_source(state: State<'_, AppState>, id: i64) -> Result<(), String> {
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
            .ok_or_else(|| "备份源不存在".to_string())?;
        backup::source_report(&db, &source)
    })
    .await
    .map_err(|e| format!("读取备份源异常: {e}"))?
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn apply_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    source_id: i64,
    repo_ids: Option<Vec<i64>>,
    remote_name: String,
    push_mode: String,
    push_tags: bool,
    update_existing: bool,
    convert_non_bare: bool,
    adopt_existing: bool,
) -> Result<BackupReport, String> {
    let trimmed = remote_name.trim();
    if trimmed.is_empty() {
        return Err("远端名称不能为空".into());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err("远端名称只能使用字母、数字、点、横线和下划线".into());
    }
    if !matches!(push_mode.as_str(), "all" | "current" | "none") {
        return Err("未知的推送模式".into());
    }

    let db = state.db.clone();
    let source = db
        .get_backup_source(source_id)?
        .ok_or_else(|| "备份源不存在".to_string())?;
    let repos: Vec<Repo> = match repo_ids {
        Some(ids) => {
            let mut selected = Vec::new();
            for id in ids {
                if let Some(repo) = db.get_repo(id)?
                    && repo.status == "active"
                {
                    selected.push(repo);
                }
            }
            selected
        }
        None => db.list_repos(&RepoQuery {
            status: Some("active".into()),
            limit: Some(5000),
            ..Default::default()
        })?,
    };

    let options = BackupOptions {
        remote_name: trimmed.to_string(),
        push_mode,
        push_tags,
        update_existing,
        convert_non_bare,
        adopt_existing,
    };

    tauri::async_runtime::spawn_blocking(move || {
        let total = repos.len();
        let report =
            backup::apply_backup(&db, &source, &repos, &options, |index, _total, result| {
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
            });
        Ok(report)
    })
    .await
    .map_err(|e| format!("备份线程异常: {e}"))?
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
        .ok_or_else(|| "备份源不存在".to_string())?;
    let mut guard = state.server.lock().map_err(|e| e.to_string())?;
    if guard.is_some() {
        return Err("已有 Git 服务在运行，请先停止".into());
    }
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
pub async fn clone_from_source(
    state: State<'_, AppState>,
    source_id: i64,
    repo_path: String,
    dest_parent: String,
) -> Result<String, String> {
    let source = state
        .db
        .get_backup_source(source_id)?
        .ok_or_else(|| "备份源不存在".to_string())?;
    let repo = PathBuf::from(&repo_path);
    let source_root =
        std::fs::canonicalize(&source.path).unwrap_or_else(|_| PathBuf::from(&source.path));
    let repo_canon = std::fs::canonicalize(&repo).unwrap_or(repo.clone());
    if !repo_canon.starts_with(&source_root) {
        return Err("只能从当前备份源克隆".into());
    }
    if !gitinfo::is_bare_repo(&repo_canon) {
        return Err("源仓库不是 bare，无法作为克隆源".into());
    }
    let parent = PathBuf::from(&dest_parent);
    if !parent.is_dir() {
        return Err("目标目录不存在".into());
    }
    let name = repo_canon
        .file_name()
        .map(|n| n.to_string_lossy().trim_end_matches(".git").to_string())
        .unwrap_or_else(|| "repo".into());
    let target = parent.join(&name);
    if target.exists() {
        return Err(format!("目标已存在：{}", target.display()));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let bin = tools::git_bin().ok_or_else(|| "未找到可用的 git".to_string())?;
        let out = Command::new(bin)
            .arg("clone")
            .arg(&repo_canon)
            .arg(&target)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|e| format!("克隆失败: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(target.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| format!("克隆线程异常: {e}"))?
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
    let repo = state
        .db
        .get_repo(id)?
        .ok_or_else(|| "仓库不存在".to_string())?;
    let next = !repo.favorite;
    state.db.set_favorite(id, next)?;
    Ok(next)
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
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || remove_repo_blocking(&db, id, &scope))
        .await
        .map_err(|e| format!("移除线程异常: {e}"))?
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

fn refresh_for(db: &Db, id: i64) -> Result<Repo, String> {
    let repo = db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())?;
    let path = Path::new(&repo.path);
    if !path.is_dir() {
        db.set_status(id, "missing")?;
        return db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string());
    }
    match gitinfo::probe(path) {
        Some(probe) => {
            db.upsert_many(&[(probe, repo.root_id)], now_ms())?;
        }
        None => {
            db.set_status(id, "missing")?;
        }
    }
    db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())
}

#[tauri::command]
pub async fn refresh_repo(state: State<'_, AppState>, id: i64) -> Result<Repo, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || refresh_for(&db, id))
        .await
        .map_err(|e| format!("刷新线程异常: {e}"))?
}

fn detail_for(db: &Db, id: i64) -> Result<RepoDetail, String> {
    let repo = db.get_repo(id)?.ok_or_else(|| "仓库不存在".to_string())?;
    let path = Path::new(&repo.path);

    let (remotes, branches, commits, disk_size): (
        Vec<Remote>,
        Vec<BranchInfo>,
        Vec<CommitInfo>,
        i64,
    ) = match gitinfo::resolve_git_dir(path) {
        Some((gitdir, kind)) => {
            let remotes = gitinfo::remotes(&gitdir);
            let branches = gitinfo::branches(path, &gitdir, &kind, repo.branch.as_deref());
            let commits = gitinfo::commits(path, &gitdir, &kind, 12);
            let disk_size = gitinfo::dir_size(&gitdir) as i64;
            db.set_metrics(
                id,
                branches.len() as i64,
                gitinfo::tag_count(&gitdir, path, &kind),
                disk_size,
            )?;
            (remotes, branches, commits, disk_size)
        }
        None => (Vec::new(), Vec::new(), Vec::new(), repo.git_bytes),
    };

    let refreshed = db.get_repo(id)?.unwrap_or(repo);
    Ok(RepoDetail {
        repo: refreshed,
        remotes,
        branches,
        commits,
        disk_size,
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
            let status = Command::new("open")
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
            let status = Command::new("open")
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
                let status = Command::new("open").args(["-a", app, path_str]).status();
                if let Ok(s) = status
                    && s.success()
                {
                    return Ok(());
                }
            }
            Command::new("open")
                .arg(path_str)
                .status()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Err("未知的打开方式".to_string()),
    }
}

#[cfg(target_os = "windows")]
fn explorer_exe() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .map(|root| root.join("explorer.exe"))
        .unwrap_or_else(|| PathBuf::from("explorer.exe"))
}

#[cfg(target_os = "windows")]
fn open_repo_target(mode: &str, path: &Path, path_str: &str) -> Result<(), String> {
    match mode {
        "finder" => Command::new(explorer_exe())
            .arg(format!("/select,{path_str}"))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开资源管理器: {e}")),
        "terminal" => {
            if Command::new("wt")
                .args(["-d", path_str])
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
            {
                return Ok(());
            }
            Command::new("cmd")
                .args(["/C", "start", "", "cmd.exe", "/K"])
                .current_dir(path)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("无法打开终端: {e}"))
        }
        "editor" => {
            for app in ["code", "cursor", "zed"] {
                if Command::new("cmd")
                    .args(["/C", app, path_str])
                    .status()
                    .map(|status| status.success())
                    .unwrap_or(false)
                {
                    return Ok(());
                }
            }
            Command::new(explorer_exe())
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
) -> Result<ScanSummary, String> {
    if state.scanning.swap(true, Ordering::SeqCst) {
        return Err("已有扫描任务正在进行".to_string());
    }
    state.cancel.store(false, Ordering::SeqCst);

    let db = state.db.clone();
    let scanning = state.scanning.clone();
    let cancel = state.cancel.clone();
    let handle = app.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let outcome = do_scan(&handle, db, root_ids, cancel);
        scanning.store(false, Ordering::SeqCst);
        outcome
    })
    .await;

    state.scanning.store(false, Ordering::SeqCst);
    result.map_err(|e| format!("扫描线程异常: {e}"))?
}

fn do_scan(
    app: &AppHandle,
    db: Arc<Db>,
    root_ids: Option<Vec<i64>>,
    cancel: Arc<AtomicBool>,
) -> Result<ScanSummary, String> {
    if tools::git_bin().is_none() {
        return Err(
            "未找到可用的 git，无法读取仓库信息。请打开“环境自检”查看修复建议。".to_string(),
        );
    }
    let started = Instant::now();
    let started_ms = now_ms();

    let all_roots = db.list_roots()?;
    let selected: Vec<Root> = all_roots
        .into_iter()
        .filter(|r| {
            root_ids
                .as_ref()
                .map(|ids| ids.contains(&r.id))
                .unwrap_or(r.enabled)
        })
        .collect();

    if selected.is_empty() {
        return Err("没有可扫描的目录，请先添加一个目录".to_string());
    }

    let ignored = db.ignored_set()?;
    let mut found_paths: HashSet<String> = HashSet::new();
    let mut probes: Vec<(Probe, Option<i64>)> = Vec::new();
    let scanned_root_ids: Vec<i64> = selected.iter().map(|r| r.id).collect();

    for root in &selected {
        let root_path = Path::new(&root.path);
        let _ = app.emit(
            "scan:progress",
            ScanProgress {
                phase: "discover".into(),
                root: Some(root.path.clone()),
                current: 0,
                total: 0,
                repo: None,
            },
        );

        let mut paths = scanner::discover(root_path, 10, &cancel);
        paths.retain(|path| !ignored.contains(path.to_string_lossy().as_ref()));
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let total = paths.len();
        let counter = AtomicUsize::new(0);

        let collected: Vec<Probe> = paths
            .par_iter()
            .filter_map(|path| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let probe = gitinfo::probe(path);
                let done = counter.fetch_add(1, Ordering::Relaxed) + 1;
                if done.is_multiple_of(15) || done == total {
                    let _ = app.emit(
                        "scan:progress",
                        ScanProgress {
                            phase: "probe".into(),
                            root: Some(root.path.clone()),
                            current: done,
                            total,
                            repo: Some(path.to_string_lossy().into_owned()),
                        },
                    );
                }
                probe
            })
            .collect();

        for probe in collected {
            found_paths.insert(probe.path.clone());
            probes.push((probe, Some(root.id)));
        }
        db.touch_root_scan(root.id, now_ms())?;
    }

    let (added, updated) = if probes.is_empty() {
        (0, 0)
    } else {
        db.upsert_many(&probes, started_ms)?
    };
    let missing = db.mark_missing(&scanned_root_ids, &found_paths)?;

    let duration_ms = started.elapsed().as_millis() as i64;
    let canceled = cancel.load(Ordering::Relaxed);
    db.record_scan(
        started_ms,
        duration_ms,
        &scanned_root_ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(","),
        added,
        updated,
        missing,
    )?;

    let summary = ScanSummary {
        added,
        updated,
        missing,
        found: probes.len() as i64,
        duration_ms: duration_ms as u64,
        canceled,
    };
    let _ = app.emit(
        "scan:progress",
        ScanProgress {
            phase: "done".into(),
            root: None,
            current: probes.len(),
            total: probes.len(),
            repo: None,
        },
    );
    let _ = app.emit("scan:finished", &summary);
    Ok(summary)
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
