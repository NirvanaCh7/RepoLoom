use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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

// Git for Windows expects drive/UNC syntax in command arguments, without Rust's verbatim prefix.
pub(crate) fn git_path(path: &Path) -> std::borrow::Cow<'_, str> {
    let value = path.to_string_lossy();
    #[cfg(windows)]
    {
        let normal = if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
            format!("//{unc}")
        } else {
            value.strip_prefix(r"\\?\").unwrap_or(&value).to_string()
        };
        normal.replace('\\', "/").into()
    }
    #[cfg(not(windows))]
    value
}

fn run_git_bytes(path: &Path, gitdir: &Path, kind: &str, args: &[&str]) -> Option<Vec<u8>> {
    let bin = crate::tools::git_bin()?;
    let mut cmd = crate::tools::command(bin);
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("LC_ALL", "C");
    if kind == "bare" {
        cmd.arg(format!("--git-dir={}", git_path(gitdir)));
    } else {
        cmd.arg("-C").arg(path);
    }
    cmd.args(args);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(out.stdout)
}

fn run_git(path: &Path, gitdir: &Path, kind: &str, args: &[&str]) -> Option<String> {
    let bytes = run_git_bytes(path, gitdir, kind, args)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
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

pub(crate) fn read_head(gitdir: &Path) -> (Option<String>, Option<String>) {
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
    // A linked worktree has its own HEAD and index, but shares the main config.
    let common = fs::read_to_string(gitdir.join("commondir"))
        .map(|rel| gitdir.join(rel.trim_end()))
        .unwrap_or_else(|_| gitdir.to_path_buf());
    let config = match fs::read_to_string(common.join("config")) {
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
            if out.iter().any(|(n, _)| n == &name) {
                continue;
            }
            let raw = value.trim();
            // Let Git handle quoting, e.g. a backup volume named "Disk #1".
            let url = if raw.contains(['"', '\\']) {
                run_git(
                    gitdir,
                    gitdir,
                    "bare",
                    &["config", "--local", "--get", &format!("remote.{name}.url")],
                )
                .map(|s| s.trim_end_matches(['\r', '\n']).to_owned())
                .unwrap_or_else(|| raw.to_owned())
            } else {
                raw.to_owned()
            };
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
            // A Windows drive letter indicates a local path.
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
        return local_path_from_url(cleaned)
            .map(|path| local_remote_parts(&path.to_string_lossy()))
            .unwrap_or_else(|| local_remote_parts(cleaned));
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
    if url.is_empty() || url != url.trim() || url.chars().any(char::is_control) {
        return None;
    }
    if let Some(uri) = url.strip_prefix("file://") {
        let (host, path) = uri.split_once('/')?;
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        // Git decodes file URLs before resolving symlinks and "..". Validate
        // precisely that path rather than treating "%20" as a literal folder.
        let decoded = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?;
        if decoded.chars().any(char::is_control) || decoded.starts_with(['/', '\\']) {
            return None;
        }
        #[cfg(windows)]
        let local = PathBuf::from(decoded.as_ref());
        #[cfg(not(windows))]
        let local = PathBuf::from("/").join(decoded.as_ref());
        return local.is_absolute().then_some(local);
    }
    let cleaned = url;
    if cleaned.contains("://") {
        return None;
    }
    if let Some((host, path)) = cleaned.split_once(':') {
        let drive = cfg!(windows)
            && host.len() == 1
            && host.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && path.starts_with(['\\', '/']);
        if !drive && !host.contains('/') {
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
    run_git(path, path, "bare", &["rev-parse", "--is-bare-repository"])
        .is_some_and(|output| output.trim() == "true")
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
    probe_for_scan(path, &AtomicBool::new(false), None)
}

pub(crate) fn probe_for_scan(
    path: &Path,
    cancel: &AtomicBool,
    previous: Option<&CommitInfo>,
) -> Option<Probe> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let (gitdir, kind) = resolve_git_dir(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut p = Probe {
        path: path.to_string_lossy().into_owned(),
        name: if kind == "bare" {
            name.trim_end_matches(".git").to_string()
        } else {
            name.into_owned()
        },
        kind,
        ..Default::default()
    };

    let remotes = parse_remotes(&gitdir);
    if let Some((_, url)) = remotes
        .iter()
        .find(|(n, _)| n == "origin")
        .or_else(|| remotes.first())
    {
        (p.remote_host, p.remote_owner, p.remote_name) = split_remote_url(url);
        p.remote_url = Some(url.clone());
    }

    if p.kind == "bare" {
        (p.branch, p.head_sha) = read_head(&gitdir);
    } else {
        read_worktree(path, &gitdir, &mut p, cancel)?;
    }
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    // A commit's metadata is immutable. Never reuse status, sizes or reference counts.
    let cached = previous.filter(|old| p.head_sha.as_deref() == Some(&old.sha));
    if let Some(head) = cached.cloned().or_else(|| {
        if p.kind != "bare" && p.head_sha.is_none() {
            return None; // unborn branch
        }
        commits(path, &gitdir, &p.kind, 1).into_iter().next()
    }) {
        p.head_sha = Some(head.sha);
        p.head_author = Some(head.author);
        p.head_subject = Some(head.subject);
        p.last_commit_at = Some(head.at);
    }

    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let refs = run_git_bytes(
        path,
        &gitdir,
        &p.kind,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/tags",
        ],
    )?;
    for name in refs.split(|b| *b == b'\n') {
        if name.starts_with(b"refs/heads/") {
            p.branch_count += 1;
        } else if name.starts_with(b"refs/tags/") {
            p.tag_count += 1;
        }
    }
    p.git_bytes = dir_size(&gitdir, cancel) as i64;
    p.size_bytes = p.git_bytes + p.code_bytes + p.untracked_bytes + p.ignored_bytes;
    (!cancel.load(Ordering::Relaxed)).then_some(p)
}

fn read_worktree(path: &Path, gitdir: &Path, p: &mut Probe, cancel: &AtomicBool) -> Option<()> {
    // -z keeps filenames unquoted. A rename/copy has a second record for the source path.
    let status = run_git_bytes(
        path,
        gitdir,
        &p.kind,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--ahead-behind",
            "--untracked-files=normal",
            "--ignored=matching",
            "--ignore-submodules=dirty",
        ],
    )?;
    let mut records = status.split(|b| *b == 0);
    while let Some(record) = records.next() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if let Some(oid) = record.strip_prefix(b"# branch.oid ") {
            if oid != b"(initial)" {
                p.head_sha = Some(String::from_utf8_lossy(oid).into_owned());
            }
        } else if let Some(branch) = record.strip_prefix(b"# branch.head ") {
            if branch != b"(detached)" {
                p.branch = Some(String::from_utf8_lossy(branch).into_owned());
            }
        } else if let Some(ab) = record.strip_prefix(b"# branch.ab +")
            && let Some((ahead, behind)) = std::str::from_utf8(ab).ok()?.split_once(" -")
        {
            p.ahead = ahead.parse().unwrap_or(0);
            p.behind = behind.parse().unwrap_or(0);
        } else if let Some(ignored) = record.strip_prefix(b"! ") {
            p.ignored_bytes += listed_size(path, ignored, cancel);
        } else if matches!(record.first(), Some(b'1' | b'2' | b'u' | b'?')) {
            p.dirty_files += 1;
            if record.starts_with(b"2 ") {
                records.next();
            }
        }
    }

    // Enumerate individual untracked files. Walking a collapsed '? dir/' would
    // count ignored children twice. -t distinguishes index entries from '?'.
    let files = run_git_bytes(
        path,
        gitdir,
        &p.kind,
        &[
            "ls-files",
            "-z",
            "-t",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut last_tracked = None;
    for record in files.split(|b| *b == 0) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if let Some(name) = record.strip_prefix(b"? ") {
            p.untracked_bytes += listed_size(path, name, cancel);
        } else if let Some(name) = record.get(2..)
            && last_tracked != Some(name)
        {
            // Multiple index stages of a merge conflict refer to the same file.
            last_tracked = Some(name);
            p.code_bytes += listed_size(path, name, cancel);
        }
    }
    Some(())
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
            let parts: Vec<&str> = line.splitn(4, '\u{1f}').collect();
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
            let parts: Vec<&str> = line.splitn(4, '\u{1f}').collect();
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

fn listed_size(root: &Path, entry: &[u8], cancel: &AtomicBool) -> i64 {
    let name = entry.strip_suffix(b"/").unwrap_or(entry);
    #[cfg(unix)]
    let full = {
        use std::os::unix::ffi::OsStrExt;
        root.join(std::ffi::OsStr::from_bytes(name))
    };
    #[cfg(not(unix))]
    let full = root.join(String::from_utf8_lossy(name).as_ref());
    let Ok(meta) = fs::symlink_metadata(&full) else {
        return 0;
    };
    if meta.is_file() || meta.is_symlink() {
        meta.len() as i64
    } else if meta.is_dir() && entry.ends_with(b"/") {
        dir_size(&full, cancel) as i64
    } else {
        0
    }
}

fn dir_size(root: &Path, cancel: &AtomicBool) -> u64 {
    let mut stack = vec![root.to_path_buf()];
    let mut total = 0u64;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return 0;
            }
            match entry.file_type() {
                Ok(ft) if ft.is_dir() => stack.push(entry.path()),
                Ok(ft) if ft.is_file() || ft.is_symlink() => {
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
    use super::{local_path_from_url, split_remote_url};
    use std::path::Path;

    #[test]
    fn file_urls_decode_once_and_other_hosts_are_never_relative_directories() {
        let path = std::env::temp_dir().join("资料 #1").join("%20");
        let url = tauri::Url::from_file_path(&path).unwrap();
        assert_eq!(local_path_from_url(url.as_str()).as_ref(), Some(&path));
        assert_eq!(
            local_path_from_url("../%20").as_deref(),
            Some(Path::new("../%20"))
        );
        for invalid in [
            "file://elsewhere/root",
            "file://localhost.example/test",
            "file:///a%00b",
            "host:/repo",
            "ssh://host/repo",
            "repo\n",
        ] {
            assert_eq!(local_path_from_url(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn local_paths_are_not_missing_remotes() {
        assert_eq!(
            split_remote_url("/Users/x/Repositories/demo-project"),
            (
                Some("local".into()),
                Some("Repositories".into()),
                Some("demo-project".into())
            )
        );
        assert_eq!(
            split_remote_url("file:///Users/x/Repositories/demo-project.git"),
            (
                Some("local".into()),
                Some("Repositories".into()),
                Some("demo-project".into())
            )
        );
        assert_eq!(
            split_remote_url("~/Library/CloudStorage/demo-project"),
            (
                Some("local".into()),
                Some("CloudStorage".into()),
                Some("demo-project".into())
            )
        );
        assert_eq!(
            split_remote_url(r"C:\repos\demo-project"),
            (
                Some("local".into()),
                Some("repos".into()),
                Some("demo-project".into())
            )
        );
    }

    #[test]
    fn scp_remotes_still_parse() {
        assert_eq!(
            split_remote_url("git@github.com:acme/demo-project.git"),
            (
                Some("github.com".into()),
                Some("acme".into()),
                Some("demo-project".into())
            )
        );
    }
}
