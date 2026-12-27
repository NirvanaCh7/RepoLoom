import { strict as assert } from "node:assert";
import { test } from "node:test";
import {
  catalog,
  duration,
  filterEntries,
  githubSlug,
  netTotal,
  repositoryCosts,
  restBalance,
  runnerDurations,
  usd,
} from "../src/github.ts";

test("REST balance uses observed limits without treating unknown or expired data as a fresh quota", () => {
  const rate = { limit: 5000, remaining: 4982, resetAt: 300, retryAt: null, observedAt: 50 };
  assert.equal(restBalance(rate, 100), "4982 / 5000");
  assert.equal(restBalance({ ...rate, remaining: 0, limit: 60 }, 100), "0 / 60");
  assert.equal(restBalance({ ...rate, remaining: null }, 100), null);
  assert.equal(restBalance({ ...rate, limit: null }, 100), "剩余 4982");
  assert.equal(restBalance({ ...rate, retryAt: 200 }, 100), "限流中");
  assert.equal(restBalance(rate, 300), "上次配额已过期");
});

const snapshot = {
  pins: [{ name: "Demo/One", tags: "构建 工具", note: "本机备注", savedAt: 100 }],
  stars: [{ name: "demo/one", id: 2, stars: 31, language: "Rust" }],
  repos: [
    { name: "me/project", id: 3, stars: 1, fork: false, updated: "2026-02-02" },
    { name: "me/branch", id: 4, stars: 3, fork: true, updated: "2026-01-02" },
  ],
  links: [
    { id: 3, name: "Me/project", path: "/repo" },
    { id: 4, name: "Demo/One", path: "/original", clonedAt: 100 },
    { id: 5, name: "demo/ONE", path: "/clone" },
  ],
  archives: [{ name: "author/download", path: "/source.zip", savedAt: 155 }],
  copies: [{ source: "demo/ONE", target: "me/safe", createdAt: 175, syncedAt: 180 }],
};

test("normalize GitHub input for local lookup without forwarding credentials or arbitrary URLs", () => {
  for (const input of [
    "Demo/R",
    "github.com/Demo/R.git",
    "https://github.com/Demo/R/",
    "ssh://git@GITHUB.com/Demo/R.git",
    " git@github.com:Demo/R.git ",
  ])
    assert.equal(githubSlug(input), "Demo/R");
  for (const input of [
    "a",
    "https://name:secret@github.com/a/b",
    "github.com.evil.dev/a/b",
    "a/b/c",
    "file://a/b",
    "../x",
    "owner/.",
    "user/-C",
    "user/repo?token=xx",
    "a/b.git.git",
    "a/b#main",
    "a/%2f",
    "a/../b",
    "a/..",
    "a/b\\c",
    "https://github.com/a/b/issues/20",
  ])
    assert.equal(githubSlug(input), null);
});

test("join records by case insensitive owner/repo without conflating local pins, GitHub Star and fork", () => {
  const all = catalog(snapshot);
  assert.equal(all.links.length, 2);
  assert.equal(all.pins[0], all.stars[0]);
  assert.equal(all.pins[0].links.length, 2);
  assert.equal(all.forks.length, 1);
  assert.equal(all.forks[0].name, "me/branch");
  assert.deepEqual(
    all.saved.map((e) => e.name),
    ["Demo/One", "author/download"],
  );
  const after = catalog({ ...snapshot, stars: [] });
  assert.equal(after.pins[0].starred, false);
  assert.equal(after.pins[0].pin.note, "本机备注");
  assert.equal(after.repos[0].links[0].id, 3);
});

test("filter tags, notes, language, ZIP and private target locally, keeping snapshot order stable", () => {
  const all = catalog(snapshot);
  for (const query of ["构建 Rust", "git@github.com:demo/one.git", "备注", "me/safe", "/original"]) {
    assert.equal(filterEntries(all.saved, query, "default")[0].name, "Demo/One");
  }
  assert.equal(filterEntries(all.saved, "source.zip", "default")[0].name, "author/download");
  assert.equal(filterEntries(all.repos, "", "stars")[0].name, "me/branch");
  assert.equal(filterEntries(all.repos, "", "updated")[0].name, "me/project");
  assert.equal(all.repos[0].name, "me/project");
});

