use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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

fn is_repo(path: &Path) -> bool {
    let dot_git = path.join(".git");
    if dot_git.exists() {
        return true;
    }
    let looks_bare = path
        .file_name()
        .map(|n| n.to_string_lossy().ends_with(".git"))
        .unwrap_or(false);
    looks_bare && path.join("HEAD").is_file() && path.join("objects").is_dir()
}

/// Walk a root and collect git repository work trees, skipping heavy build/vendor folders.
pub fn discover(root: &Path, max_depth: usize, cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if !root.is_dir() {
        return found;
    }
    if is_repo(root) {
        found.push(root.to_path_buf());
        return found;
    }

    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if depth >= max_depth {
            continue;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut children: Vec<(PathBuf, bool)> = Vec::new();
        for entry in entries.flatten() {
            let file_type = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if file_type.is_symlink() {
                continue;
            }
            if !file_type.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if PRUNE_DIRS.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
                continue;
            }
            children.push((entry.path(), false));
        }
        children.sort_by(|a, b| a.0.cmp(&b.0));
        // Push in reverse so traversal visits in sorted order.
        for (child, _) in children.into_iter().rev() {
            if is_repo(&child) {
                found.push(child);
            } else {
                stack.push((child, depth + 1));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}
