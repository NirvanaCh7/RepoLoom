use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Job,
    api::Api,
    models::{Account, login},
};
use crate::{db::Db, gitinfo, now_ms};

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    source: String,
    scope: String,
    period: String,
    saved_at: i64,
    rows: Vec<Line>,
    #[serde(default)]
    details: Vec<Detail>,
}
#[derive(Debug, Serialize, Deserialize)]
struct Detail {
    repository: String,
    day: String,
    #[serde(flatten)]
    line: Line,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    product: String,
    sku: String,
    unit: String,
    quantity: Option<f64>,
    gross: Option<f64>,
    discount: Option<f64>,
    net: Option<f64>,
}

#[derive(Default)]
struct Totals {
    rows: BTreeMap<(String, String, String), Line>,
    details: Vec<Detail>,
    from: Option<String>,
    to: Option<String>,
}

fn normalized(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
fn product(product: &str, sku: &str) -> Option<&'static str> {
    for label in [product, sku] {
        let key = normalized(label);
        if key.starts_with("actions") || key.starts_with("githubactions") {
            return Some("Actions");
        }
        if [
            "gitlfs",
            "gitlargefilestorage",
            "githublfs",
            "githubgitlfs",
            "lfs",
            "largefilestorage",
        ]
        .iter()
        .any(|p| key.starts_with(p))
        {
            return Some("Git LFS");
        }
    }
    None
}
fn sum(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    let n = a? + b?;
    n.is_finite().then_some(n)
}

