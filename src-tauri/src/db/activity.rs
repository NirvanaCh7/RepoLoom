use super::{
    Db,
    github::{decode, encode},
};
use crate::github::watch::{Item, Page, Record};
use crate::now_ms;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

fn error(e: rusqlite::Error) -> String {
    e.to_string()
}

fn discard_orphans(tx: &Transaction<'_>) -> Result<(), String> {
    tx.execute(
        "DELETE FROM github_items WHERE NOT EXISTS (
         SELECT 1 FROM github_watch_items l WHERE l.item_id=github_items.id)",
        [],
    )
    .map_err(error)?;
    Ok(())
}

// Different API views may return the same issue. The full PR endpoint also
// supplies a head SHA. Keep it when a search or repository listing is less
// detailed, and never regress to an older index snapshot.
fn upsert_item(
    tx: &Transaction<'_>,
    account: i64,
    item: &Item,
    initial: bool,
    now: i64,
) -> Result<i64, String> {
    let key = item.resource();
    let existing = tx
        .query_row(
            "SELECT id, data, changed_at FROM github_items WHERE account=? AND resource=?",
            params![account, key],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(error)?;
    if let Some((id, data, previous_at)) = existing {
        let mut old: Item = decode(data)?;
        if item.updated_at < old.updated_at {
            return Ok(id);
        }
        let mut next = item.clone();
        if next.head.is_none() {
            next.head = old.head.clone();
        }
        // The same GitHub slug can appear with different case on each endpoint.
        next.name.clone_from(&old.name);
        if old.state == "merged" && next.state == "closed" {
            // Some summary responses omit pull_request.merged_at.
            next.state.clone_from(&old.state);
        }
        if old == next {
            return Ok(id);
        }
        if old.head.is_none() {
            old.head = next.head.clone();
        }
        if old == next {
            // First PR head lookup enriches the baseline without flagging an edit.
            tx.execute(
                "UPDATE github_items SET data=? WHERE id=?",
                params![encode(&next)?, id],
            )
            .map_err(error)?;
        } else {
            tx.execute(
                "UPDATE github_items SET data=?,changed_at=?,unread=1,change_note=? WHERE id=?",
                params![
                    encode(&next)?,
                    now.max(previous_at + 1),
                    next.change_note(Some(&old)),
                    id
                ],
            )
            .map_err(error)?;
        }
        return Ok(id);
    }
    let note = if initial {
        String::new()
    } else {
        item.change_note(None)
    };
    tx.execute(
        "INSERT INTO github_items(account,resource,changed_at,unread,change_note,data) VALUES(?,?,?,?,?,?)",
        params![account, key, now, !initial, note, encode(item)?],
    )
    .map_err(error)?;
    Ok(tx.last_insert_rowid())
}

fn summary(conn: &Connection, owner: i64) -> Result<Value, String> {
    let (total, next, errors) = conn
        .query_row(
            "SELECT COUNT(*),MIN(due_at),COUNT(json_extract(data,'$.watch.error'))
         FROM github_watches WHERE account IN (0,?1)",
            [owner],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .map_err(error)?;
    let unread = conn
        .query_row(
            "SELECT COUNT(DISTINCT i.id) FROM github_items i
         JOIN github_watch_items l ON l.item_id=i.id
         JOIN github_watches w ON w.id=l.watch_id AND w.account=i.account
         WHERE i.account IN (0,?1) AND i.unread=1 AND json_extract(w.data,'$.watch.muted')=0",
            [owner],
            |r| r.get::<_, i64>(0),
        )
        .map_err(error)?;
    Ok(json!({"total":total,"unread":unread,"errors":errors,"nextAt":next}))
}

impl Db {
    pub(crate) fn insert_watch(&self, record: &mut Record) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let watch = &record.watch;
        conn.execute(
            "INSERT INTO github_watches(account,subject,due_at,data) VALUES(?,?,?,?)",
            params![
                watch.account,
                watch.spec.subject(),
                watch.next_at,
                encode(record)?
            ],
        )
        .map_err(error)?;
        record.watch.id = conn.last_insert_rowid();
        Ok(())
    }
    pub(crate) fn save_watch(
        &self,
        record: &Record,
        pages: &[Page],
        remove: &[String],
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(error)?;
        let watch = &record.watch;
        let changed = tx
            .execute(
                "UPDATE github_watches SET due_at=?,data=? WHERE id=? AND account=? AND subject=?",
                params![
                    watch.next_at,
                    encode(record)?,
                    watch.id,
                    watch.account,
                    watch.spec.subject()
                ],
            )
            .map_err(error)?;
        if changed != 1 {
            return Err("关注记录已变化，请刷新".into());
        }
        // Replace only channels that returned a complete, fresh page. A 304
        // keeps every link, as does a failure before this transaction.
        let now = now_ms();
        for channel in remove.iter().chain(pages.iter().map(|page| &page.channel)) {
            tx.execute(
                "DELETE FROM github_watch_items WHERE watch_id=? AND channel=?",
                params![watch.id, channel],
            )
            .map_err(error)?;
        }
        for page in pages {
            for item in &page.items {
                let id = upsert_item(&tx, watch.account, item, page.initial, now)?;
                tx.execute(
                    "INSERT OR IGNORE INTO github_watch_items(watch_id,channel,item_id) VALUES(?,?,?)",
                    params![watch.id,page.channel,id]
                ).map_err(error)?;
            }
        }
        if !remove.is_empty() || !pages.is_empty() {
            discard_orphans(&tx)?;
        }
        tx.commit().map_err(error)
    }
    pub(crate) fn watches(&self, owner: i64) -> Result<Vec<Record>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id,data FROM github_watches WHERE account IN (0,?1) ORDER BY id DESC")
            .map_err(error)?;
        let rows = stmt
            .query_map([owner], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(error)?;
        rows.map(|row| {
            let (id, data) = row.map_err(error)?;
            let mut record: Record = decode(data)?;
            record.watch.id = id;
            Ok(record)
        })
        .collect()
    }
    pub(crate) fn watch(&self, owner: i64, id: i64) -> Result<Record, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let data = conn
            .query_row(
                "SELECT data FROM github_watches WHERE account IN (0,?1) AND id=?2",
                params![owner, id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(error)?
            .ok_or("关注记录已移除或账号已切换")?;
        let mut record: Record = decode(data)?;
        record.watch.id = id;
        Ok(record)
    }
    pub(crate) fn due_watch(&self, owner: i64, now: i64) -> Result<Option<Record>, String> {
        let id = self
            .conn
            .lock()
            .map_err(|e| e.to_string())?
            .query_row(
                "SELECT id FROM github_watches WHERE account IN (0,?1) AND due_at<=?2
             ORDER BY due_at,id LIMIT 1",
                params![owner, now],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(error)?;
        id.map(|id| self.watch(owner, id)).transpose()
    }
    pub(crate) fn remove_watch(&self, owner: i64, id: i64) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(error)?;
        tx.execute(
            "DELETE FROM github_watches WHERE id=?2 AND account IN (0,?1)",
            params![owner, id],
        )
        .map_err(error)?;
        discard_orphans(&tx)?;
        tx.commit().map_err(error)
    }
    pub(crate) fn mark_activity(
        &self,
        owner: i64,
        items: &[(i64, i64)],
        unread: bool,
    ) -> Result<(), String> {
        if items.len() > 2000 {
            return Err("请分批标记动态".into());
        }
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(error)?;
        {
            let mut statement=tx.prepare(
                "UPDATE github_items SET unread=?1 WHERE id=?2 AND account IN (0,?3) AND changed_at=?4"
            ).map_err(error)?;
            for &(item, changed) in items {
                statement
                    .execute(params![unread, item, owner, changed])
                    .map_err(error)?;
            }
        }
        tx.commit().map_err(error)
    }
    pub(crate) fn activity_item(&self, owner: i64, id: i64) -> Result<Item, String> {
        let data = self
            .conn
            .lock()
            .map_err(|e| e.to_string())?
            .query_row(
                "SELECT data FROM github_items WHERE id=?1 AND account IN (0,?2)",
                params![id, owner],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(error)?
            .ok_or("动态已更新或已移除")?;
        decode(data)
    }
    pub(crate) fn watch_status(&self, owner: i64) -> Result<Value, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        summary(&conn, owner)
    }
    pub(crate) fn activity_view(&self, owner: i64) -> Result<Value, String> {
        let watches = self
            .watches(owner)?
            .into_iter()
            .map(|record| record.watch)
            .collect::<Vec<_>>();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let status = summary(&conn, owner)?;
        let sql=
            "SELECT i.id,i.unread,i.changed_at,i.data,json_group_array(json_array(l.watch_id,l.channel)),i.change_note
             FROM github_items i JOIN github_watch_items l ON l.item_id=i.id
             WHERE i.account IN (0,?1)
             GROUP BY i.id ORDER BY i.unread DESC,i.changed_at DESC,
             json_extract(i.data,'$.updatedAt') DESC,i.id DESC LIMIT 2001";
        let mut stmt = conn.prepare(sql).map_err(error)?;
        let rows = stmt
            .query_map([owner], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(error)?;
        let mut items = Vec::new();
        for row in rows {
            let (id, unread, changed, data, links, note) = row.map_err(error)?;
            let mut item: Value = decode(data)?;
            item["id"] = json!(id);
            item["unread"] = json!(unread);
            item["changedAt"] = json!(changed);
            item["change"] = json!(note);
            item["sources"] = decode(links)?;
            items.push(item);
        }
        let truncated = items.len() > 2000;
        items.truncate(2000);
        Ok(json!({"summary":status,"watches":watches,"items":items,"truncated":truncated}))
    }
}
