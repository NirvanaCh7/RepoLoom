//! Workflow and job records are operational evidence. The billing API is
//! the only source of charges; no price or multiplier is inferred here.
use serde_json::{Value, json};
use time::{Month, OffsetDateTime, format_description::well_known::Rfc3339};

use super::{
    api::Api,
    models::{positive_id, slug},
};
use crate::now_ms;

fn seconds(job: &Value) -> Option<i64> {
    if job["conclusion"] == "skipped" {
        return None;
    }
    let timestamp = |key: &str| OffsetDateTime::parse(job[key].as_str()?, &Rfc3339).ok();
    let elapsed = (timestamp("completed_at")? - timestamp("started_at")?).whole_seconds();
    (elapsed >= 0).then_some(elapsed)
}

fn job_summary(job: &Value) -> Value {
    let labels = job["labels"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .take(20)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "name":job["name"],"labels":labels,"attempt":job["run_attempt"],
        "status":job["conclusion"].as_str().or_else(||job["status"].as_str()),
        "seconds":seconds(job),
    })
}

pub(super) fn runs(
    api: &Api<'_>,
    name: &str,
    year: u16,
    month: u8,
    page: u16,
) -> Result<Value, String> {
    if !(2008..=2200).contains(&year) || !(1..=100).contains(&page) {
        return Err("请选择有效的月份和页码".into());
    }
    let end = Month::try_from(month)
        .map_err(|_| "月份无效")?
        .length(year.into());
    let name = slug(name)?;
    let repo = api.get(&format!("/repos/{name}"))?;
    let period = format!("{year}-{month:02}");
    let root = format!("/repos/{name}/actions");
    let data = api.get(&format!(
        "{root}/runs?created={period}-01..{period}-{end:02}&per_page=10&page={page}"
    ))?;
    let rows = data["workflow_runs"]
        .as_array()
        .ok_or("无法读取 Actions 记录")?;
    let mut runs = Vec::new();
    for (i, run) in rows.iter().take(10).enumerate() {
        let id = positive_id(run)?;
        api.job.progress(&format!(
            "正在读取 Actions 任务 · {} / {}",
            i + 1,
            rows.len()
        ));
        let mut jobs = vec![];
        let mut warning = None;
        // Include re-runs rather than silently counting only the last attempt.
        match api.get(&format!("{root}/runs/{id}/jobs?filter=all&per_page=100")) {
            Ok(payload) => {
                let items = payload["jobs"].as_array().ok_or("GitHub 未返回任务列表")?;
                jobs.extend(items.iter().map(job_summary));
                if payload["total_count"]
                    .as_u64()
                    .is_some_and(|n| n as usize > jobs.len())
                {
                    warning = Some("此运行只列出前 100 个任务，时长不完整".to_string());
                }
            }
            Err(e) if matches!(e.status, 403 | 404) => warning = Some(e.message),
            Err(e) => return Err(e.message),
        }
        runs.push(json!({
            "id":id,"name":run["name"],"number":run["run_number"],"created":run["created_at"],
            "branch":run["head_branch"],"event":run["event"],"attempt":run["run_attempt"],
            "status":run["conclusion"].as_str().or_else(||run["status"].as_str()),
            "jobs":jobs,"warning":warning,
        }));
    }
    api.job.progress("正在查询 GitHub 当前的缓存与产物");
    let cache = api.get(&format!("{root}/cache/usage")).ok();
    let artifacts = api.get(&format!("{root}/artifacts?per_page=100")).ok();
    api.job.check()?;
    let artifacts = artifacts.as_ref().and_then(active_artifacts);
    Ok(json!({
        "name":name,"period":period,"page":page,"total":data["total_count"],
        "public":repo["visibility"]=="public"&&repo["private"]==false,
        "runs":runs,"savedAt":now_ms(),
        "cacheBytes":cache.as_ref().and_then(|v|v["active_caches_size_in_bytes"].as_u64()),
        "artifactsBytes":artifacts,
    }))
}

fn active_artifacts(data: &Value) -> Option<u64> {
    let list = data["artifacts"].as_array()?;
    if data["total_count"].as_u64()? != list.len() as u64 {
        return None;
    }
    list.iter().try_fold(0u64, |total, row| {
        if row["expired"].as_bool()? {
            Some(total)
        } else {
            total.checked_add(row["size_in_bytes"].as_u64()?)
        }
    })
}
