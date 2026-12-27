import { useMemo, useState } from "react";
import { duration, githubSlug, runnerDurations } from "../../github";
import type { RunsReport } from "../../github";
import { formatBytes, formatDate } from "../../utils";
import { Icon } from "../Icon";
import type { Hub } from "./useGithub";

function bytes(n: number | null) {
  return n == null ? "未知" : n === 0 ? "0 B" : formatBytes(n);
}

export function ActionsRecords({ hub, initial }: { hub: Hub; initial: string }) {
  const data = hub.data!;
  const now = new Date().toISOString().slice(0, 7);
  const [name, setName] = useState(initial);
  const [month, setMonth] = useState(now);
  const [report, setReport] = useState<RunsReport | null>(null);
  const slug = githubSlug(name);
  const options = useMemo(
    () => [...new Set([...data.links, ...data.repos, ...data.pins].map((r) => r.name))],
    [data],
  );
  async function query(page = 1, repo = slug, period = month) {
    if (!repo) return;
    const [year, m] = period.split("-").map(Number);
    if (!year || !m) return;
    const next = await hub.run(
      { action: "runs", name: repo, year, month: m, page },
      { label: "正在读取 GitHub Actions 记录" },
    );
    if (next) setReport(next);
  }
  const totals = runnerDurations(report?.runs ?? []);
  const incomplete = !!report?.runs.some((run) => run.warning) || totals.unknown > 0;
  return (
    <>
      <form
        className="gh-billing-query"
        onSubmit={(e) => {
          e.preventDefault();
          void query();
        }}
      >
        <input
          className="gh-runs-input"
          type="text"
          list="gh-repo-choices"
          placeholder="owner/repo 或 GitHub 地址"
          value={name}
          aria-label="Actions 仓库"
          onChange={(e) => setName(e.target.value)}
          required
        />
        <datalist id="gh-repo-choices">
          {options.map((n) => (
            <option value={n} key={n} />
          ))}
        </datalist>
        <input
          aria-label="运行月份"
          type="month"
          max={now}
          value={month}
          required
          onChange={(e) => setMonth(e.target.value)}
          placeholder="YYYY-MM"
        />
        <button className="primary" disabled={!slug || hub.busy || !month}>
          <Icon name="refresh" size={15} />
          查询运行记录
        </button>
      </form>
      <p>
        按 UTC 创建月份读取 GitHub 的运行和任务记录，包含重新运行。每页最多 10 次运行，每次最多 100
        个任务。{data.account ? "" : "未登录时仅能查询公开仓库。"}
      </p>
      {!report ? (
        <div className="gh-bill-empty">
          <Icon name="scan" size={28} />
          <h3>查看各 runner 的实际运行时长</h3>
          <p>查询记录不需要账单权限。任务时长不能代替计费用量。</p>
        </div>
      ) : (
        <div className="gh-usage-card">
          <header>
            <h3>
              {report.name} · {report.period}
            </h3>
            <small>
              共 {report.total} 次运行 · {formatDate(report.savedAt)}
            </small>
          </header>
          <p className="gh-tip">
            {report.public
              ? "仓库当前公开。公开期间使用标准 GitHub 托管 runner（包括 macos-latest）计算免费，大型 runner 另计。"
              : "非公开或可见性未确认。请在 GitHub 账单核对实际费用。"}{" "}
            以下为本页任务时长之和，不等于计费时长。
          </p>
          <div className="gh-costs gh-counts">
            <div>
              <span>本页 {totals.jobs} 个已计时任务</span>
              <strong>{totals.jobs ? duration(totals.total) : "—"}</strong>
            </div>
            <div>
              <span>当前缓存</span>
              <strong>{bytes(report.cacheBytes)}</strong>
            </div>
            <div>
              <span>当前有效产物</span>
              <strong>{bytes(report.artifactsBytes)}</strong>
            </div>
          </div>
          {totals.rows.map((row) => (
            <div className="gh-runner" key={row.label}>
              <code>{row.label}</code>
              <div>
                <span style={{ width: (totals.total ? (row.seconds * 100) / totals.total : 0) + "%" }} />
              </div>
              <small>{row.count} 个任务</small>
              <strong>{duration(row.seconds)}</strong>
            </div>
          ))}
          {incomplete && <p className="gh-warning">部分任务缺少时间或未能读取，总时长可能不完整。</p>}
          <small>
            缓存和产物是查询时的仓库状态，不能反映整月存储费用。产物超过 100 条或无读取权限时显示未知。
          </small>
          {report.runs.map((run) => (
            <section className="gh-run" key={run.id}>
              <header>
                <button
                  className="gh-text"
                  disabled={hub.busy}
                  onClick={() => void hub.run({ action: "openRun", name: report.name, id: run.id })}
                >
                  <strong>
                    {run.name} #{run.number}
                  </strong>
                  <Icon name="external" size={13} />
                </button>
                <small>
                  {run.event} · {run.branch ?? "—"} · {run.status} ·{" "}
                  {formatDate(Date.parse(run.created))}
                </small>
              </header>
              {run.warning && <p className="gh-warning">{run.warning}</p>}
              {run.jobs.map((job, i) => (
                <div key={i}>
                  <span>
                    {job.name}
                    {run.attempt > 1 && job.attempt ? " · 第 " + job.attempt + " 次" : ""}
                  </span>
                  <code>{job.labels.join(", ") || "—"}</code>
                  <small>{job.status}</small>
                  <span>{duration(job.seconds)}</span>
                </div>
              ))}
            </section>
          ))}
          {report.total > 10 && (
            <footer className="gh-pagination">
              <button
                className="ghost tiny"
                disabled={hub.busy || report.page <= 1}
                onClick={() => void query(report.page - 1, report.name, report.period)}
              >
                上一页
              </button>
              <small>
                第 {report.page} 页{report.total > 1000 ? " · GitHub 筛选结果最多 1,000 条" : ""}
              </small>
              <button
                className="ghost tiny"
                disabled={hub.busy || report.page * 10 >= Math.min(report.total, 1000)}
                onClick={() => void query(report.page + 1, report.name, report.period)}
              >
                下一页
              </button>
            </footer>
          )}
        </div>
      )}
    </>
  );
}
