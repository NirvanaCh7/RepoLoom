//! Independent private repositories only. No fork creation, visibility
//! transition, implicit adoption of an existing repository or force-push.
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    api::Api,
    git::Stage,
    models::{Account, Collection, PrivateCopy, Repository, repository_name, slug},
    repositories,
};
use crate::{db::Db, now_ms};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Publish {
    path: String,
    source: String,
    saved_at: i64,
    target: String,
    lfs: bool,
}

fn verify(
    value: &Value,
    account: &Account,
    target: &str,
    expected: Option<i64>,
) -> Result<Repository, String> {
    let repo = Repository::parse(value)?;
    if repo.owner_id != account.id
        || !repo.name.eq_ignore_ascii_case(target)
        || expected.is_some_and(|id| repo.id != id)
        || !repo.private
        || repo.fork
        || repo.archived
        || value["visibility"].as_str() != Some("private")
    {
        return Err("无法确认这是当前账号下的原独立私有仓库，已停止上传".into());
    }
    Ok(repo)
}

fn guard(
    api: &Api<'_>,
    account: &Account,
    copy: &PrivateCopy,
    disable: bool,
) -> Result<Repository, String> {
    let target = slug(&copy.target)?;
    let path = format!("/repos/{target}");
    let check = || -> Result<Repository, String> {
        verify(&api.get(&path)?, account, &target, Some(copy.target_id))
    };
    let mut repo = check()?;
    let actions = format!("{path}/actions/permissions");
    if disable {
        api.job.progress("正在关闭目标仓库的 GitHub Actions");
        let res = api
            .request(Method::PUT, &actions, Some(json!({"enabled":false})), None)
            .map_err(|e| {
                format!(
                    "无法关闭目标 Actions，请检查 Administration 写权限。{}",
                    e.message
                )
            })?;
        if res.status != 204 {
            return Err("关闭 Actions 未获确认，已停止上传".into());
        }
        repo = check()?;
    }
    let permission = api
        .get(&actions)
        .map_err(|e| format!("无法核实目标 Actions 已关闭。{}", e.message))?;
    if permission["enabled"].as_bool() != Some(false) {
        return Err("目标仓库的 Actions 尚未关闭，未上传源码".into());
    }
    Ok(repo)
}

pub(super) fn publish(
    api: &Api<'_>,
    db: &Db,
    account: &Account,
    request: Publish,
) -> Result<String, String> {
    let name = repository_name(request.target.trim())?;
    let target = format!("{}/{name}", account.login);
    if db
        .github_copies(account.id)?
        .iter()
        .any(|copy| copy.target.eq_ignore_ascii_case(&target))
    {
        return Err("该私有仓库已有本机关联。请从「隐秘 Fork」重试或同步副本".into());
    }
    let saved = db.github_clone(&request.path)?;
    if saved.saved_at != request.saved_at
        || !saved.source.eq_ignore_ascii_case(&slug(&request.source)?)
    {
        return Err("本地克隆记录已改变，请重新确认".into());
    }
    if saved.source.eq_ignore_ascii_case(&target) {
        return Err("私有仓库名称必须与源地址不同".into());
    }
    let stage = Stage::from_snapshot(api.job, &saved)?;
    if request.lfs {
        stage.fetch_lfs(api, &saved.source)?;
    }
    api.job.progress("正在创建独立私有仓库");
    let created = api
        .request(
            Method::POST,
            "/user/repos",
            Some(json!({
                "name":name,"private":true,"auto_init":false
            })),
            None,
        )
        .map_err(|e| format!("创建私有仓库未获确认，请检查 GitHub 后再试。{}", e.message))?;
    if created.status != 201 {
        return Err("未能确认仓库创建结果，未上传源码".into());
    }
    let repo = verify(&created.body, account, &target, None)?;
    let copy = PrivateCopy {
        source: saved.source,
        source_id: saved.source_id,
        source_saved_at: saved.saved_at,
        source_path: saved.path,
        target: repo.name.clone(),
        target_id: repo.id,
        license: saved.license,
        branch: saved.branch,
        created_at: now_ms(),
        synced_at: None,
        last_error: None,
        lfs: request.lfs,
    };
    // Persist this before any subsequent network operation. A failed permissions
    // check or interrupted transfer can be retried without creating a second repo.
    db.github_save_copy(account.id, &copy)
        .map_err(|e| format!("{target} 已创建，无法记录关联，未上传源码。{e}"))?;
    upload(api, db, account, copy, stage, true)
}

