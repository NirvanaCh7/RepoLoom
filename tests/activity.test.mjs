import { strict as assert } from "node:assert";
import { test } from "node:test";
import {
  archiveForCommit,
  parseWatchInput,
  watchDelay,
  managedRows,
  visibleEvents,
  unreadCount,
  matchWatch,
} from "../src/activity.ts";

test("commit reminders compare only matching repository identities and existing ZIPs", () => {
  const item = { name: "owner/project", kind: "commit", reference: "head", sources: [[11, "commit"]] };
  const watch = { id: 11, name: item.name, targetId: 87, kind: "repo" };
  const saved = { name: "Owner/Project", sourceId: 87, sha: "before", savedAt: 20, exists: true };
  const older = { ...saved, sha: "older", savedAt: 10 };
  const same = { ...older, sha: "head" };
  assert.equal(archiveForCommit(item, watch, [older, saved]), saved);
  assert.equal(archiveForCommit(item, watch, [older, saved, same]), same);
  assert.equal(
    archiveForCommit(item, watch, [
      { ...same, exists: false },
      { ...same, sourceId: 635 },
      { ...same, name: "other/project" },
    ]),
    undefined,
  );
  assert.equal(archiveForCommit(item, { ...watch, id: 12 }, [saved]), undefined);
  assert.equal(archiveForCommit({ ...item, kind: "release" }, watch, [saved]), undefined);
});

test("parse GitHub watch targets without sending fragments, credentials, or arbitrary URLs", () => {
  const issue = { name: "Owner/Lib", number: 23, kind: "issue" };
  const pull = { ...issue, kind: "pull" };
  assert.deepEqual(parseWatchInput("git@github.com:Owner/Lib.git"), {
    kind: "repo",
    name: "Owner/Lib",
    number: 0,
  });
  assert.deepEqual(parseWatchInput("https://github.com/Owner/Lib/issues/23#issuecomment-999"), issue);
  assert.deepEqual(parseWatchInput("Owner/Lib#23"), issue);
  assert.deepEqual(parseWatchInput("Owner/Lib/pull/23/files"), pull);
  assert.deepEqual(parseWatchInput("https://github.com/Owner/Lib/pull/23#discussion_r123"), pull);
  assert.deepEqual(parseWatchInput("Owner/Lib", "pull", "23"), pull);
  for (const input of [
    "https://someone@github.com/u/repo/issues/1",
    "https://github.com.evil.test/u/repo/pull/2",
    "u/r/issues/0",
    "a/b/pull/1?key=x",
    "u/r/pull/10000000000",
    "u/r/issues/../login",
    "a/b/pull/23/files/x",
    "user/repo#-2",
  ]) {
    assert.equal(parseWatchInput(input), null, input);
  }
});
test("reviews, repository and direct tracking can share a row and retain local mute preferences", () => {
  const watches = [
    { id: 2, kind: "repo", name: "a/b", number: 0, muted: true },
    { id: 3, kind: "issue", name: "a/b", number: 1, muted: false },
    { id: 9, kind: "related", name: "", number: 0, muted: false },
  ];
  const row = {
    id: 13,
    sources: [
      [2, "issues"],
      [3, "single"],
      [9, "assigned"],
      [9, "mentioned"],
    ],
    unread: true,
  };
  const activity = {
    watches,
    items: [
      row,
      { id: 14, sources: [[2, "issues"]], unread: true },
      { id: 15, sources: [[9, "created"]], unread: false },
    ],
  };
  assert.deepEqual(
    visibleEvents(activity, false).map((i) => i.id),
    [13, 14],
  );
  assert.deepEqual(
    visibleEvents(activity, true).map((i) => i.id),
    [13, 15],
  );
  assert.equal(unreadCount(activity, true), 1);
  assert.equal(unreadCount(activity, false), 1);
  assert.equal(matchWatch(watches, { name: "A/B", number: 1 }).id, 3);
  assert.equal(matchWatch(watches, { name: "A/B", number: 0 }).id, 2);
});
test("manage repositories by remote visibility, fork, archive, local links and repo subscriptions", () => {
  const rows = [
    { name: "a/b", repo: { private: true }, links: [{}] },
    { name: "c/d", repo: { private: false, archived: true, fork: true }, links: [] },
  ];
  const watches = [
    { kind: "repo", name: "A/B" },
    { kind: "pull", name: "c/d", number: 4 },
  ];
  for (const scope of ["private", "linked", "watched"])
    assert.deepEqual(managedRows(rows, scope, watches), [rows[0]]);
  for (const scope of ["public", "unlinked", "archived", "fork"])
    assert.deepEqual(managedRows(rows, scope, watches), [rows[1]]);
  assert.equal(managedRows(rows, "all", watches), rows);
});
test("no background timer without scheduled targets, and due checks stay staggered after waking", () => {
  assert.equal(watchDelay(null, 1), null);
  assert.equal(watchDelay(0, 1000), 12000);
  assert.equal(watchDelay(70000, 10000), 60000);
  assert.equal(watchDelay(3000000000, 0), 86400000);
});
