use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::models::{BranchInfo, CommitInfo, Remote};

#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub remote_url: Option<String>,
    pub remote_host: Option<String>,
    pub remote_owner: Option<String>,
    pub remote_name: Option<String>,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub head_subject: Option<String>,
    pub head_author: Option<String>,
    pub last_commit_at: Option<i64>,
    pub dirty_files: i64,
    pub ahead: i64,
    pub behind: i64,
    pub branch_count: i64,
    pub tag_count: i64,
    pub git_bytes: i64,
    pub code_bytes: i64,
    pub untracked_bytes: i64,
    pub ignored_bytes: i64,
    pub size_bytes: i64,
}

fn run_git(path: &Path, gitdir: &Path, kind: &str, args: &[&str]) -> Option<String> {
    let bin = crate::tools::git_bin()?;
    let mut cmd = Command::new(bin);
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    if kind == "bare" {
        cmd.arg(format!("--git-dir={}", gitdir.display()));
    } else {
        cmd.arg("-C").arg(path);
    }
    cmd.args(args);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Returns (git dir, kind). Kind is `worktree` or `bare`.
pub fn resolve_git_dir(path: &Path) -> Option<(PathBuf, String)> {
    let dot_git = path.join(".git");
    if dot_git.is_dir() {
        return Some((dot_git, "worktree".to_string()));
    }
    if dot_git.is_file() {
        let content = fs::read_to_string(&dot_git).ok()?;
        let first = content.lines().next()?.trim();
        let rest = first.strip_prefix("gitdir:")?.trim();
        let gitdir = if Path::new(rest).is_absolute() {
            PathBuf::from(rest)
        } else {
            path.join(rest)
        };
        if gitdir.exists() {
            return Some((gitdir, "worktree".to_string()));
        }
        return None;
    }
    if path.join("HEAD").is_file() && path.join("objects").is_dir() {
        return Some((path.to_path_buf(), "bare".to_string()));
    }
    None
}

fn read_head(gitdir: &Path) -> (Option<String>, Option<String>) {
    let head = fs::read_to_string(gitdir.join("HEAD")).unwrap_or_default();
    let value = head.trim();
    if let Some(reference) = value.strip_prefix("ref: refs/heads/") {
        (Some(reference.trim().to_string()), None)
    } else if value.len() >= 7 && value.chars().all(|c| c.is_ascii_hexdigit()) {
        (None, Some(value.to_string()))
    } else {
        (None, None)
    }
}

fn section_name(line: &str) -> Option<String> {
    let inner = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    let inner = inner.trim();
    if let Some(rest) = inner.strip_prefix("remote ") {
        let name = rest.trim().trim_matches('"').to_string();
        return Some(format!("remote\u{1f}{}", name));
    }
    Some(inner.to_string())
}

/// Parse remotes out of a git config file. Returns (name, url) pairs in file order.
pub fn parse_remotes(gitdir: &Path) -> Vec<(String, String)> {
    let config = match fs::read_to_string(gitdir.join("config")) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut section = String::new();
    for raw in config.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            section = section_name(line).unwrap_or_default();
            continue;
        }
        if !section.starts_with("remote\u{1f}") {
            continue;
        }
        let name = section.trim_start_matches("remote\u{1f}").to_string();
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "url"
        {
            let url = value.trim().to_string();
            if out.iter().any(|(n, _)| n == &name) {
                continue;
            }
            out.push((name, url));
        }
    }
    out
}

fn local_remote_parts(path: &str) -> (Option<String>, Option<String>, Option<String>) {
    let cleaned = path
        .trim()
        .strip_prefix("file://localhost")
        .or_else(|| path.trim().strip_prefix("file://"))
        .unwrap_or_else(|| path.trim());
    let trimmed = cleaned.trim_end_matches(['/', '\\']);
    let segments: Vec<&str> = trimmed
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    let Some(raw_name) = segments.last() else {
        return (None, None, None);
    };
    let name = raw_name.strip_suffix(".git").unwrap_or(raw_name);
    if name.is_empty() || name == "." || name == ".." {
        return (None, None, None);
    }
    let parent = segments
        .len()
        .checked_sub(2)
        .and_then(|i| segments.get(i))
        .copied()
        .filter(|s| !matches!(*s, "." | ".." | "~"));
    (
        Some("local".to_string()),
        parent.map(str::to_string),
        Some(name.to_string()),
    )
}

