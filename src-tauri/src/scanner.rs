use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use rayon::prelude::*;

use crate::db::Db;
use crate::gitinfo;
use crate::models::{ScanProgress, ScanSummary};
use crate::{now_ms, tools};

const PRUNE_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    ".cache",
    ".gradle",
    ".idea",
    ".tox",
    ".terraform",
    ".venv",
    "venv",
    "env",
    "Pods",
    "DerivedData",
    "__pycache__",
    "Library",
    "Applications",
    ".Trash",
];

fn is_repo(path: &Path) -> std::io::Result<bool> {
    if path.join(".git").try_exists()? {
        return Ok(true);
    }
    let looks_bare = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with(".git"));
    Ok(looks_bare && path.join("HEAD").is_file() && path.join("objects").is_dir())
}

struct Discovery {
    paths: Vec<PathBuf>,
    complete: bool,
}

const MAX_DEPTH: usize = 10;
const STARTUP_INSIDE_WORKTREE: usize = 2;

/// Resolve explicit submodule paths and previously indexed paths one component
/// at a time. They may bypass a pruning rule, never a symlink or a paused root.
fn nested_repo(
    base: &Path,
    relative: &Path,
    budget: usize,
    roots: &HashSet<&Path>,
) -> std::io::Result<Option<(PathBuf, usize)>> {
    let mut dir = base.to_path_buf();
    let mut depth = 0;
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            return Ok(None);
        };
        depth += 1;
        if depth > budget || part.eq_ignore_ascii_case(std::ffi::OsStr::new(".git")) {
            return Ok(None);
        }
        dir.push(part);
        if roots.contains(dir.as_path()) {
            return Ok(None);
        }
        match std::fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() && !meta.is_symlink() => {}
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    if depth > 0 && is_repo(&dir)? {
        Ok(Some((dir, depth)))
    } else {
        Ok(None)
    }
}

/// Use Git's config parser for quoting and submodule names. No init, clone,
/// network access or config includes, even for entries below vendor/.
fn module_paths(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    match std::fs::symlink_metadata(dir.join(".gitmodules")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_file() => return Ok(Vec::new()),
        Ok(_) => {}
    }
    let git = tools::git_bin().ok_or_else(|| std::io::Error::other("Git unavailable"))?;
    let result = tools::command(git)
        .current_dir(dir)
        .args([
            "config",
            "--no-includes",
            "--null",
            "--file",
            ".gitmodules",
            "--get-regexp",
            r"^submodule\..*\.path$",
        ])
        .output()?;
    if !result.status.success() && result.status.code() != Some(1) {
        return Err(std::io::Error::other("Invalid .gitmodules"));
    }
    Ok(result
        .stdout
        .split(|b| *b == 0)
        .filter_map(|row| {
            let path = &row[row.iter().position(|b| *b == b'\n')? + 1..];
            std::str::from_utf8(path).ok().map(PathBuf::from)
        })
        .collect())
}

pub fn discover(root: &Path, max_depth: usize, cancel: &AtomicBool) -> Vec<PathBuf> {
    walk(
        root,
        max_depth,
        cancel,
        &HashSet::new(),
        false,
        std::iter::empty(),
    )
    .paths
}

fn walk<'a>(
    root: &Path,
    max_depth: usize,
    cancel: &AtomicBool,
    roots: &HashSet<&Path>,
    startup: bool,
    known: impl Iterator<Item = &'a String>,
) -> Discovery {
    let mut paths = HashSet::new();
    let mut complete = true;
    let mut stack = vec![(root.to_path_buf(), 0, max_depth)];
    if startup {
        // Recheck deep children discovered during manual scans, even unborn
        // repositories. A shallow discovery pass must not mark them missing.
        for name in known {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let Ok(relative) = Path::new(name).strip_prefix(root) else {
                continue;
            };
            if relative.components().count() <= STARTUP_INSIDE_WORKTREE {
                continue;
            }
            match nested_repo(root, relative, max_depth, roots) {
                Ok(Some((dir, depth))) => stack.push((dir, depth, depth)),
                Ok(None) => {}
                Err(_) => complete = false,
            }
        }
    }
    while let Some((dir, depth, mut limit)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if depth > 0 && roots.contains(dir.as_path()) {
            continue;
        }
        match is_repo(&dir) {
            Ok(true) => {
                if !paths.insert(dir.clone()) || !dir.join(".git").exists() || depth >= max_depth {
                    continue;
                }
                if startup {
                    limit = max_depth.min(depth + STARTUP_INSIDE_WORKTREE);
                }
                match module_paths(&dir) {
                    Ok(modules) => {
                        for module in modules {
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            match nested_repo(&dir, &module, max_depth - depth, roots) {
                                Ok(Some((path, n))) => stack.push((path, depth + n, max_depth)),
                                Ok(None) => {}
                                Err(_) => complete = false,
                            }
                        }
                    }
                    Err(_) => complete = false,
                }
            }
            Err(_) => {
                complete = false;
                continue;
            }
            Ok(false) => {}
        }
        if depth >= limit {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            complete = false;
            continue;
        };
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let Ok(entry) = entry else {
                complete = false;
                continue;
            };
            let Ok(ty) = entry.file_type() else {
                complete = false;
                continue;
            };
            if !ty.is_dir() || ty.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || PRUNE_DIRS.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
                continue;
            }
            stack.push((entry.path(), depth + 1, limit));
        }
    }
    let mut paths: Vec<_> = paths.into_iter().collect();
    paths.sort_unstable();
    Discovery { paths, complete }
}

