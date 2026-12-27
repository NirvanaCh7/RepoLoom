//! Opt-in, portable metadata for one directory of repositories. Nothing is
//! written on registration, scan, backup, restore or conversion.
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{BackupSource, Db, git, is_bare, is_worktree, source_report, validate_remote_name};
use crate::models::SourceRepo;

mod remotes;
pub use remotes::{Remote, Tracking};

pub const FILENAME: &str = "repoloom.json";
const LIMIT: usize = 2 * 1024 * 1024;
const INVALID: &str = "repoloom.json 不符合 RepoLoom 清单格式，已忽略。请核对文件，原件不会被覆盖";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub bare: bool,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub remotes: Vec<Remote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<Tracking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_remote: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    format: String,
    version: u32,
    generated_at: i64,
    repositories: Vec<Entry>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub revision: Option<String>,
    pub generated_at: Option<i64>,
    pub total: usize,
    pub missing: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub fingerprint: String,
    pub json: String,
    pub total: usize,
    pub with_remotes: usize,
    pub skipped_remotes: usize,
    pub changes: Vec<String>,
    pub conflicts: Vec<String>,
}

pub(super) fn is_oid(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn digest(input: &[u8]) -> String {
    Sha256::digest(input)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn clean_path(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 4096
        && !text.contains(['\\', ':'])
        && !text.chars().any(char::is_control)
        && text
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(['.', ' ']))
}

pub(super) fn relative(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path.strip_prefix(root).map_err(|_| "仓库不在所选目录内")?;
    if relative.as_os_str().is_empty() {
        return Ok(".".into());
    }
    relative
        .iter()
        .map(|part| {
            part.to_str()
                .ok_or_else(|| "仓库路径不是有效的 UTF-8".to_string())
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join("/"))
}

fn valid_entry(entry: &Entry) -> bool {
    clean_path(&entry.path)
        && entry.head.as_deref().is_none_or(is_oid)
        && entry.branch.as_deref().is_none_or(remotes::valid_branch)
        && remotes::valid_settings(entry)
}

fn read(root: &Path) -> Result<Option<(File, String)>, String> {
    if is_worktree(root) || is_bare(root) {
        return Err("当前选择的是单个仓库。请添加它的上级目录来管理清单".into());
    }
    let path = root.join(FILENAME);
    let meta = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("无法检查 repoloom.json，请确认目录已同步".into()),
        Ok(meta) => meta,
    };
    if !meta.is_file() || meta.is_symlink() || meta.len() > LIMIT as u64 {
        return Err("清单须为不超过 2 MiB 的普通文件，已跳过链接或异常文件".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take((LIMIT + 1) as u64).read_to_end(&mut bytes))
        .map_err(|_| "读取 repoloom.json 失败，请确认文件已同步")?;
    if bytes.len() > LIMIT {
        return Err(INVALID.into());
    }
    let file: File = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let mut seen = HashSet::new();
    if file.format != "RepoLoom"
        || file.version != 1
        || file.generated_at < 0
        || file
            .repositories
            .iter()
            .any(|r| !valid_entry(r) || !seen.insert(r.path.to_lowercase()))
    {
        return Err(INVALID.into());
    }
    Ok(Some((file, digest(&bytes))))
}

/// A newer backup can use old addresses only after verifying ancestry.
pub(super) fn previous_commit(repo: &Path, prior: &Entry, current: Option<&str>) -> bool {
    let (Some(old), Some(now)) = (prior.head.as_deref(), current) else {
        return false;
    };
    old != now
        && git(&["merge-base", "--is-ancestor", old, now], Some(repo))
            .is_ok_and(|result| result.status.success())
}

pub(super) fn inspect(root: &Path, rows: &mut [SourceRepo]) -> Status {
    let (file, revision) = match read(root) {
        Ok(None) => return Status::default(),
        Ok(Some(value)) => value,
        Err(error) => {
            return Status {
                error: Some(error),
                ..Default::default()
            };
        }
    };
    let total = file.repositories.len();
    let mut entries: BTreeMap<_, _> = file
        .repositories
        .into_iter()
        .map(|e| (e.path.clone(), e))
        .collect();
    let prior = rows
        .iter_mut()
        .filter_map(|row| {
            row.saved = entries.remove(&row.relative_path);
            let old = row.saved.as_ref()?;
            (old.branch == row.branch
                && old.bare == row.bare
                && !old.remotes.is_empty()
                && old.head != row.head)
                .then_some(row)
        })
        .collect();
    super::catalog::read_many(prior, |row| {
        row.previous_snapshot = row
            .saved
            .as_ref()
            .is_some_and(|e| previous_commit(Path::new(&row.path), e, row.head.as_deref()));
    });
    Status {
        revision: Some(revision),
        generated_at: Some(file.generated_at),
        total,
        missing: entries.into_keys().collect(),
        error: None,
    }
}

pub(super) fn for_restore(root: &Path, path: &Path, revision: &str) -> Result<Entry, String> {
    let name = relative(root, path)?;
    let (file, hash) = read(root)?.ok_or("清单已移除，请重新检查")?;
    if hash != revision {
        return Err("清单已变化，请重新检查并确认远端".into());
    }
    file.repositories
        .into_iter()
        .find(|entry| entry.path == name)
        .ok_or_else(|| "清单中找不到这个仓库".into())
}

#[derive(Debug, Copy, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    pub include_remotes: bool,
    pub keep_missing: bool,
}

pub fn preview(db: &Db, source: &BackupSource, options: Options) -> Result<Preview, String> {
    make_plan(db, source, options, crate::now_ms())
}

fn make_plan(
    db: &Db,
    source: &BackupSource,
    options: Options,
    generated_at: i64,
) -> Result<Preview, String> {
    let report = source_report(db, source)?;
    if let Some(error) = report.manifest.error {
        return Err(error);
    }
    if report.incomplete > 0 || !report.manifest.missing.is_empty() {
        return Err("部分目录或旧清单中的仓库不可读。请核对同步状态，旧清单已保留".into());
    }
    if report.repos.is_empty() {
        return Err("没有可写入清单的仓库".into());
    }
    let mut seen = HashSet::new();
    let mut repositories = Vec::new();
    let mut skipped_remotes = 0;
    let mut changes = Vec::new();
    let mut conflicts = Vec::new();
    for row in report.repos {
        let mut entry = Entry {
            path: row.relative_path,
            bare: row.bare,
            branch: row.branch,
            head: row.head,
            remotes: Vec::new(),
            tracking: None,
            push_remote: None,
        };
        if options.include_remotes {
            // Never infer an origin by folder name. Two checkouts can track
            // different forks even if they share every commit today.
            let paths: BTreeSet<_> = row
                .relations
                .iter()
                .filter(|r| r.verified && r.bound && r.remote.is_some())
                .map(|r| &r.path)
                .collect();
            let mut settings = None;
            if paths.is_empty() && row.saved.as_ref().is_none_or(|e| e.remotes.is_empty()) {
                // Some pre-existing backup repositories have their own upstream.
                let (config, omitted) =
                    remotes::export(Path::new(&row.path), entry.branch.as_deref())?;
                skipped_remotes += omitted;
                if !config.0.is_empty() {
                    changes.push(format!("{} · 未关联开发仓，地址取自备份库本身", entry.path));
                    settings = Some(config);
                }
            }
            for path in paths {
                if row
                    .saved
                    .as_ref()
                    .is_some_and(|prior| prior.head != entry.head)
                    && !super::catalog::related(
                        Path::new(path),
                        Path::new(&row.path),
                        entry.head.as_deref(),
                    )
                {
                    return Err(format!(
                        "{} 的备份和开发仓已没有可验证的共同提交，请核对后再生成清单",
                        entry.path
                    ));
                }
                let (config, omitted) = remotes::export(Path::new(path), entry.branch.as_deref())?;
                skipped_remotes += omitted;
                if config.0.is_empty() {
                    continue;
                }
                if settings.as_ref().is_some_and(|s| s != &config) {
                    conflicts.push(entry.path.clone());
                    settings = None;
                    break;
                }
                settings = Some(config);
            }
            if let Some((remotes, tracking, push_remote)) = settings {
                entry.remotes = remotes;
                entry.tracking = tracking;
                entry.push_remote = push_remote;
            }
        }
        if let Some(old) = row.saved {
            let no_settings = entry.remotes.is_empty();
            let mut validated = false;
            for remote in old.remotes {
                let name = &remote.name;
                if let Some(new) = entry.remotes.iter().find(|r| r.name == *name) {
                    if new != &remote {
                        changes.push(format!("{} · {name} 的地址已修改", entry.path));
                    }
                } else if options.include_remotes && options.keep_missing {
                    if !validated
                        && old.head != entry.head
                        && !old.head.as_ref().is_some_and(|h| {
                            git(
                                &["merge-base", "--is-ancestor", h, "HEAD"],
                                Some(Path::new(&row.path)),
                            )
                            .is_ok_and(|out| out.status.success())
                        })
                    {
                        return Err(format!(
                            "{} 的历史已变化。请核对开发仓库或取消沿用旧远端",
                            entry.path
                        ));
                    }
                    validated = true;
                    changes.push(format!("{} · 沿用旧清单中的 {name}", entry.path));
                    entry.remotes.push(remote);
                } else {
                    changes.push(format!("{} · 将移除 {name}", entry.path));
                }
            }
            if validated && no_settings && old.branch == entry.branch {
                entry.tracking = old.tracking;
                entry.push_remote = old.push_remote;
            } else if entry.tracking != old.tracking || entry.push_remote != old.push_remote {
                changes.push(format!("{} · 默认分支的拉取或推送设置有变动", entry.path));
            }
        }
        entry.remotes.sort_by(|a, b| a.name.cmp(&b.name));
        if !valid_entry(&entry) || !seen.insert(entry.path.to_lowercase()) {
            return Err("有无法跨设备使用的路径、分支或重名目录，未写入清单".into());
        }
        repositories.push(entry);
    }
    repositories.sort_by(|a, b| a.path.cmp(&b.path));
    let total = repositories.len();
    let with_remotes = repositories
        .iter()
        .filter(|e| !e.remotes.is_empty())
        .count();
    let file = File {
        format: "RepoLoom".into(),
        version: 1,
        generated_at,
        repositories,
    };
    let check = serde_json::to_vec(&(report.manifest.revision, &file, options))
        .map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())? + "\n";
    if json.len() > LIMIT {
        return Err("清单超过 2 MiB，请选择较小的备份目录".into());
    }
    Ok(Preview {
        fingerprint: format!("{generated_at}:{}", digest(&check)),
        json,
        total,
        with_remotes,
        skipped_remotes,
        changes,
        conflicts,
    })
}

