import { useMemo, useState } from "react";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import {
  backupTargetLabels,
  checkoutSetting,
  currentSnapshot,
  relationship,
  relationshipLabels,
  restoreTracking,
  type Relationship,
} from "../backup";
import type { BackupRelation, BackupSourceReport, ManifestPreview, SourceRepo } from "../types";
import { shortenPath } from "../utils";
import { BackupRows, ReceiveSetting } from "./BackupResults";
import { Icon } from "./Icon";
import "./BackupCatalog.css";

interface Props {
  report: BackupSourceReport;
  home: string;
  serverRunning: boolean;
  busy: boolean;
  setBusy: (value: boolean) => void;
  refresh: () => void;
  notify: (message: string, kind?: "error" | "ok") => void;
  onIndexPath: (path: string) => Promise<number>;
  onDone: (message: string) => void;
}

type Run = (task: () => Promise<string | void>) => Promise<void>;
const statuses = Object.keys(relationshipLabels) as Relationship[];

export function BackupCatalog({
  report,
  home,
  busy,
  setBusy,
  notify,
  refresh,
  onDone,
  onIndexPath,
  serverRunning,
}: Props) {
  const { source, repos, manifest, incomplete } = report;
  const [filter, setFilter] = useState<Relationship | "all">("all");
  const [query, setQuery] = useState("");
  const [remoteName, setRemoteName] = useState("backup");
  const [restore, setRestore] = useState<SourceRepo | null>(null);
  const [showPlan, setShowPlan] = useState(false);
  const [error, setError] = useState("");
  const [openRow, setOpenRow] = useState<string | null>(null);
  const [visible, counts, stale] = useMemo(() => {
    const counts = { linked: 0, available: 0, review: 0, backupOnly: 0 };
    const text = query.trim().toLowerCase();
    let stale = 0;
    const visible = repos.filter((row) => {
      const status = relationship(row);
      counts[status]++;
      if (row.saved && !currentSnapshot(row)) stale++;
      if (filter !== "all" && status !== filter) return false;
      return (
        !text ||
        [
          row.relativePath,
          row.name,
          row.branch,
          row.head,
          ...row.relations.map((r) => r.path),
          ...(row.saved?.remotes.map((r) => r.url) ?? []),
        ].some((value) => value?.toLowerCase().includes(text))
      );
    });
    return [visible, counts, stale] as const;
  }, [repos, query, filter]);

  const run: Run = async (task) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const result = await task();
      if (result) onDone(result);
    } catch (reason) {
      setError(String(reason));
      notify(String(reason), "error");
    } finally {
      setBusy(false);
    }
  };

  const link = (row: SourceRepo, match: BackupRelation) =>
    run(async () => {
      const name = match.remote && !match.bound ? match.remote : remoteName.trim();
      const verb = match.remote === name ? "确认关联" : "添加远端";
      const ok = await confirm(
        [
          `在下方本地仓库${verb} ${name}？`,
          match.path,
          "",
          `目标 · ${row.path}`,
          "",
          "仅更新本地 Git 配置，保留其他远端。不推送、不拉取，也不改变当前分支。",
        ].join("\n"),
        { title: verb, kind: "info", okLabel: verb, cancelLabel: "取消" },
      );
      if (!ok) return;
      await api.linkBackup(source.id, {
        repoId: match.repoId,
        localPath: match.path,
        path: row.path,
        expectedHead: row.head,
        remoteName: name,
      });
      return `已将 ${match.name} 的 ${name} 关联到 ${row.relativePath}，没有推送提交。`;
    });

  const convert = (row: SourceRepo) =>
    run(async () => {
      const kind = backupTargetLabels[row.bare ? "worktree" : "bare"];
      const ok = await confirm(
        [
          `将 ${row.name} 转为${kind}？`,
          row.path,
          "",
          "会复制 Git 数据、校验后切换到原路径，并在同级隐藏目录保留原仓库。请预留空间并确保其他设备已停止写入、同步已完成。",
          row.bare
            ? `检出默认提交并设置 ${checkoutSetting}。不下载子模块或 LFS 对象。`
            : "未提交的修改和未跟踪文件仅留在原工作区。裸仓库可能在下次启动 Git 服务时共享。",
          "已有 JSON 清单需手动更新。",
        ].join("\n"),
        { title: "转换备份仓库", kind: "warning", okLabel: "保留原库并转换", cancelLabel: "取消" },
      );
      if (!ok) return;
      const result = await api.convertBackup(source.id, {
        path: row.path,
        toBare: !row.bare,
        expectedHead: row.head,
        expectedBranch: row.branch,
      });
      return `${row.name} 已转为${kind}。原仓库保留在 ${result.retained}`;
    });

  const back = () => {
    setRestore(null);
    setShowPlan(false);
    setError("");
  };
  const disabled = !!manifest.error || incomplete > 0 || manifest.missing.length > 0 || !repos.length;
  return (
    <section className="backup-section catalog" aria-busy={busy}>
      <header className="backup-section-head">
        {restore || showPlan ? (
          <>
            <div>
              <button className="ghost tiny" disabled={busy} onClick={back}>
                返回列表
              </button>
              <strong>
                {showPlan
                  ? manifest.revision
                    ? "更新仓库清单"
                    : "生成仓库清单"
                  : `恢复 ${restore?.name}`}
              </strong>
            </div>
            <span>{source.name}</span>
          </>
        ) : (
          <>
            <div>
              <strong>仓库对照</strong>
              <span className="count">
                {repos.length} 个仓库 · {report.monitoredWithoutSource} 个本地库未关联此位置
              </span>
            </div>
            <div>
              <button className="ghost tiny" disabled={busy} onClick={refresh}>
                <Icon name="refresh" size={12} />
                重新检查
              </button>
              <button
                className="ghost tiny"
                disabled={busy || disabled}
                onClick={() => {
                  setError("");
                  setShowPlan(true);
                }}
              >
                {manifest.revision ? "更新清单" : "生成清单"}
              </button>
            </div>
          </>
        )}
      </header>
      {error && (
        <p className="catalog-error" role="alert">
          {error}
        </p>
      )}
      {busy && (
        <p className="settings-note" role="status">
          正在处理，请保持目录可用…
        </p>
      )}
      {showPlan ? (
        <ManifestPlan home={home} report={report} busy={busy} run={run} />
      ) : restore ? (
        <RestorePanel
          home={home}
          row={restore}
          report={report}
          run={run}
          busy={busy}
          onIndexPath={onIndexPath}
        />
      ) : (
        <>
          <div className="catalog-info">
            {manifest.error ? (
              <span className="catalog-warn">{manifest.error}</span>
            ) : manifest.revision ? (
              <span>
                repoloom.json · {manifest.total} 个仓库 ·{" "}
                {new Date(manifest.generatedAt!).toLocaleString()}
                {stale > 0 && <span className="catalog-warn"> · {stale} 个已变化</span>}
                {repos.some((r) => !r.saved) && " · 有仓库未收录"}
              </span>
            ) : (
              <span>未生成清单。换机前可将原站远端和默认分支跟踪关系保存到 repoloom.json。</span>
            )}
            {!!incomplete && (
              <span className="catalog-warn">{incomplete} 个目录未完整读取，请检查权限与同步状态。</span>
            )}
            {!!manifest.missing.length && (
              <details className="catalog-warn">
                <summary>清单中有 {manifest.missing.length} 个目录尚不可用，已暂停清单更新</summary>
                {manifest.missing.map((p) => (
                  <div key={p}>{p}</div>
                ))}
              </details>
            )}
          </div>
          {repos.length > 0 ? (
            <>
              <div className="catalog-tools">
                <div className="catalog-filters" aria-label="按关联状态筛选">
                  {(["all", ...statuses] as const).map((value) => (
                    <button key={value} aria-pressed={value === filter} onClick={() => setFilter(value)}>
                      {value === "all" ? "全部" : relationshipLabels[value]}{" "}
                      <span>{value === "all" ? repos.length : counts[value]}</span>
                    </button>
                  ))}
                </div>
                <input
                  type="search"
                  className="backup-search"
                  value={query}
                  placeholder="搜索仓库、路径或远端"
                  aria-label="搜索备份仓库"
                  onChange={(e) => setQuery(e.currentTarget.value)}
                />
              </div>
              {visible.length === 0 ? (
                <p className="settings-note">没有符合条件的仓库。</p>
              ) : (
                <BackupRows
                  items={visible}
                  key={filter + query}
                  className="source-repo-list catalog-list"
                >
                  {(row) => {
                    const status = relationship(row);
                    const expanded = openRow === row.path;
                    const first = row.relations[0];
                    const saved = currentSnapshot(row);
                    const chosen = remoteName.trim();
                    return (
                      <article className="catalog-row" key={row.path}>
                        <div className="catalog-line">
                          <button
                            className="catalog-name"
                            aria-expanded={expanded}
                            onClick={() => setOpenRow(expanded ? null : row.path)}
                          >
                            <span>
                              <Icon name="chevron" size={13} />
                              <strong title={row.path}>
                                {row.relativePath === "." ? row.name : row.relativePath}
                              </strong>
                              <span className={`catalog-state ${status}`}>
                                {relationshipLabels[status]}
                              </span>
                            </span>
                            <small>
                              {row.bare ? "裸仓库" : "带工作区"} · {row.branch ?? "分离的 HEAD"} ·{" "}
                              {row.head?.slice(0, 8) ?? "暂无提交"}
                              {row.saved && !saved
                                ? " · 清单已过期"
                                : saved?.remotes.length
                                  ? ` · ${saved.remotes.map((r) => r.name).join(" / ")}`
                                  : " "}
                            </small>
                          </button>
                          <div className="backup-inline">
                            {status === "available" && (
                              <button
                                className="ghost tiny"
                                disabled={busy || !chosen}
                                onClick={() => void link(row, first)}
                              >
                                添加 {chosen || "远端"}
                              </button>
                            )}
                            {status === "review" && (
                              <button
                                className="ghost tiny"
                                onClick={() => setOpenRow(expanded ? null : row.path)}
                              >
                                核对
                              </button>
                            )}
                            <button
                              className="ghost tiny"
                              disabled={busy}
                              onClick={() => {
                                setError("");
                                setRestore(row);
                              }}
                            >
                              克隆恢复
                            </button>
                            <button
                              className="ghost tiny"
                              disabled={busy || serverRunning || row.relativePath === "."}
                              title={
                                serverRunning
                                  ? "请先停止 Git 服务"
                                  : row.relativePath === "."
                                    ? "请添加上级目录后转换"
                                    : "原路径不变，保留旧仓库"
                              }
                              onClick={() => void convert(row)}
                            >
                              {row.bare ? "转为带工作区" : "转为裸仓库"}
                            </button>
                          </div>
                        </div>
                        {expanded && (
                          <div className="catalog-expanded">
                            <code title={row.path}>{shortenPath(row.path, home)}</code>
                            {row.relations.map((match) => (
                              <div className="catalog-match" key={`${match.repoId}:${match.remote}`}>
                                <span title={match.path}>
                                  <strong>{match.remote || match.name}</strong> ·{" "}
                                  {shortenPath(match.path, home)}
                                  <small>
                                    {!match.verified
                                      ? match.remote
                                        ? "读取和推送地址不一致，请核对本地远端"
                                        : "仅名称相似，未确认提交关系"
                                      : !match.remote
                                        ? "已核对提交关系"
                                        : match.bound
                                          ? "已关联，读写地址一致"
                                          : "读写地址一致，需确认跨设备关联"}
                                  </small>
                                </span>
                                {match.verified && (!match.bound || match.remote !== chosen) && (
                                  <button
                                    className="ghost tiny"
                                    disabled={busy || !chosen}
                                    onClick={() => void link(row, match)}
                                  >
                                    {match.remote && !match.bound
                                      ? `确认 ${match.remote}`
                                      : `添加 ${chosen}`}
                                  </button>
                                )}
                              </div>
                            ))}
                            {!row.relations.length && <span>未在本机索引中发现对应仓库。</span>}
                            <div className="backup-inline">
                              {row.relations.length > 0 && (
                                <label>
                                  关联远端名{" "}
                                  <input
                                    className="backup-search"
                                    disabled={busy}
                                    value={remoteName}
                                    onChange={(e) => setRemoteName(e.currentTarget.value)}
                                  />
                                </label>
                              )}
                              {!row.bare && <ReceiveSetting sourceId={source.id} path={row.path} />}
                              {row.indexed && <span>此工作区已加入索引</span>}
                              {!row.indexed && !row.matchedRepoId && !row.bare && (
                                <button
                                  className="ghost tiny"
                                  disabled={busy}
                                  onClick={() =>
                                    void run(async () => {
                                      if (await onIndexPath(row.path)) return "已将工作区加入索引";
                                    })
                                  }
                                >
                                  加入索引
                                </button>
                              )}
                            </div>
                          </div>
                        )}
                      </article>
                    );
                  }}
                </BackupRows>
              )}
            </>
          ) : (
            <p className="settings-note">这个位置暂未发现可用仓库。请检查目录层级和云盘同步状态。</p>
          )}
        </>
      )}
    </section>
  );
}
interface ActionProps {
  home: string;
  report: BackupSourceReport;
  run: Run;
  busy: boolean;
}