impl Totals {
    fn add<'a>(&mut self, field: impl Fn(&str) -> Option<&'a str>) -> Result<(), String> {
        let sku = field("sku").unwrap_or_default().trim();
        let Some(product) = product(field("product").unwrap_or_default(), sku) else {
            return Ok(());
        };
        let number = |keys: &[&str]| -> Result<Option<f64>, String> {
            let Some(raw) = keys
                .iter()
                .find_map(|k| field(k).map(str::trim).filter(|v| !v.is_empty()))
            else {
                return Ok(None);
            };
            raw.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or_else(|| format!("报告中的 {} 数值无效", keys[0]))
        };
        let line = Line {
            product: product.into(),
            sku: sku.chars().take(180).collect(),
            unit: field("unittype")
                .unwrap_or("")
                .trim()
                .chars()
                .take(60)
                .collect(),
            quantity: number(&["quantity", "grossquantity"])?,
            gross: number(&["grossamount"])?,
            discount: number(&["discountamount"])?,
            net: number(&["netamount"])?,
        };
        let date = field("date").and_then(|s| s.get(..10)).filter(|s| {
            s.bytes().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            })
        });
        if let Some(day) = date {
            if self.from.as_deref().is_none_or(|d| day < d) {
                self.from = Some(day.into())
            }
            if self.to.as_deref().is_none_or(|d| day > d) {
                self.to = Some(day.into())
            }
        }
        let repo = field("repositoryname")
            .or_else(|| field("repository"))
            .unwrap_or("")
            .trim();
        // Some exports put the organization and short repository name in
        // separate columns. Keep identically named projects distinct.
        let org = field("organizationname")
            .or_else(|| field("organization"))
            .map(str::trim)
            .filter(|org| !org.is_empty() && !repo.is_empty() && !repo.contains('/'));
        if date.is_some() || !repo.is_empty() {
            if self.details.len() >= 50000 {
                return Err("报告超过 5 万条明细，请按较短时段导出".into());
            }
            self.details.push(Detail {
                repository: match org {
                    Some(owner) => format!("{owner}/{repo}").chars().take(210).collect(),
                    None => repo.chars().take(210).collect(),
                },
                day: date.unwrap_or_default().into(),
                line: line.clone(),
            });
        }
        let key = (line.product.clone(), line.sku.clone(), line.unit.clone());
        if let Some(total) = self.rows.get_mut(&key) {
            // Missing financial fields propagate. A partial bill must not look free.
            total.quantity = sum(total.quantity, line.quantity);
            total.gross = sum(total.gross, line.gross);
            total.discount = sum(total.discount, line.discount);
            total.net = sum(total.net, line.net);
        } else {
            if self.rows.len() >= 5000 {
                return Err("报告中计费项过多，请缩小时间范围".into());
            }
            self.rows.insert(key, line);
        }
        Ok(())
    }

    fn json(job: &Job<'_>, body: &Value) -> Result<Self, String> {
        let items = body
            .get("usageItems")
            .unwrap_or(body)
            .as_array()
            .ok_or("GitHub 用量数据缺少 usageItems")?;
        let mut totals = Self::default();
        for item in items {
            job.check()?;
            let fields = item
                .as_object()
                .ok_or("用量行无效")?
                .iter()
                .filter_map(|(key, value)| {
                    let s = match value {
                        Value::String(v) => v.clone(),
                        Value::Number(n) => n.to_string(),
                        _ => return None,
                    };
                    Some((normalized(key), s))
                })
                .collect::<BTreeMap<_, _>>();
            totals.add(|k| fields.get(k).map(String::as_str))?;
        }
        Ok(totals)
    }
    fn csv(job: &Job<'_>, text: &str) -> Result<Self, String> {
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(text.as_bytes());
        let headers = reader
            .headers()
            .map_err(|_| "无法读取 CSV 列名")?
            .iter()
            .enumerate()
            .map(|(i, h)| (normalized(h), i))
            .collect::<BTreeMap<_, _>>();
        if !(headers.contains_key("product") || headers.contains_key("sku"))
            || !["quantity", "grossquantity", "netamount", "grossamount"]
                .iter()
                .any(|k| headers.contains_key(*k))
        {
            return Err(
                "请导入 GitHub 用量报告（包含 product、sku、quantity 或 net_amount）".into(),
            );
        }
        let mut totals = Self::default();
        for (i, line) in reader.records().enumerate() {
            job.check()?;
            let record = line.map_err(|_| format!("CSV 第 {} 行格式不正确", i + 2))?;
            totals.add(|k| headers.get(k).and_then(|i| record.get(*i)))?;
        }
        Ok(totals)
    }
    fn report(self, source: &str, scope: &str, period: Option<String>) -> Report {
        let period = period.unwrap_or_else(|| match (self.from, self.to) {
            (Some(a), Some(b)) if a != b => format!("{a} – {b}"),
            (Some(a), _) => a,
            _ => "报告未注明日期".into(),
        });
        Report {
            source: source.into(),
            scope: scope.into(),
            period,
            saved_at: now_ms(),
            rows: self.rows.into_values().collect(),
            details: self.details,
        }
    }
}

pub(super) fn import(job: &Job<'_>, input: &str) -> Result<Report, String> {
    if input.len() > 16 * 1024 * 1024 {
        return Err("报告超过 16 MiB，请导出更短时段".into());
    }
    let input = input.trim_start_matches('\u{feff}').trim();
    let (totals, source, period) = if input.starts_with(['{', '[']) {
        let root = serde_json::from_str::<Value>(input).map_err(|_| "JSON 格式不正确")?;
        let period = root["timePeriod"]["year"].as_u64().map(|y| {
            if let Some(m) = root["timePeriod"]["month"].as_u64() {
                format!("{y}-{m:02}")
            } else {
                y.to_string()
            }
        });
        (Totals::json(job, &root)?, "JSON", period)
    } else {
        (Totals::csv(job, input)?, "CSV", None)
    };
    if totals.rows.is_empty() {
        return Err("报告中未找到 Actions 或 Git LFS 记录，已保留上次导入".into());
    }
    Ok(totals.report(source, "本地导入", period))
}