/// Rebuild the exact bytes shown in the preview, including its timestamp.
/// The UI never provides file contents or a destination path.
pub fn save(
    db: &Db,
    source: &BackupSource,
    options: Options,
    expected: &str,
) -> Result<(), String> {
    let root = fs::canonicalize(&source.path).map_err(|_| "备份位置不可用")?;
    let previous = read(&root)?.map(|(_, hash)| hash);
    let timestamp = expected
        .split_once(':')
        .and_then(|(t, _)| t.parse::<i64>().ok())
        .filter(|t| *t >= 0 && *t <= crate::now_ms())
        .ok_or("请重新预览清单")?;
    let plan = make_plan(db, source, options, timestamp)?;
    if plan.fingerprint != expected {
        return Err("清单或仓库已变化，请重新预览".into());
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(&root).map_err(|e| format!("无法创建清单临时文件，{e}"))?;
    tmp.write_all(plan.json.as_bytes())
        .and_then(|_| tmp.as_file_mut().sync_all())
        .map_err(|e| format!("写入临时清单失败，{e}"))?;
    if read(&root)?.map(|(_, hash)| hash) != previous {
        return Err("清单已被其他设备更新，请重新预览".into());
    }
    let path = root.join(FILENAME);
    if previous.is_some() {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    }
    .map_err(|e| format!("保存清单失败，{e}"))?;
    Ok(())
}
