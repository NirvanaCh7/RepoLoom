use super::{Account, Api, Check, Cursor, Item, Kind, Page, Record, Topic, segment, slug};
use crate::github::api::valid_oid;
use crate::github::models::{Repository, positive_id};
use reqwest::Method;
use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn millis(value: &Value) -> Result<i64, String> {
    let raw = value.as_str().ok_or("动态时间缺失")?;
    OffsetDateTime::parse(raw, &Rfc3339)
        .map(|time| time.unix_timestamp() * 1000)
        .map_err(|_| "动态时间无效".into())
}
fn text(value: &Value, limit: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}
fn name_of(row: &Value) -> Result<String, String> {
    let path = row["repository_url"]
        .as_str()
        .and_then(|u| u.strip_prefix("https://api.github.com/repos/"))
        .ok_or("搜索结果缺少仓库标识")?;
    slug(path)
}

fn issue(row: &Value, name: &str, full_pull: bool) -> Result<Item, String> {
    let pull = full_pull || row["pull_request"].is_object();
    let merged = if full_pull {
        row["merged_at"].is_string() || row["merged"] == true
    } else {
        row["pull_request"]["merged_at"].is_string()
    };
    let state = if merged {
        "merged"
    } else if row["state"] == "closed" {
        "closed"
    } else if pull && row["draft"] == true {
        "draft"
    } else {
        "open"
    };
    let number = row["number"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("动态编号缺失")?;
    let mut labels = row["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|label| {
            let name = text(&label["name"], 80);
            (!name.is_empty()).then_some(name)
        })
        .take(20)
        .collect::<Vec<_>>();
    labels.sort();
    let head = if full_pull {
        row["head"]["sha"]
            .as_str()
            .filter(|v| valid_oid(v))
            .map(str::to_owned)
    } else {
        None
    };
    Ok(Item {
        kind: if pull { Topic::Pull } else { Topic::Issue },
        name: name.into(),
        number,
        title: text(&row["title"], 300),
        author: text(&row["user"]["login"], 100),
        state: state.into(),
        updated_at: millis(&row["updated_at"])?,
        comments: row["comments"].as_u64(),
        labels,
        reference: String::new(),
        head,
    })
}
fn release(row: &Value, name: &str) -> Result<Item, String> {
    let tag = text(&row["tag_name"], 1024);
    if tag.is_empty() || tag == "." || tag == ".." {
        return Err("Release 标签无效".into());
    }
    let mut title = text(&row["name"], 300);
    if title.is_empty() {
        title = tag.clone();
    }
    Ok(Item {
        kind: Topic::Release,
        name: name.into(),
        number: positive_id(row)? as u64,
        title,
        author: text(&row["author"]["login"], 100),
        state: if row["prerelease"] == true {
            "prerelease"
        } else {
            "published"
        }
        .into(),
        updated_at: millis(&row["published_at"])?,
        reference: tag,
        head: None,
        comments: None,
        labels: vec![],
    })
}
fn commit(row: &Value, name: &str) -> Result<Item, String> {
    let sha = row["sha"]
        .as_str()
        .filter(|s| valid_oid(s))
        .ok_or("提交标识无效")?;
    let commit = &row["commit"];
    Ok(Item {
        kind: Topic::Commit,
        name: name.into(),
        number: 0,
        title: commit["message"]
            .as_str()
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect(),
        author: text(&row["author"]["login"], 100),
        state: "push".into(),
        updated_at: millis(&commit["committer"]["date"])?,
        reference: sha.into(),
        head: None,
        comments: None,
        labels: vec![],
    })
}

fn query(channel: &str, record: &Record, account: Option<&Account>) -> Result<String, String> {
    let spec = &record.watch.spec;
    let repo = format!("/repos/{}", spec.name);
    let number = spec.number;
    Ok(match channel {
        "repository" => repo,
        "issues" => format!("{repo}/issues?state=all&sort=updated&direction=desc&per_page=50"),
        "releases" => format!("{repo}/releases?per_page=15"),
        "commit" => format!("{repo}/commits?per_page=1"),
        "single" if spec.kind == Kind::Issue => format!("{repo}/issues/{number}"),
        "single" => format!("{repo}/pulls/{number}"),
        role => {
            let me = &account.ok_or("请先连接账号")?.login;
            let filter = match role {
                "created" => format!("author:{me}"),
                "assigned" => format!("assignee:{me}"),
                "mentioned" => format!("mentions:{me}"),
                "commented" => format!("commenter:{me}"),
                "requested" => format!("is:pr review-requested:{me}"),
                _ => return Err("未知关注类型".into()),
            };
            format!(
                "/search/issues?q={}&sort=updated&order=desc&per_page=50",
                segment(&filter)
            )
        }
    })
}

