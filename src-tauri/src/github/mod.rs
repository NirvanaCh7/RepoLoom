//! Local-first GitHub operations. Only this bounded, typed command surface is
//! exposed to the WebView. Opening the workspace makes no network requests.
mod actions;
mod api;
mod archive;
mod copies;
mod git;
pub(crate) mod models;
mod process;
mod repositories;
#[cfg(test)]
mod tests;
mod usage;
pub(crate) mod watch;

use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::Db;
use api::{Api, Rate};
use models::{Account, Collection, Shelf, login, slug};

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Snapshot,
    WatchStatus,
    WatchTick,
    Follow {
        spec: watch::Spec,
        guest: bool,
    },
    ConfigureWatch {
        id: i64,
        spec: watch::Spec,
    },
    Unfollow {
        id: i64,
    },
    RefreshWatch {
        id: Option<i64>,
    },
    MarkActivity {
        items: Vec<(i64, i64)>,
        unread: bool,
    },
    OpenActivity {
        id: i64,
    },
    Connect,
    Disconnect,
    Pin {
        name: String,
        note: String,
        tags: String,
    },
    Unpin {
        name: String,
    },
    Refresh {
        kind: Collection,
    },
    Inspect {
        name: String,
    },
    Star {
        name: String,
        id: Option<i64>,
        include: bool,
    },
    Compare {
        name: String,
        id: i64,
    },
    SyncFork {
        name: String,
        id: i64,
        branch: String,
    },
    Clone {
        name: String,
        dir: String,
        lfs: bool,
    },
    Archive {
        name: String,
        dir: String,
    },
    CheckArchive {
        path: String,
    },
    StageArchive {
        path: String,
        sha: String,
    },
    ArchivePatch {
        ticket: u64,
        index: usize,
    },
    FinishArchive {
        ticket: u64,
        accept: bool,
    },
    ForgetArchive {
        path: String,
    },
    RevealArchive {
        path: String,
    },
    Publish {
        options: copies::Publish,
    },
    SyncCopy {
        id: i64,
        lfs: bool,
        disable: bool,
    },
    ForgetCopy {
        id: i64,
    },
    Usage {
        org: String,
        year: u16,
        month: u8,
    },
    ImportUsage {
        text: String,
    },
    LocalLfs,
    Runs {
        name: String,
        year: u16,
        month: u8,
        page: u16,
    },
    OpenRun {
        name: String,
        id: u64,
    },
    Open {
        name: Option<String>,
        org: Option<String>,
    },
}

#[derive(Default)]
pub struct Service {
    active: Mutex<Weak<AtomicBool>>,
    pending: Mutex<Option<archive::Pending>>,
    rates: Mutex<[Rate; 3]>,
    // Only retain the validator and identity, never the token or raw profile.
    identity: Mutex<Option<(String, Account)>>,
}
pub(crate) struct Job<'a> {
    automatic: bool,
    service: &'a Service,
    cancel: Arc<AtomicBool>,
    report: &'a dyn Fn(&str),
}

impl Job<'_> {
    fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err("已停止操作。已完成的本地和远端更改仍然保留".into())
        } else {
            Ok(())
        }
    }
    fn progress(&self, msg: &str) {
        (self.report)(msg)
    }
    fn rate(&self, auth: bool) -> Rate {
        self.service.rates.lock().unwrap()[auth as usize].clone()
    }
    fn set_rate(&self, auth: bool, rate: Rate) {
        self.service.rates.lock().unwrap()[auth as usize] = rate;
    }
    fn search_rate(&self) -> Rate {
        self.service.rates.lock().unwrap()[2].clone()
    }
    fn set_search_rate(&self, rate: Rate) {
        self.service.rates.lock().unwrap()[2] = rate;
    }
}

fn as_json(data: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(data).map_err(|e| e.to_string())
}
fn parent_dir(input: &str) -> Result<PathBuf, String> {
    let path = Path::new(input);
    if !path.is_absolute() || !path.is_dir() || input.contains(['\n', '\r']) {
        return Err("请选择有效的本地目录".into());
    }
    let dir = path.canonicalize().map_err(|e| e.to_string())?;
    if dir.to_str().is_none() {
        return Err("目录不支持 UTF-8".into());
    }
    Ok(dir)
}