pub fn split_remote_url(url: &str) -> (Option<String>, Option<String>, Option<String>) {
    let cleaned = url.trim();
    if cleaned.is_empty() {
        return (None, None, None);
    }

    // scp-like: git@github.com:owner/repo.git
    if !cleaned.contains("://") {
        if let Some((host_part, path_part)) = cleaned.split_once(':')
            && (host_part.contains('@')
                || (!host_part.contains('/') && !path_part.starts_with('/')))
        {
            // Windows drive paths (C:\repos\VDR) are local, not scp-like.
            let win_drive = host_part.len() == 1
                && host_part
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
                && (path_part.starts_with('\\') || path_part.starts_with('/'));
            if !win_drive {
                let host = host_part
                    .rsplit('@')
                    .next()
                    .unwrap_or(host_part)
                    .to_string();
                let path = path_part.trim_start_matches('/').trim_end_matches('/');
                let path = path.strip_suffix(".git").unwrap_or(path);
                return finish(host, path);
            }
        }
        // Any remaining no-scheme remote is a local path (absolute, relative, ~, file://).
        return local_remote_parts(cleaned);
    }

    if cleaned.starts_with("file://") {
        return local_remote_parts(cleaned);
    }

    let rest = cleaned.split("://").nth(1).unwrap_or("");
    let (authority, path_part) = match rest.split_once('/') {
        Some(v) => v,
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host).to_string();
    let path = path_part.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    finish(host, path)
}

/// Resolve a local filesystem remote (absolute, relative, `~`, `file://`).
pub fn local_path_from_url(url: &str) -> Option<PathBuf> {
    let cleaned = url
        .trim()
        .strip_prefix("file://localhost")
        .or_else(|| url.trim().strip_prefix("file://"))
        .unwrap_or_else(|| url.trim());
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.contains("://") {
        return None;
    }
    if let Some((host, path)) = cleaned.split_once(':') {
        let drive = host.len() == 1
            && host.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && (path.starts_with('\\') || path.starts_with('/'));
        if !drive && (host.contains('@') || (!host.contains('/') && !path.starts_with('/'))) {
            return None; // scp-like remote, not a local path
        }
    }
    let text = if let Some(rest) = cleaned.strip_prefix("~/") {
        crate::tools::home_dir()?
            .join(rest)
            .to_string_lossy()
            .into_owned()
    } else if cleaned == "~" {
        crate::tools::home_dir()?.to_string_lossy().into_owned()
    } else {
        cleaned.to_string()
    };
    Some(PathBuf::from(text))
}

/// Choose `origin` when present, otherwise the first configured remote.
pub fn primary_remote(path: &Path) -> Option<(String, String)> {
    let (gitdir, _) = resolve_git_dir(path)?;
    let remotes = parse_remotes(&gitdir);
    remotes
        .iter()
        .find(|(name, _)| name == "origin")
        .or_else(|| remotes.first())
        .cloned()
}

