use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

use super::{Db, write_probes};
use crate::github::models::{Account, Archive, CloneSnapshot, Link, Pin, PrivateCopy, slug};
use crate::{gitinfo::Probe, now_ms};

pub(super) fn encode(data: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(data).map_err(|e| e.to_string())
}
pub(super) fn decode<T: DeserializeOwned>(data: String) -> Result<T, String> {
    serde_json::from_str(&data).map_err(|_| "本地 GitHub 记录格式无效".to_string())
}

impl Db {
    pub(crate) fn github_account(&self) -> Result<Option<Account>, String> {
        self.get_setting("github.account")?.map(decode).transpose()
    }

    pub(crate) fn github_connect(&self, account: &Account) -> Result<(), String> {
        self.set_setting("github.account", &encode(account)?)
    }

    pub(crate) fn github_disconnect(&self) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM settings WHERE key='github.account'", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM github_cache WHERE account <> 0", [])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub(crate) fn github_read<T: DeserializeOwned>(
        &self,
        account: i64,
        kind: &str,
    ) -> Result<Option<T>, String> {
        let json: Option<String> = self
            .conn
            .lock()
            .map_err(|e| e.to_string())?
            .query_row(
                "SELECT data FROM github_cache WHERE account=? AND kind=?",
                params![account, kind],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        json.map(decode).transpose()
    }

    pub(crate) fn github_write(
        &self,
        account: i64,
        kind: &str,
        data: &impl Serialize,
    ) -> Result<(), String> {
        let json = encode(data)?;
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute(
                "INSERT INTO github_cache(account,kind,data) VALUES(?,?,?)
                 ON CONFLICT(account,kind) DO UPDATE SET data=excluded.data",
                params![account, kind, json],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn github_pin(&self, input: &str, note: &str, tags: &str) -> Result<String, String> {
        let name = slug(input)?;
        if note.chars().count() > 4000 || tags.chars().count() > 300 || tags.contains(['\r', '\n'])
        {
            return Err("备注最多 4000 字，标签最多 300 字".into());
        }
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute(
                "INSERT INTO github_pins(name,note,tags,saved_at) VALUES(?,?,?,?) ON CONFLICT(name)
             DO UPDATE SET note=excluded.note,tags=excluded.tags,saved_at=excluded.saved_at",
                params![name, note.trim(), tags.trim(), now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(name)
    }

    pub(crate) fn github_unpin(&self, input: &str) -> Result<(), String> {
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute("DELETE FROM github_pins WHERE name=?", [slug(input)?])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn github_pins(&self) -> Result<Vec<Pin>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT name,note,tags,saved_at FROM github_pins ORDER BY saved_at DESC,name")
            .map_err(|e| e.to_string())?;
        stmt.query_map([], |row| {
            Ok(Pin {
                name: row.get(0)?,
                note: row.get(1)?,
                tags: row.get(2)?,
                saved_at: row.get(3)?,
            })
        })
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())
    }

    // Link through normalized index fields, never through a credential-bearing remote URL.
    pub(crate) fn github_links(&self) -> Result<Vec<Link>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = "SELECT r.id, r.path, r.remote_owner||'/'||r.remote_name, c.saved_at,
                    c.source_id, c.branch, c.license, json_array_length(c.refs), r.branch, r.head_sha
             FROM repos r LEFT JOIN github_clones c
               ON c.path=r.path AND c.source=r.remote_owner||'/'||r.remote_name
             WHERE r.status='active' AND r.remote_host='github.com' COLLATE NOCASE
               AND r.remote_owner IS NOT NULL AND r.remote_name IS NOT NULL
             ORDER BY c.saved_at DESC, r.path";
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Link {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    name: r.get(2)?,
                    cloned_at: r.get(3)?,
                    source_id: r.get(4)?,
                    branch: r.get(5)?,
                    license: r.get(6)?,
                    ref_count: r.get(7)?,
                    local_branch: r.get(8)?,
                    local_head: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut links = vec![];
        for row in rows {
            let link = row.map_err(|e| e.to_string())?;
            if slug(&link.name).as_deref() == Ok(link.name.as_str()) {
                links.push(link);
            }
        }
        Ok(links)
    }

    pub(crate) fn github_save_clone(
        &self,
        probe: Probe,
        snapshot: &CloneSnapshot,
    ) -> Result<(), String> {
        let refs = encode(&snapshot.refs)?;
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let root = tx
            .query_row(
                "SELECT id FROM roots
                 WHERE enabled=1 AND (path=?1 OR substr(?1,1,length(path)+1)=path||?2)
                 ORDER BY length(path) DESC LIMIT 1",
                params![snapshot.path, std::path::MAIN_SEPARATOR_STR],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM ignored_repos WHERE path=?", [&snapshot.path])
            .map_err(|e| e.to_string())?;
        write_probes(&tx, &[(probe, root)], snapshot.saved_at).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR REPLACE INTO github_clones
             (path,source,source_id,branch,license,refs,saved_at) VALUES (?,?,?,?,?,?,?)",
            params![
                snapshot.path,
                snapshot.source,
                snapshot.source_id,
                snapshot.branch,
                snapshot.license,
                refs,
                snapshot.saved_at
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub(crate) fn github_clone(&self, path: &str) -> Result<CloneSnapshot, String> {
        let sql = "SELECT c.source, c.source_id, c.branch, c.license, c.saved_at, c.refs
             FROM github_clones c JOIN repos r ON c.path=r.path
             WHERE r.status='active' AND c.path=? AND r.remote_host='github.com' COLLATE NOCASE
               AND c.source=r.remote_owner||'/'||r.remote_name";
        let (mut saved, refs) = self
            .conn
            .lock()
            .map_err(|e| e.to_string())?
            .query_row(sql, [path], |r| {
                let saved = CloneSnapshot {
                    path: path.into(),
                    source: r.get(0)?,
                    source_id: r.get(1)?,
                    branch: r.get(2)?,
                    license: r.get(3)?,
                    saved_at: r.get(4)?,
                    refs: vec![],
                };
                Ok((saved, r.get::<_, String>(5)?))
            })
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("请先用隐秘 Fork 克隆到本地，再从该副本发布")?;
        saved.refs = decode(refs)?;
        Ok(saved)
    }

    pub(crate) fn github_save_copy(&self, account: i64, copy: &PrivateCopy) -> Result<(), String> {
        let changed = self
            .conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute(
                "INSERT INTO github_copies(account,target_id,data) VALUES(?,?,?)
                 ON CONFLICT(target_id) DO UPDATE SET data=excluded.data
                 WHERE account=excluded.account",
                params![account, copy.target_id, encode(copy)?],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("私有副本已关联其他账号".into());
        }
        Ok(())
    }

    pub(crate) fn github_copies(&self, account: i64) -> Result<Vec<PrivateCopy>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT data FROM github_copies WHERE account=? ORDER BY target_id DESC")
            .map_err(|e| e.to_string())?;
        stmt.query_map([account], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .map(|row| decode(row.map_err(|e| e.to_string())?))
            .collect()
    }

    pub(crate) fn github_forget_copy(&self, account: i64, id: i64) -> Result<(), String> {
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute(
                "DELETE FROM github_copies WHERE account=? AND target_id=?",
                params![account, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn github_archives(&self) -> Result<Vec<Archive>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT data FROM github_archives ORDER BY rowid DESC")
            .map_err(|e| e.to_string())?;
        stmt.query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .map(|row| decode(row.map_err(|e| e.to_string())?))
            .collect()
    }

    pub(crate) fn github_archive(&self, path: &str) -> Result<Archive, String> {
        let data = self
            .conn
            .lock()
            .map_err(|e| e.to_string())?
            .query_row(
                "SELECT data FROM github_archives WHERE path=?",
                [path],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("未找到本地 ZIP 记录")?;
        decode(data)
    }

    pub(crate) fn github_save_archive(&self, archive: &Archive) -> Result<(), String> {
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute(
                "INSERT INTO github_archives(path,data) VALUES(?,?)
                 ON CONFLICT(path) DO UPDATE SET data=excluded.data",
                params![archive.path, encode(archive)?],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn github_forget_archive(&self, path: &str) -> Result<(), String> {
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute("DELETE FROM github_archives WHERE path=?", [path])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