/// Discovery and Git work run outside the DB lock. Only complete roots can
/// provide negative evidence: an unreadable mount is not an empty directory.
pub fn scan(
    db: &Db,
    root_ids: Option<&[i64]>,
    cancel: &AtomicBool,
    progress: impl Fn(ScanProgress) + Sync,
) -> Result<ScanSummary, String> {
    scan_with_mode(db, root_ids, cancel, false, progress)
}

pub fn scan_with_mode(
    db: &Db,
    root_ids: Option<&[i64]>,
    cancel: &AtomicBool,
    startup: bool,
    progress: impl Fn(ScanProgress) + Sync,
) -> Result<ScanSummary, String> {
    if tools::git_bin().is_none() {
        return Err("未找到可用的 git，无法读取仓库信息。请打开“环境自检”查看修复建议。".into());
    }
    let started = Instant::now();
    let started_ms = now_ms();
    let registered = db.list_roots()?;
    let roots = registered.iter().map(|r| Path::new(&r.path)).collect();
    let selected: Vec<_> = registered
        .iter()
        .filter(|r| root_ids.map_or(r.enabled, |ids| ids.contains(&r.id)))
        .collect();
    if selected.is_empty() {
        return Err("没有可扫描的目录，请先添加一个目录".into());
    }
    let ignored = db.ignored_set()?;
    let mut probes = Vec::new();
    let mut completed = Vec::new();
    let mut incomplete_roots = Vec::new();
    for root in selected {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress(ScanProgress {
            phase: "discover".into(),
            root: Some(root.path.clone()),
            current: 0,
            total: 0,
            repo: None,
        });
        let heads = db.indexed_heads(root.id)?;
        let mut discovery = walk(
            Path::new(&root.path),
            MAX_DEPTH,
            cancel,
            &roots,
            startup,
            heads.keys(),
        );
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        discovery
            .paths
            .retain(|p| !ignored.contains(p.to_string_lossy().as_ref()));
        let total = discovery.paths.len();
        if total > 0 {
            progress(ScanProgress {
                phase: "probe".into(),
                root: Some(root.path.clone()),
                current: 0,
                total,
                repo: None,
            });
        }
        let counter = AtomicUsize::new(0);
        let collected: Vec<_> = discovery
            .paths
            .par_iter()
            .filter_map(|path| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let old = heads
                    .get(path.to_string_lossy().as_ref())
                    .and_then(Option::as_ref);
                let probe = gitinfo::probe_for_scan(path, cancel, old);
                let done = counter.fetch_add(1, Ordering::Relaxed) + 1;
                if done.is_multiple_of(15) || done == total {
                    progress(ScanProgress {
                        phase: "probe".into(),
                        root: Some(root.path.clone()),
                        current: done,
                        total,
                        repo: Some(path.to_string_lossy().into_owned()),
                    });
                }
                probe.map(|p| (p, Some(root.id)))
            })
            .collect();

        if discovery.complete && collected.len() == total {
            completed.push(root.id);
        } else {
            incomplete_roots.push(root.path.clone());
        }
        probes.extend(collected);
    }

    let elapsed = started.elapsed().as_millis() as i64;
    let result = db.commit_scan(&probes, &completed, started_ms, elapsed, cancel)?;
    let (added, updated, missing) = result.unwrap_or_default();
    Ok(ScanSummary {
        added,
        updated,
        missing,
        found: added + updated,
        canceled: result.is_none(),
        duration_ms: started.elapsed().as_millis() as u64,
        incomplete_roots,
    })
}
