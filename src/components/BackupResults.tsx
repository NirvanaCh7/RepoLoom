import { useMemo, useState, type ReactNode } from "react";
import { api } from "../api";
import { backupTargetLabels } from "../backup";
import type { BackupReport, BackupResult } from "../types";
import { shortenPath } from "../utils";
import { RepoPagination } from "./RepoPagination";

export const PAGE_SIZE = 100;

export function ReceiveSetting({ sourceId, path }: { sourceId: number; path: string }) {
  const [busy, setBusy] = useState(false);
  const [value, setValue] = useState<string | null>();
  const [error, setError] = useState("");

  const check = async () => {
    setBusy(true);
    setError("");
    setValue(undefined);
    try {
      setValue(await api.backupReceiveSetting(sourceId, path));
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="receive-setting">
      <button type="button" disabled={busy} onClick={() => void check()} title="只读检查目标仓库的 .git/config">
        {busy ? "检查中…" : "检查接收设置"}
      </button>
      <span aria-live="polite">
        {error && <span className="problem">{error}</span>}
        {value !== undefined && (
          <code className={value?.toLowerCase() === "updateinstead" ? "enabled" : "problem"}>
            {value === null
              ? "目标仓库未设置 receive.denyCurrentBranch"
              : `receive.denyCurrentBranch=${value || "（空值）"}`}
          </code>
        )}
      </span>
    </div>
  );
}

export function BackupRows<T>({ items, className, children }: {
  items: T[];
  className: string;
  children: (item: T) => ReactNode;
}) {
  const [offset, setOffset] = useState(0);
  return (
    <>
      <div className={className} key={offset}>
        {items.slice(offset, offset + PAGE_SIZE).map(children)}
      </div>
      <RepoPagination
        total={items.length}
        offset={offset}
        pageSize={PAGE_SIZE}
        onChange={setOffset}
        loading={false}
      />
    </>
  );
}

function resultLabel(result: BackupResult) {
  if (result.status === "skipped") return "跳过";
  if (result.status === "failed") return result.pushed ? "需核对" : "失败";
  return result.upToDate ? "已是最新" : "完成";
}

interface BackupResultsProps {
  report: BackupReport;
  home: string;
  onSelect: (ids: number[]) => void;
}

export function BackupResults({ report, home, onSelect }: BackupResultsProps) {
  const [problemsOnly, setProblemsOnly] = useState(false);
  const problems = useMemo(
    () => report.results.filter((result) => result.status !== "ok"),
    [report],
  );
  const pending = report.pendingRepoIds.length;

  return (
    <section className="backup-section">
      <header className="backup-section-head backup-result-head">
        <span>{pending ? "已停止" : "上次结果"} · {report.sourceName} · {backupTargetLabels[report.targetKind]} · {report.remoteName}</span>
        <span className="count">
          {report.created} 新建 · {report.converted} 转换 · {report.pushed} 推送 ·{" "}
          {report.upToDate} 已是最新 · {report.skipped} 跳过 · {report.failed} 失败
          {pending > 0 && ` · ${pending} 未处理`}
        </span>
      </header>
      {(pending > 0 || problems.length > 0) && (
        <div className="backup-inline backup-reselect">
          {pending > 0 && (
            <button className="ghost tiny" onClick={() => onSelect(report.pendingRepoIds)}>
              只选未处理 · {pending}
            </button>
          )}
          {problems.length > 0 && (
            <>
              <button className="ghost tiny" onClick={() => onSelect(problems.map((item) => item.repoId))}>
                只选跳过和失败 · {problems.length}
              </button>
              <label>
                <input type="checkbox" checked={problemsOnly} onChange={(event) => setProblemsOnly(event.target.checked)} />
                仅看跳过和失败
              </label>
            </>
          )}
        </div>
      )}
      {report.results.length > 0 && (
        <BackupRows
          key={problemsOnly ? "problems" : "all"}
          items={problemsOnly ? problems : report.results}
          className="backup-result-list"
        >
          {(result) => (
            <div key={result.repoId} className="backup-result">
              <span className={`backup-dot ${result.status}`} />
              <div>
                <span className="backup-result-name">{result.repoName}</span>
                <span className="backup-result-msg">{result.message}</span>
                {result.target && (
                  <span className="backup-result-target" title={result.target}>
                    {shortenPath(result.target, home)}
                  </span>
                )}
              </div>
              <span className={`backup-status ${result.status}`}>{resultLabel(result)}</span>
            </div>
          )}
        </BackupRows>
      )}
    </section>
  );
}