function ManifestPlan({ home, report, run, busy }: ActionProps) {
  const [include, setInclude] = useState(true);
  const [keepMissing, setKeepMissing] = useState(true);
  const options = { includeRemotes: include, keepMissing };
  const [plan, setPlan] = useState<ManifestPreview | null>(null);
  const update = Boolean(report.manifest.revision);
  const preview = () =>
    run(async () => {
      setPlan(null);
      setPlan(await api.previewBackupManifest(report.source.id, options));
    });
  const save = () =>
    run(async () => {
      if (!plan) return;
      const ok = await confirm(
        [
          `${update ? "替换已有" : "写入"} repoloom.json？`,
          report.source.path,
          "",
          `${plan.total} 个仓库，${plan.withRemotes} 个带原站远端。`,
          "能读取此目录的人也能看到清单中的项目名称和远端地址。",
          !include && update ? "已有清单中的远端及跟踪设置将一并移除。" : "",
        ]
          .filter(Boolean)
          .join("\n"),
        {
          title: "保存备份清单",
          kind: "warning",
          okLabel: update ? "更新清单" : "写入清单",
          cancelLabel: "取消",
        },
      );
      if (!ok) return;
      await api.saveBackupManifest(report.source.id, options, plan.fingerprint);
      return `已保存 repoloom.json · ${plan.total} 个仓库，${plan.withRemotes} 个带远端。`;
    });
  return (
    <div className="catalog-form">
      <div className="catalog-info">
        <strong>repoloom.json</strong>
        <code title={report.source.path}>{shortenPath(report.source.path, home)}</code>
        <span>每个仓库记录相对路径、类型、默认分支与提交。仅在你确认后写入，后续需要手动更新。</span>
      </div>
      <label className="catalog-check">
        <input
          type="checkbox"
          disabled={busy}
          checked={include}
          onChange={(e) => {
            setInclude(e.currentTarget.checked);
            setPlan(null);
          }}
        />
        记录远端与默认分支的跟踪设置，优先读取已关联的本地开发仓
      </label>
      {update && include && (
        <label className="catalog-check">
          <input
            type="checkbox"
            checked={keepMissing}
            disabled={busy}
            onChange={(e) => {
              setKeepMissing(e.currentTarget.checked);
              setPlan(null);
            }}
          />
          沿用旧清单中本机没有的远端
        </label>
      )}
      <p className="settings-note">
        {include
          ? "跳过本地地址、含凭据的 URL、多个读取或推送地址等无法安全迁移的配置。备份盘上的地址由新设备重新确定。请检查私有仓库名称和主机名。"
          : "只保存目录和版本信息。此清单无法恢复原站远端。"}
      </p>
      {plan && (
        <>
          <div className="catalog-info">
            <strong>
              {plan.total} 个仓库 · {plan.withRemotes} 个含远端 · {plan.total - plan.withRemotes}{" "}
              个仅仓库信息
            </strong>
            {plan.skippedRemotes > 0 && <span>已排除 {plan.skippedRemotes} 项不适合迁移的远端。</span>}
            {plan.changes.length > 0 && (
              <details className="catalog-warn" open>
                <summary>请核对 {plan.changes.length} 项远端与分支设置</summary>
                <div className="catalog-changes">
                  {plan.changes.map((change, i) => (
                    <div key={i}>{change}</div>
                  ))}
                </div>
              </details>
            )}
            {plan.conflicts.length > 0 && (
              <span className="catalog-warn">
                本机多个副本的远端不一致，未自动选择 · {plan.conflicts.join("、")}
              </span>
            )}
          </div>
          <pre className="catalog-json" tabIndex={0} aria-label="JSON 清单预览">
            {plan.json}
          </pre>
        </>
      )}
      <div className="catalog-actions">
        <button
          className={plan ? "ghost tiny" : "primary"}
          disabled={busy}
          onClick={() => void preview()}
        >
          {plan ? "重新预览" : "预览 JSON"}
        </button>
        {plan && (
          <button className="primary" disabled={busy} onClick={() => void save()}>
            {update ? "确认更新清单" : "确认写入清单"}
          </button>
        )}
      </div>
    </div>
  );
}

