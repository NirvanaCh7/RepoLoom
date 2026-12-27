import { useEffect, useState } from "react";
import { api } from "../api";
import type { Repo, RepoDetail } from "../types";
import { Icon } from "./Icon";
import { RepoAvatar } from "./RepoAvatar";
import { copyText, formatBytes, formatDate, isWindows, shortenPath, timeAgo } from "../utils";

interface RepoDetailPanelProps {
  id: number | null;
  home: string;
  onClose: () => void;
  onChanged: () => void;
  onGithub: (name: string) => void;
  onRemove: (repo: Repo, scope: "index" | "git" | "directory") => void;
  notify: (message: string, kind?: "error" | "ok") => void;
}

export function RepoDetailPanel({
  id,
  home,
  onClose,
  onChanged,
  onGithub,
  onRemove,
  notify,
}: RepoDetailPanelProps) {
  const [detail, setDetail] = useState<RepoDetail | null>(null);
  const [loading, setLoading] = useState(false);
  const [notes, setNotes] = useState("");
  const [saving, setSaving] = useState(false);
  const [savedNotes, setSavedNotes] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    if (id == null) {
      setDetail(null);
      return;
    }
    let canceled = false;
    setLoading(true);
    setDetail(null);
    setSavedNotes(null);
    api
      .getRepoDetail(id)
      .then((data) => {
        if (canceled) return;
        setDetail(data);
        setNotes(data.repo.notes ?? "");
      })
      .catch((error) => notify(String(error), "error"))
      .finally(() => {
        if (!canceled) setLoading(false);
      });
    return () => {
      canceled = true;
    };
  }, [id, notify]);

  if (id == null) return null;

  const repo = detail?.repo;
  const busy = loading && !repo;

  const toggleFavorite = async () => {
    if (!repo) return;
    try {
      const favorite = await api.toggleFavorite(repo.id);
      setDetail((current) =>
        current?.repo.id === repo.id
          ? { ...current, repo: { ...current.repo, favorite } }
          : current,
      );
      onChanged();
      notify(favorite ? "已收藏" : "已取消收藏");
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const refresh = async () => {
    if (!repo) return;
    setRefreshing(true);
    try {
      await api.refreshRepo(repo.id);
      onChanged();
      const data = await api.getRepoDetail(repo.id);
      setDetail((current) => (current?.repo.id === repo.id ? data : current));
      notify("已刷新仓库状态");
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setRefreshing(false);
    }
  };

  const openIn = async (mode: "finder" | "editor" | "terminal") => {
    if (!repo) return;
    try {
      await api.openRepo(repo.id, mode);
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const saveNotes = async () => {
    if (!repo) return;
    setSaving(true);
    try {
      await api.setNotes(repo.id, notes);
      setSavedNotes(notes);
      notify("备注已保存");
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <div className="drawer-backdrop" onClick={onClose} />
      <aside className="drawer">
        <header className="drawer-head">
          {repo ? (
            <RepoAvatar repo={repo} large />
          ) : (
            <div className="avatar large" style={{ ["--hue" as string]: "220" }}>
              …
            </div>
          )}
          <div className="drawer-title">
            <h2>{repo?.name ?? "加载中…"}</h2>
            <div className="drawer-path">
              <span title={repo?.path}>{repo ? shortenPath(repo.path, home) : ""}</span>
              {repo && (
                <button
                  className="icon-btn"
                  title="复制路径"
                  onClick={async () => {
                    const ok = await copyText(repo.path);
                    notify(ok ? "路径已复制" : "复制失败", ok ? "ok" : "error");
                  }}
                >
                  <Icon name="copy" size={13} />
                </button>
              )}
            </div>
          </div>
          <button className="icon-btn close" onClick={onClose} title="关闭">
            <Icon name="close" size={16} />
          </button>
        </header>

        {busy && <div className="drawer-loading">正在读取仓库信息…</div>}

        {repo && (
          <div className="drawer-body">
            <div className="badge-row">
              {repo.status === "missing" ? (
                <span className="tag danger">磁盘上已找不到</span>
              ) : (
                <span className="tag ok">已索引</span>
              )}
              {repo.branch && (
                <span className="tag mono">
                  <Icon name="branch" size={12} />
                  {repo.branch}
                </span>
              )}
              {!repo.branch && <span className="tag">detached HEAD</span>}
              {repo.dirtyFiles > 0 && <span className="tag warn">{repo.dirtyFiles} 个改动</span>}
              {repo.ahead > 0 && <span className="tag ok">领先 {repo.ahead}</span>}
              {repo.behind > 0 && <span className="tag">落后 {repo.behind}</span>}
            </div>

            <div className="meta-grid">
              <div>
                <span className="meta-key">最近提交</span>
                <span className="meta-val">{timeAgo(repo.lastCommitAt)}</span>
              </div>
              <div>
                <span className="meta-key">提交时间</span>
                <span className="meta-val">{formatDate(repo.lastCommitAt)}</span>
              </div>
              <div>
                <span className="meta-key">分支 / 标签</span>
                <span className="meta-val">
                  {repo.branchCount} / {repo.tagCount}
                </span>
              </div>
              <div>
                <span className="meta-key">合计体积</span>
                <span className="meta-val">{formatBytes(repo.sizeBytes)}</span>
              </div>
            </div>

            <section className="drawer-section">
              <header className="section-head">
                <span>体积构成</span>
                <span className="count">{formatBytes(repo.sizeBytes)}</span>
              </header>
              <ul className="plain-list size-list">
                <li>
                  <span className="size-key">检出代码</span>
                  <span className="size-val">{formatBytes(repo.codeBytes)}</span>
                </li>
                <li>
                  <span className="size-key">Git 数据（.git）</span>
                  <span className="size-val">
                    {formatBytes(detail?.diskSize || repo.gitBytes)}
                  </span>
                </li>
                <li>
                  <span className="size-key">未跟踪（不含忽略项）</span>
                  <span className="size-val">{formatBytes(repo.untrackedBytes)}</span>
                </li>
                <li>
                  <span className="size-key">忽略项（构建产物/缓存）</span>
                  <span className="size-val">{formatBytes(repo.ignoredBytes)}</span>
                </li>
              </ul>
              <p className="size-note">
                合计为四项之和，近似仓库目录的磁盘占用；未跟踪不含 .gitignore 忽略的文件。
              </p>
            </section>

            {repo.headSubject && (
              <div className="commit-quote">
                <span className="sha">{repo.headSha?.slice(0, 7)}</span>
                <span>{repo.headSubject}</span>
              </div>
            )}

            <section className="drawer-section">
              <header className="section-head">
                <span>远端</span>
                {repo.remoteHost?.toLowerCase() === "github.com" && repo.remoteOwner && repo.remoteName && (
                  <button className="ghost tiny" onClick={() => onGithub(`${repo.remoteOwner}/${repo.remoteName}`)}>
                    <Icon name="github" size={14} />
                    GitHub 工作台
                  </button>
                )}
                <span className="count">{detail?.remotes.length ?? 0}</span>
              </header>
              {detail?.remotes.length ? (
                <ul className="plain-list">
                  {detail.remotes.map((remote) => (
                    <li key={remote.name}>
                      <span className="remote-name">{remote.name}</span>
                      <span className="remote-url" title={remote.url}>
                        {remote.url}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="empty-note">没有配置远端，这是一个本地仓库。</p>
              )}
            </section>

            <section className="drawer-section">
              <header className="section-head">
                <span>分支</span>
                <span className="count">{detail?.branches.length ?? 0}</span>
              </header>
              {detail?.branches.length ? (
                <ul className="plain-list scroll">
                  {detail.branches.map((branch) => (
                    <li key={branch.name} className={branch.current ? "current" : ""}>
                      <span className="branch-name">
                        <Icon name="branch" size={12} />
                        {branch.name}
                      </span>
                      <span className="list-sub">
                        {branch.lastCommitAt ? timeAgo(branch.lastCommitAt) : ""}
                        {branch.upstream ? ` · ${branch.upstream}` : ""}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="empty-note">没有分支记录。</p>
              )}
            </section>

            <section className="drawer-section">
              <header className="section-head">
                <span>最近提交</span>
                <button className="ghost tiny" onClick={refresh} disabled={refreshing}>
                  <Icon name="refresh" size={12} />
                  {refreshing ? "刷新中…" : "刷新"}
                </button>
              </header>
              {detail?.commits.length ? (
                <ul className="commit-list">
                  {detail.commits.map((commit) => (
                    <li key={commit.sha}>
                      <span className="sha">{commit.sha.slice(0, 7)}</span>
                      <div className="commit-info">
                        <span className="commit-subject">{commit.subject}</span>
                        <span className="commit-meta">
                          {commit.author} · {timeAgo(commit.at)}
                        </span>
                      </div>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="empty-note">还没有提交记录。</p>
              )}
            </section>

            <section className="drawer-section">
              <header className="section-head">
                <span>备注</span>
                {savedNotes === notes && <span className="count">已保存</span>}
              </header>
              <textarea
                className="notes"
                value={notes}
                placeholder="给这个仓库记点什么，例如它的用途、部署位置、待办…"
                onChange={(event) => setNotes(event.target.value)}
                rows={3}
              />
              <div className="notes-actions">
                <button className="ghost tiny" onClick={saveNotes} disabled={saving}>
                  {saving ? "保存中…" : "保存备注"}
                </button>
              </div>
            </section>

            <div className="drawer-actions">
              <button className="ghost" onClick={toggleFavorite} disabled={refreshing}>
                <Icon name="star" size={14} filled={repo.favorite} />
                {repo.favorite ? "取消收藏" : "收藏"}
              </button>
              <button className="ghost" onClick={() => openIn("finder")}>
                <Icon name="folder" size={14} />
                {isWindows ? "资源管理器" : "Finder"}
              </button>
              <button className="ghost" onClick={() => openIn("editor")}>
                <Icon name="code" size={14} />
                编辑器
              </button>
              <button className="ghost" onClick={() => openIn("terminal")}>
                <Icon name="terminal" size={14} />
                终端
              </button>
              <button className="ghost danger" onClick={() => onRemove(repo, "index")}>
                <Icon name="trash" size={14} />
                移出索引
              </button>
              <button className="ghost danger" onClick={() => onRemove(repo, "git")}>
                <Icon name="trash" size={14} />
                删除 .git
              </button>
              <button className="ghost danger" onClick={() => onRemove(repo, "directory")}>
                <Icon name="trash" size={14} />
                删除目录
              </button>
            </div>
          </div>
        )}
      </aside>
    </>
  );
}
