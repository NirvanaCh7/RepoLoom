import type { ActivityData, WatchSpec, WatchSummary } from "./activity";
export type Tab =
  | "pins"
  | "saved"
  | "links"
  | "repos"
  | "forks"
  | "stars"
  | "billing"
  | "feed"
  | "related";
export type Sort = "default" | "name" | "updated" | "stars";
export interface Account {
  id: number;
  login: string;
  source: string;
  checkedAt: number;
}
export interface Rate {
  limit: number | null;
  remaining: number | null;
  resetAt: number | null;
  retryAt: number | null;
  observedAt: number | null;
}

export function restBalance(rate: Rate, now: number) {
  if (rate.retryAt != null && rate.retryAt > now) return "限流中";
  if (rate.resetAt != null && rate.resetAt <= now) return "上次配额已过期";
  if (rate.remaining == null) return null;
  return rate.limit == null ? "剩余 " + rate.remaining : rate.remaining + " / " + rate.limit;
}
export interface Pin {
  name: string;
  note: string;
  tags: string;
  savedAt: number;
}
export interface Link {
  id: number;
  name: string;
  path: string;
  clonedAt: number | null;
  localBranch: string | null;
  localHead: string | null;
  sourceId: number | null;
  branch: string | null;
  license: string | null;
  refCount: number | null;
}
export interface RemoteRepo {
  id: number;
  name: string;
  ownerId: number;
  private: boolean;
  fork: boolean;
  archived: boolean;
  description: string | null;
  language: string | null;
  license: string | null;
  stars: number | null;
  branch: string;
  updated: string | null;
  parent: string | null;
  parentBranch: string | null;
}
export interface Archive {
  name: string;
  sourceId: number;
  path: string;
  branch: string;
  sha: string;
  bytes: number;
  savedAt: number;
  checkedAt: number;
  latest: string;
  latestBranch: string;
  authenticated: boolean;
  exists: boolean;
}
export interface PrivateCopy {
  source: string;
  sourceId: number;
  sourcePath: string;
  sourceSavedAt: number;
  target: string;
  targetId: number;
  license: string | null;
  createdAt: number;
  syncedAt: number | null;
  lastError: string | null;
  lfs: boolean;
  branch: string;
}
export interface ArchivePreview {
  base: string;
  head: string;
  branch: string;
  status: string;
  ahead?: number;
  behind?: number;
  files: { path: string; kind: string; additions: number; deletions: number }[];
}
export interface ZipMember {
  size: number;
  mode: string;
  digest: string;
  link: boolean;
  binary: boolean;
}
export interface ArchiveReview {
  ticket: number;
  base: string;
  head: string;
  bytes: number;
  target: string;
  changes: {
    path: string;
    kind: "added" | "removed" | "modified";
    before: ZipMember | null;
    after: ZipMember | null;
  }[];
}
export interface Patch {
  warning?: string;
  patch?: string;
}
export interface UsageLine {
  product: "Actions" | "Git LFS";
  sku: string;
  unit: string;
  quantity: number | null;
  gross: number | null;
  discount: number | null;
  net: number | null;
}
export interface UsageDetail extends UsageLine {
  repository: string;
  day: string;
}
export interface UsageReport {
  source: string;
  scope: string;
  period: string;
  savedAt: number;
  rows: UsageLine[];
  details: UsageDetail[];
}
export interface ActionsJob {
  name: string;
  labels: string[];
  seconds: number | null;
  status: string;
  attempt: number | null;
}
export interface ActionsRun {
  id: number;
  name: string;
  number: number;
  created: string;
  branch: string | null;
  event: string;
  attempt: number;
  status: string;
  jobs: ActionsJob[];
  warning: string | null;
}
export interface RunsReport {
  page: number;
  period: string;
  name: string;
  total: number;
  public: boolean;
  cacheBytes: number | null;
  artifactsBytes: number | null;
  runs: ActionsRun[];
  savedAt: number;
}
export interface LocalLfs {
  checked: number;
  unreadable: number;
  bytes: number;
  objects: number;
  stores: { path: string; bytes: number; objects: number }[];
}
export interface Snapshot {
  account: Account | null;
  activity: ActivityData;
  searchRate: Rate;
  rate: Rate;
  guestRate: Rate;
  pins: Pin[];
  links: Link[];
  archives: Archive[];
  copies: PrivateCopy[];
  reposSynced: number | null;
  repos: RemoteRepo[];
  starsSynced: number | null;
  stars: RemoteRepo[];
  usage: UsageReport | null;
  imported: UsageReport | null;
  billingCredential: boolean;
}
export interface Lookup {
  repo: RemoteRepo;
  starred: boolean | null;
}
export interface Comparison {
  repo: RemoteRepo;
  ahead: number | null;
  behind: number | null;
}
export interface PublishOptions {
  path: string;
  source: string;
  savedAt: number;
  target: string;
  lfs: boolean;
}

