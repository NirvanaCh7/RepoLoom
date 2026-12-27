import { githubSlug } from "./github.ts";
import type { Archive, Entry } from "./github.ts";

export type Topic = "release" | "issue" | "pull" | "commit";
export type WatchKind = "repo" | "issue" | "pull" | "related";
export type Role = "created" | "assigned" | "mentioned" | "commented" | "requested";
export interface Target {
  kind: WatchKind;
  name: string;
  number: number;
}
export interface WatchSpec extends Target {
  topics: Topic[];
  minutes: number;
  note: string;
  muted: boolean;
}
export interface Watch extends WatchSpec {
  id: number;
  account: number;
  targetId: number | null;
  branch: string | null;
  checkedAt: number | null;
  successAt: number | null;
  nextAt: number | null;
  error: string | null;
  truncated: boolean;
}
export interface ActivityItem {
  id: number;
  kind: Topic;
  name: string;
  number: number;
  title: string;
  author: string;
  state: string;
  updatedAt: number;
  comments: number | null;
  labels: string[];
  reference: string;
  head: string | null;
  sources: [number, string][];
  unread: boolean;
  changedAt: number;
  change: string;
}
export interface WatchSummary {
  total: number;
  unread: number;
  errors: number;
  nextAt: number | null;
}
export interface ActivityData {
  summary: WatchSummary;
  watches: Watch[];
  items: ActivityItem[];
  truncated: boolean;
}
export const kinds: Record<WatchKind, string> = {
  repo: "仓库",
  issue: "Issue",
  pull: "PR",
  related: "与我相关",
};
export const topics: Record<Topic, string> = {
  release: "Release",
  issue: "Issue",
  pull: "PR",
  commit: "默认分支",
};
export const roles: Record<Role, string> = {
  created: "我创建的",
  assigned: "指派给我",
  mentioned: "提及我",
  commented: "我评论过",
  requested: "待我审查",
};
export const intervals: Record<number, string> = {
  0: "仅手动",
  15: "每 15 分钟",
  30: "每 30 分钟",
  60: "每小时",
  180: "每 3 小时",
  360: "每 6 小时",
  1440: "每天",
};

export function parseWatchInput(value: string, kind: WatchKind = "repo", id = ""): Target | null {
  const raw = value.trim();
  // Accept links to a conversation or to a PR tab. The original URL is
  // never sent to GitHub. A comment fragment is ignored deliberately.
  const url =
    /^(?:https:\/\/github\.com\/|github\.com\/)?([^\/]+\/[^\/]+)\/(issues|pull)\/(\d+)(?:\/(?:files|checks|commits))?\/?(?:#[\w.-]*)?$/i.exec(
      raw,
    );
  const short = /^([^\/]+\/[^\/#]+)#(\d+)$/.exec(raw);
  const name = githubSlug(url?.[1] ?? short?.[1] ?? raw);
  if (!name || kind === "related") return null;
  if (url) kind = url[2].toLowerCase() === "pull" ? "pull" : "issue";
  if (short && kind === "repo") kind = "issue";
  if (kind === "repo") return { kind, name, number: 0 };
  const numberText = url?.[3] ?? short?.[2] ?? id.trim();
  const number = Number(numberText);
  if (!/^\d+$/.test(numberText) || number < 1 || number > 2147483647) return null;
  return { kind, name, number };
}
export function subject(w: Target) {
  return w.kind === "related" ? "与我相关" : w.name + (w.number ? " #" + w.number : "");
}
export function matchWatch(watches: Watch[], target: Target) {
  return watches.find(
    (w) => w.name.toLowerCase() === target.name.toLowerCase() && w.number === target.number,
  );
}
export function fromWatch(item: ActivityItem, id: number) {
  return item.sources.some(([source]) => source === id);
}

// A renamed/reused repository slug alone is not proof that the ZIP belongs
// to this commit. All matching here is local. An explicit check revalidates
// the file digest, repository ID and current default branch before review.
export function archiveForCommit(item: ActivityItem, watch: Watch | undefined, archives: Archive[]) {
  if (item.kind !== "commit" || watch?.kind !== "repo" || !watch.targetId || !fromWatch(item, watch.id))
    return;
  const candidates = archives.filter(
    (a) => a.exists && a.sourceId === watch.targetId && a.name.toLowerCase() === item.name.toLowerCase(),
  );
  return (
    candidates.find((a) => a.sha === item.reference) ??
    candidates.sort((a, b) => b.savedAt - a.savedAt)[0]
  );
}
export function visibleEvents(activity: ActivityData, related: boolean) {
  const ids = new Set(
    activity.watches.filter((w) => (w.kind === "related") === related).map((w) => w.id),
  );
  return activity.items.filter((item) => item.sources.some(([id]) => ids.has(id)));
}
export function unreadCount(activity: ActivityData, related: boolean) {
  const ids = new Set(
    activity.watches.filter((w) => !w.muted && (w.kind === "related") === related).map((w) => w.id),
  );
  return activity.items.filter((item) => item.unread && item.sources.some(([id]) => ids.has(id))).length;
}
export type Scope =
  | "all"
  | "public"
  | "private"
  | "fork"
  | "archived"
  | "linked"
  | "unlinked"
  | "watched";
export const scopes: Record<Scope, string> = {
  all: "全部仓库",
  public: "公开",
  private: "私有",
  fork: "原生 fork",
  archived: "已归档",
  linked: "已关联本地",
  unlinked: "尚未关联",
  watched: "已关注仓库",
};
export function managedRows(rows: Entry[], scope: Scope, watches: Watch[]) {
  if (scope === "all") return rows;
  const tracked = new Set(watches.filter((w) => w.kind === "repo").map((w) => w.name.toLowerCase()));
  return rows.filter((r) => {
    switch (scope) {
      case "public":
        return r.repo?.private === false;
      case "private":
        return r.repo?.private === true;
      case "fork":
        return r.repo?.fork;
      case "archived":
        return r.repo?.archived;
      case "linked":
        return !!r.links.length;
      case "unlinked":
        return !r.links.length;
      case "watched":
        return tracked.has(r.name.toLowerCase());
    }
  });
}
// Space due subscriptions out even after sleep/resume or a large import.
export function watchDelay(next: number | null, now: number) {
  return next == null ? null : Math.min(86400000, Math.max(12000, next - now));
}
