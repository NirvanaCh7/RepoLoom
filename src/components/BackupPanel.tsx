import { useEffect, useMemo, useRef, useState } from "react";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, onBackupProgress } from "../api";
import { backupTargetLabels, checkoutSetting, prepareBackup } from "../backup";
import type {
  BackupRepo,
  BackupReport,
  BackupTargetKind,
  BackupSource,
  BackupSourceReport,
  BackupProgress,
  GitServerStatus,
} from "../types";
import { formatBytes, shortenPath } from "../utils";
import { Icon } from "./Icon";
import { RepoPagination } from "./RepoPagination";
import { BackupResults, BackupRows, PAGE_SIZE, ReceiveSetting } from "./BackupResults";

type Tab = "backup" | "sources" | "server";

interface BackupPanelProps {
  home: string;
  onClose: () => void;
  onChanged: () => void;
  onIndexPath: (path: string) => Promise<number>;
  notify: (message: string, kind?: "error" | "ok") => void;
}

const SERVER_NAME_KEY = "repoloom.server.name";

export function BackupPanel({
  home,
  onClose,
  onChanged,
  onIndexPath,
  notify,
}: BackupPanelProps) {
  const [tab, setTab] = useState<Tab>("backup");
  const [sources, setSources] = useState<BackupSource[]>([]);
  const [sourceId, setSourceId] = useState<number | null>(null);
  const [repos, setRepos] = useState<BackupRepo[]>([]);
  const [checked, setChecked] = useState<Set<number>>(new Set());
  const [loading, setLoading] = useState(true);

  const [query, setQuery] = useState("");
  const [offset, setOffset] = useState(0);
  const [targetKind, setTargetKind] = useState<BackupTargetKind>("bare");
  const worktree = targetKind === "worktree";
  const [remoteName, setRemoteName] = useState("backup");
  const [pushEnabled, setPushEnabled] = useState(true);
  const [pushAll, setPushAll] = useState(true);
  const [pushTags, setPushTags] = useState(false);
  const [updateExisting, setUpdateExisting] = useState(true);
  const [convertNonBare, setConvertNonBare] = useState(false);
  const [adoptExisting, setAdoptExisting] = useState(false);

  const [running, setRunning] = useState(false);
  const [stopping, setStopping] = useState(false);
  const backupForm = useRef<HTMLDivElement>(null);
  const [progress, setProgress] = useState<BackupProgress | null>(null);
  const [report, setReport] = useState<BackupReport | null>(null);

  const outcome = useRef<HTMLDivElement>(null);
  const [newName, setNewName] = useState("");
  const [newPath, setNewPath] = useState("");
  const [sourceReport, setSourceReport] = useState<BackupSourceReport | null>(null);
  const [reportLoading, setReportLoading] = useState(false);
  const [reportRevision, setReportRevision] = useState(0);
  const refreshReport = () => setReportRevision((revision) => revision + 1);

  const [serverName, setServerName] = useState(() => {
    try {
      return localStorage.getItem(SERVER_NAME_KEY) || "RepoLoom Git";
    } catch {
      return "RepoLoom Git";
    }
  });
  const [serverBind, setServerBind] = useState("127.0.0.1");
  const [serverPort, setServerPort] = useState("9418");
  const [allowWrite, setAllowWrite] = useState(false);
  const [server, setServer] = useState<GitServerStatus | null>(null);
  const [serverBusy, setServerBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    Promise.all([
      api.listBackupSources(),
      api.listBackupRepos(),
    ])
      .then(([list, repoList]) => {
        if (!alive) return;
        setSources(list);
        setSourceId(list[0]?.id ?? null);
        setRepos(repoList);
        setChecked(new Set(repoList.map((repo) => repo.id)));
      })
      .catch((error) => notify(String(error), "error"))
      .finally(() => {
        if (alive) setLoading(false);
      });
    api.gitServerStatus().then(setServer).catch(() => {});
    return () => {
      alive = false;
    };
  }, [notify]);

  useEffect(() => {
    setAdoptExisting(false);
    setConvertNonBare(false);
  }, [sourceId, targetKind, remoteName]);

  useEffect(() => {
    if (tab !== "sources" || sourceId == null) return;
    let current = true;
    setReportLoading(true);
    setSourceReport(null);
    api
      .backupSourceReport(sourceId)
      .then((result) => { if (current) setSourceReport(result); })
      .catch((error) => { if (current) notify(String(error), "error"); })
      .finally(() => { if (current) setReportLoading(false); });
    return () => { current = false; };
  }, [tab, sourceId, reportRevision, notify]);

  useEffect(() => {
    if (running || report) outcome.current?.scrollIntoView({ block: "nearest" });
  }, [running, report]);

  const filtered = useMemo(() => {
    const text = query.trim().toLowerCase();
    if (!text) return repos;
    return repos.filter((repo) =>
      repo.name.toLowerCase().includes(text) || repo.path.toLowerCase().includes(text),
    );
  }, [query, repos]);

  const selected = useMemo(
    () => repos.filter((repo) => checked.has(repo.id)),
    [repos, checked],
  );
  const selectedBytes = useMemo(
    () => selected.reduce((total, repo) => total + repo.sizeBytes, 0),
    [selected],
  );
  const currentSource = sources.find((source) => source.id === sourceId) ?? null;

  const toggle = (id: number) => {
    setChecked((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const addSource = async () => {
    if (!newPath) {
      notify("先选择一个目录", "error");
      return;
    }
    try {
      const added = await api.addBackupSource(newName, newPath);
      setSources((list) => [...list.filter((item) => item.id !== added.id), added]);
      setSourceId(added.id);
      setNewName("");
      setNewPath("");
      setTab("sources");
      notify(`已添加备份源「${added.name}」`);
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const pickSourcePath = async () => {
    const picked = await open({ directory: true, multiple: false, title: "选择备份源目录" });
    if (typeof picked === "string") setNewPath(picked);
  };

  const removeSource = async (source: BackupSource) => {
    const ok = await confirm(
      `移除备份源「${source.name}」的登记？\n\n只删除 RepoLoom 里的记录，磁盘上的仓库和远端配置都会保留。`,
      { title: "移除备份源", kind: "warning", okLabel: "移除", cancelLabel: "取消" },
    );
    if (!ok) return;
    try {
      await api.removeBackupSource(source.id);
      const list = sources.filter((item) => item.id !== source.id);
      setSources(list);
      if (sourceId === source.id) setSourceId(list[0]?.id ?? null);
      notify("已移除备份源登记");
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const selectAgain = (ids: number[]) => {
    setChecked(new Set(ids));
    setQuery("");
    setOffset(0);
    backupForm.current?.scrollTo({ top: 0 });
  };

  const stopBackup = async () => {
    setStopping(true);
    try {
      if (!(await api.cancelBackup())) setStopping(false);
    } catch (error) {
      setStopping(false);
      notify(String(error), "error");
    }
  };

  const runBackup = async () => {
    if (sourceId == null) {
      notify("先添加并选择一个备份源", "error");
      return;
    }
    if (selected.length === 0) {
      notify("至少选择一个仓库", "error");
      return;
    }
    if (!currentSource || !remoteName.trim()) {
      notify("请选择备份源并填写远端名称", "error");
      return;
    }
    const { request, confirmation } = prepareBackup({
      source: currentSource,
      selected,
      targetKind,
      remoteName,
      pushEnabled,
      pushAll,
      pushTags,
      updateExisting,
      convertNonBare,
      adoptExisting,
    });
    let unlisten: UnlistenFn | undefined;
    try {
      const ok = await confirm(confirmation, {
        title: "开始备份", kind: "warning", okLabel: "开始", cancelLabel: "取消",
      });
      if (!ok) return;
      unlisten = await onBackupProgress(setProgress);
      setRunning(true);
      setStopping(false);
      setReport(null);
      setProgress(null);
      const result = await api.applyBackup(request);
      setReport(result);
      onChanged();
      setSourceReport(null);
      const done = result.pendingRepoIds.length
        ? `已停止 · 未处理 ${result.pendingRepoIds.length}`
        : "备份完成";
      notify(
        `${done} · 推送 ${result.pushed} · 已是最新 ${result.upToDate} · 跳过 ${result.skipped} · 失败 ${result.failed}`,
        result.failed > 0 ? "error" : "ok",
      );
    } catch (error) {
      notify(String(error), "error");
    } finally {
      unlisten?.();
      setRunning(false);
      setStopping(false);
    }
  };

  const adoptSourceRepo = async (path: string) => {
    try {
      const added = await onIndexPath(path);
      if (added > 0) notify("已加入监控索引");
      refreshReport();
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const cloneSourceRepo = async (path: string) => {
    if (sourceId == null) return;
    const parent = await open({ directory: true, multiple: false, title: "选择克隆到哪个目录" });
    if (typeof parent !== "string") return;
    try {
      const cloned = await api.cloneFromSource(sourceId, path, parent);
      notify(`已克隆到 ${shortenPath(cloned, home)}`);
      await onIndexPath(cloned);
      refreshReport();
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const startServer = async () => {
    if (sourceId == null) return;
    const port = Number.parseInt(serverPort, 10);
    if (!Number.isFinite(port) || port < 1 || port > 65535) {
      notify("端口需在 1–65535 之间", "error");
      return;
    }

    const host = serverBind.trim().toLowerCase();
    const loopback = host === "127.0.0.1" || host === "localhost" || host === "::1";
    if (!loopback || allowWrite) {
      const reach = loopback ? "本机其他进程或用户" : "同一网络内任何人";
      const message = allowWrite
        ? `即将把 Git 服务监听在 ${serverBind}，并允许 push。\n\ngit:// 没有认证，${reach}都能向所选备份源中的 bare 仓库推送或改写内容。\n\n确定要开放写权限吗？`
        : `即将把 Git 服务监听在 ${serverBind}。\n\ngit:// 没有认证，${reach}都能读取所选备份源中的 bare 仓库。\n\n确定要开放非回环地址访问吗？`;
      const ok = await confirm(message, {
        title: allowWrite ? "开放 Git 写权限" : "开放局域网访问",
        kind: "warning",
        okLabel: "仍然启动",
        cancelLabel: "取消",
      });
      if (!ok) return;
    }

    setServerBusy(true);
    try {
      try {
        localStorage.setItem(SERVER_NAME_KEY, serverName);
      } catch {
        // Name persistence is optional.
      }
      const status = await api.startGitServer({
        sourceId,
        name: serverName,
        bind: serverBind,
        port,
        allowWrite,
      });
      setServer(status);
      notify(`Git 服务已启动 · ${status.bind}:${status.port}`);
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setServerBusy(false);
    }
  };

  const stopServer = async () => {
    setServerBusy(true);
    try {
      setServer(await api.stopGitServer());
      notify("Git 服务已停止");
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setServerBusy(false);
    }
  };

  return (
    <>
      <div className="modal-backdrop" onClick={running ? undefined : onClose} />
      <div className="modal backup-modal" role="dialog" aria-modal="true" aria-label="备份与 Git 服务">
        <header className="modal-head">
          <div className="backup-head">
            <span className="backup-mark">
              <Icon name="backup" size={18} />
            </span>
            <div>
              <h2>备份与 Git 服务</h2>
              <p>将已提交的分支和标签备份到本地磁盘或已挂载的网络盘</p>
            </div>
          </div>
          <button className="icon-btn close" onClick={onClose} disabled={running} title="关闭">
            <Icon name="close" size={16} />
          </button>
        </header>

        <div className="backup-tabs">
          {(
            [
              ["backup", "批量备份"],
              ["sources", "备份源"],
              ["server", "Git 服务"],
            ] as Array<[Tab, string]>
          ).map(([value, label]) => (
            <button
              key={value}
              className={tab === value ? "backup-tab active" : "backup-tab"}
              onClick={() => setTab(value)}
              disabled={running}
            >
              {label}
            </button>
          ))}
        </div>

        {tab === "backup" && (
          <div className="modal-body backup-body" ref={backupForm}>
            <section className="backup-section">
              <div className="backup-grid backup-config">
                <label className="field">
                  <span>备份源</span>
                  <select
                    value={sourceId ?? ""}
                    onChange={(event) => setSourceId(Number(event.target.value))}
                    disabled={running || sources.length === 0}
                  >
                    {sources.length === 0 && <option value="">还没有备份源</option>}
                    {sources.map((source) => (
                      <option key={source.id} value={source.id}>
                        {source.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field">
                  <span>远端名称</span>
                  <input
                    value={remoteName}
                    onChange={(event) => setRemoteName(event.target.value)}
                    disabled={running}
                    spellCheck={false}
                  />
                </label>
                <div className="field">
                  <span>目标类型</span>
                  <div className="backup-kind" role="radiogroup" aria-label="目标类型" aria-describedby="backup-kind-note">
                    {(["bare", "worktree"] as const).map((kind) => (
                      <label key={kind}>
                        <input
                          type="radio"
                          name="backup-kind"
                          value={kind}
                          checked={targetKind === kind}
                          onChange={() => setTargetKind(kind)}
                          disabled={running}
                        />
                        <span>{backupTargetLabels[kind]}</span>
                      </label>
                    ))}
                  </div>
                </div>
              </div>
              {currentSource && (
                <p className="settings-note path-note" title={currentSource.path}>
                  {shortenPath(currentSource.path, home)}
                </p>
              )}
              <p className="backup-kind-note" id="backup-kind-note" aria-live="polite">
                {worktree ? (
                  <>
                    在目标仓库设置 <code>{checkoutSetting}</code>，允许推送到已检出的分支并同步文件。
                    <br />
                    新建到「仓库名/」。推送其他分支不会切换目标的当前分支。
                  </>
                ) : (
                  "新建到「仓库名.git/」，只保存 Git 数据，适合克隆和通过 Git 服务共享。"
                )}
              </p>
              {sources.length === 0 && (
                <button className="ghost tiny" onClick={() => setTab("sources")}>
                  <Icon name="plus" size={13} />
                  先添加备份源
                </button>
              )}
            </section>

            <section className="backup-section">
              <header className="backup-section-head">
                <div>
                  <span>仓库</span>
                  <span className="count">
                    {checked.size === repos.length ? `全部 ${repos.length}` : `已选 ${checked.size}`}
                  </span>
                </div>
                <div className="backup-inline">
                  <input
                    type="search"
                    className="backup-search"
                    aria-label="查找待备份仓库"
                    placeholder="搜索名称或路径"
                    value={query}
                    onChange={(event) => {
                      setQuery(event.target.value);
                      setOffset(0);
                    }}
                    disabled={running}
                  />
                  <button
                    className="ghost tiny"
                    onClick={() => setChecked(new Set(filtered.map((repo) => repo.id)))}
                    disabled={running}
                  >
                    {query.trim() ? "只选匹配项" : "全选"}
                  </button>
                  <button className="ghost tiny" onClick={() => setChecked(new Set())} disabled={running}>
                    清空
                  </button>
                </div>
              </header>
              <div className="backup-repo-list" key={offset + ":" + query}>
                {loading && <p className="settings-note">正在读取仓库…</p>}
                {!loading && repos.length === 0 && <p className="settings-note">没有在管仓库。</p>}
                {repos.length > 0 && filtered.length === 0 && <p className="settings-note">没有符合条件的仓库。</p>}
                {filtered.slice(offset, offset + PAGE_SIZE).map((repo) => (
                  <label key={repo.id} className="backup-repo-row">
                    <input
                      type="checkbox"
                      checked={checked.has(repo.id)}
                      onChange={() => toggle(repo.id)}
                      disabled={running}
                    />
                    <span className="backup-repo-main">
                      <span className="backup-repo-name">{repo.name}</span>
                      <span className="backup-repo-path">{shortenPath(repo.path, home)}</span>
                    </span>
                    <span className="backup-repo-branch">{repo.branch ?? "detached"}</span>
                    <span className="backup-repo-size">{formatBytes(repo.sizeBytes)}</span>
                  </label>
                ))}
              </div>
              <RepoPagination
                total={filtered.length}
                offset={offset}
                pageSize={PAGE_SIZE}
                onChange={setOffset}
                loading={running}
              />
            </section>

            <section className="backup-section">
              <header className="backup-section-head">
                <span>推送与目标</span>
              </header>
              <div className="backup-options">
                <label className="option-row">
                  <input
                    type="checkbox"
                    checked={pushEnabled}
                    onChange={(event) => setPushEnabled(event.target.checked)}
                    disabled={running}
                  />
                  <span>
                    建好远端后立即推送
                    <small>取消后仅配置远端，不传输提交</small>
                  </span>
                </label>
                <label className="option-row">
                  <input
                    type="checkbox"
                    checked={pushAll}
                    onChange={(event) => setPushAll(event.target.checked)}
                    disabled={running || !pushEnabled}
                  />
                  <span>
                    推送全部分支
                    <small>取消则只推当前分支</small>
                  </span>
                </label>
                <label className="option-row">
                  <input
                    type="checkbox"
                    checked={pushTags}
                    onChange={(event) => setPushTags(event.target.checked)}
                    disabled={running || !pushEnabled}
                  />
                  <span>
                    同时推送标签
                    <small>随分支一起推送，不覆盖已有同名标签</small>
                  </span>
                </label>
                <label className="option-row">
                  <input
                    type="checkbox"
                    checked={updateExisting}
                    onChange={(event) => setUpdateExisting(event.target.checked)}
                    disabled={running}
                  />
                  <span>
                    复用已有同名远端
                    <small>仅限所选备份源内的单一本地地址</small>
                  </span>
                </label>
                {!worktree && (
                  <label className="option-row">
                    <input
                      type="checkbox"
                      checked={convertNonBare}
                      onChange={(event) => setConvertNonBare(event.target.checked)}
                      disabled={running}
                    />
                    <span>
                      允许将非裸仓库转换为 bare
                      <small>原工作区会改名保留，选择带工作区时无需转换</small>
                    </span>
                  </label>
                )}
                <label className="option-row">
                  <input
                    type="checkbox"
                    checked={adoptExisting}
                    onChange={(event) => setAdoptExisting(event.target.checked)}
                    disabled={running}
                  />
                  <span>
                    {worktree ? "复用未标记的非裸仓库" : "复用未标记的 bare 仓库"}
                    <small>
                      {worktree
                        ? "写入来源标记并启用 updateInstead，请先核对目标"
                        : "写入来源标记，已属于其他仓库的目标会跳过"}
                    </small>
                  </span>
                </label>
                {worktree && (
                  <p className="backup-guard">
                    目标有未提交改动时跳过。已有 bare 远端可保留，另取远端名即可并存。
                  </p>
                )}
              </div>
            </section>

            <div ref={outcome} className="backup-outcome" aria-live="polite">
              {running && !progress && <p className="settings-note">正在准备备份…</p>}
              {running && progress && (
                <div className="backup-progress">
                  <div className="backup-progress-head">
                    <span>
                      已处理 {progress.index}/{progress.total}
                    </span>
                    <span className={progress.status}>{progress.repoName}</span>
                  </div>
                  <div className="backup-bar">
                    <span style={{ width: `${(progress.index / Math.max(1, progress.total)) * 100}%` }} />
                  </div>
                  <p className="settings-note">{progress.message}</p>
                </div>
              )}

              {report && <BackupResults report={report} home={home} onSelect={selectAgain} />}
            </div>
          </div>
        )}

        {tab === "sources" && (
          <div className="modal-body backup-body">
            <section className="backup-section">
              <header className="backup-section-head">
                <span>添加备份源</span>
              </header>
              <div className="backup-grid">
                <label className="field">
                  <span>名称</span>
                  <input
                    value={newName}
                    onChange={(event) => setNewName(event.target.value)}
                    placeholder="例如 Seafile / 移动硬盘"
                    spellCheck={false}
                  />
                </label>
                <label className="field">
                  <span>目录</span>
                  <div className="path-picker">
                    <input
                      value={newPath}
                      onChange={(event) => setNewPath(event.target.value)}
                      placeholder="本地目录或挂载的网络盘"
                      spellCheck={false}
                    />
                    <button className="ghost tiny" onClick={() => void pickSourcePath()}>
                      选择
                    </button>
                  </div>
                </label>
              </div>
              <div className="backup-inline">
                <button className="primary" onClick={() => void addSource()}>
                  <Icon name="plus" size={14} />
                  添加备份源
                </button>
                <span className="settings-note">添加时会做一次写入探测。</span>
              </div>
            </section>

            <section className="backup-section">
              <header className="backup-section-head">
                <span>已登记的源</span>
                <span className="count">{sources.length}</span>
              </header>
              {sources.length === 0 && <p className="settings-note">还没有备份源。</p>}
              {sources.length > 0 && (
                <ul className="source-list">
                  {sources.map((source) => (
                    <li key={source.id}>
                      <button
                        className={source.id === sourceId ? "source-main active" : "source-main"}
                        onClick={() => setSourceId(source.id)}
                      >
                        <span className="source-name">{source.name}</span>
                        <span className="source-path" title={source.path}>
                          {shortenPath(source.path, home)}
                        </span>
                      </button>
                      <button
                        className="ghost tiny danger"
                        onClick={() => void removeSource(source)}
                      >
                        移除
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>

            {currentSource && (
              <section className="backup-section">
                <header className="backup-section-head">
                  <div>
                    <span>{currentSource.name} 的关系</span>
                    {sourceReport && (
                      <span className="count">
                        {sourceReport.matched} 已匹配 · {sourceReport.unmatched} 未监控
                      </span>
                    )}
                  </div>
                  <button
                    className="ghost tiny"
                    onClick={refreshReport}
                    disabled={reportLoading}
                  >
                    <Icon name="refresh" size={12} />
                    {reportLoading ? "检查中…" : "重新检查"}
                  </button>
                </header>
                {sourceReport && (
                  <p className="settings-note">
                    该备份源内共 {sourceReport.repos.length} 个仓库，另有 {sourceReport.monitoredWithoutSource} 个在管仓库未关联此备份源。
                  </p>
                )}
                {sourceReport && sourceReport.repos.length > 0 && (
                  <BackupRows items={sourceReport.repos} className="source-repo-list">
                    {(item) => (
                      <div key={item.path} className="source-repo">
                        <span className={`backup-dot ${item.matchedRepoId ? "ok" : "skip"}`} />
                        <div className="source-repo-main">
                          <span className="backup-result-name">{item.name}</span>
                          <span className="backup-result-target" title={item.path}>
                            {shortenPath(item.path, home)}
                          </span>
                          <span className="settings-note">
                            {backupTargetLabels[item.bare ? "bare" : "worktree"]}
                            {item.branch && ` · ${item.branch}`}
                            {item.matchedRepoPath
                              ? ` · 已监控：${shortenPath(item.matchedRepoPath, home)}`
                              : " · 监控列表中没有对应仓库"}
                          </span>
                          {!item.bare && <ReceiveSetting sourceId={sourceReport.source.id} path={item.path} />}
                        </div>
                        <div className="backup-inline">
                          {!item.matchedRepoId && !item.bare && (
                            <button
                              className="ghost tiny"
                              onClick={() => void adoptSourceRepo(item.path)}
                            >
                              加入索引
                            </button>
                          )}
                          <button
                            className="ghost tiny"
                            title="克隆已提交的内容到新目录"
                            onClick={() => void cloneSourceRepo(item.path)}
                          >
                            克隆
                          </button>
                        </div>
                      </div>
                    )}
                  </BackupRows>
                )}
                {!sourceReport && !reportLoading && (
                  <p className="settings-note">
                    点击“重新检查”核对备份源内各仓库与监控仓库的远端关系。
                  </p>
                )}
              </section>
            )}
          </div>
        )}

        {tab === "server" && (
          <div className="modal-body backup-body">
            <section className="backup-section">
              <header className="backup-section-head">
                <span>启动本地 Git 服务</span>
                {server?.running && <span className="status-pill ok">运行中</span>}
              </header>
              <div className="backup-grid">
                <label className="field">
                  <span>服务名称</span>
                  <input
                    value={serverName}
                    onChange={(event) => setServerName(event.target.value)}
                    placeholder="例如 Seafile / RepoLoom Git"
                    spellCheck={false}
                  />
                </label>
                <label className="field">
                  <span>备份源</span>
                  <select
                    value={sourceId ?? ""}
                    onChange={(event) => setSourceId(Number(event.target.value))}
                    disabled={server?.running}
                  >
                    {sources.length === 0 && <option value="">还没有备份源</option>}
                    {sources.map((source) => (
                      <option key={source.id} value={source.id}>
                        {source.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field">
                  <span>监听</span>
                  <select
                    value={serverBind}
                    onChange={(event) => setServerBind(event.target.value)}
                    disabled={server?.running}
                  >
                    <option value="127.0.0.1">仅本机 127.0.0.1</option>
                    <option value="0.0.0.0">局域网 0.0.0.0</option>
                  </select>
                </label>
                <label className="field">
                  <span>端口</span>
                  <input
                    value={serverPort}
                    onChange={(event) => setServerPort(event.target.value)}
                    disabled={server?.running}
                    spellCheck={false}
                  />
                </label>
              </div>
              <label className="option-row">
                <input
                  type="checkbox"
                  checked={allowWrite}
                  onChange={(event) => setAllowWrite(event.target.checked)}
                  disabled={server?.running}
                />
                <span>
                  允许 push
                  <small>git:// 没有认证；关闭后只读。写权限请只在可信网络使用。</small>
                </span>
              </label>
              <p className="settings-note">
                服务仅共享启动时发现的裸仓库。新增裸仓库后请重启服务，带工作区的仓库仅在本地使用。
              </p>
              <div className="backup-inline">
                {!server?.running ? (
                  <button
                    className="primary"
                    onClick={() => void startServer()}
                    disabled={serverBusy || sourceId == null}
                  >
                    <Icon name="server" size={14} />
                    {serverBusy ? "启动中…" : "启动服务"}
                  </button>
                ) : (
                  <button
                    className="ghost danger"
                    onClick={() => void stopServer()}
                    disabled={serverBusy}
                  >
                    停止服务
                  </button>
                )}
                {server?.running && (
                  <span className="settings-note">
                    {server.name} · {server.bind}:{server.port} ·{" "}
                    {server.allowWrite ? "可读写" : "只读"}
                  </span>
                )}
              </div>
            </section>

            {server?.running && (
              <section className="backup-section">
                <header className="backup-section-head">
                  <span>克隆地址</span>
                  <span className="count">{server.urls.length}</span>
                </header>
                {server.urls.length === 0 && (
                  <p className="settings-note">源内还没有可导出的 bare 仓库。</p>
                )}
                <div className="server-url-list">
                  {server.urls.map((url) => (
                    <div key={url} className="server-url">
                      <code>{url}</code>
                      <button
                        className="icon-btn"
                        title="复制"
                        onClick={() => void navigator.clipboard.writeText(url).catch(() => {})}
                      >
                        <Icon name="copy" size={13} />
                      </button>
                    </div>
                  ))}
                </div>
              </section>
            )}
          </div>
        )}

        <footer className="modal-foot">
          {tab === "backup" ? (
            <>
              <span aria-live="polite">
                {stopping
                  ? "正在等待当前仓库完成，已完成的备份会保留"
                  : `已选 ${selected.length} / ${repos.length} 个仓库 · 本地占用 ${formatBytes(selectedBytes)}`}
              </span>
              {running && selected.length > 1 ? (
                <button className="ghost" onClick={() => void stopBackup()} disabled={stopping}>
                  {stopping ? "正在停止…" : "当前仓库完成后停止"}
                </button>
              ) : (
                <button
                  className="primary"
                  onClick={() => void runBackup()}
                  disabled={running || loading || !currentSource || !remoteName.trim() || selected.length === 0}
                >
                  <Icon name="backup" size={15} />
                  {running ? "备份中…" : `开始备份 · ${selected.length}`}
                </button>
              )}
            </>
          ) : (
            <>
              <span>移除备份源登记会保留磁盘上的仓库和远端设置</span>
              <button className="ghost tiny" onClick={onClose}>
                关闭
              </button>
            </>
          )}
        </footer>
      </div>
    </>
  );
}
