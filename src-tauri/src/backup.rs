//! Local backup remotes with either bare storage or a checked-out worktree.

mod catalog;
mod convert;
pub use convert::{Convert, Converted, convert_repository};
pub mod manifest;
mod restore;
mod target;

pub use catalog::{Link, link_repository, source_report};
pub use restore::{Restore, clone_from_source, restore_repository};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::db::Db;
use crate::gitinfo::{self, git_path};
use crate::models::{BackupRepo, BackupReport, BackupResult, BackupSource, BackupTargetKind};
use crate::tools;
use crate::tools::backup_check::{self, RECEIVER, Support};

const PRUNE: &[&str] = &[
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    "out",
    ".git",
    ".cache",
    "Library",
];

fn git(args: &[&str], cwd: Option<&Path>) -> Result<std::process::Output, String> {
    let bin = tools::git_bin().ok_or_else(|| "未找到可用的 git".to_string())?;
    let mut cmd = tools::command(bin);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_CONFIG")
        .env("LC_ALL", "C");
    if let Some(dir) = cwd {
        cmd.arg("-C").arg(git_path(dir).as_ref());
    }
    cmd.args(args);
    cmd.output().map_err(|e| format!("执行 git 失败: {e}"))
}

fn git_out(args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let out = git(args, cwd)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("git {} 失败", args.join(" "))
        } else {
            err
        })
    }
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Install a staged directory only if the reviewed destination is still vacant.
fn install_dir(staging: &Path, dest: &Path) -> Result<(), String> {
    if fs::symlink_metadata(dest).is_ok() {
        return Err(format!("目标已存在，{}", dest.display()));
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let path = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|_| "路径无效");
        let (from, to) = (path(staging)?, path(dest)?);
        // SAFETY: both NUL-terminated paths remain alive for the call.
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
            return Err(format!("安装目录失败，{}", std::io::Error::last_os_error()));
        }
    }
    #[cfg(not(target_os = "macos"))]
    fs::rename(staging, dest).map_err(|e| format!("安装目录失败，{e}"))?;
    Ok(())
}

fn is_bare(path: &Path) -> bool {
    // Most directories are not repositories. Avoid launching Git in each one.
    path.join("HEAD").is_file()
        && path.join("objects").is_dir()
        && !is_worktree(path)
        && gitinfo::is_bare_repo(path)
}

fn is_worktree(path: &Path) -> bool {
    path.join(".git").exists()
}

/// Both kinds of remote are listed. Only bare repositories are exported by the server.
pub fn find_source_repos(root: &Path, max_depth: usize) -> Vec<(String, PathBuf, bool)> {
    // The server also validates bare repositories, but keeps its narrower
    // export depth and exclusions independent of the desktop catalog.
    discover_source(root, max_depth, false)
        .0
        .into_iter()
        .filter(|(_, path, bare)| !*bare || gitinfo::is_bare_repo(path))
        .collect()
}

type Repositories = Vec<(String, PathBuf, bool)>;

fn discover_source(root: &Path, max_depth: usize, catalog: bool) -> (Repositories, usize) {
    let mut found = Vec::new();
    let mut incomplete = 0;
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let worktree = is_worktree(&dir);
        let bare = !worktree && dir.join("HEAD").is_file() && dir.join("objects").is_dir();
        if bare || worktree {
            let name = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_end_matches(".git")
                .to_string();
            found.push((name, dir, bare));
            continue;
        }
        // A placeholder with missing metadata may be an incompletely synced bare repo.
        if dir.join("HEAD").is_file() && (dir.join("objects").exists() || dir.join("refs").exists())
        {
            incomplete += 1;
            continue;
        }
        if depth >= max_depth {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            incomplete += 1;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                incomplete += 1;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                incomplete += 1;
                continue;
            };
            if !kind.is_dir() || kind.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            // A project may itself be named "build" or "vendor". Never
            // descend into actual dependency trees just to find out.
            if !PRUNE.iter().any(|p| p.eq_ignore_ascii_case(&name))
                || (catalog && (is_worktree(&path) || path.join("HEAD").is_file()))
            {
                stack.push((path, depth + 1));
            }
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    (found, incomplete)
}