test("bill totals keep unknown, free and sub-cent charges distinct", () => {
  assert.equal(netTotal([], "Actions"), null);
  assert.equal(netTotal([{ product: "Git LFS", net: 0 }], "Actions"), null);
  const partlyKnown = [
    { product: "Actions", net: 0 },
    { product: "Actions", net: null },
  ];
  assert.equal(netTotal(partlyKnown, "Actions"), null);
  assert.equal(usd(null), "未知");
  assert.equal(usd(Number.NaN), "未知");
  assert.equal(usd(-0), "$0.00");
  assert.equal(usd(0.00013), "$0.00013");
  assert.equal(usd(0.00000001), "< $0.000001");
  assert.equal(
    usd(
      netTotal(
        [
          { product: "Git LFS", net: 0.1 },
          { product: "Git LFS", net: 0.2 },
        ],
        "Git LFS",
      ),
    ),
    "$0.30",
  );
});

test("runner totals count job attempts, skip skipped jobs and do not estimate a bill", () => {
  const job = (label, seconds, status = "success") => ({ labels: [label], seconds, status });
  const runs = [
    {
      jobs: [
        job("macos-latest", 294),
        job("macos-latest", 591),
        job("windows-latest", 161),
        job("windows-latest", 497),
        job("ubuntu-latest", 6),
        job("ubuntu-latest", 4),
      ],
    },
    {
      jobs: [
        job("windows-latest", 181),
        job("macos-latest", 305),
        job("pending", null, "queued"),
        job("ignore", 1000, "skipped"),
      ],
    },
  ];
  const result = runnerDurations(runs);
  assert.deepEqual(result.rows[0], { label: "macos-latest", seconds: 1190, count: 3 });
  assert.equal(result.unknown, 1);
  assert.equal(result.jobs, 8);
  assert.equal(duration(result.total), "33 分 59 秒");
  assert.equal(duration(null), "未知");
  assert.equal(Object.hasOwn(result, "price"), false);
});
test("rank only recorded repository costs, sum both products and preserve missing values", () => {
  const details = [
    { product: "Actions", repository: "A/Repo", net: 0.6 },
    { product: "Git LFS", repository: "a/repo", net: 0.5 },
    { product: "Actions", repository: "b/demo", net: 0.8 },
    { product: "Git LFS", repository: "", net: 10 },
    { product: "Actions", repository: "c/demo", net: null },
  ];
  const groups = repositoryCosts(details);
  assert.equal(groups.length, 3);
  assert.equal(groups[0].repository, "A/Repo");
  assert.equal(usd(groups[0].reported), "$1.10");
  assert.equal(groups[1].lfs, null);
  assert.equal(groups[2].reported, null);
});
test("compare repository use before discounts only within a single SKU and unit", () => {
  const item = {
    product: "Actions",
    sku: "Actions macOS",
    unit: "minutes",
    gross: 2,
    discount: 2,
    net: 0,
  };
  const rows = [
    { ...item, repository: "a/one", quantity: 3 },
    { ...item, repository: "b/two", quantity: 9 },
    { ...item, repository: "A/One", quantity: 8 },
    { ...item, repository: "b/two", unit: "seconds", quantity: 800 },
    { ...item, repository: "b/two", sku: "Actions Linux", quantity: 100 },
    { ...item, repository: "c/unknown", quantity: null },
    { ...item, repository: "", quantity: 300 },
  ];
  const groups = repositoryCosts(rows, item);
  assert.deepEqual(
    groups.map((g) => [g.repository, g.quantity]),
    [
      ["a/one", 11],
      ["b/two", 9],
      ["c/unknown", null],
    ],
  );
  assert.equal(groups[0].discount, 4);
  assert.equal(groups[0].reported, 0);
  assert.equal(repositoryCosts(rows)[0].quantity, null);
});
