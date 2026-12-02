use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};

use crate::gitinfo::Probe;
use crate::models::{BackupSource, IgnoredPath, Repo, RepoQuery, Root, Stats};

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS roots (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  path         TEXT NOT NULL UNIQUE,
  enabled      INTEGER NOT NULL DEFAULT 1,
  created_at   INTEGER NOT NULL,
  last_scan_at INTEGER
);

CREATE TABLE IF NOT EXISTS repos (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  path          TEXT NOT NULL UNIQUE,
  name          TEXT NOT NULL,
  kind          TEXT NOT NULL DEFAULT 'worktree',
  remote_url    TEXT,
  remote_host   TEXT,
  remote_owner  TEXT,
  remote_name   TEXT,
  branch        TEXT,
  head_sha      TEXT,
  head_subject  TEXT,
  head_author   TEXT,
  last_commit_at INTEGER,
  dirty_files   INTEGER NOT NULL DEFAULT 0,
  ahead         INTEGER NOT NULL DEFAULT 0,
  behind        INTEGER NOT NULL DEFAULT 0,
  branch_count  INTEGER NOT NULL DEFAULT 0,
  tag_count     INTEGER NOT NULL DEFAULT 0,
  size_bytes    INTEGER NOT NULL DEFAULT 0,
  git_bytes     INTEGER NOT NULL DEFAULT 0,
  code_bytes    INTEGER NOT NULL DEFAULT 0,
  untracked_bytes INTEGER NOT NULL DEFAULT 0,
  ignored_bytes INTEGER NOT NULL DEFAULT 0,
  status        TEXT NOT NULL DEFAULT 'active',
  favorite      INTEGER NOT NULL DEFAULT 0,
  notes         TEXT,
  first_seen_at INTEGER NOT NULL,
  last_seen_at  INTEGER NOT NULL,
  root_id       INTEGER REFERENCES roots(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_repos_status ON repos(status);
CREATE INDEX IF NOT EXISTS idx_repos_favorite ON repos(favorite);
CREATE INDEX IF NOT EXISTS idx_repos_root ON repos(root_id);
CREATE INDEX IF NOT EXISTS idx_repos_remote_host ON repos(remote_host);

CREATE TABLE IF NOT EXISTS settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- Paths the user explicitly removed from the index; scans skip them until un-ignored.
CREATE TABLE IF NOT EXISTS ignored_repos (
  path       TEXT PRIMARY KEY,
  reason     TEXT,
  created_at INTEGER NOT NULL
);

-- Backup destinations (local folders or mounted network drives).
CREATE TABLE IF NOT EXISTS backup_sources (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT NOT NULL,
  path       TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS scans (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  started_at  INTEGER NOT NULL,
  finished_at INTEGER NOT NULL,
  duration_ms INTEGER NOT NULL,
  roots       TEXT,
  added       INTEGER NOT NULL DEFAULT 0,
  updated     INTEGER NOT NULL DEFAULT 0,
  missing     INTEGER NOT NULL DEFAULT 0
);
"#;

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

/// Adds columns introduced after the first schema version, for existing databases.
fn migrate(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(repos)")
        .map_err(|e| e.to_string())?;
    let existing: HashSet<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<HashSet<_>>>()
        .map_err(|e| e.to_string())?;
    for (column, ddl) in [
        (
            "git_bytes",
            "ALTER TABLE repos ADD COLUMN git_bytes INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "code_bytes",
            "ALTER TABLE repos ADD COLUMN code_bytes INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "untracked_bytes",
            "ALTER TABLE repos ADD COLUMN untracked_bytes INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "ignored_bytes",
            "ALTER TABLE repos ADD COLUMN ignored_bytes INTEGER NOT NULL DEFAULT 0",
        ),
    ] {
        if !existing.contains(column) {
            conn.execute(ddl, [])
                .map_err(|e| format!("迁移 {column} 失败: {e}"))?;
        }
    }
    Ok(())
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("打开数据库失败: {e}"))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| format!("设置 WAL 失败: {e}"))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| format!("设置 synchronous 失败: {e}"))?;
        conn.execute_batch(SCHEMA)
            .map_err(|e| format!("初始化表结构失败: {e}"))?;
        migrate(&conn)?;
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
        let mut sql = format!(
            "SELECT {REPO_COLUMNS} FROM repos r LEFT JOIN roots o ON o.id = r.root_id WHERE 1 = 1"
        );
        let mut args: Vec<Value> = Vec::new();
        let mut n = 0usize;
        macro_rules! ph {
            () => {{
                n += 1;
                format!("?{}", n)
            }};
        }

        if let Some(search) = query.search.as_ref().map(|s| s.trim())
            && !search.is_empty()
        {
            let p = ph!();
            sql.push_str(&format!(
                " AND (r.name LIKE {p} OR r.path LIKE {p} OR r.remote_owner LIKE {p} OR r.head_subject LIKE {p})"
            ));
            args.push(Value::Text(format!("%{search}%")));
        }
        if query.favorite_only {
            sql.push_str(" AND r.favorite = 1");
        }
        if query.dirty_only {
            sql.push_str(" AND r.dirty_files > 0");
        }
        if let Some(status) = query.status.as_deref()
            && status != "all"
        {
            let p = ph!();
            sql.push_str(&format!(" AND r.status = {p}"));
            args.push(Value::Text(status.to_string()));
        }
        if let Some(root_id) = query.root_id {
            let p = ph!();
            sql.push_str(&format!(" AND r.root_id = {p}"));
            args.push(Value::Integer(root_id));
        }

        let order = match query.sort.as_deref() {
            Some("name") => "r.name COLLATE NOCASE ASC",
            Some("size") => "r.size_bytes DESC",
            Some("dirty") => "r.dirty_files DESC, r.last_commit_at DESC",
            Some("path") => "r.path ASC",
            _ => "COALESCE(r.last_commit_at, 0) DESC, r.name ASC",
        };
        sql.push_str(&format!(" ORDER BY {order}"));

        let limit = query.limit.unwrap_or(1000).clamp(1, 5000);
        let offset = query.offset.unwrap_or(0).max(0);
        let lp = ph!();
        let op = ph!();
        sql.push_str(&format!(" LIMIT {lp} OFFSET {op}"));
        args.push(Value::Integer(limit));
        args.push(Value::Integer(offset));

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params_from_iter(args), map_repo)
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())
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

    pub fn upsert_many(
        &self,
        probes: &[(Probe, Option<i64>)],
        now: i64,
    ) -> Result<(i64, i64), String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut added = 0i64;
        let mut updated = 0i64;
        {
            let mut exists = tx
                .prepare("SELECT id FROM repos WHERE path = ?1")
                .map_err(|e| e.to_string())?;
            let mut insert = tx
                .prepare(
                    "INSERT INTO repos (path, name, kind, remote_url, remote_host, remote_owner, remote_name, \
                     branch, head_sha, head_subject, head_author, last_commit_at, dirty_files, ahead, behind, \
                     branch_count, tag_count, size_bytes, git_bytes, code_bytes, untracked_bytes, ignored_bytes, \
                     status, favorite, first_seen_at, last_seen_at, root_id) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, 'active', 0, ?23, ?23, ?24)",
                )
                .map_err(|e| e.to_string())?;
            let mut update = tx
                .prepare(
                    "UPDATE repos SET name = ?2, kind = ?3, remote_url = ?4, remote_host = ?5, remote_owner = ?6, \
                     remote_name = ?7, branch = ?8, head_sha = ?9, head_subject = ?10, head_author = ?11, \
                     last_commit_at = ?12, dirty_files = ?13, ahead = ?14, behind = ?15, status = 'active', \
                     last_seen_at = ?16, root_id = ?17, size_bytes = ?18, git_bytes = ?19, code_bytes = ?20, \
                     untracked_bytes = ?21, ignored_bytes = ?22 WHERE path = ?1",
                )
                .map_err(|e| e.to_string())?;

            for (p, root_id) in probes {
                let existing: Option<i64> = exists
                    .query_row([&p.path], |row| row.get(0))
                    .optional()
                    .map_err(|e| e.to_string())?;
                if existing.is_some() {
                    update
                        .execute(params![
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
                            now,
                            root_id,
                            p.size_bytes,
                            p.git_bytes,
                            p.code_bytes,
                            p.untracked_bytes,
                            p.ignored_bytes,
                        ])
                        .map_err(|e| e.to_string())?;
                    updated += 1;
                } else {
                    insert
                        .execute(params![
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
                        ])
                        .map_err(|e| e.to_string())?;
                    added += 1;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok((added, updated))
    }

    pub fn mark_missing(
        &self,
        scanned_root_ids: &[i64],
        found: &HashSet<String>,
    ) -> Result<i64, String> {
        if scanned_root_ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut missing = 0i64;
        {
            let mut select = tx
                .prepare("SELECT id, path, root_id FROM repos WHERE status = 'active'")
                .map_err(|e| e.to_string())?;
            let mut update = tx
                .prepare("UPDATE repos SET status = 'missing' WHERE id = ?1")
                .map_err(|e| e.to_string())?;
            let rows = select
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                let (id, path, root_id) = row.map_err(|e| e.to_string())?;
                let in_scope = root_id
                    .map(|rid| scanned_root_ids.contains(&rid))
                    .unwrap_or(false);
                if in_scope && !found.contains(&path) {
                    update.execute([id]).map_err(|e| e.to_string())?;
                    missing += 1;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(missing)
    }

    pub fn touch_root_scan(&self, id: i64, now: i64) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE roots SET last_scan_at = ?2 WHERE id = ?1",
            params![id, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn record_scan(
        &self,
        started_at: i64,
        duration_ms: i64,
        roots: &str,
        added: i64,
        updated: i64,
        missing: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO scans (started_at, finished_at, duration_ms, roots, added, updated, missing) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                started_at,
                started_at + duration_ms / 1000,
                duration_ms,
                roots,
                added,
                updated,
                missing
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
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

    pub fn set_metrics(
        &self,
        id: i64,
        branch_count: i64,
        tag_count: i64,
        git_bytes: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE repos SET branch_count = ?2, tag_count = ?3, git_bytes = ?4, \
             size_bytes = code_bytes + untracked_bytes + ignored_bytes + ?4 WHERE id = ?1",
            params![id, branch_count, tag_count, git_bytes],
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
        let total = conn
            .query_row("SELECT COUNT(*) FROM repos", [], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        let active = conn
            .query_row(
                "SELECT COUNT(*) FROM repos WHERE status = 'active'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?;
        let missing = conn
            .query_row(
                "SELECT COUNT(*) FROM repos WHERE status = 'missing'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?;
        let dirty = conn
            .query_row(
                "SELECT COUNT(*) FROM repos WHERE dirty_files > 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?;
        let favorites = conn
            .query_row("SELECT COUNT(*) FROM repos WHERE favorite = 1", [], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(|e| e.to_string())?;
        let roots = conn
            .query_row("SELECT COUNT(*) FROM roots", [], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        let with_remote = conn
            .query_row(
                "SELECT COUNT(*) FROM repos WHERE remote_url IS NOT NULL",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?;
        let last_scan_at = conn
            .query_row("SELECT MAX(finished_at) FROM scans", [], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .map_err(|e| e.to_string())?;
        Ok(Stats {
            total,
            active,
            missing,
            dirty,
            favorites,
            roots,
            with_remote,
            last_scan_at,
        })
    }
}