fn source_repository(source: &BackupSource, repo: &Path) -> Result<(PathBuf, bool), String> {
    let root = fs::canonicalize(&source.path).map_err(|_| "备份位置不可用".to_string())?;
    let from = fs::canonicalize(repo).map_err(|_| "源仓库不存在".to_string())?;
    if !from.starts_with(&root)
        || from.components().any(|c| {
            c.as_os_str()
                .eq_ignore_ascii_case(std::ffi::OsStr::new(".git"))
        })
    {
        return Err("只能选择当前备份位置内的仓库".into());
    }
    let bare = is_bare(&from);
    if !bare && (!is_worktree(&from) || target::check_worktree(&from).is_err()) {
        return Err("请选择裸仓库或带独立工作区的非裸仓库".into());
    }
    Ok((from, bare))
}

/// Read only the repository-local policy, never an inherited Git default.
pub fn receive_setting(source: &BackupSource, repo: &Path) -> Result<Option<String>, String> {
    let (path, bare) = source_repository(source, repo)?;
    if bare {
        return Err("裸仓库没有已检出的工作区，无需此设置".into());
    }
    target::receive_setting(&path)
}

pub(crate) fn validate_remote_name(trimmed: &str) -> Result<&str, String> {
    if trimmed.is_empty() {
        return Err("远端名称不能为空".into());
    }
    if trimmed.len() > 128
        || trimmed.starts_with(['-', '.'])
        || trimmed.ends_with(['.', '/'])
        || trimmed.contains("..")
        || trimmed.ends_with(".lock")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err("请使用有效的 Git 远端名称，例如 backup 或 backup-files".into());
    }
    Ok(trimmed)
}

impl BackupError {
    fn message(self) -> String {
        match self {
            Self::Conflict(s) | Self::Failed(s) => s,
        }
    }
}

fn sanitize_name(value: &str) -> String {
    let mut out: String = value
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    out = out.trim().to_string();
    if out.is_empty() || out.starts_with('.') {
        out = "repo".to_string();
    }
    out
}

pub struct BackupOptions {
    pub remote_name: String,
    pub target_kind: BackupTargetKind,
    pub push_mode: String,
    pub push_tags: bool,
    pub update_existing: bool,
    pub convert_non_bare: bool,
    pub adopt_existing: bool,
}

enum BackupError {
    Conflict(String),
    Failed(String),
}

impl From<String> for BackupError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

type BackupResultOf<T> = Result<T, BackupError>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PushOutcome {
    NoRefs,
    UpToDate,
    Updated,
}

struct BranchPlan {
    names: Vec<String>,
    initial: String,
    refspecs: Vec<String>,
}

impl BranchPlan {
    fn read(repo: &Path, options: &BackupOptions) -> BackupResultOf<Self> {
        let names: Vec<_> = git_out(
            &["for-each-ref", "--format=%(refname)", "refs/heads"],
            Some(repo),
        )?
        .lines()
        .filter_map(|line| line.strip_prefix("refs/heads/").map(String::from))
        .collect();
        let head = git_out(&["symbolic-ref", "--quiet", "HEAD"], Some(repo))
            .ok()
            .and_then(|r| r.trim_end().strip_prefix("refs/heads/").map(String::from));
        let initial = head
            .as_ref()
            .filter(|branch| names.is_empty() || names.contains(branch))
            .or_else(|| names.first())
            .cloned()
            .unwrap_or_else(|| "main".to_string());
        let mut refspecs = Vec::new();
        if options.push_mode != "none" && !names.is_empty() {
            match options.push_mode.as_str() {
                "current" => {
                    if head.as_ref().is_none_or(|branch| !names.contains(branch)) {
                        return Err(BackupError::Conflict(
                            "当前处于 detached HEAD 或分支尚无提交，无法只推送当前分支".into(),
                        ));
                    }
                    refspecs.push(format!("refs/heads/{initial}:refs/heads/{initial}"));
                }
                "all" => refspecs.push("refs/heads/*:refs/heads/*".to_string()),
                _ => return Err("未知的推送模式".to_string().into()),
            }
            if options.push_tags {
                refspecs.push("refs/tags/*:refs/tags/*".to_string());
            }
        }
        Ok(Self {
            names,
            initial,
            refspecs,
        })
    }