pub fn is_bare_repo(path: &Path) -> bool {
    let bin = match crate::tools::git_bin() {
        Some(bin) => bin,
        None => return false,
    };
    Command::new(bin)
        .arg(format!("--git-dir={}", path.display()))
        .args(["rev-parse", "--is-bare-repository"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map(|out| out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true")
        .unwrap_or(false)
}

fn finish(host: String, path: &str) -> (Option<String>, Option<String>, Option<String>) {
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return (Some(host), None, None);
    }
    let name = segments.last().unwrap().to_string();
    let owner = if segments.len() > 1 {
        Some(segments[..segments.len() - 1].join("/"))
    } else {
        None
    };
    (Some(host), owner, Some(name))
}

pub fn probe(path: &Path) -> Option<Probe> {
    let (gitdir, kind) = resolve_git_dir(path)?;
    let name = match kind.as_str() {
        "bare" => path
            .file_name()
            .map(|n| n.to_string_lossy().trim_end_matches(".git").to_string())
            .unwrap_or_default(),
        _ => path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };

    let remotes = parse_remotes(&gitdir);
    let origin = remotes
        .iter()
        .find(|(n, _)| n == "origin")
        .or_else(|| remotes.first());
    let (remote_url, remote_host, remote_owner, remote_name) = match origin {
        Some((_, url)) => {
            let (host, owner, repo) = split_remote_url(url);
            (Some(url.clone()), host, owner, repo)
        }
        None => (None, None, None, None),
    };

    let (branch, detached_sha) = read_head(&gitdir);

    let mut head_sha = detached_sha;
    let mut head_subject = None;
    let mut head_author = None;
    let mut last_commit_at = None;

    if let Some(log) = run_git(
        path,
        &gitdir,
        &kind,
        &[
            "log",
            "-1",
            "--no-decorate",
            "--format=%H\u{1f}%an\u{1f}%ae\u{1f}%at\u{1f}%s",
        ],
    ) {
        let line = log.lines().next().unwrap_or("").trim();
        let parts: Vec<&str> = line.split('\u{1f}').collect();
        if parts.len() >= 5 {
            head_sha = Some(parts[0].to_string());
            head_author = Some(parts[1].to_string());
            last_commit_at = parts[3].parse::<i64>().ok().map(|s| s * 1000);
            head_subject = Some(parts[4].to_string());
        }
    }

    let mut dirty_files = 0i64;
    let mut ahead = 0i64;
    let mut behind = 0i64;
    if kind != "bare"
        && let Some(status) = run_git(
            path,
            &gitdir,
            &kind,
            &[
                "status",
                "--porcelain=v1",
                "-b",
                "--untracked-files=normal",
                "--ignore-submodules=dirty",
            ],
        )
    {
        for line in status.lines() {
            if line.starts_with("## ") {
                if let Some(idx) = line.find("ahead ") {
                    ahead = line[idx + 6..]
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(0);
                }
                if let Some(idx) = line.find("behind ") {
                    behind = line[idx + 7..]
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(0);
                }
            } else if !line.trim().is_empty() {
                dirty_files += 1;
            }
        }
    }

    // Branch/tag counts are resolved lazily when a repo's detail is opened.
    let branch_count = if branch.is_some() { 1 } else { 0 };
    let tag_count = 0;

    // Size breakdown:
    //   code      = tracked files currently checked out in the worktree
    //   untracked = files not in the index and not ignored
    //   ignored   = ignored build artifacts / caches (node_modules, target, ...)
    //   git       = the .git directory (objects, refs, local LFS cache)
    // total is their sum, i.e. the approximate on-disk footprint of the repo.
    let git_bytes = dir_size(&gitdir) as i64;
    let (code_bytes, untracked_bytes, ignored_bytes) = if kind == "bare" {
        (0, 0, 0)
    } else {
        let tracked = run_git(path, &gitdir, &kind, &["ls-files", "-z"]).unwrap_or_default();
        let untracked = run_git(
            path,
            &gitdir,
            &kind,
            &["ls-files", "-z", "-o", "--exclude-standard", "--directory"],
        )
        .unwrap_or_default();
        let ignored = run_git(
            path,
            &gitdir,
            &kind,
            &[
                "ls-files",
                "-z",
                "-o",
                "-i",
                "--exclude-standard",
                "--directory",
            ],
        )
        .unwrap_or_default();
        (
            sum_listed_size(path, &tracked),
            sum_listed_size(path, &untracked),
            sum_listed_size(path, &ignored),
        )
    };
    let size_bytes = git_bytes + code_bytes + untracked_bytes + ignored_bytes;

    Some(Probe {
        path: path.to_string_lossy().into_owned(),
        name,
        kind,
        remote_url,
        remote_host,
        remote_owner,
        remote_name,
        branch,
        head_sha,
        head_subject,
        head_author,
        last_commit_at,
        dirty_files,
        ahead,
        behind,
        branch_count,
        tag_count,
        git_bytes,
        code_bytes,
        untracked_bytes,
        ignored_bytes,
        size_bytes,
    })
}

pub fn remotes(gitdir: &Path) -> Vec<Remote> {
    parse_remotes(gitdir)
        .into_iter()
        .map(|(name, url)| {
            let (host, _, _) = split_remote_url(&url);
            Remote { name, url, host }
        })
        .collect()
}

pub fn branches(path: &Path, gitdir: &Path, kind: &str, current: Option<&str>) -> Vec<BranchInfo> {
    let out = run_git(
        path,
        gitdir,
        kind,
        &[
            "for-each-ref",
            "--format=%(refname:short)\u{1f}%(objectname)\u{1f}%(committerdate:unix)\u{1f}%(upstream:short)",
            "refs/heads",
        ],
    )
    .unwrap_or_default();

    let mut list: Vec<BranchInfo> = out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\u{1f}').collect();
            if parts.len() < 3 {
                return None;
            }
            Some(BranchInfo {
                name: parts[0].to_string(),
                sha: parts[1].to_string(),
                last_commit_at: parts[2].parse::<i64>().ok().map(|s| s * 1000),
                upstream: parts
                    .get(3)
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                current: current.map(|c| c == parts[0]).unwrap_or(false),
            })
        })
        .collect();
    list.sort_by(|a, b| {
        b.current
            .cmp(&a.current)
            .then(b.last_commit_at.cmp(&a.last_commit_at))
    });
    list
}

