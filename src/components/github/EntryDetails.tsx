import { useState } from "react";
import { api } from "../../api";
import type { Archive, Comparison, Entry, Lookup, PrivateCopy, Tab } from "../../github";
import { copyText, formatBytes, formatDate, shortenPath, timeAgo } from "../../utils";
import { Icon } from "../Icon";
import type { ActionDialog } from "./GithubDialog";
import type { Hub } from "./useGithub";

interface Props {
  row: Entry;
  hub: Hub;
  home: string;
  tab: Tab;
  open: (dialog: ActionDialog) => void;
  local: (id: number) => void;
  actions: () => void;
  watch: () => void;
  review: (item: Archive) => void;
}

function ArchiveItem({
  item,
  hub,
  review,
  home,
}: { item: Archive } & Pick<Props, "hub" | "review" | "home">) {
  const changed = item.sha !== item.latest;
  const historical =
    changed &&
    hub.data?.archives.some((a) => a.exists && a.sourceId === item.sourceId && a.sha === item.latest);
  const forget = async () => {
    if (
      await hub.ask(
        "移除 ZIP 记录",
        "只移除这份 SHA 和版本记录，磁盘上的 ZIP 会保留。\n\n" + item.path,
        "移除记录",
      )
    ) {
      await hub.run(
        { action: "forgetArchive", path: item.path },
        { success: "已移除记录，ZIP 文件已保留" },
      );
    }
  };
  return (
    <section className="gh-asset">
      <h4>
        <Icon name="zip" />
        源码 ZIP <span>{formatBytes(item.bytes)}</span>
      </h4>
      <code className="gh-path" title={item.path}>
        {shortenPath(item.path, home)}
      </code>
      <div className="gh-row-inline">
        <span>{item.branch}</span>
        <button
          className="gh-hash"
          title={"复制完整 SHA · " + item.sha}
          onClick={async () => {
            const ok = await copyText(item.sha);
            hub.say(ok ? "已复制提交 SHA" : "无法复制提交 SHA", !ok);
          }}
        >
          {item.sha.slice(0, 12)} <Icon name="copy" size={12} />
        </button>
      </div>
      <small>
        保存于 {formatDate(item.savedAt)} · {timeAgo(item.checkedAt)}检查
      </small>
      {!item.exists ? (
        <p className="gh-warning">原文件缺失，无法安全比对。可另选目录重新下载。</p>
      ) : historical ? (
        <small>保留的旧版 · 新版 {item.latest.slice(0, 12)} 已保存</small>
      ) : changed ? (
        <p className="gh-warning">
          上游已变更 · {item.latestBranch} · {item.latest.slice(0, 12)}
        </p>
      ) : null}
      <div className="gh-actions">
        {!historical && (
          <button
            className="ghost tiny"
            disabled={hub.busy || !item.exists}
            onClick={() => review(item)}
          >
            <Icon name="refresh" size={13} />
            {changed ? "查看更新差异" : "检查更新"}
          </button>
        )}
        <button
          className="ghost tiny"
          disabled={hub.busy}
          onClick={() => void hub.run({ action: "revealArchive", path: item.path })}
        >
          打开目录
        </button>
        <button className="gh-text" onClick={() => void forget()} disabled={hub.busy}>
          移除记录
        </button>
      </div>
    </section>
  );
}

function CopyItem({ item, hub, open }: { item: PrivateCopy } & Pick<Props, "hub" | "open">) {
  async function forget() {
    if (
      await hub.ask(
        "移除副本关联",
        "将失去从 RepoLoom 快捷同步此副本的入口。GitHub 仓库不会被删除。\n\n" + item.target,
        "移除关联",
      )
    )
      await hub.run(
        { action: "forgetCopy", id: item.targetId },
        { success: "已移除本机关联，远程仓库未改动" },
      );
  }
  return (
    <section className="gh-asset">
      <h4>
        <Icon name="lock" />
        独立私有副本
      </h4>
      <button
        className="gh-text"
        disabled={hub.busy}
        onClick={() => void hub.run({ action: "open", name: item.target })}
      >
        {item.target} <Icon name="external" size={13} />
      </button>
      <small>
        {item.syncedAt ? "上次推送 " + formatDate(item.syncedAt) : "等待首次推送"} ·{" "}
        {item.lfs ? "含 LFS 对象" : "仅 Git 对象"}
      </small>
      {item.lastError && <p className="gh-warning">{item.lastError}</p>}
      <div className="gh-actions">
        <button
          className="ghost tiny"
          disabled={hub.busy}
          onClick={() => open({ kind: "syncCopy", copy: item })}
        >
          <Icon name="refresh" size={13} />
          {item.syncedAt ? "同步私有副本" : "重试私有推送"}
        </button>
        <button className="gh-text" disabled={hub.busy} onClick={() => void forget()}>
          移除关联
        </button>
      </div>
    </section>
  );
}

