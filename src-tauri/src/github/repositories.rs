use reqwest::Method;
use serde_json::{Value, json};

use super::{
    api::{Api, segment},
    models::{Account, Collection, Page, Repository, Shelf, slug},
};
use crate::{db::Db, now_ms};

fn shelf(db: &Db, account: i64, kind: Collection) -> Result<Shelf, String> {
    Ok(db.github_read(account, kind.key())?.unwrap_or_default())
}

pub(super) fn refresh(
    api: &Api<'_>,
    db: &Db,
    account: &Account,
    kind: Collection,
) -> Result<String, String> {
    let (path, label) = match kind {
        Collection::Repos => (
            "/user/repos?affiliation=owner&sort=updated&direction=desc",
            "我的仓库",
        ),
        Collection::Stars => ("/user/starred?sort=created&direction=desc", "GitHub Star"),
    };
    let cached = shelf(db, account.id, kind)?;
    let mut result = Shelf::default();
    let mut prior = cached.pages.into_iter();
    let mut count = 0;
    for page in 1..=1000 {
        api.job.progress(&format!(
            "正在同步{label} · 第 {page} 页 · 已读取 {count} 项"
        ));
        let old = prior.next();
        let response = api.request(
            Method::GET,
            &format!("{path}&per_page=100&page={page}"),
            None,
            old.as_ref().and_then(|p| p.etag.as_deref()),
        )?;
        let result_page = if response.status == 304 {
            old.ok_or("分页缓存缺失，请重新刷新")?
        } else {
            let items = response
                .body
                .as_array()
                .ok_or("GitHub 返回的仓库列表无效")?;
            let repos = items
                .iter()
                .map(Repository::parse)
                .collect::<Result<Vec<_>, _>>()?;
            Page {
                etag: response.etag,
                more: response.more,
                repos,
            }
        };
        let more = result_page.more;
        count += result_page.repos.len();
        result.pages.push(result_page);
        if !more {
            api.job.check()?;
            result.synced = Some(now_ms());
            db.github_write(account.id, kind.key(), &result)?;
            return Ok(format!(
                "{label}已刷新，共 {} 个仓库",
                result.flatten().len()
            ));
        }
    }
    Err("超过 10 万个仓库，已保留之前的完整列表".into())
}

pub(super) fn record(
    db: &Db,
    account: i64,
    kind: Collection,
    repo: Repository,
    include: bool,
) -> Result<(), String> {
    let mut list = shelf(db, account, kind)?;
    list.update(repo, include);
    db.github_write(account, kind.key(), &list)
}

pub(super) fn inspect(api: &Api<'_>, name: &str) -> Result<Value, String> {
    let repo = api.repo(name)?;
    let mut starred = None;
    if api.secret().is_some() {
        starred = match api.get(&format!("/user/starred/{}", repo.name)) {
            Ok(_) => Some(true),
            Err(e) if e.status == 404 => Some(false),
            Err(_) => None,
        }
    }
    Ok(json!({"repo":repo,"starred":starred}))
}

pub(super) fn star(
    api: &Api<'_>,
    db: &Db,
    account: &Account,
    name: &str,
    expected: Option<i64>,
    include: bool,
) -> Result<String, String> {
    let name = slug(name)?;
    let repo = api.repo(&name)?;
    if expected.is_some_and(|id| id != repo.id) {
        return Err("仓库 ID 已变化，请重新查看后确认".into());
    }
    let reply = api.request(
        if include { Method::PUT } else { Method::DELETE },
        &format!("/user/starred/{name}"),
        None,
        None,
    )?;
    if reply.status != 204 {
        return Err("未能确认 Star 状态，请重新刷新列表".into());
    }
    record(db, account.id, Collection::Stars, repo, include)
        .map_err(|_| "GitHub 已更新，写入本地缓存失败，请刷新 Star 列表")?;
    Ok(if include {
        "已在 GitHub 上 Star"
    } else {
        "已在 GitHub 上取消 Star"
    }
    .into())
}

fn owned_fork(api: &Api<'_>, account: &Account, name: &str, id: i64) -> Result<Repository, String> {
    let repo = api.repo(name)?;
    if repo.id != id || repo.owner_id != account.id {
        return Err("仓库归属或 ID 已变化，请刷新列表".into());
    }
    if !repo.fork || repo.parent.is_none() {
        return Err("未找到此仓库的 GitHub fork 上游".into());
    }
    if repo.archived {
        return Err("已归档的 fork 无法同步".into());
    }
    Ok(repo)
}

pub(super) fn compare(
    api: &Api<'_>,
    account: &Account,
    name: &str,
    id: i64,
) -> Result<Value, String> {
    let repo = owned_fork(api, account, name, id)?;
    let parent = repo.parent.as_deref().ok_or("缺少上游仓库")?;
    let base = repo.parent_branch.as_deref().ok_or("缺少上游默认分支")?;
    let path = format!(
        "/repos/{parent}/compare/{}...{}:{}?per_page=1",
        segment(base),
        account.login,
        segment(&repo.branch)
    );
    let comparison = api.get(&path)?;
    Ok(
        json!({"repo":repo,"ahead":comparison["ahead_by"].as_u64(),"behind":comparison["behind_by"].as_u64()}),
    )
}

pub(super) fn sync_fork(
    api: &Api<'_>,
    db: &Db,
    account: &Account,
    name: &str,
    id: i64,
    branch: &str,
) -> Result<String, String> {
    let repo = owned_fork(api, account, name, id)?;
    if repo.branch != branch {
        return Err("默认分支已变化，请刷新列表后重新确认".into());
    }
    let reply = api
        .request(
            Method::POST,
            &format!("/repos/{}/merge-upstream", repo.name),
            Some(json!({"branch":branch})),
            None,
        )
        .map_err(|e| match e.status {
            409 => "上游有冲突，请手动合并。未强制覆盖 fork".to_owned(),
            422 => "GitHub 无法同步此分支，请检查上游关系和分支规则".to_owned(),
            _ => e.message,
        })?;
    let label = match reply.body["merge_type"].as_str() {
        Some("none") => "已与上游一致",
        Some("fast-forward") => "已快进到上游",
        Some("merge") => "已合并上游",
        _ => "已提交同步请求",
    };
    record(db, account.id, Collection::Repos, repo, true)
        .map_err(|_| "已同步 GitHub fork，本地缓存写入失败，请刷新列表")?;
    Ok(format!("{label} · {branch} · 本地工作区未改动"))
}