fn identify(record: &mut Record, id: i64) -> Result<(), String> {
    if record
        .watch
        .target_id
        .is_some_and(|expected| id != expected)
    {
        return Err("关注对象的 GitHub ID 已改变，请重新核对".into());
    }
    record.watch.target_id = Some(id);
    Ok(())
}

fn list(body: &Value) -> Result<&[Value], String> {
    body.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "动态列表格式错误".into())
}

fn parse(channel: &str, record: &mut Record, row: &Value) -> Result<Vec<Item>, String> {
    let name = record.watch.spec.name.clone();
    let mut items = Vec::new();
    match channel {
        "repository" => {
            let repo = Repository::parse(row)?;
            if !repo.name.eq_ignore_ascii_case(&name) {
                return Err("关注的仓库名称已变更".into());
            }
            identify(record, repo.id)?;
            if record.watch.branch.as_ref() != Some(&repo.branch) {
                if let Some(cursor) = record.cursors.get_mut("commit") {
                    cursor.tag = None;
                }
                record.watch.branch = Some(repo.branch);
            }
        }
        "issues" => {
            for value in list(row)?.iter().take(50) {
                let item = issue(value, &name, false)?;
                if record.watch.spec.topics.contains(&item.kind) {
                    items.push(item);
                }
            }
        }
        "single" => {
            let pull = record.watch.spec.kind == Kind::Pull;
            let item = issue(row, &name, pull)?;
            if item.number != record.watch.spec.number {
                return Err("GitHub 返回了不同的编号".into());
            }
            if !pull && item.kind == Topic::Pull {
                return Err("这个编号是 PR，请用 /pull/ 地址添加".into());
            }
            identify(record, positive_id(row)?)?;
            items.push(item);
        }
        "releases" => {
            for value in list(row)?.iter().take(15) {
                if value["draft"] != true {
                    items.push(release(value, &name)?);
                }
            }
        }
        "commit" => {
            if let Some(head) = list(row)?.first() {
                items.push(commit(head, &name)?);
            }
        }
        _ => {
            if row["incomplete_results"] == true {
                return Err("GitHub 搜索未完整返回，保留上次结果".into());
            }
            for value in list(&row["items"])?.iter().take(50) {
                items.push(issue(value, &name_of(value)?, false)?);
            }
        }
    }
    Ok(items)
}

pub(super) fn check(
    api: &Api<'_>,
    record: &Record,
    account: Option<&Account>,
) -> Result<(Record, Check), String> {
    let mut updated = record.clone();
    let mut pages = Vec::new();
    for channel in record.watch.spec.channels() {
        let url = query(channel, &updated, account)?;
        let previous = updated.cursors.get(channel);
        let tag = previous.and_then(|c| c.tag.as_deref());
        let initial = previous.is_none();
        let mut response = match api.request(Method::GET, &url, None, tag) {
            Ok(response) => response,
            Err(e)
                if channel == "commit" && e.status == 409 && previous.is_none_or(|c| c.empty) =>
            {
                // An empty repository has no commit yet.
                updated.cursors.insert(
                    channel.into(),
                    Cursor {
                        empty: true,
                        ..Default::default()
                    },
                );
                continue;
            }
            Err(e) => return Err(e.message),
        };
        if response.status == 304 {
            if initial {
                return Err("动态校验缓存缺失".into());
            }
            continue;
        }
        // GitHub shares issue and pull request numbers. Resolve an ambiguous
        // owner/repo#123 once, then poll only the full PR with its head SHA.
        if channel == "single"
            && initial
            && updated.watch.spec.kind == Kind::Issue
            && response.body["pull_request"].is_object()
        {
            updated.watch.spec.kind = Kind::Pull;
            let detail = query(channel, &updated, account)?;
            response = api.request(Method::GET, &detail, None, None)?;
        }
        let items = parse(channel, &mut updated, &response.body)?;
        let truncated = channel != "commit"
            && (response.more
                || response.body["total_count"]
                    .as_u64()
                    .is_some_and(|n| n > items.len() as u64));
        let empty = items.is_empty();
        if channel == "issues" {
            let (issues, pulls) = items
                .into_iter()
                .partition(|item| item.kind == Topic::Issue);
            pages.push(Page {
                channel: "issues".into(),
                items: issues,
                initial,
            });
            pages.push(Page {
                channel: "pulls".into(),
                items: pulls,
                initial,
            });
        } else if channel != "repository" {
            pages.push(Page {
                channel: channel.into(),
                items,
                initial,
            });
        }
        updated.cursors.insert(
            channel.into(),
            Cursor {
                tag: response.etag,
                truncated,
                empty,
            },
        );
    }
    Ok((updated, pages))
}
