import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { containsHome, homePaths, msvcFlags } from "../scripts/build-paths.mjs";

const roots = ["C:\\Users\\Build Example", "C:\\Users\\BUILDE~1"];

test("map both MSVC path spellings and keep the caller's options", () => {
  assert.equal(
    msvcFlags("/nologo", roots),
    '/nologo /experimental:deterministic /pathmap:"C:\\Users\\Build Example=/home/builder" ' +
      '/pathmap:"C:\\Users\\BUILDE~1=/home/builder"',
  );
  assert.throws(() => msvcFlags(undefined, ['C:\\invalid"root']));
  assert.equal(homePaths()[0], homedir());
});

test("scan native path literals in either encoding at odd and even offsets", () => {
  for (const path of [roots[0], roots[1].toLowerCase(), "C:/Users/Build Example", "/Users/示例"]) {
    for (const encoding of ["utf8", "utf16le"]) {
      for (const offset of [1, 2]) {
        const data = Buffer.concat([Buffer.alloc(offset), Buffer.from(path + "\\source.c", encoding)]);
        assert.equal(containsHome(data, [...roots, "/Users/示例"]), true);
      }
    }
  }
  assert.equal(containsHome(Buffer.from(roots[0] + "\0"), roots), true);
  assert.equal(containsHome(Buffer.from("/home/builder/a.c"), roots), false);
  assert.equal(containsHome(Buffer.from(roots[0] + "2\\main.c"), roots), false);
});

test("packaging rejects a path-bearing binary without printing the path", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "repoloom-path-check-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, "fixture");
  const check = () =>
    spawnSync(process.execPath, ["scripts/build-paths.mjs", bin], { encoding: "utf8" });
  writeFileSync(bin, join(homedir(), "sensitive-example.c"), "utf16le");
  const blocked = check();
  assert.notEqual(blocked.status, 0);
  assert.match(blocked.stderr, /Do not distribute/);
  assert.ok(!blocked.stderr.includes(homedir()));
  assert.ok(!blocked.stderr.includes("sensitive-example.c"));
  writeFileSync(bin, "anonymous build");
  assert.equal(check().status, 0);
});
