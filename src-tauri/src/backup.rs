//! Backup destinations: create bare remotes, optionally convert a work tree,
//! push branches, and reconcile a source against the monitored repositories.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::Db;
use crate::gitinfo;
use crate::models::{
    BackupReport, BackupResult, BackupSource, BackupSourceReport, Repo, SourceRepo,
};
use crate::tools;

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
    let mut cmd = Command::new(bin);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .env("LC_ALL", "C");
    if let Some(dir) = cwd {
        cmd.arg("-C").arg(dir);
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

fn is_bare(path: &Path) -> bool {
    if gitinfo::is_bare_repo(path) {
        return true;
    }
    // A bare repository always has HEAD + objects and no .git entry.
    path.join("HEAD").is_file()
        && path.join("objects").is_dir()
        && !path.join(".git").exists()
        && fs::read_to_string(path.join("config"))
            .map(|config| {
                config
                    .lines()
                    .any(|line| line.trim().replace(' ', "") == "bare=true")
            })
            .unwrap_or(false)
}

fn is_worktree(path: &Path) -> bool {
    path.join(".git").exists()
}

/// Recursively find repositories under a backup source. Work trees are included
/// so the UI can warn about non-bare targets, but only bare ones are usable.
pub fn find_source_repos(root: &Path, max_depth: usize) -> Vec<(String, PathBuf, bool)> {
    fn name_of(path: &Path) -> String {
        path.file_name()
            .map(|n| n.to_string_lossy().trim_end_matches(".git").to_string())
            .unwrap_or_else(|| path.to_string_lossy().into_owned())
    }

    let mut found = Vec::new();
    if !root.is_dir() {
        return found;
    }
    if is_bare(root) || is_worktree(root) {
        found.push((name_of(root), root.to_path_buf(), is_bare(root)));
        return found;
    }

    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth >= max_depth {
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        let mut children = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() || !file_type.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || PRUNE.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let bare = is_bare(&path);
            if bare || is_worktree(&path) {
                found.push((name_of(&path), path, bare));
            } else {
                children.push(path);
            }
        }
        children.sort();
        for child in children.into_iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

pub fn source_report(db: &Db, source: &BackupSource) -> Result<BackupSourceReport, String> {
    let found = find_source_repos(Path::new(&source.path), 3);
    let repos = db.list_repos(&crate::models::RepoQuery {
        status: Some("active".into()),
        limit: Some(5000),
        ..Default::default()
    })?;

    let mut targets: HashMap<PathBuf, usize> = HashMap::new();
    for (idx, (_, path, _bare)) in found.iter().enumerate() {
        targets.insert(canonical(path), idx);
    }

    let mut matched_ids = vec![None; found.len()];
    let mut matched_repo = vec![None; found.len()];
    let mut monitored_without_source = 0i64;

    for repo in &repos {
        let Some((gitdir, _)) = gitinfo::resolve_git_dir(Path::new(&repo.path)) else {
            monitored_without_source += 1;
            continue;
        };
        let remotes = gitinfo::parse_remotes(&gitdir);
        let mut has_source = false;
        for (_name, url) in &remotes {
            let Some(local) = gitinfo::local_path_from_url(url) else {
                continue;
            };
            let local = canonical(&local);
            if let Some(idx) = targets.get(&local) {
                has_source = true;
                matched_ids[*idx] = Some(repo.id);
                matched_repo[*idx] = Some(repo.clone());
                break;
            }
        }
        if !has_source {
            monitored_without_source += 1;
        }
    }

    let mut rows = Vec::with_capacity(found.len());
    let mut matched = 0i64;
    for (idx, (name, path, bare)) in found.into_iter().enumerate() {
        let repo = matched_repo[idx].clone();
        if repo.is_some() {
            matched += 1;
        }
        rows.push(SourceRepo {
            name,
            path: path.to_string_lossy().into_owned(),
            bare,
            matched_repo_id: matched_ids[idx].or_else(|| repo.as_ref().map(|r| r.id)),
            matched_repo_name: repo.as_ref().map(|r| r.name.clone()),
            matched_repo_path: repo.as_ref().map(|r| r.path.clone()),
        });
    }
    let unmatched = rows.len() as i64 - matched;
    Ok(BackupSourceReport {
        source: BackupSource {
            repo_count: rows.len() as i64,
            ..source.clone()
        },
        repos: rows,
        matched,
        unmatched,
        monitored_without_source,
    })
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
    if out.is_empty() {
        out = "repo".to_string();
    }
    out
}

fn marker(gitdir: &Path) -> Option<String> {
    let out = git(&["config", "repoloom.sourceRepo"], Some(gitdir)).ok()?;
    if !out.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn set_marker(gitdir: &Path, repo_path: &Path) -> Result<(), String> {
    let value = canonical(repo_path).to_string_lossy().into_owned();
    git_out(&["config", "repoloom.sourceRepo", &value], Some(gitdir))?;
    Ok(())
}

fn init_bare(target: &Path) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    git_out(&["init", "--bare", &target.to_string_lossy()], None).map(|_| ())
}

fn unique_sibling(target: &Path, suffix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "repo".into());
    target.with_file_name(format!(".{name}.{suffix}-{stamp}"))
}

struct BareOutcome {
    message: String,
    kind: &'static str,
}

/// Create a bare repository or convert an existing work tree. The original
/// work tree is renamed, never deleted, so conversion is reversible.
fn ensure_bare(
    target: &Path,
    repo: &Repo,
    convert: bool,
    adopt: bool,
) -> Result<BareOutcome, String> {
    if target.exists() {
        if is_bare(target) {
            match marker(target) {
                Some(existing)
                    if canonical(Path::new(&existing)) == canonical(Path::new(&repo.path)) =>
                {
                    return Ok(BareOutcome {
                        message: "复用已有 bare 仓库".into(),
                        kind: "reused",
                    });
                }
                Some(existing) => {
                    return Err(format!("目标 bare 仓库属于另一个仓库：{existing}"));
                }
                None if adopt => {
                    set_marker(target, Path::new(&repo.path))?;
                    return Ok(BareOutcome {
                        message: "复用已有 bare 仓库".into(),
                        kind: "reused",
                    });
                }
                None => {
                    return Err(
                        "目标已是 bare 仓库，但不是 RepoLoom 创建的；勾选“复用已有 bare”后再试"
                            .into(),
                    );
                }
            }
        }

        if is_worktree(target) {
            if !convert {
                return Err("目标是普通工作区，不是 bare；勾选“非 bare 自动转换”后再试".into());
            }
            let staging = unique_sibling(target, "repoloom-bare");
            let original = unique_sibling(target, "worktree");
            let clone = git_out(
                &[
                    "clone",
                    "--bare",
                    &target.to_string_lossy(),
                    &staging.to_string_lossy(),
                ],
                None,
            );
            if let Err(error) = clone {
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("转换为 bare 失败（源工作区不可读？）：{error}"));
            }
            fs::rename(target, &original).map_err(|e| {
                let _ = fs::remove_dir_all(&staging);
                format!("移动原工作区失败: {e}")
            })?;
            if let Err(error) = fs::rename(&staging, target) {
                let _ = fs::rename(&original, target);
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("安装 bare 仓库失败: {error}"));
            }
            set_marker(target, Path::new(&repo.path))?;
            return Ok(BareOutcome {
                message: format!(
                    "已转换为 bare；原工作区保留在 {}",
                    original.to_string_lossy()
                ),
                kind: "converted",
            });
        }

        let empty = fs::read_dir(target)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if empty {
            init_bare(target)?;
            set_marker(target, Path::new(&repo.path))?;
            return Ok(BareOutcome {
                message: "在空目录创建 bare 仓库".into(),
                kind: "created",
            });
        }
        return Err("目标目录非空且不是 Git 仓库，已跳过".into());
    }

    init_bare(target)?;
    set_marker(target, Path::new(&repo.path))?;
    Ok(BareOutcome {
        message: "已创建 bare 仓库".into(),
        kind: "created",
    })
}

