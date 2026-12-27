import { createHash } from "node:crypto";
import { execSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("..", import.meta.url)));
const read = (path) =>
  readFileSync(path, "utf8")
    .replace(/\r\n?/g, "\n")
    .replace(/[ \t]+$/gm, "")
    .trim();
const json = (command) =>
  JSON.parse(execSync(command, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }));
const cargo = json("cargo metadata --format-version 1 --locked --manifest-path src-tauri/Cargo.toml");
const npm = json("pnpm licenses list --prod --json");

// These crates publish a workspace-level license outside their crate archive.
const upstream = {
  "alloc-stdlib": "alloc-stdlib",
  dlopen2: "dlopen2",
  dlopen2_derive: "dlopen2",
  "rsqlite-vfs": "rsqlite-vfs",
  "webview2-com": "webview2-com",
  "webview2-com-sys": "webview2-com",
  "webview2-com-macros": "webview2-com",
};
const embedded = {
  "aws-lc-sys": ["aws-lc/LICENSE", "aws-lc/third_party/fiat/LICENSE"],
  ring: ["third_party/fiat/LICENSE", "src/polyfill/once_cell/LICENSE-MIT"],
  "regex-syntax": ["src/unicode_tables/LICENSE-UNICODE"],
  rfd: ["src/backend/xdg_desktop_portal/window_identifier/LICENSE"],
  "tracing-core": ["src/spin/LICENSE"],
};
const packages = [];
for (const p of cargo.packages.filter((pkg) => pkg.source)) {
  packages.push({
    name: p.name,
    version: p.version,
    license: p.license,
    dir: dirname(p.manifest_path),
    kind: "cargo",
  });
}
for (const pkg of Object.values(npm).flat()) {
  for (const dir of pkg.paths) {
    const { name, version, license } = JSON.parse(read(join(dir, "package.json")));
    packages.push({ name, version, license, dir, kind: "npm" });
  }
}

const texts = new Map();
const records = new Map();
const apache = read("LICENSE-APACHE");
const mit = read("LICENSE-MIT").replace(/^Copyright .*\n\n/m, "");
const mpl = read("licenses/MPL-2.0.txt");
function reference(text) {
  const key = text.replace(/\s+/g, " ");
  if (!key || text.includes("\0") || text.includes("\uFFFD")) throw new Error("Invalid license text");
  const id = createHash("sha256").update(key).digest("hex").slice(0, 16);
  if (!texts.has(id)) texts.set(id, text);
  return id;
}

for (const { kind, name, version, license, dir } of packages.sort((a, b) => {
  const key = (p) => `${p.kind}/${p.name}@${p.version}`;
  return key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0;
})) {
  const id = `${kind}  ${name} ${version}`;
  if (!license) throw new Error(`Missing license for ${id}`);
  if (records.has(id)) continue;
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[sc]e|copyright|notices?|unlicense|copying)/i.test(f.name))
    .map((f) => f.name)
    .sort();
  // Prefer the supplied MIT text for simple alternatives. Retain additional notices and AND terms.
  const useMit =
    /^(MIT|Apache-2\.0)( OR |\/)(MIT|Apache-2\.0)$/.test(license) &&
    files.some((f) => /^license[-_.]mit(\.md)?$/i.test(f));
  const selected = files.filter((file) => !useMit || !/^license[-_.]apache/i.test(file));
  const docs = [...selected, ...(embedded[name] ?? [])].map((filename) => read(join(dir, filename)));
  if (upstream[name]) docs.push(read(`licenses/upstream/${upstream[name]}.txt`));
  if (name === "block2" || name === "dispatch2" || /^objc2(-|$)/.test(name)) {
    docs.push(read("licenses/upstream/objc2.txt"), mit);
  }
  if (license === "MPL-2.0") docs.push(mpl);
  // A standalone SPDX manifest carries attribution, but no complete grant.
  if (!docs.length || (selected.length === 1 && selected[0] === "LICENSE.spdx")) {
    if (!license.split(/\s*(?:OR|\/)\s*/).includes("Apache-2.0")) {
      throw new Error(`Check upstream license for ${id}`);
    }
    docs.push(apache);
  }
  const refs = [...new Set(docs.map(reference))];
  records.set(id, { kind, name, version, license, refs });
}

// Keep stable keys so adding a transitive package does not renumber the other entries.
for (const [output, data] of [
  ["licenses/dependencies.json", [...records.values()]],
  ["licenses/texts.json", Object.fromEntries(texts)],
]) {
  const result = JSON.stringify(data, null, 2) + "\n";
  if (process.argv.includes("--check")) {
    if (!existsSync(output) || read(output) !== result.trim()) {
      throw new Error("Notices changed. Run pnpm notices and review the diff.");
    }
  } else {
    writeFileSync(output, result);
  }
}
console.log(`${records.size} packages, ${texts.size} distinct notices.`);