function RestorePanel({
  home,
  row,
  report,
  run,
  busy,
  onIndexPath,
}: ActionProps & Pick<Props, "onIndexPath"> & { row: SourceRepo }) {
  const current = currentSnapshot(row);
  const saved = current ?? (row.previousSnapshot ? row.saved : null);
  const [selected, setSelected] = useState<string[]>(() => current?.remotes.map((r) => r.name) ?? []);
  const [pull, setPull] = useState(current?.tracking?.remote ?? "");
  const [push, setPush] = useState(current?.pushRemote ?? "");
  const [index, setIndex] = useState(true);
  const [parent, setParent] = useState("");
  const { pullRemote, pushRemote, branch } = restoreTracking(row, selected, pull, push);
  const pick = () =>
    run(async () => {
      const folder = await open({ directory: true, multiple: false, title: "选择恢复到哪个目录" });
      if (typeof folder === "string") setParent(folder);
    });
  const restore = () =>
    run(async () => {
      if (!parent) return;
      const ok = await confirm(
        [
          `从 ${row.name} 恢复到新目录？`,
          parent,
          "",
          `backup · ${row.path}`,
          ...(saved?.remotes ?? [])
            .filter((r) => selected.includes(r.name))
            .map((r) => `${r.name} · ${r.url}${r.pushUrl ? `\n推送 · ${r.pushUrl}` : ""}`),
          "",
          pullRemote ? `${row.branch} 将跟踪 ${pullRemote}/${branch}。` : "不设置跟踪分支。",
          pushRemote ? `推送远端 · ${pushRemote}` : "禁用无参数推送。",
          "只从本地备份克隆。请确认以上地址可信，遇到同名目录会停止。",
        ].join("\n"),
        { title: "确认恢复", kind: "info", okLabel: "克隆恢复", cancelLabel: "取消" },
      );
      if (!ok) return;
      const path = await api.cloneFromSource(report.source.id, {
        path: row.path,
        expectedHead: row.head,
        destParent: parent,
        revision: report.manifest.revision,
        remotes: selected,
        pullRemote,
        pushRemote,
      });
      let msg = `已恢复到 ${shortenPath(path, home)}。远端 · ${["backup", ...selected].join("、")}。`;
      if (pullRemote) msg += `核对来源后可执行 git fetch ${pullRemote}。`;
      if (!pushRemote) msg += "未指定推送远端，已在副本中配置 push.default=nothing。";
      if (index) {
        try {
          if (!(await onIndexPath(path))) msg += "请核对本地索引。";
        } catch (reason) {
          msg += `加入索引失败，${String(reason)}`;
        }
      }
      return msg;
    });
  return (
    <div className="catalog-form">
      <div className="catalog-info">
        <strong>
          backup · {row.branch ?? "分离的 HEAD"} · {row.head?.slice(0, 12) ?? "暂无提交"}
        </strong>
        <code title={row.path}>{shortenPath(row.path, home)}</code>
        <span>
          只克隆已提交的内容，不会连接原站。未提交的文件、子模块内容和独立 LFS 对象需要另行恢复。
        </span>
      </div>
      {row.previousSnapshot && (
        <p className="catalog-warn">
          备份比清单更新，已核对旧提交属于当前历史。远端默认不选中，请重新确认地址。
        </p>
      )}
      {saved?.remotes.length ? (
        <>
          <div className="catalog-tools">
            <strong>从清单添加远端</strong>
            <button
              className="ghost tiny"
              disabled={busy}
              onClick={() => setSelected(selected.length ? [] : saved.remotes.map((r) => r.name))}
            >
              {selected.length ? "只保留 backup" : "选择全部远端"}
            </button>
          </div>
          <div className="catalog-remotes">
            {saved.remotes.map((r) => (
              <label className="catalog-check" key={r.name}>
                <input
                  type="checkbox"
                  checked={selected.includes(r.name)}
                  disabled={busy}
                  onChange={(e) =>
                    setSelected(
                      e.currentTarget.checked
                        ? [...selected, r.name]
                        : selected.filter((n) => n !== r.name),
                    )
                  }
                />
                <b>{r.name}</b>
                <span>
                  <code>{r.url}</code>
                  {r.pushUrl && <code>推送 · {r.pushUrl}</code>}
                </span>
              </label>
            ))}
          </div>
          {selected.length > 0 && row.branch && (
            <div className="backup-grid">
              <label className="field">
                <span>拉取与跟踪 · {row.branch}</span>
                <select
                  value={pullRemote ?? ""}
                  onChange={(e) => setPull(e.currentTarget.value)}
                  disabled={busy}
                >
                  <option value="">不设置上游</option>
                  {selected.map((name) => (
                    <option key={name} value={name}>
                      {name}/{name === saved.tracking?.remote ? saved.tracking.branch : row.branch}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field">
                <span>推送远端 · {row.branch}</span>
                <select
                  value={pushRemote ?? ""}
                  onChange={(e) => setPush(e.currentTarget.value)}
                  disabled={busy}
                >
                  <option value="">不默认推送</option>
                  {selected.map((name) => (
                    <option key={name}>{name}</option>
                  ))}
                </select>
              </label>
            </div>
          )}
        </>
      ) : (
        <p className="settings-note">
          {row.saved && !saved
            ? "备份与清单的类型、分支或提交不一致，已停用远端导入。"
            : "未找到可以恢复的原站远端。"}
          仍可从 backup 克隆。
        </p>
      )}
      <p className="settings-note">
        {pullRemote ? `首次 fetch 后可比较与 ${pullRemote}/${branch} 的进度。` : "未设置上游。"}
        {pushRemote
          ? `当前分支将推送到 ${pushRemote}，请确认写入权限。`
          : "仅允许显式推送，副本将设置 push.default=nothing。"}
      </p>
      <div className="catalog-destination">
        <code title={parent}>{parent ? shortenPath(parent, home) : "请选择备份位置之外的父目录"}</code>
        <button className="ghost tiny" disabled={busy} onClick={() => void pick()}>
          <Icon name="folder" size={13} />
          选择目录
        </button>
      </div>
      <div className="catalog-actions">
        <label className="catalog-check">
          <input
            type="checkbox"
            checked={index}
            disabled={busy}
            onChange={(e) => setIndex(e.currentTarget.checked)}
          />
          恢复后加入本地索引
        </label>
        <button className="primary" disabled={busy || !parent} onClick={() => void restore()}>
          确认恢复
        </button>
      </div>
    </div>
  );
}
