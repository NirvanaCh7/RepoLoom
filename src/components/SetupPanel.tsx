import { Icon } from "./Icon";
import { shortenPath } from "../utils";

interface SetupPanelProps {
  suggestions: string[];
  home: string;
  busy: boolean;
  onScanSuggested: () => void;
  onPickFolders: () => void;
  onSkip: () => void;
}

export function SetupPanel({
  suggestions,
  home,
  busy,
  onScanSuggested,
  onPickFolders,
  onSkip,
}: SetupPanelProps) {
  const hasSuggestions = suggestions.length > 0;

  return (
    <>
      <div className="modal-backdrop" />
      <div className="modal setup">
        <header className="modal-head setup-head">
          <div className="setup-badge">
            <Icon name="scan" size={18} />
          </div>
          <div>
            <h2>仓库从哪里开始找</h2>
            <p>首次启动引导，之后每次启动会自动刷新已录入的目录</p>
          </div>
        </header>

        <div className="modal-body">
          <p className="setup-lead">
            RepoLoom 会递归查找目录下的 <code>.git</code>。可以先扫描这些常用位置，也可以自己指定一个或多个文件夹。
          </p>

          {hasSuggestions ? (
            <ul className="setup-list">
              {suggestions.map((path) => (
                <li key={path}>
                  <Icon name="folder" size={14} />
                  <span className="setup-path">{shortenPath(path, home)}</span>
                </li>
              ))}
            </ul>
          ) : (
            <div className="setup-empty">没有找到常见的开发目录，直接指定一个吧。</div>
          )}

          <p className="setup-hint">
            引导只出现一次。目录会保存在本地 SQLite，之后启动只做增量刷新，不再询问。
          </p>
        </div>

        <footer className="modal-foot setup-foot">
          <button className="link" onClick={onSkip} disabled={busy}>
            稍后设置
          </button>
          <div className="setup-actions">
            {hasSuggestions && (
              <button className="ghost" onClick={onPickFolders} disabled={busy}>
                选择其他目录…
              </button>
            )}
            <button
              className="primary"
              onClick={hasSuggestions ? onScanSuggested : onPickFolders}
              disabled={busy}
            >
              {busy ? <span className="spinner" /> : <Icon name={hasSuggestions ? "scan" : "plus"} size={15} />}
              {busy ? "正在添加…" : hasSuggestions ? `扫描这些目录（${suggestions.length}）` : "选择目录"}
            </button>
          </div>
        </footer>
      </div>
    </>
  );
}
