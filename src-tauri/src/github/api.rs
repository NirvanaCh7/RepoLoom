use std::io::Read;
use std::process::Command;
use std::time::Duration;

use reqwest::{
    Method, StatusCode, Url,
    blocking::{Client, Response},
    header,
    redirect::Policy,
};
use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroizing;

use super::{
    Job,
    models::{Account, Repository, login, positive_id, slug},
    process,
};
use crate::{now_ms, tools};

const HOST: &str = "https://api.github.com";
const API_VERSION: &str = "2026-03-10";
const ACCEPT: &str = "application/vnd.github+json";
const MAX_BODY: u64 = 32 * 1024 * 1024;

#[derive(Default, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Rate {
    pub limit: Option<i64>,
    pub remaining: Option<i64>,
    pub reset_at: Option<i64>,
    pub retry_at: Option<i64>,
    pub observed_at: Option<i64>,
}

pub(super) struct Api<'a> {
    client: Client,
    credential: Option<Zeroizing<String>>,
    source: &'static str,
    pub job: &'a Job<'a>,
    #[cfg(test)]
    pub mock: Option<String>,
    #[cfg(test)]
    pub git_root: Option<std::path::PathBuf>,
}

#[derive(Debug)]
pub(super) struct Failure {
    pub status: u16,
    pub message: String,
    pub missing_user_scope: bool,
}
impl From<Failure> for String {
    fn from(f: Failure) -> String {
        f.message
    }
}
impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            status: 0,
            message,
            missing_user_scope: false,
        }
    }
}

#[derive(Debug)]
pub(super) struct Reply {
    pub status: u16,
    pub body: Value,
    pub etag: Option<String>,
    pub more: bool,
}

fn token(job: &Job<'_>) -> Result<(Zeroizing<String>, &'static str), String> {
    for key in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(value) = std::env::var(key)
            && !value.trim().is_empty()
        {
            return Ok((Zeroizing::new(value), key));
        }
    }
    let bin = tools::which("gh")
        .ok_or("未找到 gh，请安装 GitHub CLI 后运行 gh auth login，或设置 GH_TOKEN")?;
    let mut cmd = Command::new(bin);
    cmd.args(["auth", "token", "--hostname", "github.com"])
        .env_remove(BILLING_KEY)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .env_remove("GH_HOST");
    if let Some(path) = tools::tool_path() {
        cmd.env("PATH", path);
    }
    let out = process::run(
        cmd,
        job,
        None,
        Duration::from_secs(20),
        "无法读取 GitHub 凭据，请运行 gh auth login -h github.com",
    )?;
    let value = std::str::from_utf8(&out).map_err(|_| "gh 凭据无效")?.trim();
    if value.is_empty() {
        return Err("请先登录 gh".into());
    }
    Ok((Zeroizing::new(value.to_owned()), "gh"))
}

fn http_client(https: bool) -> Result<Client, String> {
    Client::builder()
        .user_agent(concat!("RepoLoom/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(40))
        .redirect(Policy::none())
        .https_only(https)
        .build()
        .map_err(|_| "无法初始化 GitHub HTTPS 客户端".to_string())
}

fn network_error(err: reqwest::Error) -> Failure {
    let message = if err.is_timeout() {
        "GitHub 请求超时，请稍后重试"
    } else if err.is_connect() {
        "无法连接 GitHub，请检查网络、代理和系统证书"
    } else {
        "GitHub 网络请求失败，请检查网络"
    };
    message.to_owned().into()
}

fn header_value<'a>(res: &'a Response, key: &str) -> Option<&'a str> {
    res.headers().get(key)?.to_str().ok()
}

fn bounded(response: Response) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    response
        .take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取 GitHub 响应失败".to_string())?;
    if bytes.len() > MAX_BODY as usize {
        return Err("GitHub 响应超过 32 MiB，请缩小查询范围".to_string().into());
    }
    Ok(bytes)
}

pub(super) const BILLING_KEY: &str = "REPOLOOM_BILLING_TOKEN";
pub(super) fn billing_configured() -> bool {
    std::env::var_os(BILLING_KEY).is_some_and(|s| !s.is_empty())
}

impl<'a> Api<'a> {
    pub fn billing(job: &'a Job<'a>) -> Result<Self, String> {
        let mut api = Self::new(job, false)?;
        api.source = BILLING_KEY;
        api.credential = Some(Zeroizing::new(
            std::env::var(BILLING_KEY).map_err(|_| "请设置专用账单凭据")?,
        ));
        Ok(api)
    }
    pub fn new(job: &'a Job<'a>, auth: bool) -> Result<Self, String> {
        let (credential, source) = if auth {
            let (key, src) = token(job)?;
            (Some(key), src)
        } else {
            (None, "anonymous")
        };
        Ok(Self {
            client: http_client(true)?,
            credential,
            source,
            job,
            #[cfg(test)]
            mock: None,
            #[cfg(test)]
            git_root: None,
        })
    }