export function EntryDetails({ row, hub, home, tab, open, local, actions, watch, review }: Props) {
  const { account, starsSynced } = hub.data!;
  const [lookup, setLookup] = useState<Lookup | null>(null);
  const [compare, setCompare] = useState<Comparison | null>(null);
  const repo = compare?.repo ?? lookup?.repo ?? row.repo;
  const name = row.name;
  const { busy } = hub;
  const starred = lookup?.starred ?? row.starred;
  const fork = !!account && repo?.fork && repo.ownerId === account.id;
  const inspect = async () => {
    const info = await hub.run({ action: "inspect", name }, { label: "正在读取仓库详情" });
    if (info) {
      setLookup(info);
      setCompare(null);
    }
  };
  const toggle = async () => {
    if (!account) return;
    let current = starred;
    let id = repo?.id ?? null;
    if (!starsSynced && !row.starred && lookup?.starred == null) {
      const check = await hub.run({ action: "inspect", name }, { label: "正在核对 GitHub Star" });
      if (!check) return;
      setLookup(check);
      id = check.repo.id;
      if (check.starred == null) {
        hub.say("无法核对当前 Star 状态，请先刷新 GitHub Star 列表", true);
        return;
      }
      current = check.starred;
    }
    const label = current ? "取消 GitHub Star" : "在 GitHub 上 Star";
    if (
      !(await hub.ask(
        label,
        "账号 @" +
          account.login +
          "\n仓库 " +
          name +
          "\n\n这会更改 GitHub 上的 Star 关系，其他人可能看到。隐秘 Star 不会改变。",
        label,
      ))
    )
      return;
    const result = await hub.run({ action: "star", name, id, include: !current });
    if (result !== undefined) setLookup((old) => (old ? { ...old, starred: !current } : null));
  };
  const unpin = async () => {
    if (
      await hub.ask(
        "移除隐秘 Star",
        "从本机移除 " + name + " 的收藏、标签和备注？GitHub 的 Star 关系不会改变。",
        "移除",
      )
    ) {
      await hub.run({ action: "unpin", name }, { success: "已从本机移除隐秘 Star" });
    }
  };
  const sync = async () => {
    if (!repo || !account) return;
    if (
      !(await hub.ask(
        "同步 GitHub fork",
        "将上游更改合并到 @" +
          account.login +
          " 的 " +
          repo.name +
          " · " +
          repo.branch +
          "。\n\n这会更新 GitHub 远端，可能触发该 fork 的 Actions。遇到冲突不会强推，本地工作区保持原样。",
        "同步默认分支",
      ))
    )
      return;
    const result = await hub.run(
      { action: "syncFork", name, id: repo.id, branch: repo.branch },
      { label: "正在同步上游" },
    );
    if (result !== undefined) setCompare(null);
  };
  const clone = () => open({ kind: "save", name, authenticated: repo?.private });
  return (
    <aside className="gh-details">
      <div className="gh-detail-title">
        <div>
          <small>{name.split("/")[0]}</small>
          <h2>{name.split("/")[1]}</h2>
        </div>
        <button
          className="gh-icon"
          title="在浏览器中打开 GitHub 仓库"
          disabled={busy}
          onClick={() => void hub.run({ action: "open", name })}
        >
          <Icon name="external" />
        </button>
      </div>
      <div className="gh-badges">
        {row.pin && (
          <span className="accent">
            <Icon name="lock" size={12} />
            隐秘 Star
          </span>
        )}
        {starred && (
          <span>
            <Icon name="star" size={12} />
            GitHub Star
          </span>
        )}
        {repo && <span>{repo.private ? "Private" : "Public"}</span>}
        {repo?.fork && <span>Fork</span>}
        {repo?.archived && <span>已归档</span>}
        {repo?.language && <span>{repo.language}</span>}
        {repo?.license && <span>{repo.license}</span>}
      </div>
      {repo?.description && <p>{repo.description}</p>}
      {repo && (
        <div className="gh-meta">
          <span>
            <Icon name="branch" size={13} />
            {repo.branch}
          </span>
          {repo.stars != null && (
            <span>
              <Icon name="star" size={13} />
              {repo.stars.toLocaleString()}
            </span>
          )}
          {repo.updated && <span>推送于 {repo.updated.slice(0, 10)}</span>}
        </div>
      )}
      <div className="gh-actions gh-detail-actions">
        <button className="primary" disabled={busy} onClick={clone}>
          <Icon name="download" size={15} />
          隐秘 Fork
        </button>
        <button className="ghost" disabled={busy} onClick={() => open({ kind: "pin", name })}>
          <Icon name="lock" size={14} />
          {row.pin ? "编辑收藏" : "隐秘 Star"}
        </button>
        <button className="ghost" disabled={busy} onClick={watch}>
          <Icon name="bell" size={14} />
          {hub.data!.activity.watches.some(
            (w) => w.kind === "repo" && w.name.toLowerCase() === name.toLowerCase(),
          )
            ? "查看关注"
            : "关注仓库"}
        </button>
      </div>
      <div className="gh-actions">
        <button className="gh-text" onClick={() => void inspect()} disabled={busy}>
          <Icon name="refresh" size={13} />
          {repo ? "刷新详情" : "联网查看详情"}
        </button>
        <button className="gh-text" onClick={actions} disabled={busy}>
          <Icon name="bill" size={13} />
          Actions 记录
        </button>
        {account && (
          <button className="gh-text" disabled={busy} onClick={() => void toggle()}>
            <Icon name="star" size={14} filled={starred} />
            {starred ? "取消 GitHub Star" : "GitHub Star"}
          </button>
        )}
      </div>
      {fork && (
        <section className="gh-asset">
          <h4>
            <Icon name="branch" />
            原生 fork
          </h4>
          <small>
            {repo?.parent
              ? repo.parent + " · " + (repo.parentBranch ?? "默认分支")
              : "比较默认分支与 GitHub 上游的差异"}
          </small>
          {compare && (
            <p>
              领先 {compare.ahead ?? "未知"} · 落后 {compare.behind ?? "未知"} 个提交
            </p>
          )}
          <div className="gh-actions">
            <button
              className="ghost tiny"
              disabled={busy || repo.archived}
              onClick={async () => {
                const next = await hub.run(
                  { action: "compare", name, id: repo.id },
                  { label: "正在比较默认分支" },
                );
                if (next) setCompare(next);
              }}
            >
              对比上游
            </button>
            <button className="primary" onClick={() => void sync()} disabled={busy || repo.archived}>
              同步上游
            </button>
          </div>
        </section>
      )}
      {row.pin && tab !== "saved" && (
        <section className="gh-asset">
          <h4>
            <Icon name="lock" />
            本机收藏<span>{formatDate(row.pin.savedAt)}</span>
          </h4>
          {row.pin.tags && (
            <div className="gh-badges">
              {row.pin.tags
                .split(/[,，、\s]+/)
                .filter(Boolean)
                .map((t, i) => (
                  <span key={i}>{t}</span>
                ))}
            </div>
          )}
          {row.pin.note && <p className="gh-note">{row.pin.note}</p>}
          <button className="gh-text" onClick={() => void unpin()} disabled={busy}>
            移除隐秘 Star
          </button>
        </section>
      )}
      {row.copies.map((c) => (
        <CopyItem key={c.targetId} item={c} hub={hub} open={open} />
      ))}
      {row.archives.map((a) => (
        <ArchiveItem key={a.path} item={a} hub={hub} review={review} home={home} />
      ))}
      {row.links.map((link) => (
        <section key={link.id} className="gh-asset">
          <h4>
            <Icon name="folder" />
            {link.clonedAt ? "Git 克隆" : "关联本地仓库"} {link.license && <span>{link.license}</span>}
          </h4>
          <code className="gh-path" title={link.path}>
            {shortenPath(link.path, home)}
          </code>
          {link.clonedAt != null && (
            <small>
              {formatDate(link.clonedAt)} · {link.branch} · {link.refCount} 个引用
            </small>
          )}
          <div className="gh-actions">
            <button className="ghost tiny" disabled={busy} onClick={() => local(link.id)}>
              本地详情
            </button>
            <button
              className="gh-text"
              disabled={busy}
              onClick={() => void api.openRepo(link.id, "finder").catch((e) => hub.say(String(e), true))}
            >
              打开目录
            </button>
          </div>
          {link.clonedAt != null && (
            <button
              className="ghost"
              disabled={busy || !account || !link.refCount}
              onClick={() => open({ kind: "publish", link })}
            >
              <Icon name="lock" size={14} />
              {account ? "推到私有仓库" : "连接账号后可推到私有仓库"}
            </button>
          )}
        </section>
      ))}
      {!repo && !row.links.length && !row.archives.length && !row.copies.length && (
        <small>仓库详情只在你选择联网时加载。保存本地收藏无需连接账号。</small>
      )}
    </aside>
  );
}
