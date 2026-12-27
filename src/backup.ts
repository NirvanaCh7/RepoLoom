import type { BackupRepo, BackupSource, BackupTargetKind, SourceRepo } from "./types";

export const backupTargetLabels = {
  bare: "裸仓库 (bare)",
  worktree: "带工作区 (非 bare)",
} satisfies Record<BackupTargetKind, string>;

export const checkoutSetting = "receive.denyCurrentBranch=updateInstead";

export interface BackupRequest {
  sourceId: number;
  repoIds: number[];
  remoteName: string;
  targetKind: BackupTargetKind;
  pushMode: "all" | "current" | "none";
  pushTags: boolean;
  updateExisting: boolean;
  convertNonBare: boolean;
  adoptExisting: boolean;
}

interface BackupSelection {
  source: BackupSource;
  selected: BackupRepo[];
  remoteName: string;
  targetKind: BackupTargetKind;
  pushEnabled: boolean;
  pushAll: boolean;
  pushTags: boolean;
  updateExisting: boolean;
  convertNonBare: boolean;
  adoptExisting: boolean;
}

export function prepareBackup(selection: BackupSelection) {
  const { source, selected, targetKind, pushEnabled, pushAll, updateExisting, adoptExisting } =
    selection;
  const worktree = targetKind === "worktree";
  const request: BackupRequest = {
    sourceId: source.id,
    // Send exactly the IDs displayed at confirmation time, even when all were selected.
    repoIds: selected.map((repo) => repo.id),
    remoteName: selection.remoteName.trim(),
    targetKind,
    pushMode: !pushEnabled ? "none" : pushAll ? "all" : "current",
    pushTags: pushEnabled && selection.pushTags,
    updateExisting,
    convertNonBare: !worktree && selection.convertNonBare,
    adoptExisting,
  };
  const kind = backupTargetLabels[targetKind];
  const action = pushEnabled
    ? `推送${pushAll ? "全部本地分支" : "当前分支"}${request.pushTags ? "和标签" : ""}`
    : "仅配置远端，不传输提交";
  const details = [
    `将 ${selected.length} 个仓库备份为${kind}？`,
    `${source.name} · ${source.path}`,
    `远端 ${request.remoteName} · ${action}`,
    "",
  ];
  if (worktree) {
    details.push(`在目标仓库本地设置 ${checkoutSetting}，允许推送到已检出的分支并同步文件。`);
    if (adoptExisting) details.push("允许写入已有非裸仓库的接收设置和来源标记。");
    if (pushEnabled) details.push("空目标首次接收时会对齐默认分支，已有提交的目标保留检出分支。");
    details.push("中文路径如需兼容处理，会在源仓库为该远端配置本地接收命令。");
  } else {
    if (request.convertNonBare) details.push("允许把非裸仓库转换为 bare，原工作区将改名保留。");
    if (adoptExisting) details.push("允许给无标记的 bare 仓库写入来源标记。");
  }
  if (pushEnabled) details.push("只备份已提交的内容。遇到分叉会停止推送该仓库。");
  return { request, confirmation: details.join("\n") };
}

export const relationshipLabels = {
  linked: "已关联",
  available: "可关联",
  review: "待核对",
  backupOnly: "仅备份",
} as const;

export type Relationship = keyof typeof relationshipLabels;

export function relationship(row: SourceRepo): Relationship {
  const { relations } = row;
  if (relations.some((r) => r.remote && r.verified && r.bound)) return "linked";
  if (relations.length === 0) return "backupOnly";
  if (relations.length === 1 && relations[0].verified && !relations[0].remote) return "available";
  return "review";
}

export function currentSnapshot(row: SourceRepo) {
  const entry = row.saved;
  return entry &&
    entry.path === row.relativePath &&
    entry.head === row.head &&
    entry.bare === row.bare &&
    entry.branch === row.branch
    ? entry
    : null;
}

// Never infer a publishing destination from names like origin or upstream.
export function restoreTracking(row: SourceRepo, selected: string[], pull?: string, push?: string) {
  const entry = currentSnapshot(row) ?? (row.previousSnapshot ? row.saved : null);
  const available = (value?: string) =>
    entry?.branch && value && selected.includes(value) && entry.remotes.some((r) => r.name === value)
      ? value
      : null;
  const pullRemote = available(pull ?? entry?.tracking?.remote);
  const pushRemote = available(push ?? entry?.pushRemote);
  const branch = pullRemote
    ? entry?.tracking?.remote === pullRemote
      ? entry.tracking.branch
      : row.branch
    : null;
  return { pullRemote, pushRemote, branch };
}