export type Request =
  | { action: "watchStatus" | "watchTick" }
  | { action: "follow"; spec: WatchSpec; guest: boolean }
  | { action: "configureWatch"; id: number; spec: WatchSpec }
  | { action: "refreshWatch"; id: number | null }
  | { action: "unfollow" | "openActivity"; id: number }
  | { action: "markActivity"; items: [number, number][]; unread: boolean }
  | { action: "snapshot" | "connect" | "disconnect" | "localLfs" }
  | { action: "pin"; name: string; note: string; tags: string }
  | { action: "unpin" | "inspect"; name: string }
  | { action: "refresh"; kind: "repos" | "stars" }
  | { action: "star"; name: string; id: number | null; include: boolean }
  | { action: "compare"; name: string; id: number }
  | { action: "syncFork"; name: string; id: number; branch: string }
  | { action: "clone"; name: string; dir: string; lfs: boolean }
  | { action: "archive"; name: string; dir: string }
  | { action: "checkArchive"; path: string }
  | { action: "stageArchive"; path: string; sha: string }
  | { action: "archivePatch"; ticket: number; index: number }
  | { action: "finishArchive"; ticket: number; accept: boolean }
  | { action: "revealArchive" | "forgetArchive"; path: string }
  | { action: "publish"; options: PublishOptions }
  | { action: "syncCopy"; id: number; lfs: boolean; disable: boolean }
  | { action: "forgetCopy"; id: number }
  | { action: "usage"; org: string; year: number; month: number }
  | { action: "runs"; name: string; year: number; month: number; page: number }
  | { action: "openRun"; name: string; id: number }
  | { action: "importUsage"; text: string }
  | { action: "open"; name?: string; org?: string };

interface Responses {
  snapshot: Snapshot;
  watchStatus: WatchSummary;
  watchTick: WatchSummary;
  follow: number;
  openActivity: null;
  markActivity: null;
  connect: Account;
  localLfs: LocalLfs;
  inspect: Lookup;
  compare: Comparison;
  checkArchive: ArchivePreview;
  stageArchive: ArchiveReview;
  archivePatch: Patch;
  usage: UsageReport;
  importUsage: UsageReport;
  runs: RunsReport;
  openRun: null;
  unpin: null;
  disconnect: null;
  forgetArchive: null;
  revealArchive: null;
  forgetCopy: null;
  open: null;
}
export type Result<R extends Request> = R["action"] extends keyof Responses
  ? Responses[R["action"]]
  : string;

export function githubSlug(input: string): string | null {
  const raw = input
    .trim()
    .replace(
      /^(?:https:\/\/github\.com\/|git@github\.com:|ssh:\/\/git@github\.com\/|github\.com\/)/i,
      "",
    )
    .replace(/\/+$/, "")
    .replace(/\.git$/, "");
  const parts = raw.split("/");
  if (parts.length !== 2) return null;
  const [owner, name] = parts;
  if (
    !/^[a-z0-9_][a-z0-9_-]{0,99}$/i.test(owner) ||
    !/^[a-z0-9_.][a-z0-9_.-]{0,99}$/i.test(name) ||
    name.endsWith(".") ||
    /\.git$/i.test(name)
  )
    return null;
  return raw;
}

export interface Entry {
  name: string;
  repo?: RemoteRepo;
  pin?: Pin;
  starred: boolean;
  owned: boolean;
  links: Link[];
  archives: Archive[];
  copies: PrivateCopy[];
}
export function emptyEntry(name: string): Entry {
  return { name, starred: false, owned: false, links: [], archives: [], copies: [] };
}

