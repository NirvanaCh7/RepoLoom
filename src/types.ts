export interface AppInfo {
  home: string;
  version: string;
}

export type ToolStatus = "ok" | "warn" | "error" | "missing";

export interface ToolCheck {
  id: string;
  label: string;
  status: ToolStatus;
  required: boolean;
  version: string | null;
  path: string | null;
  detail: string | null;
}

export interface DoctorReport {
  checks: ToolCheck[];
  generatedAt: number;
  ready: boolean;
  gitPath: string | null;
  warnings: number;
  missing: number;
}

export interface Root {
  id: number;
  path: string;
  enabled: boolean;
  createdAt: number;
  lastScanAt: number | null;
  repoCount: number;
}

export interface Repo {
  id: number;
  path: string;
  name: string;
  kind: string;
  remoteUrl: string | null;
  remoteHost: string | null;
  remoteOwner: string | null;
  remoteName: string | null;
  branch: string | null;
  headSha: string | null;
  headSubject: string | null;
  headAuthor: string | null;
  lastCommitAt: number | null;
  dirtyFiles: number;
  ahead: number;
  behind: number;
  branchCount: number;
  tagCount: number;
  sizeBytes: number;
  gitBytes: number;
  codeBytes: number;
  untrackedBytes: number;
  ignoredBytes: number;
  status: string;
  favorite: boolean;
  notes: string | null;
  lastSeenAt: number;
  rootId: number | null;
  rootPath: string | null;
}

export interface IgnoredPath {
  path: string;
  reason: string | null;
  createdAt: number;
}

export type BackupRepo = Pick<Repo, "id" | "name" | "path" | "branch" | "sizeBytes">;

export interface BackupSource {
  id: number;
  name: string;
  path: string;
  createdAt: number;
  repoCount: number;
}

export interface BackupRelation {
  repoId: number;
  name: string;
  path: string;
  remote: string | null;
  verified: boolean;
  bound: boolean;
}

export interface SavedBackup {
  path: string;
  head: string | null;
  bare: boolean;
  branch: string | null;
  remotes: { name: string; url: string; pushUrl?: string }[];
  tracking?: { remote: string; branch: string };
  pushRemote?: string;
}

export interface ManifestOptions {
  includeRemotes: boolean;
  keepMissing: boolean;
}

export interface ManifestPreview {
  fingerprint: string;
  json: string;
  total: number;
  withRemotes: number;
  skippedRemotes: number;
  changes: string[];
  conflicts: string[];
}

export interface SourceRepo {
  previousSnapshot: boolean;
  indexed: boolean;
  relativePath: string;
  head: string | null;
  relations: BackupRelation[];
  saved: SavedBackup | null;
  name: string;
  path: string;
  bare: boolean;
  branch: string | null;
  matchedRepoId: number | null;
  matchedRepoName: string | null;
  matchedRepoPath: string | null;
}

export interface BackupSourceReport {
  manifest: {
    revision: string | null;
    generatedAt: number | null;
    total: number;
    missing: string[];
    error: string | null;
  };
  incomplete: number;
  source: BackupSource;
  repos: SourceRepo[];
  matched: number;
  unmatched: number;
  monitoredWithoutSource: number;
}

export interface BackupResult {
  repoId: number;
  repoName: string;
  target: string | null;
  remoteName: string;
  status: "ok" | "skipped" | "failed";
  action: string;
  message: string;
  pushed: boolean;
  upToDate: boolean;
  branchCount: number;
}

export type BackupTargetKind = "bare" | "worktree";

export interface BackupReport {
  sourceId: number;
  sourceName: string;
  remoteName: string;
  targetKind: BackupTargetKind;
  pushMode: string;
  results: BackupResult[];
  pendingRepoIds: number[];
  created: number;
  converted: number;
  pushed: number;
  upToDate: number;
  skipped: number;
  failed: number;
}

export interface BackupProgress {
  index: number;
  total: number;
  repoName: string;
  status: string;
  message: string;
}

export interface GitServerStatus {
  running: boolean;
  name: string;
  sourceId: number | null;
  sourceName: string | null;
  bind: string | null;
  port: number | null;
  allowWrite: boolean;
  pid: number | null;
  urls: string[];
}

export interface RepoQuery {
  search?: string;
  favoriteOnly?: boolean;
  dirtyOnly?: boolean;
  status?: string;
  rootId?: number | null;
  sort?: string;
  limit?: number;
  offset?: number;
}

export interface RepoPage {
  repos: Repo[];
  total: number;
  withRemote: number;
  offset: number;
}

export interface Remote {
  name: string;
  url: string;
  host: string | null;
}

export interface BranchInfo {
  name: string;
  sha: string;
  lastCommitAt: number | null;
  upstream: string | null;
  current: boolean;
}

export interface CommitInfo {
  sha: string;
  author: string;
  at: number;
  subject: string;
}

export interface RepoDetail {
  repo: Repo;
  remotes: Remote[];
  branches: BranchInfo[];
  commits: CommitInfo[];
  diskSize: number;
}

export interface Stats {
  total: number;
  active: number;
  missing: number;
  dirty: number;
  favorites: number;
  roots: number;
  withRemote: number;
  lastScanAt: number | null;
}

export interface ScanProgress {
  phase: "discover" | "probe" | "done" | string;
  root: string | null;
  current: number;
  total: number;
  repo: string | null;
}

export interface ScanSummary {
  added: number;
  updated: number;
  missing: number;
  found: number;
  durationMs: number;
  canceled: boolean;
  incompleteRoots: string[];
}

export type FilterKey = "all" | "favorite" | "dirty" | "missing";

export type ViewMode = "list" | "cards";
