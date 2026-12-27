import { memo } from "react";
import type { Repo } from "../types";
import { Icon } from "./Icon";
import { RepoActionMenu, useRepoActionMenu } from "./RepoActionMenu";
import { RepoAvatar } from "./RepoAvatar";
import { formatBytes, remoteLabel, shortenPath, timeAgo } from "../utils";

interface RepoCardsProps {
  repos: Repo[];
  selectedId: number | null;
  home: string;
  onSelect: (id: number) => void;
  onFavorite: (repo: Repo) => void;
  onOpenMode: (id: number, mode: "finder" | "editor" | "terminal") => void;
  onRefresh: (id: number) => void;
  onRemove: (repo: Repo, scope: "index" | "git" | "directory") => void;
}

export const RepoCards = memo(function RepoCards({
  repos,
  selectedId,
  home,
  onSelect,
  onFavorite,
  onOpenMode,
  onRefresh,
  onRemove,
}: RepoCardsProps) {
  const { menu, menuRef, toggleMenu, closeMenu } = useRepoActionMenu();

  return (
    <div className="cards">
      {repos.map((repo) => {
        const missing = repo.status === "missing";
        return (
          <article
            key={repo.id}
            className={[
              "repo-card",
              selectedId === repo.id ? "selected" : "",
              missing ? "missing" : "",
            ]
              .filter(Boolean)
              .join(" ")}
            onClick={() => onSelect(repo.id)}
          >
            <div className="card-head">
              <RepoAvatar repo={repo} large />
              <div className="repo-text">
                <div className="repo-name">
                  <span className="name-text">{repo.name}</span>
                  {repo.favorite && (
                    <span className="star-on">
                      <Icon name="star" size={12} filled />
                    </span>
                  )}
                </div>
                <div className="repo-path" title={repo.path}>
                  {shortenPath(repo.path, home)}
                </div>
              </div>
              <button
                className="icon-btn card-menu"
                title="更多操作"
                onMouseDown={(event) => event.stopPropagation()}
                onClick={(event) => toggleMenu(event, repo)}
              >
                <Icon name="more" size={15} />
              </button>
            </div>

            <div className="card-branch">
              <span className="card-branch-main">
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
              </span>
              {repo.remoteUrl ? (
                <span className="remote-chip" title={repo.remoteUrl}>
                  {remoteLabel(repo.remoteHost, repo.remoteOwner, repo.remoteName)}
                </span>
              ) : (
                <span className="faint">仅本地</span>
              )}
            </div>

            <div className="card-commit">
              <span className="commit-subject" title={repo.headSubject ?? ""}>
                {repo.headSubject ?? "尚无提交"}
              </span>
              <span className="commit-when">
                {timeAgo(repo.lastCommitAt)}
                {repo.headAuthor ? ` · ${repo.headAuthor}` : ""}
              </span>
            </div>

            <div className="card-foot">
              <div className="card-tags">
                {missing && <span className="tag danger">已丢失</span>}
                {repo.kind === "bare" && <span className="tag">bare</span>}
                {repo.dirtyFiles > 0 ? (
                  <span className="dirty-badge">
                    <span className="dot" />
                    {repo.dirtyFiles}
                  </span>
                ) : (
                  <span className="faint">干净</span>
                )}
              </div>
              <span
                className="card-size"
                title={`检出 ${formatBytes(repo.codeBytes)} · .git ${formatBytes(repo.gitBytes)} · 未跟踪 ${formatBytes(repo.untrackedBytes)} · 忽略 ${formatBytes(repo.ignoredBytes)}`}
              >
                {formatBytes(repo.sizeBytes)}
              </span>
            </div>
          </article>
        );
      })}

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
