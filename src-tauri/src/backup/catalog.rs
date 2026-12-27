//! Compare the actual repositories with the active index. A saved catalog
//! never supplies a filesystem path to Git.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

use super::{
    BackupError, BackupRepo, BackupSource, Db, RECEIVER, canonical, discover_source, git, git_out,
    git_path, gitinfo, manifest, receiver_needed, remote_path, sanitize_name, source_repository,
    target, update_db_remote, validate_remote_name, verify_proposed_remote, verify_push_path,
};
use crate::models::{BackupSourceReport, LocalRelation, SourceRepo};

pub(super) fn head(repo: &Path) -> Result<Option<String>, String> {
    let output = git(&["rev-parse", "--verify", "--quiet", "HEAD"], Some(repo))?;
    let oid = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if output.status.success() && manifest::is_oid(&oid) {
        return Ok(Some(oid));
    }
    if output.status.code() == Some(1)
        && git_out(
            &[
                "for-each-ref",
                "--count=1",
                "--format=%(refname)",
                "refs/heads",
            ],
            Some(repo),
        )?
        .is_empty()
        && git_out(&["symbolic-ref", "-q", "HEAD"], Some(repo)).is_ok()
    {
        return Ok(None);
    }
    Err("无法读取仓库默认分支，请检查同步状态".into())
}

fn related(local: &Path, backup: &Path, saved: Option<&str>) -> bool {
    let Some(saved) = saved else { return false };
    let Ok(Some(current)) = head(local) else {
        return false;
    };
    let ancestor = |dir: &Path, sha: &str| {
        git(&["merge-base", "--is-ancestor", sha, "HEAD"], Some(dir))
            .is_ok_and(|result| result.status.success())
    };
    current == saved || ancestor(local, saved) || ancestor(backup, &current)
}

fn relation(
    repo: &BackupRepo,
    remote: Option<String>,
    verified: bool,
    bound: bool,
) -> LocalRelation {
    LocalRelation {
        repo_id: repo.id,
        name: repo.name.clone(),
        path: repo.path.clone(),
        remote,
        verified,
        bound,
    }
}

