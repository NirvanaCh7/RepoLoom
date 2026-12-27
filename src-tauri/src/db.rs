use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};

mod activity;
mod github;
use crate::gitinfo::Probe;
use crate::models::{
    BackupRepo, BackupSource, CommitInfo, IgnoredPath, Repo, RepoPage, RepoQuery, Root, Stats,
};

const REPO_COLUMNS: &str = "r.id, r.path, r.name, r.kind, r.remote_url, r.remote_host, r.remote_owner, r.remote_name, \
r.branch, r.head_sha, r.head_subject, r.head_author, r.last_commit_at, r.dirty_files, r.ahead, r.behind, \
r.branch_count, r.tag_count, r.size_bytes, r.git_bytes, r.code_bytes, r.untracked_bytes, r.ignored_bytes, r.status, r.favorite, r.notes, r.last_seen_at, r.root_id, o.path AS root_path";

fn map_repo(row: &rusqlite::Row<'_>) -> rusqlite::Result<Repo> {
    Ok(Repo {
        id: row.get(0)?,
        path: row.get(1)?,
        name: row.get(2)?,
        kind: row.get(3)?,
        remote_url: row.get(4)?,
        remote_host: row.get(5)?,
        remote_owner: row.get(6)?,
        remote_name: row.get(7)?,
        branch: row.get(8)?,
        head_sha: row.get(9)?,
        head_subject: row.get(10)?,
        head_author: row.get(11)?,
        last_commit_at: row.get(12)?,
        dirty_files: row.get(13)?,
        ahead: row.get(14)?,
        behind: row.get(15)?,
        branch_count: row.get(16)?,
        tag_count: row.get(17)?,
        size_bytes: row.get(18)?,
        git_bytes: row.get(19)?,
        code_bytes: row.get(20)?,
        untracked_bytes: row.get(21)?,
        ignored_bytes: row.get(22)?,
        status: row.get(23)?,
        favorite: row.get::<_, i64>(24)? != 0,
        notes: row.get(25)?,
        last_seen_at: row.get(26)?,
        root_id: row.get(27)?,
        root_path: row.get(28)?,
    })
}

/// v0.1.0 and earlier databases have user_version = 0. New databases start
/// there too, so a fresh install follows the same steps as an upgrade.
fn migrate_to_v1(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(include_str!("schema/v0.sql"))?;
    let mut stmt = conn.prepare("PRAGMA table_info(repos)")?;
    let existing = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    for column in [
        "git_bytes",
        "code_bytes",
        "untracked_bytes",
        "ignored_bytes",
    ] {
        if !existing.contains(column) {
            conn.execute(
                &format!("ALTER TABLE repos ADD COLUMN {column} INTEGER NOT NULL DEFAULT 0"),
                [],
            )?;
        }
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_repos_recent \
         ON repos(status, COALESCE(last_commit_at, 0) DESC, name, id)",
    )
}

fn migrate_to_v2(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(include_str!("schema/v2.sql"))
}

fn migrate_to_v3(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(include_str!("schema/v3.sql"))
}

