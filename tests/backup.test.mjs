import assert from "node:assert/strict";
import test from "node:test";
import { prepareBackup } from "../src/backup.ts";

const selection = (overrides) => ({
  source: { id: 3, name: "外置盘", path: "/Volumes/备份 disk" },
  selected: [{ id: 7 }, { id: 5001 }],
  remoteName: " backup-files ",
  targetKind: "worktree",
  pushEnabled: true,
  pushAll: false,
  pushTags: true,
  updateExisting: true,
  convertNonBare: false,
  adoptExisting: false,
  ...overrides,
});

test("worktree requests never carry over bare conversion and capture the confirmed selection", () => {
  const chosen = selection({ convertNonBare: true });
  const { request, confirmation } = prepareBackup(chosen);
  chosen.selected.pop();
  assert.deepEqual(request, {
    sourceId: 3, repoIds: [7, 5001], remoteName: "backup-files",
    targetKind: "worktree", pushMode: "current", pushTags: true,
    updateExisting: true, convertNonBare: false, adoptExisting: false,
  });
  assert.match(confirmation, /2 个仓库/);
  assert.match(confirmation, /backup-files .*当前分支和标签/);
  assert.match(confirmation, /带工作区 \(非 bare\)/);
  assert.match(confirmation, /目标仓库本地设置 receive\.denyCurrentBranch=updateInstead/);
  assert.match(confirmation, /空目标首次接收/);
  assert.match(confirmation, /中文路径/);
  assert.doesNotMatch(confirmation, /转换为 bare/);
});

test("setup without pushing disables tags even if a hidden control was checked", () => {
  const { request, confirmation } = prepareBackup(selection({ pushEnabled: false, adoptExisting: true }));
  assert.equal(request.pushMode, "none");
  assert.equal(request.pushTags, false);
  assert.equal(request.adoptExisting, true);
  assert.match(confirmation, /仅配置远端/);
  assert.match(confirmation, /接收设置和来源标记/);
  assert.match(confirmation, /receive\.denyCurrentBranch=updateInstead/);
  assert.doesNotMatch(confirmation, /空目标首次接收/);
  assert.doesNotMatch(confirmation, /标签/);
});

test("bare conversion and adoption are separate opt-ins with visible confirmation", () => {
  const bare = { targetKind: "bare", pushAll: true, pushTags: false };
  const normal = prepareBackup(selection(bare));
  assert.equal(normal.request.pushMode, "all");
  assert.equal(normal.request.convertNonBare, false);
  assert.equal(normal.request.adoptExisting, false);
  assert.match(normal.confirmation, /全部本地分支/);
  assert.doesNotMatch(normal.confirmation, /标签|转换为 bare|来源标记|updateInstead/);
  const convert = prepareBackup(selection({ ...bare, convertNonBare: true }));
  assert.equal(convert.request.convertNonBare, true);
  assert.equal(convert.request.adoptExisting, false);
  assert.match(convert.confirmation, /原工作区将改名保留/);
  const adopt = prepareBackup(selection({ ...bare, adoptExisting: true }));
  assert.equal(adopt.request.convertNonBare, false);
  assert.equal(adopt.request.adoptExisting, true);
  assert.match(adopt.confirmation, /无标记的 bare 仓库写入来源标记/);
});