    #[cfg(test)]
    pub fn fixture(job: &'a Job<'a>, base: String) -> Self {
        assert!(base.starts_with("http://127.0.0.1:"));
        Self {
            client: Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap(),
            credential: Some(Zeroizing::new("example-test-only".into())),
            source: "fixture",
            job,
            mock: Some(base),
            git_root: None,
        }
    }

    pub fn secret(&self) -> Option<&str> {
        self.credential.as_ref().map(|s| s.as_str())
    }

    fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        etag: Option<&str>,
        accept: &str,
    ) -> Result<Response, Failure> {
        self.job.check()?;
        if self.source == BILLING_KEY
            && (method != Method::GET
                || !(path == "/user" || path.contains("/settings/billing/usage")))
        {
            return Err("账单凭据仅可读取账号身份和用量".to_string().into());
        }
        let search = path.starts_with("/search/");
        let rate = if search {
            self.job.search_rate()
        } else {
            self.job.rate(self.credential.is_some())
        };
        let store_rate = |rate| {
            if search {
                self.job.set_search_rate(rate)
            } else {
                self.job.set_rate(self.credential.is_some(), rate)
            }
        };
        if let Some(until) = rate.retry_at.filter(|t| *t > now_ms()) {
            return Err(Failure {
                status: 429,
                missing_user_scope: false,
                message: format!(
                    "GitHub 正在限流，请在 {} 秒后重试",
                    (until - now_ms()).max(0) / 1000 + 1
                ),
            });
        }
        if self.job.automatic
            && rate.reset_at.is_some_and(|t| t > now_ms())
            && let (Some(left), Some(limit)) = (rate.remaining, rate.limit)
            && left <= (limit / 10).max(3)
        {
            return Err("API 配额偏低，已为手动操作保留余量，稍后自动重试"
                .to_string()
                .into());
        }
        let host = HOST;
        #[cfg(test)]
        let host = self.mock.as_deref().unwrap_or(host);
        let mut request = self
            .client
            .request(method.clone(), format!("{host}{path}"))
            .header(header::ACCEPT, accept)
            .header("X-GitHub-Api-Version", API_VERSION);
        if let Some(value) = self.secret() {
            request = request.bearer_auth(value);
        }
        if let Some(data) = body {
            request = request.json(&data);
        } else if method == Method::PUT {
            request = request.header(header::CONTENT_LENGTH, 0);
        }
        if let Some(tag) = etag {
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        let response = request.send().map_err(network_error)?;
        let status = response.status();
        let number = |key| {
            header_value(&response, key)
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|n| *n >= 0)
        };
        let limit = number("x-ratelimit-limit");
        let remaining = number("x-ratelimit-remaining");
        let reset_at = number("x-ratelimit-reset").map(|n| n.saturating_mul(1000));
        let wait = number("retry-after");
        let throttled = status.as_u16() == 429
            || (status == StatusCode::FORBIDDEN && (remaining == Some(0) || wait.is_some()));
        let retry_at = if let Some(secs) = wait {
            Some(now_ms().saturating_add(secs.clamp(1, 86400) * 1000))
        } else if remaining == Some(0) {
            Some(
                reset_at
                    .filter(|t| *t > now_ms())
                    .unwrap_or(now_ms() + 60000),
            )
        } else if throttled {
            Some(now_ms() + 60000)
        } else {
            None
        };
        let observed = Rate {
            limit,
            remaining,
            reset_at,
            retry_at,
            observed_at: Some(now_ms()),
        };
        store_rate(observed.clone());
        if status.is_success()
            || status == StatusCode::NOT_MODIFIED
            || status == StatusCode::FOUND && path.contains("/zipball/")
        {
            return Ok(response);
        }
        let code = status.as_u16();
        let has_user = |scopes: &str| scopes.split(',').any(|s| s.trim() == "user");
        let missing_user_scope = header_value(&response, "x-accepted-oauth-scopes")
            .is_some_and(has_user)
            && header_value(&response, "x-oauth-scopes").is_some_and(|s| !has_user(s));
        let mut limited = throttled;
        if !limited
            && code == 403
            && let Ok(bytes) = bounded(response)
            && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
            && value["message"]
                .as_str()
                .is_some_and(|m| m.to_lowercase().contains("rate limit"))
        {
            limited = true;
            store_rate(Rate {
                retry_at: Some(now_ms() + 60000),
                ..observed
            });
        }
        let reason = match code {
            _ if limited => "GitHub 已限流，请等待配额恢复",
            301 | 302 | 307 | 308 => "仓库可能已改名或转移，请确认新地址后重试",
            401 => "凭据失效，请重新登录 gh 或检查环境变量",
            403 => "没有操作权限，请检查令牌授权、组织规则和 SSO",
            404 => "仓库或接口不可见，请检查名称、账号和访问权限",
            409 => "与上游有冲突或仓库为空，请在 GitHub 检查",
            422 => "GitHub 拒绝了请求，请检查仓库重名、分支或同步条件",
            500..=599 => "GitHub 服务暂时不可用",
            _ => "GitHub 请求未成功",
        };
        Err(Failure {
            status: if limited { 429 } else { code },
            missing_user_scope,
            message: format!("{reason}（HTTP {code}）"),
        })
    }

    pub fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        etag: Option<&str>,
    ) -> Result<Reply, Failure> {
        let response = self.send(method, path, body, etag, ACCEPT)?;
        let status = response.status().as_u16();
        let etag = header_value(&response, "etag").map(str::to_owned);
        // Always construct the next URL ourselves; a Link cannot redirect a token.
        let more = header_value(&response, "link")
            .is_some_and(|l| l.split(',').any(|part| part.contains("rel=\"next\"")));
        let bytes = bounded(response)?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).map_err(|_| "GitHub 返回的 JSON 无效".to_string())?
        };
        Ok(Reply {
            status,
            body,
            etag,
            more,
        })
    }
    pub fn get(&self, path: &str) -> Result<Value, Failure> {
        Ok(self.request(Method::GET, path, None, None)?.body)
    }
    pub fn account(&self) -> Result<Account, String> {
        // Always revalidate with GitHub. A credential or account change must
        // never authenticate from a timer or from a failed network request.
        let identity = &self.job.service.identity;
        let cached = identity
            .lock()
            .map_err(|e| e.to_string())?
            .clone()
            .filter(|(_, account)| account.source == self.source);
        let response = self.request(
            Method::GET,
            "/user",
            None,
            cached.as_ref().map(|(tag, _)| tag.as_str()),
        )?;
        if response.status == 304 {
            let (_, mut account) = cached.ok_or("账号校验缓存缺失，请重新连接")?;
            account.checked_at = now_ms();
            return Ok(account);
        }
        let user = response.body;
        let login = login(user["login"].as_str().ok_or("无法读取当前 GitHub 账号")?)?.to_owned();
        let account = Account {
            id: positive_id(&user)?,
            login,
            source: self.source.into(),
            checked_at: now_ms(),
        };
        *identity.lock().map_err(|e| e.to_string())? =
            response.etag.map(|tag| (tag, account.clone()));
        Ok(account)
    }
    pub fn repo(&self, name: &str) -> Result<Repository, String> {
        let name = slug(name)?;
        let repo = Repository::parse(&self.get(&format!("/repos/{name}"))?)?;
        if !name.eq_ignore_ascii_case(&repo.name) {
            return Err("仓库已改名，请核对地址".into());
        }
        Ok(repo)
    }
    pub fn head(&self, repo: &Repository) -> Result<String, String> {
        let endpoint = format!("/repos/{}/commits/{}", repo.name, segment(&repo.branch));
        let response = self.send(
            Method::GET,
            &endpoint,
            None,
            None,
            "application/vnd.github.sha",
        )?;
        let bytes = bounded(response)?;
        let sha = std::str::from_utf8(&bytes).unwrap_or_default().trim();
        if !valid_oid(sha) {
            return Err("GitHub 没有返回有效的提交 SHA".into());
        }
        Ok(sha.into())
    }
    pub fn archive(&self, repo: &Repository, sha: &str) -> Result<Response, String> {
        if !valid_oid(sha) {
            return Err("无效的提交 SHA".into());
        }
        let endpoint = format!("/repos/{}/zipball/{sha}", repo.name);
        let response = self.send(Method::GET, &endpoint, None, None, ACCEPT)?;
        if response.status() == StatusCode::OK {
            return Ok(response);
        }
        let url = archive_url(header_value(&response, "location").unwrap_or_default())?;
        // codeload URLs can contain temporary signatures. Never log them, cache
        // them, or send the GitHub API Authorization header to the second host.
        let zip = self
            .client
            .get(url)
            .timeout(Duration::from_secs(1800))
            .send()
            .map_err(network_error)?;
        if zip.status() != StatusCode::OK {
            return Err(format!(
                "GitHub ZIP 下载失败（HTTP {}）",
                zip.status().as_u16()
            ));
        }
        Ok(zip)
    }
}

pub(super) fn valid_oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(super) fn segment(name: &str) -> String {
    percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC).to_string()
}
pub(super) fn archive_url(value: &str) -> Result<Url, String> {
    Url::parse(value)
        .ok()
        .filter(|url| {
            url.scheme() == "https"
                && url.host_str() == Some("codeload.github.com")
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
        })
        .ok_or_else(|| "拒绝了非 GitHub 的 ZIP 下载地址".into())
}