fn branch_count(repo: &Path) -> i64 {
    git_out(
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
        Some(repo),
    )
    .map(|out| out.lines().filter(|line| !line.trim().is_empty()).count() as i64)
    .unwrap_or(0)
}

fn current_branch(repo: &Path) -> Option<String> {
    let out = git_out(&["symbolic-ref", "--quiet", "--short", "HEAD"], Some(repo)).ok()?;
    let branch = out.trim().to_string();
    (!branch.is_empty()).then_some(branch)
}

fn push_remote(repo: &Path, remote: &str, mode: &str, tags: bool) -> Result<String, String> {
    if branch_count(repo) == 0 {
        return Ok("仓库尚无提交，未推送".into());
    }
    match mode {
        "none" => return Ok("已跳过推送".into()),
        "current" => {
            let branch = current_branch(repo)
                .ok_or_else(|| "当前是 detached HEAD，无法只推当前分支".to_string())?;
            let refspec = format!("{branch}:{branch}");
            git_out(&["push", remote, &refspec], Some(repo))?;
        }
        _ => {
            git_out(&["push", remote, "--all"], Some(repo))?;
        }
    }
    if tags {
        git_out(&["push", remote, "--tags"], Some(repo))?;
    }
    Ok(if mode == "current" {
        "已推送当前分支".into()
    } else {
        "已推送全部分支".into()
    })
}