pub fn commits(path: &Path, gitdir: &Path, kind: &str, limit: usize) -> Vec<CommitInfo> {
    let format = "--format=%H\u{1f}%an\u{1f}%at\u{1f}%s";
    let count = format!("-n{}", limit.max(1));
    let out = run_git(
        path,
        gitdir,
        kind,
        &["log", &count, "--no-decorate", format],
    )
    .unwrap_or_default();
    out.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\u{1f}').collect();
            if parts.len() < 4 {
                return None;
            }
            Some(CommitInfo {
                sha: parts[0].to_string(),
                author: parts[1].to_string(),
                at: parts[2].parse::<i64>().unwrap_or(0) * 1000,
                subject: parts[3].to_string(),
            })
        })
        .collect()
}

pub fn tag_count(gitdir: &Path, path: &Path, kind: &str) -> i64 {
    run_git(
        path,
        gitdir,
        kind,
        &["for-each-ref", "--format=%(refname)", "refs/tags"],
    )
    .map(|out| out.lines().filter(|l| !l.trim().is_empty()).count() as i64)
    .unwrap_or(0)
}

/// Sums the on-disk size of NUL-separated paths from `git ls-files`.
/// Directory entries (trailing slash, produced by `--directory`) are walked once.
fn sum_listed_size(root: &Path, output: &str) -> i64 {
    let mut total = 0u64;
    for entry in output.split('\0') {
        if entry.is_empty() {
            continue;
        }
        let rel = entry.trim_end_matches('/');
        let full = root.join(rel);
        if entry.ends_with('/') {
            total += dir_size(&full);
        } else if let Ok(meta) = fs::symlink_metadata(&full)
            && (meta.is_file() || meta.file_type().is_symlink())
        {
            total += meta.len();
        }
    }
    total as i64
}

pub fn dir_size(root: &Path) -> u64 {
    let mut stack = vec![root.to_path_buf()];
    let mut total = 0u64;
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(ft) if ft.is_dir() => stack.push(entry.path()),
                Ok(ft) if ft.is_file() => {
                    if let Ok(meta) = entry.metadata() {
                        total += meta.len();
                    }
                }
                _ => {}
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::split_remote_url;

    #[test]
    fn local_paths_are_not_missing_remotes() {
        assert_eq!(
            split_remote_url("/Users/x/Repositories/VDR"),
            (
                Some("local".into()),
                Some("Repositories".into()),
                Some("VDR".into())
            )
        );
        assert_eq!(
            split_remote_url("file:///Users/x/Repositories/VDR.git"),
            (
                Some("local".into()),
                Some("Repositories".into()),
                Some("VDR".into())
            )
        );
        assert_eq!(
            split_remote_url("~/Library/CloudStorage/VDR"),
            (
                Some("local".into()),
                Some("CloudStorage".into()),
                Some("VDR".into())
            )
        );
        assert_eq!(
            split_remote_url(r"C:\repos\VDR"),
            (
                Some("local".into()),
                Some("repos".into()),
                Some("VDR".into())
            )
        );
    }

    #[test]
    fn scp_remotes_still_parse() {
        assert_eq!(
            split_remote_url("git@github.com:acme/VDR.git"),
            (
                Some("github.com".into()),
                Some("acme".into()),
                Some("VDR".into())
            )
        );
    }
}