    fn includes(&self, branch: &str) -> bool {
        !self.refspecs.is_empty()
            && self.names.iter().any(|name| name == branch)
            && (self.refspecs[0].contains('*') || self.initial == branch)
    }

    fn push(&self, repo: &Path, remote: &str, dry_run: bool) -> Result<PushOutcome, String> {
        if self.refspecs.is_empty() {
            return Ok(PushOutcome::NoRefs);
        }
        // A single atomic push keeps branches and optional tags together.
        let mirror = format!("remote.{remote}.mirror=false");
        let mut args = Vec::new();
        if !dry_run {
            args.extend(["-c", &mirror]);
        }
        args.extend([
            "push",
            "--porcelain",
            "--atomic",
            "--no-follow-tags",
            "--recurse-submodules=no",
        ]);
        if dry_run {
            args.extend(["--dry-run", "--no-verify"]);
        }
        args.extend(["--", remote]);
        args.extend(self.refspecs.iter().map(String::as_str));
        let out = git(&args, Some(repo))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            let diagnostic = String::from_utf8_lossy(&out.stderr);
            let details = stdout
                .lines()
                .filter(|s| s.starts_with("!\t"))
                .take(3)
                .collect::<Vec<_>>();
            return Err(format!("{}\n{}", details.join("\n"), diagnostic.trim())
                .trim()
                .to_owned());
        }
        // Porcelain reports one tab-delimited status per ref. Only '=' means
        // that Git accepted the request without updating that ref.
        let mut refs = stdout
            .lines()
            .filter(|line| line.as_bytes().get(1) == Some(&b'\t'))
            .peekable();
        if refs.peek().is_none() {
            return Err("Git 没有返回分支推送结果，请核对目标仓库".into());
        }
        Ok(if refs.all(|line| line.starts_with('=')) {
            PushOutcome::UpToDate
        } else {
            PushOutcome::Updated
        })
    }
}

/// Resolve Git's effective URLs, including pushurl and URL rewriting. A named
/// remote with multiple destinations is unsuitable for a single local backup.
fn remote_path(repo: &Path, remote: &str, push: bool) -> BackupResultOf<Option<PathBuf>> {
    let mut args = vec!["remote", "get-url", "--all"];
    if push {
        args.push("--push");
    }
    args.extend(["--", remote]);
    let out = git(&args, Some(repo))?;
    if out.status.code() == Some(2) && !push {
        return Ok(None);
    }
    if !out.status.success() {
        return Err(format!("无法读取远端 {remote} 的地址").into());
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "远端地址编码无效".to_string())?;
    let mut urls = text.lines();
    let url = urls.next().unwrap_or_default();
    if urls.next().is_some() {
        return Err(BackupError::Conflict(format!(
            "远端 {remote} 配置了多个地址，已跳过"
        )));
    }
    let local = gitinfo::local_path_from_url(url)
        .ok_or_else(|| BackupError::Conflict(format!("远端 {remote} 使用非本地地址，已跳过")))?;
    Ok(Some(target::resolve_path(&repo.join(local))?))
}

fn verify_push_path(repo: &Path, remote: &str, expected: &Path) -> BackupResultOf<()> {
    if remote_path(repo, remote, true)?.as_deref() != Some(expected) {
        return Err(BackupError::Conflict(format!(
            "远端 {remote} 的推送地址与备份目标不一致，已跳过"
        )));
    }
    Ok(())
}