pub(super) fn sync(
    api: &Api<'_>,
    db: &Db,
    account: &Account,
    id: i64,
    lfs: bool,
    disable: bool,
) -> Result<String, String> {
    let mut copy = db
        .github_copies(account.id)?
        .into_iter()
        .find(|c| c.target_id == id)
        .ok_or("私有副本记录已失效")?;
    copy.lfs = lfs;
    let prepare = || -> Result<Stage, String> {
        let stage = if copy.synced_at.is_none() {
            let saved = db.github_clone(&copy.source_path)?;
            if saved.source_id != copy.source_id || saved.saved_at != copy.source_saved_at {
                return Err("初次推送需要原始克隆记录，已停止".into());
            }
            Stage::from_snapshot(api.job, &saved)?
        } else {
            let repo = api.repo(&copy.source)?;
            if repo.id != copy.source_id {
                return Err("上游仓库 ID 已变化，已停止同步".into());
            }
            Stage::from_upstream(api, &repo)?
        };
        if lfs {
            stage.fetch_lfs(api, &copy.source)?;
        }
        Ok(stage)
    };
    let stage = match prepare() {
        Ok(stage) => stage,
        Err(e) => {
            copy.last_error = Some(e.clone());
            db.github_save_copy(account.id, &copy)?;
            return Err(e);
        }
    };
    upload(api, db, account, copy, stage, disable)
}

fn upload(
    api: &Api<'_>,
    db: &Db,
    account: &Account,
    mut copy: PrivateCopy,
    stage: Stage,
    disable: bool,
) -> Result<String, String> {
    let initial = copy.synced_at.is_none();
    let task = || -> Result<Repository, String> {
        let mut repo = guard(api, account, &copy, disable)?;
        if copy.lfs {
            stage.push_lfs(api, &copy.target)?;
            // LFS may take a long time. Re-check visibility and Actions before refs.
            repo = guard(api, account, &copy, false)?;
        }
        stage.push(api, &copy.target)?;
        Ok(repo)
    };
    match task() {
        Err(error) => {
            copy.last_error = Some(error.clone());
            db.github_save_copy(account.id, &copy)?;
            Err(format!(
                "{} 已存在，{error}。可在「隐秘 Fork」重试",
                copy.target
            ))
        }
        Ok(repo) => {
            copy.synced_at = Some(now_ms());
            copy.last_error = None;
            db.github_save_copy(account.id, &copy)?;
            let mut updated = repo;
            if initial && updated.branch != copy.branch {
                let change = api.request(
                    Method::PATCH,
                    &format!("/repos/{}", copy.target),
                    Some(json!({"default_branch":copy.branch})),
                    None,
                );
                match change.and_then(|r| {
                    verify(&r.body, account, &copy.target, Some(copy.target_id)).map_err(Into::into)
                }) {
                    Ok(repo) => updated = repo,
                    Err(_) => {
                        let warning =
                            format!("源码已上传。请在 GitHub 确认默认分支为 {}", copy.branch);
                        copy.last_error = Some(warning.clone());
                        db.github_save_copy(account.id, &copy)?;
                        return Ok(warning);
                    }
                }
            }
            repositories::record(db, account.id, Collection::Repos, updated, true)
                .map_err(|_| "源码已上传，但列表缓存写入失败，请刷新我的仓库")?;
            Ok(format!(
                "已推送至 {} · Private · Actions 已关闭",
                copy.target
            ))
        }
    }
}