fn migrate(conn: &mut Connection) -> Result<(), String> {
    const STEPS: &[fn(&Connection) -> rusqlite::Result<()>] =
        &[migrate_to_v1, migrate_to_v2, migrate_to_v3];
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !(0..=STEPS.len() as i64).contains(&version) {
        return Err(format!(
            "不支持的索引数据库版本 {version}，请检查 RepoLoom 版本"
        ));
    }
    for (i, step) in STEPS.iter().enumerate().skip(version as usize) {
        let next = i as i64 + 1;
        step(&tx).map_err(|e| format!("迁移索引数据库到版本 {next} 失败: {e}"))?;
        tx.pragma_update(None, "user_version", next)
            .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut conn = Connection::open(path).map_err(|e| format!("打开数据库失败: {e}"))?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(|e| format!("启用外键失败: {e}"))?;
        migrate(&mut conn)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| format!("设置 WAL 失败: {e}"))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| format!("设置 synchronous 失败: {e}"))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn list_roots(&self) -> Result<Vec<Root>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT r.id, r.path, r.enabled, r.created_at, r.last_scan_at, \
                 (SELECT COUNT(*) FROM repos p WHERE p.root_id = r.id AND p.status = 'active') \
                 FROM roots r ORDER BY r.path",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Root {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    enabled: row.get::<_, i64>(2)? != 0,
                    created_at: row.get(3)?,
                    last_scan_at: row.get(4)?,
                    repo_count: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())
    }

    pub fn add_root(&self, path: &str, now: i64) -> Result<Root, String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO roots (path, enabled, created_at) VALUES (?1, 1, ?2) \
             ON CONFLICT(path) DO UPDATE SET enabled = 1",
            params![path, now],
        )
        .map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT r.id, r.path, r.enabled, r.created_at, r.last_scan_at, \
                 (SELECT COUNT(*) FROM repos p WHERE p.root_id = r.id AND p.status = 'active') \
                 FROM roots r WHERE r.path = ?1",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_row([path], |row| {
            Ok(Root {
                id: row.get(0)?,
                path: row.get(1)?,
                enabled: row.get::<_, i64>(2)? != 0,
                created_at: row.get(3)?,
                last_scan_at: row.get(4)?,
                repo_count: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())
    }

    pub fn set_root_enabled(&self, id: i64, enabled: bool) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE roots SET enabled = ?2 WHERE id = ?1",
            params![id, enabled as i64],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn remove_root(&self, id: i64, purge_repos: bool) -> Result<(), String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if purge_repos {
            tx.execute("DELETE FROM repos WHERE root_id = ?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        tx.execute("DELETE FROM roots WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn list_backup_sources(&self) -> Result<Vec<BackupSource>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, path, created_at FROM backup_sources ORDER BY created_at, name",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(BackupSource {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    path: row.get(2)?,
                    created_at: row.get(3)?,
                    repo_count: 0,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())
    }

    pub fn add_backup_source(
        &self,
        name: &str,
        path: &str,
        now: i64,
    ) -> Result<BackupSource, String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO backup_sources (name, path, created_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT(path) DO UPDATE SET name = ?1",
            params![name, path, now],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, name, path, created_at FROM backup_sources WHERE path = ?1",
            [path],
            |row| {
                Ok(BackupSource {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    path: row.get(2)?,
                    created_at: row.get(3)?,
                    repo_count: 0,
                })
            },
        )
        .map_err(|e| e.to_string())
    }

    pub fn get_backup_source(&self, id: i64) -> Result<Option<BackupSource>, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, name, path, created_at FROM backup_sources WHERE id = ?1",
            [id],
            |row| {
                Ok(BackupSource {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    path: row.get(2)?,
                    created_at: row.get(3)?,
                    repo_count: 0,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn remove_backup_source(&self, id: i64) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM backup_sources WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_repos(&self, query: &RepoQuery) -> Result<Vec<Repo>, String> {
        let conn = self.conn.lock().unwrap();
        RepoSelect::new(query)
            .fetch(&conn)
            .map_err(|e| e.to_string())
    }

    /// A backup operation must use the whole active index, independent of the
    /// page size and sort order used in the repository browser.
    pub fn list_backup_repos(&self) -> Result<Vec<BackupRepo>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, path, branch, size_bytes, head_sha FROM repos
             WHERE status = 'active' ORDER BY name COLLATE NOCASE, id",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map([], |row| {
            Ok(BackupRepo {
                head_sha: row.get(5)?,
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                branch: row.get(3)?,
                size_bytes: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())
    }

    pub fn list_repo_page(&self, query: &RepoQuery) -> Result<RepoPage, String> {
        // Count and read under the same lock, including when a scan is finishing.
        let conn = self.conn.lock().unwrap();
        let mut select = RepoSelect::new(query);
        let (total, with_remote): (i64, i64) = conn
            .query_row(
                &format!(
                    "SELECT COUNT(*), COUNT(r.remote_url) FROM repos r {}",
                    select.filter
                ),
                params_from_iter(&select.args),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        // Removing the last result on the last page moves back one page.
        let last = (total - 1).max(0) / select.limit * select.limit;
        select.offset = select.offset.min(last);
        let offset = select.offset;
        let repos = select.fetch(&conn).map_err(|e| e.to_string())?;
        Ok(RepoPage {
            repos,
            total,
            with_remote,
            offset,
        })
    }

    pub fn get_repo(&self, id: i64) -> Result<Option<Repo>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {REPO_COLUMNS} FROM repos r LEFT JOIN roots o ON o.id = r.root_id WHERE r.id = ?1"
            ))
            .map_err(|e| e.to_string())?;
        stmt.query_row([id], map_repo)
            .optional()
            .map_err(|e| e.to_string())
    }

    pub(crate) fn indexed_heads(
        &self,
        root: i64,
    ) -> Result<HashMap<String, Option<CommitInfo>>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT path, head_sha, head_author, head_subject, last_commit_at FROM repos \
                 WHERE root_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([root], |row| {
                let head = match (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?) {
                    (Some(sha), Some(author), Some(subject), Some(at)) => Some(CommitInfo {
                        sha,
                        author,
                        subject,
                        at,
                    }),
                    _ => None,
                };
                Ok((row.get(0)?, head))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string())
    }

    pub fn upsert_many(
        &self,
        probes: &[(Probe, Option<i64>)],
        now: i64,
    ) -> Result<(i64, i64), String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let counts = write_probes(&tx, probes, now).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(counts)
    }

    pub fn mark_missing(
        &self,
        scanned_root_ids: &[i64],
        found: &HashSet<String>,
    ) -> Result<i64, String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let missing = mark_missing(&tx, scanned_root_ids, |path| found.contains(path))
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(missing)
    }

    /// Publish the snapshot and scan history together. A cancellation before
    /// commit rolls everything back, including root timestamps and missing flags.
    pub(crate) fn commit_scan(
        &self,
        probes: &[(Probe, Option<i64>)],
        completed: &[i64],
        started_at: i64,
        duration_ms: i64,
        cancel: &AtomicBool,
    ) -> Result<Option<(i64, i64, i64)>, String> {
        let found: HashSet<&str> = probes.iter().map(|(p, _)| p.path.as_str()).collect();
        let mut conn = self.conn.lock().unwrap();
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let (added, updated) = write_probes(&tx, probes, started_at).map_err(|e| e.to_string())?;
        let missing =
            mark_missing(&tx, completed, |path| found.contains(path)).map_err(|e| e.to_string())?;
        let finished_at = started_at + duration_ms;
        for id in completed {
            tx.execute(
                "UPDATE roots SET last_scan_at = ?2 WHERE id = ?1",
                params![id, finished_at],
            )
            .map_err(|e| e.to_string())?;
        }
        if !completed.is_empty() {
            let roots = completed
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            tx.execute(
                "INSERT INTO scans (started_at, finished_at, duration_ms, roots, added, updated, missing) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![started_at, finished_at, duration_ms, roots, added, updated, missing],
            ).map_err(|e| e.to_string())?;
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some((added, updated, missing)))
    }

    pub fn toggle_favorite(&self, id: i64) -> Result<bool, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "UPDATE repos SET favorite = NOT favorite WHERE id = ?1 RETURNING favorite",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "仓库不存在".to_string())
    }

    pub fn set_favorite(&self, id: i64, favorite: bool) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE repos SET favorite = ?2 WHERE id = ?1",
            params![id, favorite as i64],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_status(&self, id: i64, status: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE repos SET status = ?2 WHERE id = ?1",
            params![id, status],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_notes(&self, id: i64, notes: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE repos SET notes = ?2 WHERE id = ?1",
            params![id, notes],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_repo_remote(
        &self,
        id: i64,
        url: Option<&str>,
        host: Option<&str>,
        owner: Option<&str>,
        name: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE repos SET remote_url = ?2, remote_host = ?3, remote_owner = ?4, remote_name = ?5 \
             WHERE id = ?1",
            params![id, url, host, owner, name],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn ignored_paths(&self) -> Result<Vec<IgnoredPath>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT path, reason, created_at FROM ignored_repos ORDER BY created_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(IgnoredPath {
                    path: row.get(0)?,
                    reason: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())
    }

    pub fn ignored_set(&self) -> Result<HashSet<String>, String> {
        Ok(self
            .ignored_paths()?
            .into_iter()
            .map(|item| item.path)
            .collect())
    }

    pub fn unignore(&self, path: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM ignored_repos WHERE path = ?1", params![path])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Removes a repo from the index and remembers the path so the next scan will not re-add it.
    pub fn forget_repo(&self, id: i64, reason: &str, now: i64) -> Result<(), String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let path: Option<String> = tx
            .query_row("SELECT path FROM repos WHERE id = ?1", params![id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(path) = path else {
            return Err("仓库不存在".to_string());
        };
        tx.execute(
            "INSERT INTO ignored_repos (path, reason, created_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT(path) DO UPDATE SET reason = excluded.reason, created_at = excluded.created_at",
            params![path, reason, now],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM repos WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Wipe every indexed row and persisted setting, returning the app to a first-run state.
    /// Only RepoLoom's own index is touched; repositories on disk are left alone.
    pub fn reset_all(&self) -> Result<(), String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for table in [
            "repos",
            "scans",
            "roots",
            "settings",
            "ignored_repos",
            "backup_sources",
            "github_pins",
            "github_cache",
            "github_clones",
            "github_copies",
            "github_archives",
            "github_watch_items",
            "github_items",
            "github_watches",
        ] {
            tx.execute(&format!("DELETE FROM {table}"), [])
                .map_err(|e| format!("清空 {table} 失败: {e}"))?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get::<_, String>(0)
        })
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn quick_check(&self) -> Result<String, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())
    }

    pub fn stats(&self) -> Result<Stats, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE status = 'active'), \
             COUNT(*) FILTER (WHERE status = 'missing'), \
             COUNT(*) FILTER (WHERE status = 'active' AND dirty_files > 0), \
             COUNT(*) FILTER (WHERE favorite = 1), COUNT(remote_url), \
             (SELECT COUNT(*) FROM roots), (SELECT MAX(finished_at) FROM scans) FROM repos",
            [],
            |r| {
                Ok(Stats {
                    total: r.get(0)?,
                    active: r.get(1)?,
                    missing: r.get(2)?,
                    dirty: r.get(3)?,
                    favorites: r.get(4)?,
                    with_remote: r.get(5)?,
                    roots: r.get(6)?,
                    last_scan_at: r.get(7)?,
                })
            },
        )
        .map_err(|e| e.to_string())
    }
}

