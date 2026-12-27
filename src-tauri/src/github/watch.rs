//! Read-only activity tracking. There is no call to GitHub subscriptions,
//! notifications, reactions or read state. The local timer asks for a single
//! due record at a time; a failed check never replaces that record's feed.
mod fetch;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::OnceCell;
use std::collections::BTreeMap;

use super::{
    Api, Job, Request,
    api::segment,
    as_json, external,
    models::{Account, slug},
};
use crate::{db::Db, now_ms};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Repo,
    Issue,
    Pull,
    Related,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Topic {
    Release,
    Issue,
    Pull,
    Commit,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Spec {
    pub kind: Kind,
    pub name: String,
    pub number: u64,
    pub topics: Vec<Topic>,
    pub minutes: u16,
    pub muted: bool,
    pub note: String,
}

impl Spec {
    fn checked(mut self, account: i64) -> Result<Self, String> {
        if !matches!(self.minutes, 0 | 15 | 30 | 60 | 180 | 360 | 1440)
            || self.note.chars().count() > 300
            || self.topics.len() > 4
        {
            return Err("请检查关注间隔、类型和备注".into());
        }
        self.note = self.note.trim().to_owned();
        if self.kind == Kind::Related {
            if account == 0 {
                return Err("请先连接 GitHub 账号".into());
            }
            self.name.clear();
        } else {
            self.name = slug(&self.name)?;
        }
        if matches!(self.kind, Kind::Issue | Kind::Pull) {
            if !(1..=i32::MAX as u64).contains(&self.number) {
                return Err("Issue 或 PR 编号无效".into());
            }
        } else {
            self.number = 0;
        }
        if self.kind == Kind::Repo {
            if self.topics.is_empty() {
                return Err("至少选择一种仓库动态".into());
            }
        } else {
            self.topics.clear();
        }
        Ok(self)
    }
    pub fn subject(&self) -> String {
        match self.kind {
            Kind::Repo => self.name.clone(),
            Kind::Issue | Kind::Pull => format!("{}#{}", self.name, self.number),
            Kind::Related => "@related".into(),
        }
    }
    pub fn channels(&self) -> Vec<&'static str> {
        match self.kind {
            Kind::Related => vec!["created", "assigned", "mentioned", "commented", "requested"],
            Kind::Issue | Kind::Pull => vec!["single"],
            Kind::Repo => {
                let mut channels = vec!["repository"];
                if self.topics.contains(&Topic::Release) {
                    channels.push("releases");
                }
                if self.topics.contains(&Topic::Issue) || self.topics.contains(&Topic::Pull) {
                    channels.push("issues");
                }
                if self.topics.contains(&Topic::Commit) {
                    channels.push("commit");
                }
                channels
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Watch {
    pub id: i64,
    pub account: i64,
    #[serde(flatten)]
    pub spec: Spec,
    pub checked_at: Option<i64>,
    pub success_at: Option<i64>,
    pub next_at: Option<i64>,
    pub error: Option<String>,
    pub truncated: bool,
    pub target_id: Option<i64>,
    pub branch: Option<String>,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Cursor {
    pub tag: Option<String>,
    pub truncated: bool,
    #[serde(default)]
    pub empty: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Record {
    pub watch: Watch,
    pub cursors: BTreeMap<String, Cursor>,
    pub failures: u8,
}

impl Record {
    pub(super) fn new(account: i64, spec: Spec) -> Result<Self, String> {
        let spec = spec.checked(account)?;
        Ok(Self {
            watch: Watch {
                id: 0,
                account,
                next_at: (spec.minutes > 0).then(now_ms),
                spec,
                checked_at: None,
                success_at: None,
                error: None,
                truncated: false,
                target_id: None,
                branch: None,
            },
            cursors: BTreeMap::new(),
            failures: 0,
        })
    }
    fn edit(&mut self, spec: Spec) -> Result<Vec<String>, String> {
        let old = &self.watch.spec;
        let spec = spec.checked(self.watch.account)?;
        if spec.kind != old.kind || !spec.subject().eq_ignore_ascii_case(&old.subject()) {
            return Err("关注目标已改变，请重新添加".into());
        }
        let mut remove: Vec<String> = Vec::new();
        if old.topics != spec.topics {
            for (topic, channel) in [
                (Topic::Issue, "issues"),
                (Topic::Pull, "pulls"),
                (Topic::Release, "releases"),
                (Topic::Commit, "commit"),
            ] {
                if old.topics.contains(&topic) != spec.topics.contains(&topic) {
                    // Both use /issues, but turning one off must not delete the
                    // other's read flags or prevent its conditional refresh.
                    self.cursors.remove(if channel == "pulls" {
                        "issues"
                    } else {
                        channel
                    });
                    if !spec.topics.contains(&topic) {
                        remove.push(channel.into());
                    }
                }
            }
        }
        if spec.minutes != old.minutes || spec.topics != old.topics {
            self.watch.next_at = (spec.minutes > 0).then(now_ms);
        }
        self.watch.spec = spec;
        self.watch.truncated = self.cursors.values().any(|c| c.truncated);
        Ok(remove)
    }
    fn finish(&mut self, now: i64, error: Option<String>) {
        self.watch.checked_at = Some(now);
        self.watch.error = error;
        if self.watch.error.is_some() {
            self.failures = self.failures.saturating_add(1);
        } else {
            self.failures = 0;
            self.watch.success_at = Some(now);
            self.watch.truncated = self.cursors.values().any(|c| c.truncated);
        }
        let minutes = i64::from(self.watch.spec.minutes);
        let delay = minutes.max(if self.failures > 0 {
            5_i64 << self.failures.min(6)
        } else {
            0
        });
        self.watch.next_at = (minutes > 0).then_some(now + delay * 60_000);
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Item {
    pub kind: Topic,
    pub name: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    pub state: String,
    pub updated_at: i64,
    pub comments: Option<u64>,
    pub labels: Vec<String>,
    pub reference: String,
    pub head: Option<String>,
}

impl Item {
    pub fn change_note(&self, previous: Option<&Self>) -> String {
        let Some(old) = previous else {
            return match self.kind {
                Topic::Issue | Topic::Pull => "新收录",
                Topic::Release => "新版本",
                Topic::Commit => "默认分支已更新",
            }
            .into();
        };
        let mut notes = Vec::new();
        if old.state != self.state {
            notes.push(
                match self.state.as_str() {
                    "open" if old.state == "draft" => "已就绪",
                    "open" => "重新打开",
                    "merged" => "已合并",
                    "closed" => "已关闭",
                    "draft" => "转为草稿",
                    "published" => "已正式发布",
                    _ => "状态变化",
                }
                .into(),
            );
        }
        if self.head != old.head {
            notes.push("PR 提交已更新".into());
        }
        if let (Some(from), Some(to)) = (old.comments, self.comments) {
            if to > from {
                notes.push(format!("新增 {} 条评论", to - from));
            } else if to < from {
                notes.push(format!("减少 {} 条评论", from - to));
            }
        }
        if old.title != self.title {
            notes.push("标题变化".into());
        }
        if old.labels != self.labels {
            notes.push("标签变化".into());
        }
        if self.reference != old.reference {
            notes.push("版本标签变化".into());
        }
        if notes.is_empty() {
            notes.push("有更新".into());
        }
        notes.join(" · ")
    }
    pub fn resource(&self) -> String {
        match self.kind {
            Topic::Issue | Topic::Pull => format!("{}#{}", self.name, self.number),
            Topic::Release => format!("{}/release/{}", self.name, self.number),
            Topic::Commit => format!("{}/commit/{}", self.name, self.reference),
        }
    }
    pub fn url(&self) -> Result<String, String> {
        let root = format!("https://github.com/{}", slug(&self.name)?);
        match self.kind {
            Topic::Issue => Ok(format!("{root}/issues/{}", self.number)),
            Topic::Pull => Ok(format!("{root}/pull/{}", self.number)),
            Topic::Release => Ok(format!("{root}/releases/tag/{}", segment(&self.reference))),
            Topic::Commit if super::api::valid_oid(&self.reference) => {
                Ok(format!("{root}/commit/{}", self.reference))
            }
            _ => Err("动态地址无效".into()),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Page {
    pub channel: String,
    pub items: Vec<Item>,
    pub initial: bool,
}
pub(crate) type Check = Vec<Page>;

fn authenticated<'a>(job: &'a Job<'a>, owner: &Account) -> Result<Api<'a>, String> {
    let api = Api::new(job, true)?;
    let actual = api.account()?;
    if actual.id != owner.id || !actual.login.eq_ignore_ascii_case(&owner.login) {
        return Err("当前凭据的账号已变化，已暂停请求。请重新连接".into());
    }
    Ok(api)
}

// A failed fetch is recorded per watch, so the other watches can still
// refresh. A database error or cancellation must stop the batch immediately.
fn check_one<'a>(
    db: &Db,
    job: &'a Job<'a>,
    account: Option<&Account>,
    client: &OnceCell<Result<Api<'a>, String>>,
    mut record: Record,
) -> Result<Option<String>, String> {
    job.check()?;
    let label = record.watch.spec.subject();
    job.progress(&format!("正在检查关注 · {label}"));
    let api = client.get_or_init(|| {
        if record.watch.account == 0 {
            Api::new(job, false)
        } else {
            authenticated(
                job,
                account
                    .filter(|a| a.id == record.watch.account)
                    .ok_or("账号已切换")?,
            )
        }
    });
    let result = api
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|api| fetch::check(api, &record, account));
    if let Err(cancelled) = job.check() {
        // Don't immediately requeue a check the user just stopped.
        record.finish(now_ms(), Some("已停止检查".into()));
        db.save_watch(&record, &[], &[])?;
        return Err(cancelled);
    }
    match result {
        Ok((mut updated, pages)) => {
            updated.finish(now_ms(), None);
            db.save_watch(&updated, &pages, &[])?;
            Ok(None)
        }
        Err(reason) => {
            record.finish(now_ms(), Some(reason.clone()));
            db.save_watch(&record, &[], &[])?;
            Ok(Some(reason))
        }
    }
}

pub(super) fn execute(
    job: &Job<'_>,
    db: &Db,
    viewer: Option<i64>,
    request: Request,
) -> Result<Value, String> {
    use Request::*;
    let account = db.github_account()?;
    let owner = account.as_ref().map_or(0, |a| a.id);
    if !matches!(request, WatchStatus | WatchTick) && viewer.unwrap_or(0) != owner {
        return Err("账号已切换，请重新查看关注列表".into());
    }
    // Reuse one connection pool and verify credentials once per manual batch.
    // Never share a client between guest and signed-in requests.
    let clients = [OnceCell::new(), OnceCell::new()];
    let check = |record: Record| {
        let client = &clients[usize::from(record.watch.account != 0)];
        check_one(db, job, account.as_ref(), client, record)
    };
    match request {
        WatchStatus => db.watch_status(owner),
        WatchTick => {
            if let Some(record) = db.due_watch(owner, now_ms())? {
                check(record)?;
            }
            db.watch_status(owner)
        }
        Follow { spec, guest } => {
            let mut record = Record::new(if guest { 0 } else { owner }, spec)?;
            if db.watches(owner)?.iter().any(|w| {
                w.watch
                    .spec
                    .subject()
                    .eq_ignore_ascii_case(&record.watch.spec.subject())
            }) {
                return Err("已在关注列表中，可直接检查或编辑设置".into());
            }
            db.insert_watch(&mut record)?;
            let id = record.watch.id;
            if let Some(e) = check(record)? {
                return Err(format!("关注已保存，首次检查未完成。{e}"));
            }
            as_json(id)
        }
        ConfigureWatch { id, spec } => {
            let mut record = db.watch(owner, id)?;
            let removed = record.edit(spec)?;
            db.save_watch(&record, &[], &removed)?;
            Ok(json!("已更新关注设置"))
        }
        Unfollow { id } => {
            db.remove_watch(owner, id)?;
            Ok(json!("已移除本机关注"))
        }
        RefreshWatch { id } => {
            let checks = match id {
                Some(id) => vec![db.watch(owner, id)?],
                None => db
                    .watches(owner)?
                    .into_iter()
                    .filter(|r| r.watch.spec.kind != Kind::Related)
                    .collect(),
            };
            let count = checks.len();
            let mut failed = 0;
            let mut last_error = None;
            for record in checks {
                if let Some(e) = check(record)? {
                    failed += 1;
                    last_error = Some(e);
                }
            }
            if let Some(e) = last_error {
                return Err(format!(
                    "{count} 项中 {failed} 项未完成，原有动态已保留。{e}"
                ));
            }
            Ok(json!(format!(
                "已检查 {count} 项，首次获取的内容按已读保存"
            )))
        }
        MarkActivity { items, unread } => as_json(db.mark_activity(owner, &items, unread)?),
        OpenActivity { id } => as_json(external(&db.activity_item(owner, id)?.url()?)?),
        _ => Err("关注操作无效".into()),
    }
}
