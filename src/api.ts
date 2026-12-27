import type { BackupRequest } from "./backup";
import type { Request as GitHubRequest, Result as GitHubResult } from "./github";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppInfo,
  BackupProgress,
  BackupRepo,
  BackupReport,
  BackupSource,
  BackupSourceReport,
  ManifestPreview,
  ManifestOptions,
  DoctorReport,
  GitServerStatus,
  IgnoredPath,
  Repo,
  RepoDetail,
  RepoPage,
  RepoQuery,
  Root,
  ScanProgress,
  ScanSummary,
  Stats,
} from "./types";

export const api = {
  github: <R extends GitHubRequest>(request: R, accountId: number | null = null) =>
    invoke<GitHubResult<R>>("github_request", { request, accountId }),
  cancelGithub: () => invoke<boolean>("github_cancel"),
  appInfo: () => invoke<AppInfo>("app_info"),
  doctor: () => invoke<DoctorReport>("doctor"),
  suggestRoots: () => invoke<string[]>("suggest_roots"),
  onboardingDone: () => invoke<boolean>("onboarding_done"),
  completeOnboarding: () => invoke<void>("complete_onboarding"),
  listRoots: () => invoke<Root[]>("list_roots"),
  resetData: () => invoke<void>("reset_data"),
  addRoots: (paths: string[]) => invoke<Root[]>("add_roots", { paths }),
  removeRoot: (id: number, purge: boolean) => invoke<void>("remove_root", { id, purge }),
  setRootEnabled: (id: number, enabled: boolean) =>
    invoke<void>("set_root_enabled", { id, enabled }),
  listRepos: (query: RepoQuery) => invoke<Repo[]>("list_repos", { query }),
  listRepoPage: (query: RepoQuery) => invoke<RepoPage>("list_repo_page", { query }),
  repoIcon: (path: string) => invoke<string | null>("repo_icon", { path }),
  stats: () => invoke<Stats>("stats"),
  toggleFavorite: (id: number) => invoke<boolean>("toggle_favorite", { id }),
  setNotes: (id: number, notes: string) => invoke<void>("set_notes", { id, notes }),
  removeRepo: (id: number, scope: "index" | "git" | "directory") =>
    invoke<void>("remove_repo", { id, scope }),
  listIgnored: () => invoke<IgnoredPath[]>("list_ignored"),
  unignorePath: (path: string) => invoke<void>("unignore_path", { path }),
  cancelScan: () => invoke<void>("cancel_scan"),
  refreshRepo: (id: number) => invoke<Repo>("refresh_repo", { id }),
  getRepoDetail: (id: number) => invoke<RepoDetail>("get_repo_detail", { id }),
  openRepo: (id: number, mode: "finder" | "editor" | "terminal") =>
    invoke<void>("open_repo", { id, mode }),
  scan: (rootIds?: number[], startup = false) => invoke<ScanSummary>("scan", { rootIds: rootIds ?? null, startup }),
  listBackupRepos: () => invoke<BackupRepo[]>("list_backup_repos"),
  listBackupSources: () => invoke<BackupSource[]>("list_backup_sources"),
  addBackupSource: (name: string, path: string) =>
    invoke<BackupSource>("add_backup_source", { name, path }),
  removeBackupSource: (id: number) => invoke<void>("remove_backup_source", { id }),
  backupSourceReport: (id: number) =>
    invoke<BackupSourceReport>("backup_source_report", { id }),
  backupReceiveSetting: (sourceId: number, repoPath: string) =>
    invoke<string | null>("backup_receive_setting", { sourceId, repoPath }),
  applyBackup: (options: BackupRequest) => invoke<BackupReport>("apply_backup", { ...options }),
  cancelBackup: () => invoke<boolean>("cancel_backup"),
  previewBackupManifest: (sourceId: number, options: ManifestOptions) =>
    invoke<ManifestPreview>("preview_backup_manifest", { sourceId, options }),
  saveBackupManifest: (sourceId: number, options: ManifestOptions, fingerprint: string) =>
    invoke<void>("save_backup_manifest", { sourceId, options, fingerprint }),
  linkBackup: (sourceId: number, request: {
    repoId: number; localPath: string; path: string; expectedHead: string | null; remoteName: string;
  }) => invoke<void>("link_backup", { sourceId, request }),
  cloneFromSource: (sourceId: number, request: {
    path: string; destParent: string; expectedHead: string | null; revision: string | null;
    remotes: string[]; pullRemote: string | null; pushRemote: string | null;
  }) => invoke<string>("clone_from_source", { sourceId, request }),
  convertBackup: (sourceId: number, request: {
    path: string; toBare: boolean; expectedHead: string | null; expectedBranch: string | null;
  }) => invoke<{ retained: string; bare: boolean }>("convert_backup", { sourceId, request }),
  startGitServer: (options: {
    sourceId: number;
    name: string;
    bind: string;
    port: number;
    allowWrite: boolean;
  }) => invoke<GitServerStatus>("start_git_server", options),
  stopGitServer: () => invoke<GitServerStatus>("stop_git_server"),
  gitServerStatus: () => invoke<GitServerStatus>("git_server_status"),
};

export function onScanProgress(handler: (payload: ScanProgress) => void) {
  return listen<ScanProgress>("scan:progress", (event) => handler(event.payload));
}

export function onBackupProgress(handler: (payload: BackupProgress) => void) {
  return listen<BackupProgress>("backup:progress", (event) => handler(event.payload));
}

export function onGithubProgress(handler: (payload: string) => void) {
  return listen<string>("github:progress", (event) => handler(event.payload));
}
