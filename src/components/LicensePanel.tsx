import { lazy, Suspense, useState } from "react";
import mit from "../../LICENSE-MIT?raw";
import apache from "../../LICENSE-APACHE?raw";
import packages from "../../licenses/dependencies.json";

const NoticeTexts = lazy(async () => {
  const texts: Record<string, string> = (await import("../../licenses/texts.json")).default;
  return { default: ({ refs }: { refs: string[] }) => refs.map((id) => texts[id]).join("\n\n") };
});
const project = [
  { title: "RepoLoom · MIT", body: mit },
  { title: "RepoLoom · Apache-2.0", body: apache },
];
const thirdParty = packages.map(({ kind, name, version, license, refs }) => ({
  title: `${name} ${version} · ${kind === "cargo" ? "Rust" : "npm"}`,
  license,
  source:
    kind === "cargo"
      ? `https://crates.io/crates/${name}/${version}`
      : `https://www.npmjs.com/package/${name}/v/${version}`,
  refs,
}));

export default function LicensePanel() {
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState("");
  const query = search.trim().toLowerCase();
  const choices = [
    ...project.filter((p) => p.title.toLowerCase().includes(query)),
    ...thirdParty.filter((p) => `${p.title} ${p.license}`.toLowerCase().includes(query)),
  ];
  const item = choices.find((p) => p.title === selected) ?? choices[0];
  return (
    <section className="modal-body license-body" aria-label="开源许可">
      <p className="settings-note">
        RepoLoom 可选 MIT 或 Apache-2.0。清单也包含构建工具与其他平台的 Rust 依赖。
      </p>
      <input
        type="search"
        aria-label="搜索组件或许可证"
        placeholder="搜索组件或许可证，例如 React、MPL-2.0"
        autoFocus
        value={search}
        onChange={(e) => {
          setSearch(e.target.value);
          setSelected("");
        }}
      />
      {item ? (
        <>
          <select
            aria-label="查看许可的组件"
            value={item.title}
            onChange={(e) => setSelected(e.target.value)}
          >
            {choices.map(({ title }) => (
              <option key={title}>{title}</option>
            ))}
          </select>
          <pre key={item.title} tabIndex={0} aria-label="许可证及声明全文">
            {"body" in item ? (
              item.body
            ) : (
              <>
                {`${item.license}\n${item.source}\n\n`}
                <Suspense fallback="正在读取声明…">
                  <NoticeTexts refs={item.refs} />
                </Suspense>
              </>
            )}
          </pre>
        </>
      ) : (
        <p className="settings-note">没有匹配的组件或许可证。</p>
      )}
    </section>
  );
}
