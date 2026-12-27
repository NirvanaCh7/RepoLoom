use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) fn login(value: &str) -> Result<&str, String> {
    if value.is_empty()
        || value.len() > 100
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || value.starts_with('-')
    {
        return Err("账号或组织名无效".into());
    }
    Ok(value)
}

pub(crate) fn repository_name(name: &str) -> Result<&str, String> {
    if name.is_empty()
        || name.len() > 100
        || name.ends_with('.')
        || name.starts_with('-')
        || name.to_ascii_lowercase().ends_with(".git")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("仓库名无效，请使用字母、数字、点、下划线或短横线".into());
    }
    Ok(name)
}

/// Only the two path components can enter a URL. In particular, never pass
/// the user's URL, Git transport options or embedded credentials to a process.
pub(crate) fn slug(input: &str) -> Result<String, String> {
    let raw = input.trim();
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
        "github.com/",
    ]
    .into_iter()
    .find_map(|prefix| {
        raw.get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .map(|_| &raw[prefix.len()..])
    })
    .unwrap_or(raw)
    .trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path
        .split_once('/')
        .ok_or("请输入 owner/repo 或 GitHub 仓库地址")?;
    login(owner)?;
    repository_name(name)?;
    Ok(path.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Account {
    pub id: i64,
    pub login: String,
    pub source: String,
    pub checked_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pin {
    pub name: String,
    pub note: String,
    pub tags: String,
    pub saved_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Link {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub cloned_at: Option<i64>,
    pub local_branch: Option<String>,
    pub local_head: Option<String>,
    pub source_id: Option<i64>,
    pub branch: Option<String>,
    pub license: Option<String>,
    pub ref_count: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Repository {
    pub id: i64,
    pub name: String,
    pub owner_id: i64,
    pub private: bool,
    pub fork: bool,
    pub archived: bool,
    pub description: Option<String>,
    pub language: Option<String>,
    pub license: Option<String>,
    pub stars: Option<i64>,
    pub branch: String,
    pub updated: Option<String>,
    pub parent: Option<String>,
    pub parent_branch: Option<String>,
}

impl Repository {
    pub fn parse(value: &Value) -> Result<Self, String> {
        let name = value["full_name"].as_str().ok_or("缺少 GitHub 仓库名称")?;
        if slug(name)? != name {
            return Err("GitHub 返回的仓库名无效".into());
        }
        let branch = value["default_branch"].as_str().ok_or("缺少默认分支")?;
        if branch.is_empty() || branch.chars().any(char::is_control) {
            return Err("GitHub 默认分支无效".into());
        }
        let parent = &value["parent"];
        Ok(Self {
            id: positive_id(value)?,
            name: name.to_owned(),
            owner_id: positive_id(&value["owner"])?,
            private: value["private"].as_bool().ok_or("无法确认仓库可见性")?,
            fork: value["fork"].as_bool().ok_or("缺少仓库类型")?,
            archived: value["archived"].as_bool().unwrap_or(false),
            description: value["description"]
                .as_str()
                .map(|s| s.chars().take(500).collect()),
            language: value["language"].as_str().map(str::to_owned),
            license: value["license"]["spdx_id"]
                .as_str()
                .filter(|s| *s != "NOASSERTION")
                .map(str::to_owned),
            stars: value["stargazers_count"].as_i64(),
            branch: branch.into(),
            updated: value["pushed_at"]
                .as_str()
                .or_else(|| value["updated_at"].as_str())
                .map(str::to_owned),
            parent: parent["full_name"].as_str().map(slug).transpose()?,
            parent_branch: parent["default_branch"].as_str().map(str::to_owned),
        })
    }
}

pub(crate) fn positive_id(value: &Value) -> Result<i64, String> {
    value["id"]
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or_else(|| "GitHub 返回的标识无效".into())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Collection {
    Repos,
    Stars,
}

impl Collection {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Repos => "repos",
            Self::Stars => "stars",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Page {
    pub etag: Option<String>,
    pub more: bool,
    pub repos: Vec<Repository>,
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub(crate) struct Shelf {
    pub synced: Option<i64>,
    pub pages: Vec<Page>,
}

impl Shelf {
    pub fn flatten(self) -> Vec<Repository> {
        let mut seen = std::collections::HashSet::new();
        self.pages
            .into_iter()
            .flat_map(|p| p.repos)
            .filter(|repo| seen.insert(repo.id))
            .collect()
    }
    // A Star write shifts page boundaries. Old ETags must never validate edited pages.
    pub fn update(&mut self, repo: Repository, include: bool) {
        for page in &mut self.pages {
            page.etag = None;
            page.repos
                .retain(|r| r.id != repo.id && !r.name.eq_ignore_ascii_case(&repo.name));
        }
        if include {
            if self.pages.is_empty() {
                self.pages.push(Page {
                    etag: None,
                    more: false,
                    repos: vec![],
                });
            }
            self.pages[0].repos.insert(0, repo);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SavedRef {
    pub name: String,
    pub oid: String,
}

#[derive(Debug)]
pub(crate) struct CloneSnapshot {
    pub path: String,
    pub source: String,
    pub source_id: i64,
    pub branch: String,
    pub license: Option<String>,
    pub refs: Vec<SavedRef>,
    pub saved_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrivateCopy {
    pub source: String,
    pub source_id: i64,
    pub source_path: String,
    pub source_saved_at: i64,
    pub target: String,
    pub target_id: i64,
    pub license: Option<String>,
    pub created_at: i64,
    pub synced_at: Option<i64>,
    pub last_error: Option<String>,
    pub lfs: bool,
    pub branch: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Archive {
    pub name: String,
    pub source_id: i64,
    pub path: String,
    pub branch: String,
    pub sha: String,
    pub bytes: u64,
    pub digest: Vec<u8>,
    pub saved_at: i64,
    pub checked_at: i64,
    pub latest: String,
    pub latest_branch: String,
    pub authenticated: bool,
}
