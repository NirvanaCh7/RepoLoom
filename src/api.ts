import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppInfo,
  BackupProgress,
  BackupReport,
  BackupSource,
  BackupSourceReport,
  DoctorReport,
  GitServerStatus,
  IgnoredPath,
  Repo,
  RepoDetail,
  RepoQuery,
  Root,
  ScanProgress,
  ScanSummary,
  Stats,
} from "./types";

export const api = {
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
  scan: (rootIds?: number[]) => invoke<ScanSummary>("scan", { rootIds: rootIds ?? null }),
  listBackupSources: () => invoke<BackupSource[]>("list_backup_sources"),
  addBackupSource: (name: string, path: string) =>
    invoke<BackupSource>("add_backup_source", { name, path }),
  removeBackupSource: (id: number) => invoke<void>("remove_backup_source", { id }),
  backupSourceReport: (id: number) =>
    invoke<BackupSourceReport>("backup_source_report", { id }),
  applyBackup: (options: {
    sourceId: number;
    repoIds: number[] | null;
    remoteName: string;
    pushMode: "all" | "current" | "none";
    pushTags: boolean;
    updateExisting: boolean;
    convertNonBare: boolean;
    adoptExisting: boolean;
  }) =>
    invoke<BackupReport>("apply_backup", {
      sourceId: options.sourceId,
      repoIds: options.repoIds,
      remoteName: options.remoteName,
      pushMode: options.pushMode,
      pushTags: options.pushTags,
      updateExisting: options.updateExisting,
      convertNonBare: options.convertNonBare,
      adoptExisting: options.adoptExisting,
    }),
  cloneFromSource: (sourceId: number, repoPath: string, destParent: string) =>
    invoke<string>("clone_from_source", { sourceId, repoPath, destParent }),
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

export function onScanFinished(handler: (payload: ScanSummary) => void) {
  return listen<ScanSummary>("scan:finished", (event) => handler(event.payload));
}

export function onBackupProgress(handler: (payload: BackupProgress) => void) {
  return listen<BackupProgress>("backup:progress", (event) => handler(event.payload));
}