export function catalog(data: Snapshot) {
  const byName = new Map<string, Entry>();
  const entry = (name: string) => {
    const key = name.toLowerCase();
    let row = byName.get(key);
    if (!row) {
      row = emptyEntry(name);
      byName.set(key, row);
    }
    return row;
  };
  const pins = data.pins.map((pin) => {
    const row = entry(pin.name);
    row.pin = pin;
    return row;
  });
  const stars = data.stars.map((repo) => {
    const row = entry(repo.name);
    row.starred = true;
    row.repo = repo;
    return row;
  });
  const repos = data.repos.map((repo) => {
    const row = entry(repo.name);
    row.owned = true;
    row.repo = repo;
    return row;
  });
  for (const link of data.links) entry(link.name).links.push(link);
  for (const archive of data.archives) entry(archive.name).archives.push(archive);
  for (const copy of data.copies) entry(copy.source).copies.push(copy);
  const all = [...byName.values()];
  const lastSaved = (r: Entry) =>
    Math.max(
      r.links[0]?.clonedAt ?? 0,
      ...r.archives.map((a) => a.savedAt),
      ...r.copies.map((c) => c.syncedAt ?? c.createdAt),
    );
  const saved = all
    .filter((r) => r.links.some((l) => l.clonedAt != null) || r.archives.length || r.copies.length)
    .sort((a, b) => lastSaved(b) - lastSaved(a));
  const links = all.filter((r) => r.links.length).sort((a, b) => a.name.localeCompare(b.name));
  return { byName, pins, stars, repos, links, saved, forks: repos.filter((r) => r.repo?.fork) };
}
export function filterEntries(entries: Entry[], search: string, sort: Sort) {
  const words = (githubSlug(search) ?? search).trim().toLowerCase().split(/\s+/).filter(Boolean);
  const rows = entries.filter((r) => {
    if (!words.length) return true;
    const content = [
      r.name,
      r.pin?.tags,
      r.pin?.note,
      r.repo?.language,
      r.repo?.description,
      r.repo?.license,
      ...r.links.map((l) => l.path),
      ...r.copies.map((c) => c.target),
      ...r.archives.map((a) => a.path),
    ]
      .join(" ")
      .toLowerCase();
    return words.every((word) => content.includes(word));
  });
  if (sort === "name") rows.sort((a, b) => a.name.localeCompare(b.name));
  if (sort === "stars") rows.sort((a, b) => (b.repo?.stars ?? -1) - (a.repo?.stars ?? -1));
  if (sort === "updated")
    rows.sort((a, b) => (b.repo?.updated ?? "").localeCompare(a.repo?.updated ?? ""));
  return rows;
}

function sumField(rows: UsageLine[], field: "quantity" | "gross" | "discount" | "net"): number | null {
  if (!rows.length || rows.some((row) => row[field] == null)) return null;
  const total = rows.reduce((n, row) => n + (row[field] ?? 0), 0);
  return Number.isFinite(total) ? total : null;
}
export function netTotal(lines: UsageLine[], product: UsageLine["product"]): number | null {
  return sumField(
    lines.filter((line) => line.product === product),
    "net",
  );
}
export function usd(value: number | null) {
  if (value == null || !Number.isFinite(value)) return "未知";
  if (value === 0) return "$0.00";
  if (Math.abs(value) < 0.000001) return value > 0 ? "< $0.000001" : "> −$0.000001";
  return value.toLocaleString("en-US", {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: 6,
  });
}
export function runnerDurations(runs: ActionsRun[]) {
  const groups = new Map<string, { label: string; seconds: number; count: number }>();
  let unknown = 0;
  for (const job of runs.flatMap((r) => r.jobs)) {
    if (job.status === "skipped") continue;
    if (job.seconds == null) {
      unknown++;
      continue;
    }
    const label = job.labels.join(" + ") || "标签未知";
    const value = groups.get(label) ?? { label, seconds: 0, count: 0 };
    value.seconds += job.seconds;
    value.count++;
    groups.set(label, value);
  }
  const rows = Array.from(groups.values()).sort((a, b) => b.seconds - a.seconds);
  return {
    rows,
    unknown,
    total: rows.reduce((n, r) => n + r.seconds, 0),
    jobs: rows.reduce((n, r) => n + r.count, 0),
  };
}
export function duration(seconds: number | null) {
  if (seconds == null) return "未知";
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  return (hours ? hours + " 时 " : "") + (minutes ? minutes + " 分 " : "") + (seconds % 60) + " 秒";
}
// Rank the amounts actually present on the report. An absent project or
// incomplete net column must not appear as a zero-cost project.
export function sameMeter(row: UsageLine, metric: UsageLine) {
  return row.product === metric.product && row.sku === metric.sku && row.unit === metric.unit;
}
export function repositoryCosts(details: UsageDetail[], metric?: UsageLine) {
  const groups = new Map<string, { repository: string; rows: UsageDetail[] }>();
  for (const line of details) {
    if (!line.repository || (metric && !sameMeter(line, metric))) continue;
    const key = line.repository.toLowerCase();
    const group = groups.get(key) ?? { repository: line.repository, rows: [] };
    group.rows.push(line);
    groups.set(key, group);
  }
  const order = metric ? "quantity" : "reported";
  return Array.from(groups.values(), ({ repository, rows }) => ({
    repository,
    actions: netTotal(rows, "Actions"),
    lfs: netTotal(rows, "Git LFS"),
    quantity: metric ? sumField(rows, "quantity") : null,
    gross: sumField(rows, "gross"),
    discount: sumField(rows, "discount"),
    reported: sumField(rows, "net"),
  })).sort(
    (a, b) =>
      (b[order] ?? -Infinity) - (a[order] ?? -Infinity) || a.repository.localeCompare(b.repository),
  );
}