struct RepoSelect {
    filter: String,
    args: Vec<Value>,
    order: &'static str,
    limit: i64,
    offset: i64,
}

impl RepoSelect {
    fn new(query: &RepoQuery) -> Self {
        let mut filter = String::from("WHERE 1 = 1");
        let mut args = Vec::new();
        if let Some(search) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            // Treat the query as literal text, including common filename characters _ and %.
            let pattern = search
                .replace('^', "^^")
                .replace('%', "^%")
                .replace('_', "^_");
            let fields = [
                "name",
                "path",
                "remote_url",
                "remote_host",
                "remote_owner",
                "remote_name",
                "head_subject",
                "head_author",
                "head_sha",
            ];
            let matches = fields
                .map(|col| format!("r.{col} LIKE ?1 ESCAPE '^'"))
                .join(" OR ");
            filter.push_str(&format!(" AND ({matches})"));
            args.push(Value::Text(format!("%{pattern}%")));
        }
        if query.favorite_only {
            filter.push_str(" AND r.favorite = 1");
        }
        if query.dirty_only {
            filter.push_str(" AND r.dirty_files > 0");
        }
        if let Some(status) = query.status.as_deref().filter(|s| *s != "all") {
            filter.push_str(" AND r.status = ?");
            args.push(Value::Text(status.to_owned()));
        }
        if let Some(id) = query.root_id {
            filter.push_str(" AND r.root_id = ?");
            args.push(Value::Integer(id));
        }
        let order = match query.sort.as_deref() {
            Some("name") => "r.name COLLATE NOCASE ASC",
            Some("size") => "r.size_bytes DESC",
            Some("dirty") => "r.dirty_files DESC, r.last_commit_at DESC",
            Some("path") => "r.path ASC",
            _ => "COALESCE(r.last_commit_at, 0) DESC, r.name ASC",
        };
        Self {
            filter,
            args,
            order,
            limit: query.limit.unwrap_or(1000).clamp(1, 5000),
            offset: query.offset.unwrap_or(0).max(0),
        }
    }

    fn fetch(mut self, conn: &Connection) -> rusqlite::Result<Vec<Repo>> {
        // The id breaks ties for every sort mode so a row can't straddle pages.
        let sql = format!(
            "SELECT {REPO_COLUMNS} FROM repos r LEFT JOIN roots o ON o.id = r.root_id \
             {} ORDER BY {}, r.id LIMIT ? OFFSET ?",
            self.filter, self.order,
        );
        self.args
            .extend([Value::Integer(self.limit), Value::Integer(self.offset)]);
        conn.prepare_cached(&sql)?
            .query_map(params_from_iter(self.args), map_repo)?
            .collect()
    }
}

