//! Only transport addresses and default-branch tracking are portable.
//! Never serialize arbitrary Git configuration or run an imported command.
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Entry, git, validate_remote_name};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Remote {
    pub name: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tracking {
    pub remote: String,
    pub branch: String,
}

pub(super) fn valid_branch(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1024
        && !value.starts_with('-')
        && !value.ends_with('.')
        && !value.contains("..")
        && !value.contains("@{")
        && value != "@"
        && !value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\\"".contains(c))
        && value
            .split('/')
            .all(|s| !s.is_empty() && !s.starts_with('.') && !s.ends_with(".lock"))
}

fn portable_url(url: &str) -> bool {
    if url.len() > 2048 || !url.is_ascii() || url.contains(['%', '?', '#', '\\']) {
        return false;
    }
    let (host, path) = if let Some(scp) = url.strip_prefix("git@") {
        let Some((host, path)) = scp.split_once(':') else {
            return false;
        };
        (host, path)
    } else {
        let Some(rest) = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("ssh://git@"))
            .or_else(|| url.strip_prefix("ssh://"))
        else {
            return false;
        };
        let Some((authority, path)) = rest.split_once('/') else {
            return false;
        };
        let host = match authority.split_once(':') {
            Some((host, port))
                if port.parse::<u16>().is_ok_and(|p| p > 0)
                    && port.bytes().all(|c| c.is_ascii_digit()) =>
            {
                host
            }
            Some(_) => return false,
            None => authority,
        };
        (host, path)
    };
    host.len() <= 253
        && host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && path.split('/').all(|s| {
            !s.is_empty()
                && !matches!(s, "." | "..")
                && !s.starts_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_~".contains(&b))
        })
        && ![
            "ghp_",
            "github_pat_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "glpat-",
        ]
        .iter()
        .any(|p| url.contains(p))
}

fn valid_remote(remote: &Remote) -> bool {
    validate_remote_name(&remote.name).is_ok()
        && !remote.name.eq_ignore_ascii_case("backup")
        && portable_url(&remote.url)
        && remote.push_url.as_deref().is_none_or(portable_url)
}

pub(super) fn valid_settings(entry: &Entry) -> bool {
    let mut names = HashSet::new();
    entry.remotes.len() <= 128
        && entry
            .remotes
            .iter()
            .all(|r| valid_remote(r) && names.insert(r.name.to_lowercase()))
        && entry.tracking.as_ref().is_none_or(|t| {
            let exists = |n: &str| entry.remotes.iter().any(|r| r.name == n);
            entry.branch.is_some() && valid_branch(&t.branch) && exists(&t.remote)
        })
        && entry
            .push_remote
            .as_deref()
            .is_none_or(|name| entry.remotes.iter().any(|r| r.name == name))
}

type Settings = (Vec<Remote>, Option<Tracking>, Option<String>);

pub(super) fn export(dir: &Path, branch: Option<&str>) -> Result<(Settings, usize), String> {
    let out = git(
        &[
            "config",
            "--local",
            "--no-includes",
            "--null",
            "--get-regexp",
            r"^(remote\..*\.(url|pushurl)|remote\.pushdefault|branch\..*\.(remote|merge|pushremote))$",
        ],
        Some(dir),
    )?;
    if !matches!(out.status.code(), Some(0 | 1)) {
        return Err("无法读取原开发仓的远端配置".into());
    }
    let text =
        std::str::from_utf8(&out.stdout).map_err(|_| "原开发仓的远端配置不是有效的 UTF-8")?;
    let mut urls: BTreeMap<&str, (Vec<&str>, Vec<&str>)> = BTreeMap::new();
    let mut config = BTreeMap::new();
    for record in text.split('\0') {
        let Some((key, value)) = record.split_once('\n') else {
            continue;
        };
        if let Some((name, kind)) = key.strip_prefix("remote.").and_then(|s| s.rsplit_once('.')) {
            let pair = urls.entry(name).or_default();
            if kind == "url" {
                pair.0.push(value);
            } else {
                pair.1.push(value);
            }
        } else {
            config.insert(key, value);
        }
    }
    let mut remotes = Vec::new();
    let mut skipped = 0;
    for (name, (urls, push)) in urls {
        if name.eq_ignore_ascii_case("backup") {
            continue;
        }
        let [url] = urls.as_slice() else {
            skipped += 1;
            continue;
        };
        let remote = Remote {
            name: name.to_owned(),
            url: (*url).to_owned(),
            push_url: push.first().map(|s| s.to_string()),
        };
        if push.len() > 1 || !valid_remote(&remote) {
            skipped += 1;
            continue;
        }
        remotes.push(remote);
    }
    let tracking = branch.and_then(|branch| {
        let read = |key: &str| {
            config
                .get(format!("branch.{branch}.{key}").as_str())
                .copied()
        };
        let remote = read("remote")?;
        let upstream = read("merge")?.strip_prefix("refs/heads/")?;
        if !valid_branch(upstream) || !remotes.iter().any(|r| r.name == remote) {
            return None;
        }
        Some(Tracking {
            remote: remote.into(),
            branch: upstream.into(),
        })
    });
    // A fork or private publishing remote can be configured without a tracking branch.
    let push_remote = branch
        .and_then(|b| {
            config
                .get(format!("branch.{b}.pushremote").as_str())
                .copied()
        })
        .or_else(|| config.get("remote.pushdefault").copied())
        .filter(|name| remotes.iter().any(|r| r.name == *name))
        .map(str::to_owned);
    Ok(((remotes, tracking, push_remote), skipped))
}
