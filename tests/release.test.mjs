import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { formatNotes, releaseNotes } from "../scripts/release-notes.mjs";

test("release notes include direct commits since the previous tag and keep installation guidance", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "repoloom notes "));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) =>
    execFileSync(
      "git",
      [
        "-c",
        "user.name=RepoLoom",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgSign=false",
        "-c",
        "tag.gpgSign=false",
        "-c",
        "core.hooksPath=disabled",
        ...args,
      ],
      { cwd, encoding: "utf8" },
    );
  git("init", "-q");
  const commit = (title) => git("commit", "--allow-empty", "-qm", title);
  commit("initial version");
  assert.match(releaseNotes(cwd), /initial version/);
  commit("feat: history before first release");
  assert.match(releaseNotes(cwd), /history before first release/);
  git("tag", "v0.1.0");
  commit("feat(github): 本机收藏");
  git("tag", "unrelated");
  commit("fix: Windows installer");
  commit("docs: squashed PR (#42)");
  git("tag", "-a", "v0.2.0", "-m", "version two");
  const text = releaseNotes(cwd);
  assert.match(text, /新功能[\s\S]*github · 本机收藏/);
  assert.match(text, /修复与性能[\s\S]*Windows installer/);
  assert.doesNotMatch(text, /initial version|history before|squashed PR/);
  assert.match(text, /下载与安装/);
  assert.match(text, /portable\.exe/);
});

test("subjects render as bounded literal text and PR-only histories have no empty groups", () => {
  const text = formatNotes([
    { hash: "1234abc", subject: "chore: `\n## Title\u202e " + "字".repeat(500) },
  ]);
  assert.doesNotMatch(text, /\n## Title|\u202e|字{151}/);
  assert.match(text, /…` \(`1234abc`\)/);
  assert.doesNotMatch(formatNotes([]), /近期提交/);
  assert.match(formatNotes([]), /\.app\.tar\.gz/);
});
