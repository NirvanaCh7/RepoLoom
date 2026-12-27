import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const installation = `## 下载与安装

- **macOS · Apple Silicon**　选择 \`.dmg\` 或 \`.app.tar.gz\`，将 RepoLoom.app 拖入「应用程序」。应用使用临时签名，未经 Developer ID 签名或 Apple 公证。
- **Windows · x64**　选择 NSIS 安装包或 \`-portable.exe\` 单文件版，均需 WebView2，未做发布者签名。

请核对下载来源和文件摘要。遇到安全警告时先停止安装，参阅 [安装说明](https://github.com/NirvanaCh7/RepoLoom#下载与安装)。`;

const groups = [
  ["新功能", /^(feat|feature)$/i],
  ["修复与性能", /^(fix|perf|revert)$/i],
  ["文档与维护", /^(docs|chore|build|ci|refactor|test|style)$/i],
  ["其他改动", /.*/],
];

export function formatNotes(commits) {
  const sections = groups.map(() => []);
  // GitHub lists merged PRs separately. Keep commit subjects inert in Markdown.
  for (const { hash, subject } of commits) {
    if (!/^[0-9a-f]{7,64}$/.test(hash) || /\(#\d+\)\s*$/.test(subject)) continue;
    const safe = subject
      .replace(/[\p{Cc}\p{Cf}]/gu, " ")
      .replaceAll("`", "'")
      .trim();
    if (!safe) continue;
    const match = safe.match(/^([a-z]+)(\([^)]*\))?!?:\s*(.+)$/i);
    const type = match?.[1] ?? "";
    const summary = match ? (match[2] ? match[2].slice(1, -1) + " · " : "") + match[3] : safe;
    const chars = Array.from(summary);
    const line = chars.length > 150 ? chars.slice(0, 149).join("") + "…" : summary;
    sections[groups.findIndex(([, pattern]) => pattern.test(type))].push(`- \`${line}\` (\`${hash}\`)`);
  }
  const body = [];
  for (const [i, [title]] of groups.entries()) {
    if (sections[i].length) body.push(`### ${title}\n\n${sections[i].join("\n")}`);
  }
  if (body.length) body.unshift("## 近期提交");
  return [...body, installation].join("\n\n");
}

export function releaseNotes(cwd = process.cwd()) {
  const git = (...args) => execFileSync("git", args, { cwd, encoding: "utf8" }).trimEnd();
  const parent = git("rev-list", "--first-parent", "-2", "HEAD").split("\n")[1];
  // --always falls back to an abbreviated SHA on the first release.
  const previous =
    parent &&
    git(
      "describe",
      "--tags",
      "--abbrev=0",
      "--first-parent",
      "--match",
      "v[0-9]*.[0-9]*.[0-9]*",
      "--always",
      parent,
    );
  const range = /^v\d+\.\d+\.\d+([.-][0-9A-Za-z.-]+)?$/.test(previous)
    ? `refs/tags/${previous}..HEAD`
    : "HEAD";
  const lines = git("log", "--no-merges", "--first-parent", "-30", "--format=%h%x09%s", range, "--");
  return formatNotes(
    lines.split("\n").map((line) => {
      const [hash, ...text] = line.split("\t");
      return { hash, subject: text.join(" ") };
    }),
  );
}

if (resolve(process.argv[1] ?? "") === fileURLToPath(import.meta.url)) {
  console.log(releaseNotes());
}
