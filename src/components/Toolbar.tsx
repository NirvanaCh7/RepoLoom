import type { FilterKey, ViewMode } from "../types";
import { Icon } from "./Icon";

interface ToolbarProps {
  title: string;
  subtitle: string;
  search: string;
  filter: FilterKey;
  sort: string;
  view: ViewMode;
  scanning: boolean;
  onSearch: (value: string) => void;
  onFilter: (value: FilterKey) => void;
  onSort: (value: string) => void;
  onView: (value: ViewMode) => void;
  onScan: () => void;
  onBackup: () => void;
}

const FILTERS: Array<{ key: FilterKey; label: string }> = [
  { key: "all", label: "全部" },
  { key: "favorite", label: "收藏" },
  { key: "dirty", label: "有改动" },
  { key: "missing", label: "缺失" },
];

export function Toolbar({
  title,
  subtitle,
  search,
  filter,
  sort,
  view,
  scanning,
  onSearch,
  onFilter,
  onSort,
  onView,
  onScan,
  onBackup,
}: ToolbarProps) {
  return (
    <header className="toolbar">
      <div className="toolbar-heading">
        <h2 title={title}>{title}</h2>
        <span className="subtitle" title={subtitle}>{subtitle}</span>
      </div>

      <div className="search">
        <Icon name="search" size={15} />
        <input
          value={search}
          aria-label="搜索仓库、路径、远端或提交"
          onChange={(event) => onSearch(event.target.value)}
          placeholder="搜索仓库、路径、远端或提交"
          spellCheck={false}
        />
        {search && (
          <button className="search-clear" onClick={() => onSearch("")} title="清空">
            <Icon name="close" size={13} />
          </button>
        )}
      </div>

      <div className="toolbar-actions">
        <div className="chips">
          {FILTERS.map((item) => (
            <button
              key={item.key}
              className={filter === item.key ? "chip active" : "chip"}
              aria-pressed={filter === item.key}
              onClick={() => onFilter(item.key)}
            >
              {item.label}
            </button>
          ))}
        </div>

        <div className="select-wrap">
          <select aria-label="仓库排序" value={sort} onChange={(event) => onSort(event.target.value)}>
            <option value="recent">最近活跃</option>
            <option value="name">名称</option>
            <option value="size">体积</option>
            <option value="dirty">改动优先</option>
          </select>
          <Icon name="chevron" size={13} />
        </div>

        <button className="ghost backup-btn" onClick={onBackup} title="备份与 Git 服务">
          <Icon name="backup" size={15} />
          备份
        </button>

        <div className="view-switch" role="group" aria-label="视图">
          <button
            className={view === "list" ? "active" : ""}
            onClick={() => onView("list")}
            title="列表视图"
            aria-pressed={view === "list"}
          >
            <Icon name="list" size={15} />
          </button>
          <button
            className={view === "cards" ? "active" : ""}
            onClick={() => onView("cards")}
            title="卡片视图"
            aria-pressed={view === "cards"}
          >
            <Icon name="grid" size={15} />
          </button>
        </div>

        <button className="ghost scan-btn" title="深入扫描当前范围，包含嵌套仓库和子模块" onClick={onScan} disabled={scanning}>
          <Icon name="refresh" size={15} />
          {scanning ? "扫描中" : "刷新"}
        </button>
      </div>
    </header>
  );
}
