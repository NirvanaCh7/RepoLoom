import { useMemo, useRef, useState } from "react";
import type { LocalLfs, UsageReport } from "../../github";
import { netTotal, repositoryCosts, sameMeter, usd } from "../../github";
import { formatBytes, formatDate, shortenPath } from "../../utils";
import { Icon } from "../Icon";
import { ActionsRecords } from "./ActionsRecords";
import type { Hub } from "./useGithub";

function quantity(n: number | null, unit: string) {
  return n == null ? "未知" : n.toLocaleString("zh-CN", { maximumFractionDigits: 8 }) + " " + unit;
}
function Report({ value }: { value: UsageReport }) {
  const stale = Date.now() - value.savedAt > 86400000;
  const [filter, setFilter] = useState("");
  const [offset, setOffset] = useState(0);
  const [meter, setMeter] = useState(-1);
  const [exact, setExact] = useState(false);
  const metric = value.rows[meter];
  const projects = useMemo(() => repositoryCosts(value.details, metric), [value.details, metric]);
  const rows = useMemo(() => {
    const query = filter.trim().toLowerCase();
    return value.details
      .filter(
        (item) =>
          (!metric || sameMeter(item, metric)) &&
          (exact
            ? item.repository.toLowerCase() === query
            : [item.day, item.repository, item.product, item.sku]
                .join(" ")
                .toLowerCase()
                .includes(query)),
      )
      .sort((a, b) => (b.net ?? -Infinity) - (a.net ?? -Infinity) || b.day.localeCompare(a.day));
  }, [value.details, filter, exact, metric]);
  return (
    <div className="gh-usage-card">
      <header>
        <h3>
          {value.scope} · {value.period}
        </h3>
        <small className={stale ? "gh-warning" : ""}>
          {value.source} · {stale ? "缓存可能过期 · " : ""}
          {formatDate(value.savedAt)}
        </small>
      </header>
      <div className="gh-costs">
        {(["Actions", "Git LFS"] as const).map((product) => (
          <div key={product}>
            <span>{product} 净额</span>
            <strong>{usd(netTotal(value.rows, product))}</strong>
          </div>
        ))}
      </div>
      {value.rows.length > 0 ? (
        <div className="gh-usage-table">
          <table>
            <thead>
              <tr>
                <th>产品 / 计费项</th>
                <th>用量</th>
                <th>原价</th>
                <th>抵扣</th>
                <th>净额</th>
              </tr>
            </thead>
            <tbody>
              {value.rows.map((row, i) => (
                <tr key={i}>
                  <td>
                    <strong>{row.sku || row.product}</strong>
                    {row.sku && <small>{row.product}</small>}
                  </td>
                  <td>{quantity(row.quantity, row.unit)}</td>
                  <td>{usd(row.gross)}</td>
                  <td>{usd(row.discount)}</td>
                  <td>{usd(row.net)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <p>本次报告没有列出 Actions 或 Git LFS 的计费项，费用未知。</p>
      )}
      <small>金额按 GitHub 用量报告的美元字段展示。缺失项表示未知，最终结算以 GitHub 账单为准。</small>
      {value.details.some((d) => d.repository) ? (
        <>
          <header>
            <h3>按仓库比较</h3>
            <select
              aria-label="仓库用量排名"
              value={meter}
              onChange={(e) => {
                setMeter(Number(e.target.value));
                setFilter("");
                setExact(false);
                setOffset(0);
              }}
            >
              <option value={-1}>全部计费项 · 按净额</option>
              {value.rows.map((line, i) =>
                line.unit && line.sku ? (
                  <option key={i} value={i}>
                    {line.sku} · {line.unit}
                  </option>
                ) : null,
              )}
            </select>
          </header>
          <small>
            仅统计注明仓库的记录，列出{metric ? "用量" : "净额"}最高的 10
            个仓库。可选择单个计费项比较用量，点仓库名筛选明细。
          </small>
          {projects.length ? (
            <div className="gh-usage-table">
              <table>
                <thead>
                  <tr>
                    <th>仓库</th>
                    {metric ? (
                      <>
                        <th>用量 ↓</th>
                        <th>原价</th>
                        <th>抵扣</th>
                        <th>净额</th>
                      </>
                    ) : (
                      <>
                        <th>Actions</th>
                        <th>Git LFS</th>
                        <th>已记录净额 ↓</th>
                      </>
                    )}
                  </tr>
                </thead>
                <tbody>
                  {projects.slice(0, 10).map((project) => (
                    <tr key={project.repository}>
                      <td>
                        <button
                          className="gh-text"
                          onClick={() => {
                            setFilter(project.repository);
                            setExact(true);
                            setOffset(0);
                          }}
                        >
                          {project.repository}
                        </button>
                      </td>
                      {metric ? (
                        <>
                          <td>{quantity(project.quantity, metric.unit)}</td>
                          <td>{usd(project.gross)}</td>
                          <td>{usd(project.discount)}</td>
                        </>
                      ) : (
                        <>
                          <td>{usd(project.actions)}</td>
                          <td>{usd(project.lfs)}</td>
                        </>
                      )}
                      <td>{usd(project.reported)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <small>此计费项没有仓库归属。</small>
          )}
        </>
      ) : (
        value.rows.length > 0 && (
          <small>本次报告未提供仓库归属。可导入含 repository 列的 GitHub 用量报告来比较各仓库。</small>
        )
      )}
      {value.details.length > 0 && (
        <>
          <header>
            <h3>用量明细 · {rows.length} 条</h3>
            <input
              type="search"
              placeholder="筛选仓库、日期或计费项"
              aria-label="筛选账单明细"
              value={filter}
              onChange={(e) => {
                setFilter(e.target.value);
                setExact(false);
                setOffset(0);
              }}
            />
          </header>
          <div className="gh-usage-table">
            <table>
              <thead>
                <tr>
                  <th>仓库 / UTC 日期</th>
                  <th>计费项</th>
                  <th>用量</th>
                  <th>抵扣</th>
                  <th>净额 ↓</th>
                </tr>
              </thead>
              <tbody>
                {rows.slice(offset, offset + 30).map((row, i) => (
                  <tr key={i}>
                    <td>
                      <strong>{row.repository || "未细分仓库"}</strong>
                      <small>{row.day || "—"}</small>
                    </td>
                    <td>{row.sku || row.product}</td>
                    <td>{quantity(row.quantity, row.unit)}</td>
                    <td>{usd(row.discount)}</td>
                    <td>{usd(row.net)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {rows.length > 30 && (
            <footer className="gh-pagination">
              <button className="ghost tiny" disabled={!offset} onClick={() => setOffset(offset - 30)}>
                上一页
              </button>
              <span>
                {offset / 30 + 1} / {Math.ceil(rows.length / 30)}
              </span>
              <button
                className="ghost tiny"
                disabled={offset + 30 >= rows.length}
                onClick={() => setOffset(offset + 30)}
              >
                下一页
              </button>
            </footer>
          )}
        </>
      )}
    </div>
  );
}

export function Billing({ hub, home, actionsRepo }: { hub: Hub; home: string; actionsRepo: string }) {
  const { account, usage, imported } = hub.data!;
  const [scope, setScope] = useState<"user" | "org">("user");
  const [org, setOrg] = useState("");
  const now = new Date().toISOString().slice(0, 7);
  const [month, setMonth] = useState(now);
  const [source, setSource] = useState<"api" | "import" | "local" | "runs">(
    actionsRepo ? "runs" : "api",
  );
  const [lfs, setLfs] = useState<LocalLfs | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const target = scope === "org" ? org.trim() : "";
  const invalid = scope === "org" && !target;
  const activeReport = source === "api" ? usage : imported;

  async function query() {
    const [year, m] = month.split("-").map(Number);
    if (invalid || !year || !m) return;
    setSource("api");
    await hub.run(
      { action: "usage", org: target, year, month: m },
      { label: "正在读取 GitHub 用量", success: "已更新 GitHub 账单记录" },
    );
  }
  async function importFile(file?: File) {
    if (!file) return;
    if (file.size > 16 * 1024 * 1024) {
      hub.say("报告超过 16 MiB，请导出更短时段", true);
      return;
    }
    try {
      const text = await file.text();
      const result = await hub.run(
        { action: "importUsage", text },
        { label: "正在本地解析报告", success: "已保存用量和明细，原始报告未保存" },
      );
      if (result) setSource("import");
    } catch (error) {
      hub.say(String(error), true);
    }
  }
  async function local() {
    setSource("local");
    const result = await hub.run({ action: "localLfs" }, { label: "正在统计本地 Git LFS 对象" });
    if (result) setLfs(result);
  }
  return (
    <div className="gh-billing">
      <div className="gh-tabs">
        <button
          disabled={hub.busy}
          aria-pressed={source === "api"}
          onClick={() => {
            hub.clear();
            setSource("api");
          }}
        >
          GitHub 账单
        </button>
        <button
          disabled={hub.busy}
          aria-pressed={source === "runs"}
          onClick={() => {
            hub.clear();
            setSource("runs");
          }}
        >
          Actions 记录
        </button>
        <button
          disabled={hub.busy}
          aria-pressed={source === "import"}
          onClick={() => {
            hub.clear();
            setSource("import");
          }}
        >
          导入报告
        </button>
        <button
          disabled={hub.busy}
          aria-pressed={source === "local"}
          onClick={() => {
            hub.clear();
            setSource("local");
          }}
        >
          本地 LFS
        </button>
      </div>
      {source === "api" && (
        <>
          <form
            className="gh-billing-query"
            onSubmit={(e) => {
              e.preventDefault();
              void query();
            }}
          >
            <select
              value={scope}
              aria-label="账单主体"
              onChange={(e) => setScope(e.target.value as "user" | "org")}
            >
              <option value="user">个人账号</option>
              <option value="org">组织</option>
            </select>
            {scope === "org" && (
              <input
                value={org}
                onChange={(e) => setOrg(e.target.value)}
                placeholder="组织名"
                aria-label="组织名"
                required
              />
            )}
            <input
              type="month"
              aria-label="账单月份"
              placeholder="YYYY-MM"
              max={now}
              value={month}
              onChange={(e) => setMonth(e.target.value)}
              required
            />
            <button className="primary" disabled={hub.busy || invalid || !account || !month}>
              查询用量
            </button>
            <button
              className="ghost"
              type="button"
              disabled={hub.busy || invalid}
              onClick={() => void hub.run({ action: "open", org: target || undefined })}
            >
              <Icon name="external" size={14} />
              GitHub 账单页
            </button>
          </form>
          <p>
            {!account ? "先连接账号即可查询。" : ""}优先读取 GitHub 用量明细，其次查询汇总。
            {hub.data?.billingCredential ? "已检测到专用账单令牌。" : "默认使用当前账号凭据。"}
          </p>
          <details className="gh-permissions" open={hub.notice?.error || undefined}>
            <summary>GitHub 账单权限与 403 / 404 排查</summary>
            <p>
              个人细粒度令牌需要账号的 Plan 只读权限，组织账单需要组织管理权限。可在启动应用前单独设置{" "}
              <code>REPOLOOM_BILLING_TOKEN</code>，只用于核对账号和读取账单。
            </p>
            <p>
              使用 gh 的 OAuth 凭据时，若接口要求 user 范围，可以在终端执行{" "}
              <code>gh auth refresh -h github.com -s user</code>。这会扩大 gh
              权限。也可从账单页导出官方用量报告，在本机导入。
            </p>
          </details>
          {usage && <small>以下是最近一次成功查询的结果，切换月份或查询失败时仍保留。</small>}
        </>
      )}
      {source === "import" && (
        <div className="gh-billing-explain">
          <h3>导入 GitHub 用量报告</h3>
          <p>
            支持官方 CSV 或含 usageItems 的 JSON，最大 16 MiB。仅在本地解析，保留最近一次导入的 Actions
            和 Git LFS 计费项、日期与仓库明细。
          </p>
          <input
            hidden
            ref={input}
            type="file"
            accept=".csv,.json,text/csv,application/json"
            onChange={(e) => {
              void importFile(e.target.files?.[0]);
              e.target.value = "";
            }}
          />
          <button className="primary" disabled={hub.busy} onClick={() => input.current?.click()}>
            <Icon name="folder" />
            选择报告
          </button>
        </div>
      )}
      {source === "runs" ? (
        <ActionsRecords hub={hub} initial={actionsRepo} />
      ) : source === "local" ? (
        <>
          <div className="gh-billing-explain">
            <h3>本地 LFS 缓存占用</h3>
            <p>
              按已索引仓库的默认 LFS
              对象目录统计，共享工作树只计一次。自定义存储路径和未下载的对象不在统计内，不能据此推算
              GitHub 账单。
            </p>
            <button className="primary" disabled={hub.busy} onClick={() => void local()}>
              <Icon name="scan" />
              统计本地对象
            </button>
          </div>
          {lfs && (
            <div className="gh-usage-card">
              <header>
                <h3>{lfs.checked} 个可读仓库目录</h3>
                {lfs.unreadable > 0 && (
                  <small className="gh-warning">{lfs.unreadable} 个不可读，结果不完整</small>
                )}
              </header>
              <div className="gh-costs">
                <div>
                  <span>本地对象</span>
                  <strong>{lfs.checked ? lfs.objects : "未知"}</strong>
                </div>
                <div>
                  <span>本地大小</span>
                  <strong>{!lfs.checked ? "未知" : lfs.bytes ? formatBytes(lfs.bytes) : "0 B"}</strong>
                </div>
              </div>
              {lfs.stores.map((store) => (
                <div className="gh-lfs-row" key={store.path}>
                  <code title={store.path}>{shortenPath(store.path, home)}</code>
                  <span>{store.objects} 个</span>
                  <strong>{formatBytes(store.bytes)}</strong>
                </div>
              ))}
            </div>
          )}
        </>
      ) : activeReport ? (
        <Report key={activeReport.savedAt} value={activeReport} />
      ) : (
        <div className="gh-bill-empty">
          <Icon name="bill" size={30} />
          <h3>{source === "api" ? "尚无账单查询结果" : "尚未导入用量报告"}</h3>
          <p>Actions 和 Git LFS 费用未知</p>
        </div>
      )}
    </div>
  );
}
