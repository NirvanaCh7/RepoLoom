import type { DoctorReport, Root, ScanProgress, Stats } from "../types";
import { BrandMark } from "./BrandMark";
import { Icon } from "./Icon";
import { shortenPath, timeAgo } from "../utils";

interface SidebarProps {
  roots: Root[];
  stats: Stats | null;
  doctor: DoctorReport | null;
  home: string;
  activeRootId: number | null;
  scanning: boolean;
  canceling: boolean;
  progress: ScanProgress | null;
  onSelectRoot: (id: number | null) => void;
  onAddRoot: () => void;
  onToggleRoot: (root: Root) => void;
  onRemoveRoot: (root: Root) => void;
  onScanAll: () => void;
  onCancelScan: () => void;
  onOpenDoctor: () => void;
  onOpenSettings: () => void;
  resetting: boolean;
  onResetData: () => void;
  onGithub: () => void;
  unread: number;
}

function progressText(progress: ScanProgress | null, home: string): string {
  if (!progress) return "正在准备扫描…";
  if (progress.phase === "discover") {
    return progress.root ? `发现中 · ${shortenPath(progress.root, home)}` : "发现中…";
  }
  if (progress.total > 0) {
    return `读取中 · ${progress.current}/${progress.total}`;
  }
  return "读取中…";
}

export function Sidebar({
  roots,
  stats,
  doctor,
  home,
  activeRootId,
  scanning,
  canceling,
  progress,
  onSelectRoot,
  onAddRoot,
  onToggleRoot,
  onRemoveRoot,
  onScanAll,
  onCancelScan,
  onOpenDoctor,
  onOpenSettings,
  resetting,
  onResetData,
  onGithub,
  unread,
}: SidebarProps) {
  const percent =
    scanning && progress && progress.total > 0
      ? Math.min(100, Math.round((progress.current / progress.total) * 100))
      : scanning
        ? 8
        : 0;

  const envStatus = !doctor
    ? "unknown"
    : doctor.missing > 0 || doctor.checks.some((check) => check.status === "error")
      ? "missing"
      : doctor.warnings > 0 ? "warn" : "ok";
  const envLabel =
    envStatus === "missing" ? "环境异常" : envStatus === "warn" ? "环境注意" : envStatus === "ok" ? "环境就绪" : "环境检测";

  return (
    <aside className="sidebar">
      <div className="brand">
        <BrandMark className="brand-mark" />
        <div className="brand-text">
          <h1>RepoLoom</h1>
          <p>本地 Git 仓库索引</p>
        </div>
        <button
          className="theme-toggle"
          onClick={onOpenSettings}
          title="设置：外观、忽略名单、维护"
          aria-label="设置"
        >
          <Icon name="settings" size={15} />
        </button>
      </div>

      <button className="gh-switch" aria-label="GitHub 工作台" onClick={onGithub} disabled={resetting}>
        <Icon name="github" size={17} />
        <span>GitHub 工作台</span>
        {unread > 0 && <small className="gh-unread" title="关注动态未读">{unread}</small>}
        <Icon name="chevron" size={14} />
      </button>

      <div className="stat-strip">
        <div>
          <strong>{stats?.active ?? 0}</strong>
          <span>在管</span>
        </div>
        <div>
          <strong className={stats?.dirty ? "warn" : ""}>{stats?.dirty ?? 0}</strong>
          <span>有改动</span>
        </div>
        <div>
          <strong className={stats?.missing ? "danger" : ""}>{stats?.missing ?? 0}</strong>
          <span>缺失</span>
        </div>
      </div>

      <button
        className="primary block"
        title={scanning ? "取消本次扫描，保留原索引" : "深入检查所有已启用目录，包含子模块与嵌套仓库，最多 10 层"}
        onClick={scanning ? onCancelScan : onScanAll}
        disabled={canceling || (!scanning && !roots.some((root) => root.enabled))}
      >
        {scanning ? <span className="spinner" /> : <Icon name="scan" size={16} />}
        {canceling ? "正在取消…" : scanning ? "取消扫描" : "扫描全部目录"}
      </button>

      {scanning && (
        <div className="scan-status">
          <div className="scan-bar">
            <div style={{ width: `${percent}%` }} />
          </div>
          <span>{progressText(progress, home)}</span>
        </div>
      )}

      <section className="roots">
        <header className="section-head">
          <span>监控目录</span>
          <button className="ghost tiny" onClick={onAddRoot} disabled={scanning}>
            <Icon name="plus" size={13} />
            添加
          </button>
        </header>
        <ul className="root-list">
          {roots.map((root) => (
            <li
              key={root.id}
              className={activeRootId === root.id ? "root-item active" : "root-item"}
              onClick={() => onSelectRoot(activeRootId === root.id ? null : root.id)}
            >
              <span className={root.enabled ? "root-dot on" : "root-dot"} />
              <div className="root-meta">
                <span className="root-path" title={root.path}>
                  {shortenPath(root.path, home)}
                </span>
                <span className="root-sub">
                  {root.repoCount} 个仓库
                  {root.lastScanAt ? ` · ${timeAgo(root.lastScanAt)}` : " · 未扫描"}
                </span>
              </div>
              <div className="root-actions">
                <button
                  className="icon-btn"
                  disabled={scanning}
                  title={root.enabled ? "暂停监控" : "恢复监控"}
                  onClick={(event) => {
                    event.stopPropagation();
                    onToggleRoot(root);
                  }}
                >
                  {root.enabled ? (
                    <span className="switch on">
                      <span />
                    </span>
                  ) : (
                    <span className="switch">
                      <span />
                    </span>
                  )}
                </button>
                <button
                  className="icon-btn subtle"
                  disabled={scanning}
                  title="移除监控目录"
                  onClick={(event) => {
                    event.stopPropagation();
                    onRemoveRoot(root);
                  }}
                >
                  <Icon name="close" size={13} />
                </button>
              </div>
            </li>
          ))}
          {roots.length === 0 && (
            <li className="roots-empty">还没有监控目录，先添加一个文件夹。</li>
          )}
        </ul>
      </section>

      <div className="sidebar-foot">
        <span>上次扫描 {timeAgo(stats?.lastScanAt ?? null)}</span>
        <div className="foot-tools">
          <button className="env-btn" onClick={onOpenDoctor} title="打开环境自检">
            <span className={`env-dot ${envStatus}`} />
            {envLabel}
          </button>
          <button
            className="reset-btn"
            onClick={onResetData}
            disabled={scanning || resetting}
            title={scanning ? "扫描结束后可清空" : "清空本地索引，回到初始状态"}
          >
            清空数据
          </button>
        </div>
      </div>
    </aside>
  );
}