fn update_db_remote(db: &Db, repo: &Repo) {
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

pub struct BackupOptions {
    pub remote_name: String,
    pub push_mode: String,
    pub push_tags: bool,
    pub update_existing: bool,
    pub convert_non_bare: bool,
    pub adopt_existing: bool,
}

pub fn apply_backup(
    db: &Db,
    source: &BackupSource,
    repos: &[Repo],
    options: &BackupOptions,
    mut progress: impl FnMut(usize, usize, &BackupResult),
) -> BackupReport {
    let mut results = Vec::with_capacity(repos.len());
    let (mut created, mut converted, mut pushed, mut skipped, mut failed) = (0, 0, 0, 0, 0);
    let total = repos.len();

    for (idx, repo) in repos.iter().enumerate() {
        let mut result = BackupResult {
            repo_id: repo.id,
            repo_name: repo.name.clone(),
            target: None,
            remote_name: options.remote_name.clone(),
            status: "failed".into(),
            action: "error".into(),
            message: String::new(),
            pushed: false,
            branch_count: 0,
        };

        let path = Path::new(&repo.path);
        if !path.is_dir() {
            result.status = "skipped".into();
            result.action = "conflict".into();
            result.message = "仓库目录不存在".into();
            skipped += 1;
            progress(idx + 1, total, &result);
            results.push(result);
            continue;
        }

        let gitdir = match gitinfo::resolve_git_dir(path) {
            Some((gitdir, _)) => gitdir,
            None => {
                result.status = "skipped".into();
                result.action = "conflict".into();
                result.message = "不是可识别的 Git 仓库".into();
                skipped += 1;
                progress(idx + 1, total, &result);
                results.push(result);
                continue;
            }
        };

        let remotes = gitinfo::parse_remotes(&gitdir);
        let existing = remotes
            .iter()
            .find(|(name, _)| name == &options.remote_name)
            .map(|(_, url)| url.clone());

        let target = if let Some(url) = existing {
            if !options.update_existing {
                result.status = "skipped".into();
                result.action = "conflict".into();
                result.message = format!("远端名 {} 已存在，未更新", options.remote_name);
                skipped += 1;
                progress(idx + 1, total, &result);
                results.push(result);
                continue;
            }
            match gitinfo::local_path_from_url(&url) {
                Some(local) => {
                    result.target = Some(local.to_string_lossy().into_owned());
                    match ensure_bare(
                        &local,
                        repo,
                        options.convert_non_bare,
                        options.adopt_existing,
                    ) {
                        Ok(outcome) => {
                            match outcome.kind {
                                "converted" => {
                                    converted += 1;
                                    result.action = "converted".into();
                                }
                                "created" => {
                                    created += 1;
                                    result.action = "created".into();
                                }
                                _ => {
                                    result.action = "updated".into();
                                }
                            }
                            result.message = outcome.message;
                            local
                        }
                        Err(error) => {
                            result.status = "failed".into();
                            result.action = "conflict".into();
                            result.message = error;
                            failed += 1;
                            update_db_remote(db, repo);
                            progress(idx + 1, total, &result);
                            results.push(result);
                            continue;
                        }
                    }
                }
                None => {
                    result.status = "skipped".into();
                    result.action = "conflict".into();
                    result.message = format!("同名远端不是本地路径：{url}");
                    skipped += 1;
                    progress(idx + 1, total, &result);
                    results.push(result);
                    continue;
                }
            }
        } else {
            let target = Path::new(&source.path).join(format!("{}.git", sanitize_name(&repo.name)));
            result.target = Some(target.to_string_lossy().into_owned());
            match ensure_bare(
                &target,
                repo,
                options.convert_non_bare,
                options.adopt_existing,
            ) {
                Ok(outcome) => {
                    match outcome.kind {
                        "converted" => {
                            converted += 1;
                            result.action = "converted".into();
                        }
                        "created" => {
                            created += 1;
                            result.action = "created".into();
                        }
                        _ => {
                            result.action = "updated".into();
                        }
                    }
                    result.message = outcome.message;
                    if let Err(error) = git_out(
                        &[
                            "remote",
                            "add",
                            &options.remote_name,
                            &target.to_string_lossy(),
                        ],
                        Some(path),
                    ) {
                        result.status = "failed".into();
                        result.action = "error".into();
                        result.message = format!("创建远端失败: {error}");
                        failed += 1;
                        progress(idx + 1, total, &result);
                        results.push(result);
                        continue;
                    }
                }
                Err(error) => {
                    result.status =
                        if error.contains("属于另一个") || error.contains("不是 RepoLoom") {
                            "skipped".into()
                        } else {
                            "failed".into()
                        };
                    if result.status == "skipped" {
                        skipped += 1;
                    } else {
                        failed += 1;
                    }
                    result.action = "conflict".into();
                    result.message = error;
                    progress(idx + 1, total, &result);
                    results.push(result);
                    continue;
                }
            }
            target
        };

        result.target = Some(target.to_string_lossy().into_owned());
        result.branch_count = branch_count(path);
        match push_remote(
            path,
            &options.remote_name,
            &options.push_mode,
            options.push_tags,
        ) {
            Ok(message) => {
                result.status = "ok".into();
                result.pushed = message.starts_with("已推送");
                if result.pushed {
                    pushed += 1;
                } else {
                    skipped += 1;
                }
                result.message = format!("{}；{}", result.message, message);
            }
            Err(error) => {
                result.status = "failed".into();
                result.action = "error".into();
                result.message = format!("{}；推送失败: {error}", result.message);
                failed += 1;
            }
        }
        update_db_remote(db, repo);
        progress(idx + 1, total, &result);
        results.push(result);
    }

    BackupReport {
        source_id: source.id,
        source_name: source.name.clone(),
        remote_name: options.remote_name.clone(),
        push_mode: options.push_mode.clone(),
        results,
        created,
        converted,
        pushed,
        skipped,
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Repo;

    fn run(cwd: &Path, args: &[&str]) {
        let bin = tools::git_bin().expect("git");
        let status = Command::new(bin)
            .args(args)
            .current_dir(cwd)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .expect("git");
        assert!(
            status.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&status.stderr)
        );
    }

    fn test_repo(path: &Path) -> Repo {
        Repo {
            id: 1,
            path: path.to_string_lossy().into_owned(),
            name: "Demo".into(),
            kind: "worktree".into(),
            remote_url: None,
            remote_host: None,
            remote_owner: None,
            remote_name: None,
            branch: Some("main".into()),
            head_sha: None,
            head_subject: None,
            head_author: None,
            last_commit_at: None,
            dirty_files: 0,
            ahead: 0,
            behind: 0,
            branch_count: 2,
            tag_count: 0,
            size_bytes: 0,
            git_bytes: 0,
            code_bytes: 0,
            untracked_bytes: 0,
            ignored_bytes: 0,
            status: "active".into(),
            favorite: false,
            notes: None,
            last_seen_at: 0,
            root_id: None,
            root_path: None,
        }
    }

    #[test]
    fn creates_bare_pushes_all_and_reuses_it() {
        let base = std::env::temp_dir().join(format!(
            "repoloom-backup-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let repo = base.join("Demo");
        let source = base.join("source");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&source).unwrap();
        run(&repo, &["init", "-b", "main"]);
        fs::write(repo.join("a.txt"), "one").unwrap();
        run(&repo, &["add", "a.txt"]);
        run(&repo, &["commit", "-m", "one"]);
        run(&repo, &["checkout", "-b", "feature"]);
        fs::write(repo.join("b.txt"), "two").unwrap();
        run(&repo, &["add", "b.txt"]);
        run(&repo, &["commit", "-m", "two"]);
        run(&repo, &["checkout", "main"]);

        let db = Db::open(&base.join("test.db")).unwrap();
        let backup_source = BackupSource {
            id: 1,
            name: "test".into(),
            path: source.to_string_lossy().into_owned(),
            created_at: 0,
            repo_count: 0,
        };
        let options = BackupOptions {
            remote_name: "backup".into(),
            push_mode: "all".into(),
            push_tags: false,
            update_existing: true,
            convert_non_bare: false,
            adopt_existing: false,
        };
        let first = apply_backup(
            &db,
            &backup_source,
            &[test_repo(&repo)],
            &options,
            |_, _, _| {},
        );
        assert_eq!(first.created, 1);
        assert_eq!(first.failed, 0);
        assert_eq!(first.pushed, 1);
        let target = source.join("Demo.git");
        assert!(target.is_dir());
        let branches = git_out(
            &[
                "--git-dir",
                &target.to_string_lossy(),
                "for-each-ref",
                "refs/heads",
            ],
            None,
        )
        .unwrap();
        assert_eq!(branches.lines().count(), 2);
        let remote = git_out(&["remote", "get-url", "backup"], Some(&repo)).unwrap();
        assert_eq!(remote.trim(), target.to_string_lossy());

        let second = apply_backup(
            &db,
            &backup_source,
            &[test_repo(&repo)],
            &options,
            |_, _, _| {},
        );
        assert_eq!(second.created, 0);
        assert_eq!(second.converted, 0);
        assert_eq!(second.failed, 0);
        assert_eq!(second.results[0].action, "updated");
        let _ = fs::remove_dir_all(&base);
    }
}
