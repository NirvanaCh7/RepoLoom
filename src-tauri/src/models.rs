use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub id: i64,
    pub path: String,
    pub enabled: bool,
    pub created_at: i64,
    pub last_scan_at: Option<i64>,
    pub repo_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredPath {
    pub path: String,
    pub reason: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub remote_url: Option<String>,
    pub remote_host: Option<String>,
    pub remote_owner: Option<String>,
    pub remote_name: Option<String>,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub head_subject: Option<String>,
    pub head_author: Option<String>,
    pub last_commit_at: Option<i64>,
    pub dirty_files: i64,
    pub ahead: i64,
    pub behind: i64,
    pub branch_count: i64,
    pub tag_count: i64,
    pub size_bytes: i64,
    pub git_bytes: i64,
    pub code_bytes: i64,
    pub untracked_bytes: i64,
    pub ignored_bytes: i64,
    pub status: String,
    pub favorite: bool,
    pub notes: Option<String>,
    pub last_seen_at: i64,
    pub root_id: Option<i64>,
    pub root_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoPage {
    pub repos: Vec<Repo>,
    pub total: i64,
    pub with_remote: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoQuery {
    pub search: Option<String>,
    pub favorite_only: bool,
    pub dirty_only: bool,
    pub status: Option<String>,
    pub root_id: Option<i64>,
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub name: String,
    pub url: String,
    pub host: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub sha: String,
    pub last_commit_at: Option<i64>,
    pub upstream: Option<String>,
    pub current: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    pub sha: String,
    pub author: String,
    pub at: i64,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoDetail {
    pub repo: Repo,
    pub remotes: Vec<Remote>,
    pub branches: Vec<BranchInfo>,
    pub commits: Vec<CommitInfo>,
    pub disk_size: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total: i64,
    pub active: i64,
    pub missing: i64,
    pub dirty: i64,
    pub favorites: i64,
    pub roots: i64,
    pub with_remote: i64,
    pub last_scan_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub phase: String,
    pub root: Option<String>,
    pub current: usize,
    pub total: usize,
    pub repo: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub added: i64,
    pub updated: i64,
    pub missing: i64,
    pub found: i64,
    pub duration_ms: u64,
    pub canceled: bool,
    pub incomplete_roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub home: String,
    pub version: String,
}

/// Minimal snapshot for selecting and processing a backup batch.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRepo {
    #[serde(skip)]
    pub head_sha: Option<String>,
    pub id: i64,
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSource {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub created_at: i64,
    pub repo_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRelation {
    pub repo_id: i64,
    pub name: String,
    pub path: String,
    pub remote: Option<String>,
    pub verified: bool,
    pub bound: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRepo {
    pub previous_snapshot: bool,
    pub indexed: bool,
    pub relative_path: String,
    pub head: Option<String>,
    pub relations: Vec<LocalRelation>,
    pub saved: Option<crate::backup::manifest::Entry>,
    pub name: String,
    pub path: String,
    pub bare: bool,
    pub branch: Option<String>,
    pub matched_repo_id: Option<i64>,
    pub matched_repo_name: Option<String>,
    pub matched_repo_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSourceReport {
    pub manifest: crate::backup::manifest::Status,
    pub incomplete: usize,
    pub source: BackupSource,
    pub repos: Vec<SourceRepo>,
    pub matched: i64,
    pub unmatched: i64,
    pub monitored_without_source: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupTargetKind {
    #[default]
    Bare,
    Worktree,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupResult {
    pub repo_id: i64,
    pub repo_name: String,
    pub target: Option<String>,
    pub remote_name: String,
    /// `ok` | `skipped` | `failed`
    pub status: String,
    /// `created` | `reused` | `converted` | `updated` | `conflict` | `error`
    pub action: String,
    pub message: String,
    pub pushed: bool,
    pub up_to_date: bool,
    pub branch_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReport {
    pub source_id: i64,
    pub source_name: String,
    pub remote_name: String,
    pub target_kind: BackupTargetKind,
    pub push_mode: String,
    pub results: Vec<BackupResult>,
    /// Untouched repositories after a cooperative stop. They can be selected again.
    pub pending_repo_ids: Vec<i64>,
    pub created: i64,
    pub converted: i64,
    pub pushed: i64,
    pub up_to_date: i64,
    pub skipped: i64,
    pub failed: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupProgress {
    pub index: usize,
    pub total: usize,
    pub repo_name: String,
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitServerStatus {
    pub running: bool,
    pub name: String,
    pub source_id: Option<i64>,
    pub source_name: Option<String>,
    pub bind: Option<String>,
    pub port: Option<u16>,
    pub allow_write: bool,
    pub pid: Option<u32>,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCheck {
    pub id: String,
    pub label: String,
    /// `ok` | `warn` | `error` | `missing`
    pub status: String,
    pub required: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub checks: Vec<ToolCheck>,
    pub generated_at: i64,
    pub ready: bool,
    pub git_path: Option<String>,
    pub warnings: i64,
    pub missing: i64,
}