/// Preview the proposed address in command-local config. Git applies both
/// insteadOf and pushInsteadOf rules here, before we touch either repository.
/// get-url requires a persistent remote, so use the verbose listing for this check.
fn verify_proposed_remote(repo: &Path, remote: &str, dest: &Path) -> BackupResultOf<()> {
    let path = git_path(dest);
    let url = format!("remote.{remote}.url={path}");
    let listing = git_out(&["-c", &url, "remote", "--verbose"], Some(repo))?;
    let prefix = format!("{remote}\t");
    let mut rows = listing
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix));
    if rows.next() != Some(format!("{path} (fetch)").as_str())
        || rows.next() != Some(format!("{path} (push)").as_str())
        || rows.next().is_some()
    {
        return Err(BackupError::Conflict(format!(
            "Git 重写了远端 {remote} 的读取或推送地址，请核对 URL 重写规则，未创建远端"
        )));
    }
    Ok(())
}

/// Configure a receiver only when the local compatibility check reproduces
/// the issue. An existing custom receiver belongs to the user.
fn receiver_needed(repo: &Path, remote: &str, dest: &Path) -> BackupResultOf<bool> {
    if dest.as_os_str().as_encoded_bytes().is_ascii() {
        return Ok(false);
    }
    let bin = tools::git_bin().ok_or_else(|| "未找到 Git".to_string())?;
    match backup_check::detect(&bin, false) {
        Support::Native | Support::Inconclusive(_) => Ok(false),
        Support::Unsupported(_) => Err(BackupError::Conflict(
            "当前 Git 无法向此非裸仓库推送，请检查环境自检结果或选用纯英文路径".into(),
        )),
        Support::NeedsReceiver(_) => {
            let key = format!("remote.{remote}.receivepack");
            let current = git(&["config", "--get", &key], Some(repo))?;
            match current.status.code() {
                Some(1) => Ok(true),
                Some(0) if String::from_utf8_lossy(&current.stdout).trim_end() == RECEIVER => {
                    Ok(false)
                }
                Some(0) => Err(BackupError::Conflict(
                    "远端已有自定义接收命令，未替换。请使用其他远端名称".into(),
                )),
                _ => Err("读取远端接收命令失败".to_string().into()),
            }
        }
    }
}

fn update_db_remote(db: &Db, repo: &BackupRepo) {
    let Some((_name, url)) = gitinfo::primary_remote(Path::new(&repo.path)) else {
        return;
    };
    let (host, owner, name) = gitinfo::split_remote_url(&url);
    let _ = db.set_repo_remote(
        repo.id,
        Some(&url),
        host.as_deref(),
        owner.as_deref(),
        name.as_deref(),
    );
}

fn backup_one(
    db: &Db,
    source: &BackupSource,
    repo: &BackupRepo,
    single: bool,
    options: &BackupOptions,
    result: &mut BackupResult,
) -> BackupResultOf<()> {
    let path = Path::new(&repo.path);
    if gitinfo::resolve_git_dir(path).is_none() {
        return Err(BackupError::Conflict("仓库目录不存在或无法识别".into()));
    }
    let remote = &options.remote_name;
    let existing = remote_path(path, remote, false)?;
    if let Some(dest) = &existing {
        result.target = Some(dest.to_string_lossy().into_owned());
        if !options.update_existing {
            return Err(BackupError::Conflict(format!(
                "远端 {remote} 已存在，未更新"
            )));
        }
        verify_push_path(path, remote, dest)?;
    }
    let dest = target::destination(
        source,
        repo,
        existing.as_deref(),
        single,
        options.target_kind,
    )?;
    result.target = Some(dest.to_string_lossy().into_owned());
    if existing.is_none() {
        verify_proposed_remote(path, remote, &dest)?;
    }
    let configure_receiver =
        options.target_kind == BackupTargetKind::Worktree && receiver_needed(path, remote, &dest)?;
    let plan = BranchPlan::read(path, options)?;
    result.branch_count = plan.names.len() as i64;
    let ready = target::prepare(&dest, path, options, &plan)?;
    result.action = ready.action.into();
    result.message.clone_from(&ready.message);
    if existing.is_none() {
        git_out(
            &["remote", "add", "--", remote, &git_path(&dest)],
            Some(path),
        )
        .map_err(|e| format!("创建远端失败，{e}"))?;
        update_db_remote(db, repo);
        verify_push_path(path, remote, &dest)?;
    }
    if configure_receiver {
        let key = format!("remote.{remote}.receivepack");
        git_out(&["config", "--local", &key, RECEIVER], Some(path))?;
        result.message += "，已启用中文路径兼容模式";
    }
    let sent = ready.send(&dest, path, options, &plan)?;
    if ready.adopt && options.target_kind == BackupTargetKind::Worktree {
        result.message += "，已设置 receive.denyCurrentBranch=updateInstead";
    }
    if sent == PushOutcome::NoRefs {
        result.message += if options.push_mode == "none" {
            "，仅配置远端"
        } else {
            "，仓库尚无提交，未推送"
        };
        return Ok(());
    }
    if sent == PushOutcome::UpToDate {
        result.up_to_date = true;
        result.message += "，所选引用已是最新，无需更新";
        return Ok(());
    }
    result.pushed = true;
    result.message += if options.push_mode == "current" {
        "，已推送当前分支"
    } else {
        "，已推送全部分支"
    };
    if options.push_tags {
        result.message += "和标签";
    }
    if let Some(branch) = ready.branch {
        if plan.includes(&branch) {
            target::verify_checkout(&dest, &branch)?;
            result.message += &format!("，工作区已同步到 {branch}");
        } else {
            result.message += &format!("，工作区仍在 {branch}");
        }
    }
    Ok(())
}