fn write_probes(
    tx: &rusqlite::Transaction<'_>,
    probes: &[(Probe, Option<i64>)],
    now: i64,
) -> rusqlite::Result<(i64, i64)> {
    let mut insert = tx.prepare(
        "INSERT INTO repos (path, name, kind, remote_url, remote_host, remote_owner, remote_name, \
         branch, head_sha, head_subject, head_author, last_commit_at, dirty_files, ahead, behind, \
         branch_count, tag_count, size_bytes, git_bytes, code_bytes, untracked_bytes, ignored_bytes, \
         first_seen_at, last_seen_at, root_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
                 ?18, ?19, ?20, ?21, ?22, ?23, ?23, ?24)",
    )?;
    let mut update = tx.prepare(
        "UPDATE repos SET name = ?2, kind = ?3, remote_url = ?4, remote_host = ?5, remote_owner = ?6, \
         remote_name = ?7, branch = ?8, head_sha = ?9, head_subject = ?10, head_author = ?11, \
         last_commit_at = ?12, dirty_files = ?13, ahead = ?14, behind = ?15, status = 'active', \
         branch_count = ?16, tag_count = ?17, size_bytes = ?18, git_bytes = ?19, code_bytes = ?20, \
         untracked_bytes = ?21, ignored_bytes = ?22, last_seen_at = ?23, root_id = ?24 WHERE path = ?1",
    )?;
    let mut added = 0;
    for (p, root_id) in probes {
        let values = params![
            p.path,
            p.name,
            p.kind,
            p.remote_url,
            p.remote_host,
            p.remote_owner,
            p.remote_name,
            p.branch,
            p.head_sha,
            p.head_subject,
            p.head_author,
            p.last_commit_at,
            p.dirty_files,
            p.ahead,
            p.behind,
            p.branch_count,
            p.tag_count,
            p.size_bytes,
            p.git_bytes,
            p.code_bytes,
            p.untracked_bytes,
            p.ignored_bytes,
            now,
            root_id,
        ];
        // Most paths are already indexed. Avoid a separate existence query for each one.
        if update.execute(values)? == 0 {
            insert.execute(values)?;
            added += 1;
        }
    }
    Ok((added, probes.len() as i64 - added))
}

fn mark_missing(
    tx: &rusqlite::Transaction<'_>,
    completed: &[i64],
    found: impl Fn(&str) -> bool,
) -> rusqlite::Result<i64> {
    // A newly registered child root may still contain rows owned by its
    // parent until its first successful scan. Respect its scope in between.
    let roots = tx
        .prepare("SELECT path, id FROM roots")?
        .query_map([], |r| {
            Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let mut select =
        tx.prepare("SELECT id, path FROM repos WHERE root_id = ?1 AND status = 'active'")?;
    let mut update = tx.prepare("UPDATE repos SET status = 'missing' WHERE id = ?1")?;
    let mut missing = 0;
    for id in completed {
        let mut ids = Vec::new();
        let mut rows = select.query([id])?;
        while let Some(row) = rows.next()? {
            let path = row.get_ref(1)?.as_str()?;
            if found(path) {
                continue;
            }
            let owner = Path::new(path).ancestors().find_map(|dir| roots.get(dir));
            if owner.is_some_and(|root| !completed.contains(root)) {
                continue;
            }
            ids.push(row.get::<_, i64>(0)?);
        }
        for id in ids {
            missing += update.execute([id])? as i64;
        }
    }
    Ok(missing)
}
