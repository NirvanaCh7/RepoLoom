//! Explicit, in-place conversion of a backup. Copy the Git directory, not just
//! branches and tags, so reflogs, notes, stashes and local LFS objects survive.
//! The original is retained even on success. No push or remote rewrite.
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{BackupSource, catalog, git_out, git_path, install_dir, source_repository, target};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Convert {
    pub path: String,
    pub to_bare: bool,
    pub expected_head: Option<String>,
    pub expected_branch: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Converted {
    pub retained: String,
    pub bare: bool,
}

fn ensure_independent(gitdir: &Path, repo: &Path) -> Result<(), String> {
    for part in [
        "commondir",
        "gitdir",
        "worktrees",
        "objects/info/alternates",
        "objects/info/http-alternates",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "config.worktree",
    ] {
        if fs::symlink_metadata(gitdir.join(part)).is_ok() {
            return Err(format!("目标含 {part}，请先结束未完成的操作或核对外部依赖"));
        }
    }
    let config = git_out(
        &[
            "config",
            "--local",
            "--no-includes",
            "--name-only",
            "--null",
            "--list",
        ],
        Some(repo),
    )?;
    if config.split('\0').any(|key| {
        matches!(
            key,
            "core.worktree" | "include.path" | "extensions.worktreeconfig"
        ) || key.starts_with("includeif.")
            || key.starts_with("filter.")
    }) {
        return Err("目标使用外部工作区、配置引用或自定义过滤器，请先核对".into());
    }
    Ok(())
}

fn copy_gitdir(from: &Path, to: &Path) -> Result<(), String> {
    let mut stack = vec![(from.to_path_buf(), to.to_path_buf())];
    let problem = |e: std::io::Error| format!("复制 Git 数据失败，原仓库未更改。{e}");
    while let Some((dir, dest)) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(problem)? {
            let entry = entry.map_err(problem)?;
            let kind = entry.file_type().map_err(problem)?;
            let name = entry.file_name();
            if name.to_string_lossy().ends_with(".lock") {
                return Err("检测到 Git 锁文件，请等待仓库空闲后再试".into());
            }
            if dir == from && name == "index" {
                // An index belongs to its worktree. Its original stays intact.
                continue;
            }
            let out = dest.join(&name);
            if kind.is_symlink() || (!kind.is_file() && !kind.is_dir()) {
                return Err("Git 数据目录中有链接或特殊文件，未转换".into());
            }
            if kind.is_dir() {
                fs::create_dir(&out).map_err(problem)?;
                stack.push((entry.path(), out));
            } else {
                fs::copy(entry.path(), out).map_err(problem)?;
            }
        }
    }
    Ok(())
}

fn refs(path: &Path) -> Result<String, String> {
    git_out(
        &[
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname) %(objectname) %(symref)",
        ],
        Some(path),
    )
}

fn check_default(path: &Path, request: &Convert) -> Result<(), String> {
    let (dir, _) = super::gitinfo::resolve_git_dir(path).ok_or("无法读取默认分支")?;
    if catalog::head(path)? != request.expected_head
        || super::gitinfo::read_head(&dir).0 != request.expected_branch
    {
        return Err("默认分支或提交发生变化，请重新检查".into());
    }
    Ok(())
}

fn activate(repo: &Path, stage: &Path, old_kind: &str) -> Result<PathBuf, String> {
    let name = repo
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("仓库名无效")?;
    let retained = repo.with_file_name(format!(".{name}.{old_kind}-{}", crate::now_ms()));
    install_dir(repo, &retained)?;
    if let Err(error) = install_dir(stage, repo) {
        if install_dir(&retained, repo).is_err() {
            return Err(format!(
                "切换失败，原仓库保留在 {}。{error}",
                retained.display()
            ));
        }
        return Err(format!("切换失败，已恢复原仓库。{error}"));
    }
    Ok(retained)
}

pub fn convert_repository(source: &BackupSource, request: &Convert) -> Result<Converted, String> {
    let (repo, bare) = source_repository(source, Path::new(&request.path))?;
    let root = fs::canonicalize(&source.path).map_err(|_| "备份位置不可用")?;
    if repo == root || repo != Path::new(&request.path) || repo.strip_prefix(&root).is_err() {
        return Err("请从仓库的上级备份位置选择实际目录，避免在位置之外写入".into());
    }
    if bare == request.to_bare {
        return Err("仓库类型已变化，请重新检查".into());
    }
    let gitdir = if bare {
        repo.clone()
    } else {
        repo.join(".git")
    };
    ensure_independent(&gitdir, &repo)?;
    check_default(&repo, request)?;
    let before = refs(&repo)?;
    let parent = repo.parent().ok_or("仓库上级路径无效")?;
    let temp = tempfile::Builder::new()
        .prefix(".repoloom-convert-")
        .tempdir_in(parent)
        .map_err(|e| format!("无法创建临时目录，{e}"))?;
    let stage = temp.path().join("repository");
    let staged_gitdir = if request.to_bare {
        stage.clone()
    } else {
        stage.join(".git")
    };
    fs::create_dir_all(&staged_gitdir).map_err(|e| e.to_string())?;
    copy_gitdir(&gitdir, &staged_gitdir)?;
    let config = staged_gitdir.join("config");
    let path = git_path(&config);
    git_out(
        &[
            "config",
            "--file",
            &path,
            "--replace-all",
            "core.bare",
            if request.to_bare { "true" } else { "false" },
        ],
        None,
    )?;
    if !request.to_bare {
        target::enable_checkout(&stage)?;
        if request.expected_head.is_some() {
            // No hooks, submodule initialization or external LFS download during checkout.
            let hooks = temp.path().join("empty-hooks");
            fs::create_dir(&hooks).map_err(|e| e.to_string())?;
            let disabled = format!("core.hooksPath={}", git_path(&hooks));
            git_out(
                &[
                    "-c",
                    &disabled,
                    "-c",
                    "core.fsmonitor=false",
                    "-c",
                    "core.sparseCheckout=false",
                    "read-tree",
                    "--reset",
                    "-u",
                    "HEAD",
                ],
                Some(&stage),
            )?;
        }
    }
    if super::is_bare(&stage) != request.to_bare || refs(&stage)? != before {
        return Err("临时副本的类型或 Git 引用与预期不符，原仓库未更改".into());
    }
    check_default(&stage, request)?;
    git_out(
        &["fsck", "--full", "--no-progress", "--no-dangling"],
        Some(&stage),
    )
    .map_err(|_| "临时副本未通过 Git 完整性检查，请核对同步状态，原仓库未更改")?;
    check_default(&repo, request)?;
    if refs(&repo)? != before {
        return Err("转换期间 Git 引用已变更，未切换仓库".into());
    }
    let retained = activate(&repo, &stage, if bare { "bare" } else { "worktree" })?;
    Ok(Converted {
        retained: retained.to_string_lossy().into_owned(),
        bare: request.to_bare,
    })
}
