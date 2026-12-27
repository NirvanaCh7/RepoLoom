import { memo } from "react";
import type { Repo } from "../types";
import { Icon } from "./Icon";
import { RepoActionMenu, useRepoActionMenu } from "./RepoActionMenu";
import { RepoAvatar } from "./RepoAvatar";
import { formatBytes, remoteLabel, shortenPath, timeAgo } from "../utils";

interface RepoTableProps {
  repos: Repo[];
  selectedId: number | null;
  home: string;
  sort: string;
  onSort: (sort: string) => void;
  onSelect: (id: number) => void;
  onFavorite: (repo: Repo) => void;
  onOpenMode: (id: number, mode: "finder" | "editor" | "terminal") => void;
  onRefresh: (id: number) => void;
  onRemove: (repo: Repo, scope: "index" | "git" | "directory") => void;
}

function SortHead({
  label,
  value,
  current,
  onSort,
}: {
  label: string;
  value: string;
  current: string;
  onSort: (sort: string) => void;
}) {
  return (
    <button
      className={`col-head${current === value ? " active" : ""}${value === "size" ? " num" : ""}`}
      onClick={() => onSort(value)}
    >
      {label}
    </button>
  );
}

export const RepoTable = memo(function RepoTable({
  repos,
  selectedId,
  home,
  sort,
  onSort,
  onSelect,
  onFavorite,
  onOpenMode,
  onRefresh,
  onRemove,
}: RepoTableProps) {
  const { menu, menuRef, toggleMenu, closeMenu } = useRepoActionMenu();

  return (
    <div className="table">
      <div className="table-head">
        <SortHead label="仓库" value="name" current={sort} onSort={onSort} />
        <span className="col-head static">分支</span>
        <span className="col-head static remote-col">远端</span>
        <SortHead label="最近提交" value="recent" current={sort} onSort={onSort} />
        <span className="col-head static num">改动</span>
        <SortHead label="体积" value="size" current={sort} onSort={onSort} />
        <span className="col-head static" />
      </div>

      <div className="table-body">
        {repos.map((repo) => {
          const missing = repo.status === "missing";
          return (
            <div
              key={repo.id}
              className={[
                "repo-row",
                selectedId === repo.id ? "selected" : "",
                missing ? "missing" : "",
              ]
                .filter(Boolean)
                .join(" ")}
              onClick={() => onSelect(repo.id)}
            >
              <div className="repo-main">
                <RepoAvatar repo={repo} />
                <div className="repo-text">
                  <div className="repo-name">
                    <span className="name-text">{repo.name}</span>
                    {repo.favorite && (
                      <span className="star-on">
                        <Icon name="star" size={12} filled />
                      </span>
                    )}
                    {missing && <span className="tag danger">已丢失</span>}
                    {repo.kind === "bare" && <span className="tag">bare</span>}
                  </div>
                  <div className="repo-path" title={repo.path}>
                    {shortenPath(repo.path, home)}
                  </div>
                </div>
              </div>

              <div className="cell branch-cell">
                {repo.branch ? (
                  <>
                    <Icon name="branch" size={13} />
                    <span className="branch-name">{repo.branch}</span>
                  </>
                ) : (
                  <span className="faint">detached</span>
                )}
                {repo.ahead > 0 && <span className="ab">↑{repo.ahead}</span>}
                {repo.behind > 0 && <span className="ab down">↓{repo.behind}</span>}
              </div>

              <div className="cell remote-cell">
                {repo.remoteUrl ? (
                  <span className="remote-chip" title={repo.remoteUrl}>
                    {remoteLabel(repo.remoteHost, repo.remoteOwner, repo.remoteName)}
                  </span>
                ) : (
                  <span className="faint">仅本地</span>
                )}
              </div>

              <div className="cell commit-cell">
                <span className="commit-subject" title={repo.headSubject ?? ""}>
                  {repo.headSubject ?? "尚无提交"}
                </span>
                <span className="commit-when">
                  {timeAgo(repo.lastCommitAt)}
                  {repo.headAuthor ? ` · ${repo.headAuthor}` : ""}
                </span>
              </div>

              <div className="cell dirty-cell">
                {repo.dirtyFiles > 0 ? (
                  <span className="dirty-badge">
                    <span className="dot" />
                    {repo.dirtyFiles}
                  </span>
                ) : (
                  <span className="faint">干净</span>
                )}
              </div>

              <div
                className="cell size-cell"
                title={`检出 ${formatBytes(repo.codeBytes)} · .git ${formatBytes(repo.gitBytes)} · 未跟踪 ${formatBytes(repo.untrackedBytes)} · 忽略 ${formatBytes(repo.ignoredBytes)}`}
              >
                {formatBytes(repo.sizeBytes)}
              </div>

              <div className="cell row-actions">
                <button
                  className="icon-btn menu-trigger"
                  title="更多操作"
                  onMouseDown={(event) => event.stopPropagation()}
                  onClick={(event) => toggleMenu(event, repo)}
                >
                  <Icon name="more" size={15} />
                </button>
              </div>
            </div>
          );
        })}
      </div>

      <RepoActionMenu
        menu={menu}
        menuRef={menuRef}
        onClose={closeMenu}
        onFavorite={onFavorite}
        onOpenMode={onOpenMode}
        onRefresh={onRefresh}
        onRemove={onRemove}
      />
    </div>
  );
});
