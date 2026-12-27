import assert from "node:assert/strict";
import { setImmediate } from "node:timers/promises";
import { test } from "node:test";
import { createIconLoader } from "../src/repoIcons.ts";

test("list, cards and detail share requests, including missing icons", async () => {
  let reads = 0;
  const load = createIconLoader(async () => {
    reads++;
    return null;
  });
  const first = load("repo", 1);
  assert.equal(first, load("repo", 1));
  assert.equal(await first, null);
  assert.equal(await load("repo", 1), null);
  assert.equal(reads, 1);
  await load("repo", 2);
  assert.equal(reads, 2);
});

test("a stale response cannot replace a newer icon, and transient errors retry", async () => {
  const old = Promise.withResolvers();
  let reads = 0;
  const load = createIconLoader(async () => {
    reads++;
    if (reads === 1) return old.promise;
    if (reads === 2) throw new Error("offline");
    return "new";
  });
  const stale = load("repo", 1);
  await setImmediate();
  assert.equal(await load("repo", 2), null);
  assert.equal(await load("repo", 2), "new");
  old.resolve("old");
  assert.equal(await stale, "old");
  assert.equal(await load("repo", 2), "new");
  assert.equal(reads, 3);
});

test("icon reads are bounded and the cache evicts old entries", async () => {
  let active = 0;
  let peak = 0;
  let reads = 0;
  const load = createIconLoader(async (path) => {
    reads++;
    peak = Math.max(peak, ++active);
    await setImmediate();
    active--;
    return path;
  });
  const paths = Array.from({ length: 30 }, (_, i) => String(i));
  assert.deepEqual(await Promise.all(paths.map((path) => load(path, 1))), paths);
  assert.equal(peak, 4);
  for (let i = 30; i < 129; i++) await load(String(i), 1);
  await load("128", 1);
  assert.equal(reads, 129);
  await load("0", 1);
  assert.equal(reads, 130);
});

test("large data URLs are evicted even if the entry count is small", async () => {
  let reads = 0;
  const load = createIconLoader(async () => {
    reads++;
    return "x".repeat(5 * 1024 * 1024);
  });
  await load("a", 1);
  await load("b", 1);
  await load("a", 1);
  assert.equal(reads, 3);
});
