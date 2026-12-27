import { useState } from "react";
import type { Archive, ArchivePreview, ArchiveReview, Patch, ZipMember } from "../../github";
import { formatBytes } from "../../utils";
import { Icon } from "../Icon";
import { ActivityNotice } from "./ActivityNotice";
import type { Hub } from "./useGithub";

interface Props {
  archive: Archive;
  preview: ArchivePreview;
  hub: Hub;
  close: () => void;
}
const statusLabel: Record<string, string> = {
  modified: "修改",
  removed: "删除",
  added: "新增",
  renamed: "改名",
  changed: "变更",
  copied: "复制",
};
function memberLabel(m: ZipMember | null) {
  if (!m) return "无";
  return [
    m.size ? formatBytes(m.size) : "0 B",
    m.link ? "符号链接" : m.binary ? "二进制" : "",
    m.mode,
    m.digest.slice(0, 12),
  ]
    .filter(Boolean)
    .join(" · ");
}

export function ArchiveDiff({ hub, archive, preview, close }: Props) {
  const [review, setReview] = useState<ArchiveReview | null>(null);
  const [index, setIndex] = useState(0);
  const [patch, setPatch] = useState<Patch | null>(null);
  const [search, setSearch] = useState("");
  const [checked, setChecked] = useState(false);
  const current = review?.changes[index];
  const rewritten = preview.status !== "ahead" || preview.branch !== archive.branch;
  const counts = (kind: string) => review?.changes.filter((c) => c.kind === kind).length ?? 0;
  async function showFile(next: ArchiveReview, i: number) {
    setIndex(i);
    setPatch(null);
    const file = await hub.run(
      { action: "archivePatch", ticket: next.ticket, index: i },
      { label: "正在读取文件差异" },
    );
    if (file) setPatch(file);
  }
  async function stage() {
    const next = await hub.run(
      { action: "stageArchive", path: archive.path, sha: preview.head },
      { guest: !archive.authenticated, label: "正在下载候选 ZIP" },
    );
    if (!next) return;
    setReview(next);
    if (next.changes.length) await showFile(next, 0);
  }
  async function finish(accept: boolean) {
    if (!review) {
      close();
      return;
    }
    const result = await hub.run(
      { action: "finishArchive", ticket: review.ticket, accept },
      { label: accept ? "正在复核文件" : "正在丢弃候选文件" },
    );
    if (result !== undefined || !accept) close();
  }
  const files =
    review?.changes
      .map((file, i) => ({ file, i }))
      .filter(({ file }) => file.path.toLowerCase().includes(search.trim().toLowerCase())) ?? [];
  return (
    <>
      <header>
        <h2 id="gh-modal-title">{review ? "对比新旧 ZIP" : "上游变更预览"}</h2>
        <button
          type="button"
          className="gh-icon"
          aria-label="关闭差异预览"
          onClick={() => void finish(false)}
          disabled={hub.busy}
        >
          <Icon name="close" />
        </button>
      </header>
      <div className="gh-modal-body">
        <div className="gh-diff-head">
          <strong>{archive.name}</strong>
          <code title={preview.base}>
            {archive.branch} · {preview.base.slice(0, 12)}
          </code>
          <span>→</span>
          <code title={preview.head}>
            {preview.branch} · {preview.head.slice(0, 12)}
          </code>
        </div>
        {rewritten && (
          <p className="gh-warning">
            默认分支变更、历史分叉或旧提交不可比较。上游可能重写了历史，请仔细核对本地差异。
          </p>
        )}
        {!review ? (
          <div className="gh-review-body">
            <p>
              上游{preview.ahead != null ? "新增 " + preview.ahead + " 个提交" : "无法提供完整提交历史"}
              。GitHub 最多返回 300 个变更文件，此列表可能不完整。下一步会下载临时
              ZIP，直接比对两份源码。
            </p>
            <div className="gh-remote-files">
              {preview.files.map((f, i) => (
                <div key={i}>
                  <span data-kind={f.kind}>{statusLabel[f.kind] ?? f.kind}</span>
                  <code>{f.path}</code>
                  <span>
                    +{f.additions}　−{f.deletions}
                  </span>
                </div>
              ))}
              {!preview.files.length && <p>GitHub 没有提供文件清单。请继续在本地核对。</p>}
            </div>
          </div>
        ) : (
          <>
            <div className="gh-diff-totals">
              <strong>{review.changes.length} 个变更</strong>
              <span data-kind="removed">删除 {counts("removed")}</span>
              <span data-kind="modified">修改 {counts("modified")}</span>
              <span data-kind="added">新增 {counts("added")}</span>
              <span>新版 {formatBytes(review.bytes)}</span>
            </div>
            {current ? (
              <div className="gh-diff-grid">
                <div className="gh-files">
                  <input
                    placeholder="筛选文件"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    aria-label="筛选差异文件"
                  />
                  <div>
                    {files.map(({ file, i }) => (
                      <button
                        key={i}
                        aria-pressed={index === i}
                        disabled={hub.busy}
                        onClick={() => void showFile(review, i)}
                        title={file.path}
                      >
                        <span data-kind={file.kind}>{statusLabel[file.kind]}</span>
                        <code>{file.path}</code>
                      </button>
                    ))}
                    {!files.length && <small>没有匹配的文件</small>}
                  </div>
                </div>
                <div className="gh-file-preview">
                  <strong>{current.path}</strong>
                  <div className="gh-digest">
                    <span title={current.before?.digest}>旧　{memberLabel(current.before)}</span>
                    <span title={current.after?.digest}>新　{memberLabel(current.after)}</span>
                  </div>
                  {patch?.warning && <div className="gh-warning">{patch.warning}</div>}
                  {patch?.patch && (
                    <pre key={index}>
                      {patch.patch.split("\n").map((line, i) => (
                        <span
                          key={i}
                          data-kind={
                            line[0] === "+"
                              ? "added"
                              : line[0] === "-"
                                ? "removed"
                                : line.startsWith("@@")
                                  ? "header"
                                  : ""
                          }
                        >
                          {line + "\n"}
                        </span>
                      ))}
                    </pre>
                  )}
                </div>
              </div>
            ) : (
              <p>两个提交的 ZIP 未检测到文件内容、权限或类型变化。</p>
            )}
            <label className="gh-check">
              <input
                type="checkbox"
                checked={checked}
                disabled={hub.busy}
                onChange={(e) => setChecked(e.target.checked)}
              />
              我已核对差异，确认另存新版并保留旧 ZIP。
            </label>
            <small title={review.target} className="gh-target-path">
              {review.target}
            </small>
          </>
        )}
        <ActivityNotice hub={hub} />
      </div>
      <footer>
        <button data-dismiss className="ghost" onClick={() => void finish(false)} disabled={hub.busy}>
          {review ? "丢弃候选，保留旧版" : "保留旧版"}
        </button>
        <button
          className="primary"
          disabled={hub.busy || (!!review && !checked)}
          onClick={() => (review ? void finish(true) : void stage())}
        >
          {review ? "另存新版" : "下载并在本地对比"}
        </button>
      </footer>
    </>
  );
}
