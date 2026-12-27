//! Compare the actual repositories with the active index. A saved catalog
//! never supplies a filesystem path to Git.
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::Deserialize;

use super::{
    BackupError, BackupRepo, BackupSource, Db, RECEIVER, canonical, discover_source, git, git_out,
    git_path, gitinfo, manifest, receiver_needed, remote_path, sanitize_name, source_repository,
    target, update_db_remote, validate_remote_name, verify_proposed_remote, verify_push_path,
};
use crate::models::{BackupSourceReport, LocalRelation, SourceRepo};

/// Share a bounded pool across scans and previews. Git process creation is
/// costly on Windows, while too many simultaneous reads can swamp a cloud mount.
pub(super) fn read_many<T: Send, R: Send>(
    items: Vec<T>,
    read: impl Fn(T) -> R + Send + Sync,
) -> Vec<R> {
    static POOL: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .thread_name(|n| format!("catalog-{n}"))
            .build()
            .ok()
    });
    if let Some(pool) = POOL.as_ref()
        && items.len() > 1
    {
        pool.install(|| items.into_par_iter().map(read).collect())
    } else {
        items.into_iter().map(read).collect()
    }
}

pub(super) fn head(repo: &Path) -> Result<Option<String>, String> {
    let output = git(
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        Some(repo),
    )?;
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

pub(super) fn related(local: &Path, backup: &Path, saved: Option<&str>) -> bool {
    let Some(saved) = saved else { return false };
    let Ok(Some(current)) = head(local) else {
        return false;
    };
    let ancestor = |dir: &Path, sha: &str| {
        git(&["merge-base", "--is-ancestor", sha, "HEAD"], Some(dir))
            .is_ok_and(|result| result.status.success())
    };
    if current == saved || ancestor(local, saved) || ancestor(backup, &current) {
        return true;
    }
    // Divergent copies can still be linked. Compare a bounded window of
    // actual commits without fetching, merging, or modifying either side.
    let recent = |path: &Path| git_out(&["rev-list", "--max-count=64", "HEAD"], Some(path));
    let (Ok(left), Ok(right)) = (recent(local), recent(backup)) else {
        return false;
    };
    let commits: HashSet<_> = left.lines().collect();
    right
        .lines()
        .any(|h| manifest::is_oid(h) && commits.contains(h))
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

struct CatalogIndex {
    targets: HashMap<PathBuf, usize>,
    names: HashMap<String, Vec<usize>>,
    tips: HashMap<String, Vec<usize>>,
}

enum LocalState {
    Inside(Option<usize>),
    External(Vec<(usize, LocalRelation)>),
}

impl CatalogIndex {
    fn compare(&self, root: &Path, rows: &[SourceRepo], repo: BackupRepo) -> LocalState {
        let local = Path::new(&repo.path);
        let Some((dir, _)) = gitinfo::resolve_git_dir(local) else {
            return LocalState::External(Vec::new());
        };
        let original = canonical(local);
        if original.starts_with(root) {
            return LocalState::Inside(self.targets.get(&original).copied());
        }
        let mut seen = HashSet::new();
        let mut matches = Vec::new();
        for (remote, url) in gitinfo::parse_remotes(&dir) {
            let Some(relative) = gitinfo::local_path_from_url(&url) else {
                continue;
            };
            let dest = canonical(&local.join(relative));
            let Some(&idx) = self.targets.get(&dest) else {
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
            matches.push((idx, relation(&repo, Some(remote), verified, bound)));
        }
        let key = sanitize_name(&repo.name).to_lowercase();
        let candidates = self
            .names
            .get(&key)
            .into_iter()
            .chain(repo.head_sha.as_ref().and_then(|h| self.tips.get(h)))
            .flatten();
        for &idx in candidates {
            if !seen.insert(idx) {
                continue;
            }
            let row = &rows[idx];
            let dest = Path::new(&row.path);
            if dest.starts_with(&original) {
                continue;
            }
            let verified = related(local, dest, row.head.as_deref());
            if verified || row.name.to_lowercase() == key {
                matches.push((idx, relation(&repo, None, verified, false)));
            }
        }
        LocalState::External(matches)
    }
}

pub fn source_report(db: &Db, source: &BackupSource) -> Result<BackupSourceReport, String> {
    let root =
        fs::canonicalize(&source.path).map_err(|_| "备份位置不可用，请检查挂载或同步状态")?;
    fs::read_dir(&root).map_err(|_| "备份位置不可读")?;
    let (found, mut incomplete) = discover_source(&root, 10, true);
    let inspected = read_many(found, |(name, dir, _)| -> Result<_, String> {
        let (path, bare) = source_repository(source, &dir)?;
        let oid = head(&path)?;
        let branch =
            gitinfo::resolve_git_dir(&path).and_then(|(dir, _)| gitinfo::read_head(&dir).0);
        let row = SourceRepo {
            name,
            relative_path: manifest::relative(&root, &path)?,
            path: path.to_string_lossy().into_owned(),
            bare,
            branch,
            head: oid,
            relations: Vec::new(),
            saved: None,
            indexed: false,
            previous_snapshot: false,
            matched_repo_id: None,
            matched_repo_name: None,
            matched_repo_path: None,
        };
        Ok((path, row))
    });
    let mut rows = Vec::new();
    let mut index = CatalogIndex {
        targets: HashMap::new(),
        names: HashMap::new(),
        tips: HashMap::new(),
    };
    for result in inspected {
        let Ok((path, row)) = result else {
            incomplete += 1;
            continue;
        };
        let idx = rows.len();
        index
            .names
            .entry(row.name.to_lowercase())
            .or_default()
            .push(idx);
        if let Some(sha) = &row.head {
            index.tips.entry(sha.clone()).or_default().push(idx);
        }
        index.targets.insert(path, idx);
        rows.push(row);
    }
    let mut monitored_without_source = 0;
    let comparisons = read_many(db.list_backup_repos()?, |repo| {
        index.compare(&root, &rows, repo)
    });
    for state in comparisons {
        match state {
            LocalState::Inside(Some(idx)) => rows[idx].indexed = true,
            LocalState::Inside(None) => {}
            LocalState::External(matches) => {
                let mut linked = false;
                for (idx, link) in matches {
                    let row = &mut rows[idx];
                    if link.verified && link.remote.is_some() {
                        linked = true;
                        row.matched_repo_id.get_or_insert(link.repo_id);
                        row.matched_repo_name
                            .get_or_insert_with(|| link.name.clone());
                        row.matched_repo_path
                            .get_or_insert_with(|| link.path.clone());
                    }
                    row.relations.push(link);
                }
                if !linked {
                    monitored_without_source += 1;
                }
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