pub fn source_report(db: &Db, source: &BackupSource) -> Result<BackupSourceReport, String> {
    let root =
        fs::canonicalize(&source.path).map_err(|_| "备份位置不可用，请检查挂载或同步状态")?;
    fs::read_dir(&root).map_err(|_| "备份位置不可读")?;
    let (found, mut incomplete) = discover_source(&root, 10);
    let mut rows = Vec::new();
    let mut targets = HashMap::new();
    let mut names: HashMap<String, Vec<usize>> = HashMap::new();
    let mut tips: HashMap<String, Vec<usize>> = HashMap::new();
    for (name, path, bare) in found {
        let Ok((path, _)) = source_repository(source, &path) else {
            incomplete += 1;
            continue;
        };
        let Ok(oid) = head(&path) else {
            incomplete += 1;
            continue;
        };
        let idx = rows.len();
        names.entry(name.to_lowercase()).or_default().push(idx);
        if let Some(sha) = &oid {
            tips.entry(sha.clone()).or_default().push(idx);
        }
        targets.insert(path.clone(), idx);
        let branch =
            gitinfo::resolve_git_dir(&path).and_then(|(dir, _)| gitinfo::read_head(&dir).0);
        rows.push(SourceRepo {
            name,
            relative_path: manifest::relative(&root, &path)?,
            path: path.to_string_lossy().into_owned(),
            bare,
            branch,
            head: oid,
            relations: Vec::new(),
            saved: None,
            matched_repo_id: None,
            matched_repo_name: None,
            matched_repo_path: None,
        });
    }
    let mut monitored_without_source = 0;
    for repo in db.list_backup_repos()? {
        let local = Path::new(&repo.path);
        let Some((dir, _)) = gitinfo::resolve_git_dir(local) else {
            monitored_without_source += 1;
            continue;
        };
        let original = canonical(local);
        if original.starts_with(&root) {
            continue;
        }
        let mut seen = HashSet::new();
        let mut linked = false;
        for (remote, url) in gitinfo::parse_remotes(&dir) {
            let Some(relative) = gitinfo::local_path_from_url(&url) else {
                continue;
            };
            let dest = canonical(&local.join(relative));
            let Some(&idx) = targets.get(&dest) else {
                continue;
            };
            if dest.starts_with(&original) || validate_remote_name(&remote).is_err() {
                continue;
            }
            seen.insert(idx);
            let verified = remote_path(local, &remote, false).ok().flatten().as_ref()
                == Some(&dest)
                && verify_push_path(local, &remote, &dest).is_ok();
            let bound = verified && target::bound(local, &remote, &dest).unwrap_or(false);
            let row = &mut rows[idx];
            if verified {
                linked = true;
                row.matched_repo_id.get_or_insert(repo.id);
                row.matched_repo_name
                    .get_or_insert_with(|| repo.name.clone());
                row.matched_repo_path
                    .get_or_insert_with(|| repo.path.clone());
            }
            row.relations
                .push(relation(&repo, Some(remote), verified, bound));
        }
        if !linked {
            monitored_without_source += 1;
        }
        let key = sanitize_name(&repo.name).to_lowercase();
        let matches = names
            .get(&key)
            .into_iter()
            .chain(repo.head_sha.as_ref().and_then(|h| tips.get(h)))
            .flatten();
        for &idx in matches {
            if !seen.insert(idx) {
                continue;
            }
            let row = &mut rows[idx];
            let dest = Path::new(&row.path);
            if dest.starts_with(&original) {
                continue;
            }
            let verified = related(local, dest, row.head.as_deref());
            if verified || row.name.to_lowercase() == key {
                row.relations.push(relation(&repo, None, verified, false));
            }
        }
    }
    let matched = rows.iter().filter(|r| r.matched_repo_id.is_some()).count() as i64;
    let manifest = manifest::inspect(&root, &mut rows);
    Ok(BackupSourceReport {
        source: BackupSource {
            repo_count: rows.len() as i64,
            ..source.clone()
        },
        unmatched: rows.len() as i64 - matched,
        repos: rows,
        matched,
        monitored_without_source,
        manifest,
        incomplete,
    })
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Link {
    pub repo_id: i64,
    pub local_path: String,
    pub path: String,
    pub expected_head: Option<String>,
    pub remote_name: String,
}

/// Re-check both paths and shared history on the actual checkout. No fetch,
/// push or mutation of the shared repository is needed to create this link.
pub fn link_repository(db: &Db, source: &BackupSource, request: &Link) -> Result<(), String> {
    let remote = validate_remote_name(request.remote_name.trim())?;
    let repo = db
        .list_backup_repos()?
        .into_iter()
        .find(|r| r.id == request.repo_id && r.path == request.local_path)
        .ok_or("本地仓库已变化，请重新检查")?;
    let local = fs::canonicalize(&repo.path).map_err(|_| "本地仓库不可用")?;
    let (dest, bare) = source_repository(source, Path::new(&request.path))?;
    if local.starts_with(&dest)
        || dest.starts_with(&local)
        || local.starts_with(canonical(Path::new(&source.path)))
        || gitinfo::resolve_git_dir(&local).is_none()
        || head(&dest)? != request.expected_head
        || !related(&local, &dest, request.expected_head.as_deref())
    {
        return Err("仓库已变化或无法确认提交关系，未添加远端".into());
    }
    let existing = remote_path(&local, remote, false).map_err(BackupError::message)?;
    if let Some(path) = &existing {
        if path != &dest {
            return Err(format!("已有同名远端 {remote} 指向其他位置，未更改"));
        }
        verify_push_path(&local, remote, &dest).map_err(BackupError::message)?;
    } else {
        verify_proposed_remote(&local, remote, &dest).map_err(BackupError::message)?;
    }
    let compatible =
        !bare && receiver_needed(&local, remote, &dest).map_err(BackupError::message)?;
    if existing.is_none() {
        git_out(
            &["remote", "add", "--", remote, &git_path(&dest)],
            Some(&local),
        )?;
        verify_push_path(&local, remote, &dest).map_err(BackupError::message)?;
    }
    if compatible {
        git_out(
            &[
                "config",
                "--local",
                &format!("remote.{remote}.receivepack"),
                RECEIVER,
            ],
            Some(&local),
        )?;
    }
    target::bind(&local, remote, &dest)?;
    update_db_remote(db, &repo);
    Ok(())
}
