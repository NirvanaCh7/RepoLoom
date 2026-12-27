//! A restore reads one local Git repository. Other remotes are configured
//! offline from reviewed entries only. No SSH, API request or push.
use std::fs;
use std::path::Path;

use serde::Deserialize;

use super::{
    BackupError, BackupSource, RECEIVER, catalog, git_out, git_path, manifest, receiver_needed,
    remote_path, source_repository, target, verify_push_path,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Restore {
    pub path: String,
    pub dest_parent: String,
    pub expected_head: Option<String>,
    pub revision: Option<String>,
    pub remotes: Vec<String>,
    pub pull_remote: Option<String>,
    pub push_remote: Option<String>,
}

pub fn clone_from_source(
    source: &BackupSource,
    repo: &Path,
    parent: &Path,
) -> Result<String, String> {
    let (from, _) = source_repository(source, repo)?;
    restore_repository(
        source,
        &Restore {
            path: from.to_string_lossy().into_owned(),
            dest_parent: parent.to_string_lossy().into_owned(),
            expected_head: catalog::head(&from)?,
            revision: None,
            remotes: Vec::new(),
            pull_remote: None,
            push_remote: None,
        },
    )
}

fn config(repo: &Path, key: &str, value: &str) -> Result<(), String> {
    git_out(&["config", "--local", key, value], Some(repo)).map(|_| ())
}

fn add_remote(repo: &Path, remote: &manifest::Remote) -> Result<(), String> {
    git_out(
        &["remote", "add", "--", &remote.name, &remote.url],
        Some(repo),
    )
    .map_err(|_| format!("无法添加远端 {}，请检查已有配置", remote.name))?;
    if let Some(push) = &remote.push_url {
        config(repo, &format!("remote.{}.pushurl", remote.name), push)?;
    }
    for push in [false, true] {
        let mut args = vec!["remote", "get-url", "--all"];
        if push {
            args.push("--push");
        }
        args.extend(["--", &remote.name]);
        let url = git_out(&args, Some(repo))?;
        let expected = if push {
            remote.push_url.as_ref().unwrap_or(&remote.url)
        } else {
            &remote.url
        };
        if url.lines().ne([expected.as_str()]) {
            return Err(format!(
                "本机 Git 重写了远端 {} 的地址，请核对后再恢复",
                remote.name
            ));
        }
    }
    Ok(())
}

pub fn restore_repository(source: &BackupSource, request: &Restore) -> Result<String, String> {
    let (from, bare) = source_repository(source, Path::new(&request.path))?;
    let root = fs::canonicalize(&source.path).map_err(|_| "备份位置不可用")?;
    let parent = fs::canonicalize(&request.dest_parent).map_err(|_| "目标目录不存在")?;
    if !parent.is_dir() || parent.starts_with(&root) {
        return Err("请在备份位置之外选择目标目录".into());
    }
    let name = from
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("仓库名称无效")?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    if name.is_empty() || matches!(name, "." | ".." | ".git") {
        return Err("仓库名称无效".into());
    }
    let to = parent.join(name);
    if fs::symlink_metadata(&to).is_ok() {
        return Err(format!("目标已存在，{}", to.display()));
    }
    if catalog::head(&from)? != request.expected_head {
        return Err("备份提交已变化，请重新检查".into());
    }
    let mut settings = None;
    let mut tracking = None;
    if !request.remotes.is_empty() || request.pull_remote.is_some() || request.push_remote.is_some()
    {
        let revision = request.revision.as_deref().ok_or("请先检查清单")?;
        let entry = manifest::for_restore(&root, &from, revision)?;
        if entry.bare != bare
            || (entry.head != request.expected_head
                && !manifest::previous_commit(&from, &entry, request.expected_head.as_deref()))
            || entry.branch
                != super::gitinfo::resolve_git_dir(&from)
                    .and_then(|(dir, _)| super::gitinfo::read_head(&dir).0)
        {
            return Err("清单和仓库版本不一致，请先更新清单或只恢复源码".into());
        }
        let selected = |name: &str| request.remotes.iter().any(|n| n == name);
        if entry.remotes.iter().filter(|r| selected(&r.name)).count() != request.remotes.len() {
            return Err("所选远端已变化，请重新检查".into());
        }
        for name in [&request.pull_remote, &request.push_remote]
            .into_iter()
            .flatten()
        {
            if !selected(name) {
                return Err("拉取或推送使用了未选中的远端".into());
            }
        }
        if let Some(remote) = &request.pull_remote {
            let branch = entry.branch.clone().ok_or("默认分支不可用")?;
            let upstream = entry
                .tracking
                .as_ref()
                .filter(|t| t.remote == *remote)
                .map(|t| t.branch.clone())
                .unwrap_or_else(|| branch.clone());
            tracking = Some((
                branch,
                manifest::Tracking {
                    remote: remote.clone(),
                    branch: upstream,
                },
            ));
        }
        settings = Some(entry);
    }

    let temp = tempfile::Builder::new()
        .prefix(".repoloom-restore-")
        .tempdir_in(&parent)
        .map_err(|e| format!("无法创建恢复目录，{e}"))?;
    let local = temp.path();
    git_out(
        &[
            "clone",
            "--no-local",
            "--origin",
            "backup",
            "--",
            &git_path(&from),
            &git_path(local),
        ],
        None,
    )?;
    if remote_path(local, "backup", false)
        .map_err(BackupError::message)?
        .as_ref()
        != Some(&from)
        || catalog::head(local)? != request.expected_head
        || catalog::head(&from)? != request.expected_head
    {
        return Err("克隆后的来源或默认提交不匹配，未安装副本".into());
    }
    verify_push_path(local, "backup", &from).map_err(BackupError::message)?;
    if !bare && receiver_needed(local, "backup", &from).map_err(BackupError::message)? {
        config(local, "remote.backup.receivepack", RECEIVER)?;
    }
    target::bind(local, "backup", &from)?;
    if let Some(entry) = settings {
        for remote in entry
            .remotes
            .iter()
            .filter(|r| request.remotes.contains(&r.name))
        {
            add_remote(local, remote)?;
        }
    }
    if let Some((branch, up)) = tracking {
        if git_out(&["symbolic-ref", "-q", "HEAD"], Some(local))?.trim_end()
            != format!("refs/heads/{branch}")
        {
            return Err("默认分支已变化，请重新检查".into());
        }
        // Configure the upstream without fetching. Its tracking ref will
        // appear after the user explicitly fetches on the new device.
        config(local, &format!("branch.{branch}.remote"), &up.remote)?;
        config(
            local,
            &format!("branch.{branch}.merge"),
            &format!("refs/heads/{}", up.branch),
        )?;
    } else {
        // An offline restore must not accidentally redirect a developer's next
        // plain push or pull to the backup while the original site is unavailable.
        let branch = git_out(&["branch", "--show-current"], Some(local))?;
        if !branch.trim_end().is_empty() {
            for setting in ["remote", "merge"] {
                let key = format!("branch.{}.{setting}", branch.trim_end());
                if target::local_config(local, &key)?.is_some() {
                    git_out(&["config", "--local", "--unset-all", &key], Some(local))?;
                }
            }
        }
    }
    if let Some(remote) = &request.push_remote {
        let branch = git_out(&["branch", "--show-current"], Some(local))?;
        if branch.trim_end().is_empty() {
            return Err("当前没有检出分支，不能指定推送远端".into());
        }
        config(
            local,
            &format!("branch.{}.pushRemote", branch.trim_end()),
            remote,
        )?;
    } else {
        config(local, "push.default", "nothing")?;
    }
    super::install_dir(local, &to)?;
    Ok(to.to_string_lossy().into_owned())
}