fn external(value: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = crate::tools::command("/usr/bin/open");
    #[cfg(windows)]
    let mut command = crate::tools::command(crate::commands::explorer_exe());
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = crate::tools::command("xdg-open");
    command
        .arg(value)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开，{e}"))
}

impl Service {
    pub(crate) fn clear_session(&self) -> Result<(), String> {
        *self.identity.lock().map_err(|e| e.to_string())? = None;
        self.rates.lock().map_err(|e| e.to_string())?[1] = Rate::default();
        self.rates.lock().map_err(|e| e.to_string())?[2] = Rate::default();
        *self.pending.lock().map_err(|e| e.to_string())? = None;
        Ok(())
    }

    pub(crate) fn begin(&self) -> Result<Arc<AtomicBool>, String> {
        let mut guard = self.active.lock().map_err(|e| e.to_string())?;
        if guard.upgrade().is_some() {
            return Err("GitHub 操作正在进行，请稍后重试".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *guard = Arc::downgrade(&cancel);
        Ok(cancel)
    }
    pub fn cancel(&self) -> Result<bool, String> {
        let job = self.active.lock().map_err(|e| e.to_string())?.upgrade();
        if let Some(job) = job {
            job.store(true, Ordering::Relaxed);
            return Ok(true);
        }
        Ok(false)
    }

    pub fn execute(
        &self,
        db: &Db,
        account_id: Option<i64>,
        request: Request,
        report: &dyn Fn(&str),
    ) -> Result<Value, String> {
        let cancel = if matches!(request, Request::Snapshot | Request::WatchStatus) {
            Arc::default()
        } else {
            self.begin()?
        };
        let job = Job {
            automatic: matches!(request, Request::WatchTick),
            service: self,
            cancel,
            report,
        };
        use Request::*;
        let request = match request {
            Snapshot => return snapshot(&job, db),
            WatchStatus
            | WatchTick
            | Follow { .. }
            | ConfigureWatch { .. }
            | Unfollow { .. }
            | RefreshWatch { .. }
            | MarkActivity { .. }
            | OpenActivity { .. } => {
                return watch::execute(&job, db, account_id, request);
            }
            ArchivePatch { ticket, index } => return archive::patch(&job, ticket, index),
            FinishArchive { ticket, accept } => {
                return as_json(archive::finish(&job, db, ticket, accept)?);
            }
            Pin { name, note, tags } => return as_json(db.github_pin(&name, &note, &tags)?),
            Unpin { name } => return as_json(db.github_unpin(&name)?),
            ForgetArchive { path } => return as_json(db.github_forget_archive(&path)?),
            RevealArchive { path } => {
                let archive = db.github_archive(&path)?;
                let parent = Path::new(&archive.path)
                    .parent()
                    .filter(|d| d.is_dir())
                    .and_then(Path::to_str)
                    .ok_or("目录已不存在")?;
                return as_json(external(parent)?);
            }
            ForgetCopy { id } => {
                let account = cached_account(db, account_id)?;
                return as_json(db.github_forget_copy(account.id, id)?);
            }
            Disconnect => {
                db.github_disconnect()?;
                return as_json(self.clear_session()?);
            }
            LocalLfs => return as_json(usage::local_lfs(&job, db)?),
            OpenRun { name, id } => {
                external(&format!(
                    "https://github.com/{}/actions/runs/{id}",
                    slug(&name)?
                ))?;
                return Ok(Value::Null);
            }
            ImportUsage { text } => {
                let report = usage::import(&job, &text)?;
                db.github_write(0, "usage", &report)?;
                return as_json(report);
            }
            Open { name, org } => {
                let url = if let Some(name) = name {
                    format!("https://github.com/{}", slug(&name)?)
                } else if let Some(org) = org {
                    format!(
                        "https://github.com/organizations/{}/settings/billing/usage",
                        login(&org)?
                    )
                } else {
                    "https://github.com/settings/billing/usage".into()
                };
                return as_json(external(&url)?);
            }
            Connect => {
                job.progress("正在验证 GitHub 账号");
                let account = match Api::new(&job, true) {
                    Ok(api) => api.account()?,
                    Err(_) if api::billing_configured() => Api::billing(&job)?.account()?,
                    Err(e) => return Err(e),
                };
                db.github_connect(&account)?;
                return as_json(account);
            }
            request => request,
        };
        let api = if matches!(request, Usage { .. }) && api::billing_configured() {
            Api::billing(&job)?
        } else {
            Api::new(&job, account_id.is_some())?
        };
        let account = if account_id.is_some() {
            job.progress("正在核对当前账号");
            let expected = cached_account(db, account_id)?;
            let actual = api.account()?;
            if actual.id != expected.id || !actual.login.eq_ignore_ascii_case(&expected.login) {
                return Err("凭据对应的 GitHub 账号与界面不符，已停止。请核对 gh 和专用账单令牌的账号并重新连接".into());
            }
            Some(actual)
        } else {
            None
        };
        remote(&api, db, account.as_ref(), request)
    }
}

fn cached_account(db: &Db, id: Option<i64>) -> Result<Account, String> {
    db.github_account()?
        .filter(|a| Some(a.id) == id)
        .ok_or_else(|| "账号未连接或已变化，请重新连接 GitHub".into())
}

fn remote(
    api: &Api<'_>,
    db: &Db,
    account: Option<&Account>,
    request: Request,
) -> Result<Value, String> {
    use Request::*;
    let auth = || account.ok_or("请先连接 GitHub 账号");
    match request {
        Refresh { kind } => as_json(repositories::refresh(api, db, auth()?, kind)?),
        Inspect { name } => repositories::inspect(api, &name),
        Star { name, id, include } => {
            as_json(repositories::star(api, db, auth()?, &name, id, include)?)
        }
        Compare { name, id } => repositories::compare(api, auth()?, &name, id),
        SyncFork { name, id, branch } => as_json(repositories::sync_fork(
            api,
            db,
            auth()?,
            &name,
            id,
            &branch,
        )?),
        Clone { name, dir, lfs } => as_json(git::local_clone(api, db, &name, &dir, lfs)?),
        Archive { name, dir } => as_json(archive::download(api, db, &name, &dir)?),
        CheckArchive { path } => archive::check(api, db, db.github_archive(&path)?),
        Runs {
            name,
            year,
            month,
            page,
        } => actions::runs(api, &name, year, month, page),
        StageArchive { path, sha } => archive::stage(api, db, &path, &sha),
        Publish { options } => as_json(copies::publish(api, db, auth()?, options)?),
        SyncCopy { id, lfs, disable } => as_json(copies::sync(api, db, auth()?, id, lfs, disable)?),
        Usage { org, year, month } => {
            let owner = auth()?;
            let report = usage::query(api, owner, &org, year, month)?;
            db.github_write(owner.id, "usage", &report)?;
            as_json(report)
        }
        _ => Err("无效的远端操作".into()),
    }
}

fn snapshot(job: &Job<'_>, db: &Db) -> Result<Value, String> {
    let account = db.github_account()?;
    let id = account.as_ref().map(|a| a.id);
    let list = |kind: Collection| -> Result<Shelf, String> {
        Ok(if let Some(id) = id {
            db.github_read(id, kind.key())?.unwrap_or_default()
        } else {
            Shelf::default()
        })
    };
    let repos = list(Collection::Repos)?;
    let stars = list(Collection::Stars)?;
    let mut archives = vec![];
    for record in db.github_archives()? {
        let exists = Path::new(&record.path).is_file();
        let mut archive = as_json(record)?;
        if let Some(fields) = archive.as_object_mut() {
            fields.remove("digest");
        }
        archive["exists"] = json!(exists);
        archives.push(archive);
    }
    let usage = match id {
        Some(a) => db.github_read::<usage::Report>(a, "usage")?,
        None => None,
    };
    Ok(json!({
        "account":account,"rate":job.rate(id.is_some()),"guestRate":job.rate(false),
        "searchRate":job.search_rate(),
        "activity":db.activity_view(id.unwrap_or(0))?,
        "pins":db.github_pins()?,"links":db.github_links()?,"archives":archives,
        "copies":db.github_copies(id.unwrap_or_default())?,
        "reposSynced":repos.synced,"repos":repos.flatten(),
        "starsSynced":stars.synced,"stars":stars.flatten(),
        "usage":usage,"imported":db.github_read::<usage::Report>(0,"usage")?,
        "billingCredential":api::billing_configured(),
    }))
}