pub fn apply_backup(
    db: &Db,
    source: &BackupSource,
    repos: &[BackupRepo],
    options: &BackupOptions,
    progress: impl FnMut(usize, usize, &BackupResult),
) -> BackupReport {
    apply_backup_until_cancelled(
        db,
        source,
        repos,
        options,
        &AtomicBool::new(false),
        progress,
    )
}

/// Finish the current repository as a unit. Never interrupt a conversion,
/// checkout or receive-pack while it may be updating the target.
pub fn apply_backup_until_cancelled(
    db: &Db,
    source: &BackupSource,
    repos: &[BackupRepo],
    options: &BackupOptions,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, usize, &BackupResult),
) -> BackupReport {
    let mut report = BackupReport {
        source_id: source.id,
        source_name: source.name.clone(),
        remote_name: options.remote_name.clone(),
        target_kind: options.target_kind,
        push_mode: options.push_mode.clone(),
        results: Vec::with_capacity(repos.len()),
        pending_repo_ids: Vec::new(),
        created: 0,
        converted: 0,
        pushed: 0,
        up_to_date: 0,
        skipped: 0,
        failed: 0,
    };
    for (idx, repo) in repos.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.pending_repo_ids = repos[idx..].iter().map(|item| item.id).collect();
            break;
        }
        let mut result = BackupResult {
            repo_id: repo.id,
            repo_name: repo.name.clone(),
            target: None,
            remote_name: options.remote_name.clone(),
            status: "ok".into(),
            action: "updated".into(),
            message: String::new(),
            pushed: false,
            up_to_date: false,
            branch_count: 0,
        };
        let outcome = backup_one(db, source, repo, repos.len() == 1, options, &mut result);
        match result.action.as_str() {
            "created" => report.created += 1,
            "converted" => report.converted += 1,
            _ => {}
        }
        report.pushed += i64::from(result.pushed);
        report.up_to_date += i64::from(result.up_to_date);
        if let Err(error) = outcome {
            let reason = match error {
                BackupError::Conflict(reason) => {
                    result.status = "skipped".into();
                    result.action = "conflict".into();
                    report.skipped += 1;
                    reason
                }
                BackupError::Failed(reason) => {
                    result.status = "failed".into();
                    result.action = "error".into();
                    report.failed += 1;
                    reason
                }
            };
            if !result.message.is_empty() {
                result.message += "。";
            }
            result.message += &reason;
        }
        progress(idx + 1, repos.len(), &result);
        report.results.push(result);
    }
    report
}