pub(super) fn query(
    api: &Api<'_>,
    account: &Account,
    org: &str,
    year: u16,
    month: u8,
) -> Result<Report, String> {
    if !(2008..=2200).contains(&year) || !(1..=12).contains(&month) {
        return Err("请选择有效的账单月份".into());
    }
    let (owner, base, permission) = if org.trim().is_empty() {
        (
            &account.login[..],
            format!("users/{}", account.login),
            "个人账号需要 Plan 读取权限",
        )
    } else {
        let name = login(org.trim())?;
        (
            name,
            format!("organizations/{name}"),
            "组织账号需要账单访问权和组织 Administration 读取权限",
        )
    };
    let endpoint =
        |suffix: &str| format!("/{base}/settings/billing/usage{suffix}?year={year}&month={month}");
    api.job.progress("正在查询 GitHub 账单明细");
    let (data, source) = match api.get(&endpoint("")) {
        Ok(body) => (body, "API 明细"),
        Err(e) if matches!(e.status, 403 | 404 | 422) => {
            api.job.progress("明细不可用，正在尝试 GitHub 用量汇总");
            let body = api.get(&endpoint("/summary")).map_err(|error| {
                let status = error.status;
                let missing_user = org.trim().is_empty()
                    && (error.missing_user_scope || e.missing_user_scope);
                match status {
                    403 | 404 if missing_user => format!(
                        "GitHub 账单接口要求 OAuth user 权限，当前凭据未获授权（HTTP {status}）。可单独配置只读 Plan 令牌，或导入 GitHub 用量报告"
                    ),
                    403 | 404 => format!(
                        "GitHub 账单不可用（HTTP {status}）。{permission}，也可能未开放此接口。可导入官方用量报告"
                    ),
                    _ => error.message,
                }
            })?;
            (body, "API 汇总")
        }
        Err(e) => return Err(e.message),
    };
    Ok(Totals::json(api.job, &data)?.report(source, owner, Some(format!("{year}-{month:02}"))))
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct LocalLfs {
    checked: usize,
    unreadable: usize,
    bytes: u64,
    objects: u64,
    stores: Vec<Store>,
}
#[derive(Serialize, Debug)]
struct Store {
    path: String,
    bytes: u64,
    objects: u64,
}

fn common_dir(path: &Path) -> Option<PathBuf> {
    let (dir, _) = gitinfo::resolve_git_dir(path)?;
    let root = match fs::read_to_string(dir.join("commondir")) {
        Ok(common) => dir.join(common.trim()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => dir,
        _ => return None,
    };
    fs::canonicalize(root).ok()
}

fn count_objects(dir: &Path, depth: u8, store: &mut Store, job: &Job<'_>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        job.check()?;
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.len() != if depth < 2 { 2 } else { 64 }
            || !name.bytes().all(|b| b.is_ascii_hexdigit())
        {
            continue;
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if depth < 2 && kind.is_dir() {
            count_objects(&entry.path(), depth + 1, store, job)?;
        } else if depth == 2 && kind.is_file() {
            store.bytes = store
                .bytes
                .saturating_add(entry.metadata().map_err(|e| e.to_string())?.len());
            store.objects += 1;
        }
    }
    Ok(())
}

pub(super) fn local_lfs(job: &Job<'_>, db: &Db) -> Result<LocalLfs, String> {
    let mut seen = HashSet::new();
    let mut result = LocalLfs::default();
    for repo in db.list_backup_repos()? {
        job.check()?;
        let Some(dir) = common_dir(Path::new(&repo.path)) else {
            result.unreadable += 1;
            continue;
        };
        if !seen.insert(dir.clone()) {
            continue;
        }
        let lfs = dir.join("lfs");
        let objects = lfs.join("objects");
        let mut store = Store {
            path: repo.path,
            bytes: 0,
            objects: 0,
        };
        if lfs.is_symlink()
            || objects.is_symlink()
            || !matches!(objects.try_exists(), Ok(false))
                && count_objects(&objects, 0, &mut store, job).is_err()
        {
            job.check()?;
            result.unreadable += 1;
            continue;
        }
        result.checked += 1;
        if store.objects > 0 {
            result.bytes = result.bytes.saturating_add(store.bytes);
            result.objects += store.objects;
            result.stores.push(store);
        }
    }
    result.stores.sort_by_key(|s| std::cmp::Reverse(s.bytes));
    Ok(result)
}
