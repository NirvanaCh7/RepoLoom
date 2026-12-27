import { useState } from "react";
import {
  archiveForCommit,
  fromWatch,
  intervals,
  kinds,
  matchWatch,
  roles,
  subject,
  topics,
  visibleEvents,
} from "../../activity";
import type { ActivityItem, Role, Watch, Topic } from "../../activity";
import { restBalance } from "../../github";
import type { Archive } from "../../github";
import { formatDate, timeAgo } from "../../utils";
import { Icon } from "../Icon";
import { ActivityNotice } from "./ActivityNotice";
import { personal } from "./WatchDialog";
import type { WatchDraft } from "./WatchDialog";
import type { Hub } from "./useGithub";
import "./activity.css";

interface Props {
  related: boolean;
  hub: Hub;
  draft: (d: WatchDraft) => void;
  dialogOpen: boolean;
  connect: () => void;
  initial: number;
  inspect: (name: string) => void;
  review: (item: Archive) => void;
  local: (id: number) => void;
}
const states: Record<string, string> = {
  merged: "已合并",
  closed: "已关闭",
  open: "进行中",
  draft: "草稿",
  prerelease: "预发布",
  published: "已发布",
  push: "最新提交",
};
const pageSize = 50;
function typeName(item: ActivityItem) {
  return item.kind === "commit" ? "提交" : topics[item.kind];
}
function itemRoles(item: ActivityItem) {
  return [...new Set(item.sources.map(([, key]) => roles[key as Role]).filter(Boolean))];
}
function watchHint(w: Watch) {
  return [
    w.account ? "账号访问" : "匿名访问",
    intervals[w.minutes],
    w.muted ? "静默" : "",
    w.successAt ? timeAgo(w.successAt) + "更新" : "尚未成功",
  ]
    .filter(Boolean)
    .join(" · ");
}

function WatchDetails({
  w,
  hub,
  draft,
  show,
  inspect,
}: { w: Watch; show: () => void } & Pick<Props, "hub" | "draft" | "inspect">) {
  const stop = async () => {
    if (
      await hub.ask(
        "取消本机关注",
        "将移除 " +
          subject(w) +
          " 的关注设置和仅属于此关注的动态。相关的 GitHub Watch、Star 和通知不会改变。",
        "移除关注",
      )
    ) {
      await hub.run({ action: "unfollow", id: w.id });
    }
  };
  return (
    <aside className="gh-details gh-watch-details">
      <small>
        {kinds[w.kind]} · {w.account ? "@" + hub.data!.account?.login : "匿名访问"}
      </small>
      <h2>{subject(w)}</h2>
      {w.topics.length > 0 && (
        <div className="gh-badges">
          {w.topics.map((t) => (
            <span key={t}>{topics[t]}</span>
          ))}
        </div>
      )}
      {w.note && <p className="gh-note">{w.note}</p>}
      <div className="gh-actions">
        <button className="primary" disabled={hub.busy} onClick={show}>
          查看动态
        </button>
        <button className="ghost" disabled={hub.busy} onClick={() => draft({ edit: w })}>
          关注设置
        </button>
      </div>
      <section className="gh-asset">
        <h4>检查状态</h4>
        <small>上次检查　{formatDate(w.checkedAt)}</small>
        <small>上次成功　{formatDate(w.successAt)}</small>
        <small>
          检查间隔　{intervals[w.minutes]}
          {w.muted ? " · 静默" : ""}
        </small>
        {w.nextAt && <small>下次检查　{formatDate(w.nextAt)}</small>}
        {w.error && <p className="gh-warning">{w.error}</p>}
        {w.truncated && <small>仅显示最近一批内容，较早事件可能未收录。</small>}
        <button
          className="ghost tiny"
          onClick={() => void hub.run({ action: "refreshWatch", id: w.id }, { label: "正在检查关注" })}
          disabled={hub.busy}
        >
          <Icon name="refresh" size={13} />
          立即检查
        </button>
      </section>
      <div className="gh-actions">
        {w.name && (
          <button className="gh-text" onClick={() => inspect(w.name)} disabled={hub.busy}>
            仓库详情
          </button>
        )}
        <button className="gh-text gh-warning" disabled={hub.busy} onClick={() => void stop()}>
          取消关注
        </button>
      </div>
    </aside>
  );
}

interface ItemProps extends Pick<Props, "hub" | "draft" | "inspect" | "review" | "local"> {
  item: ActivityItem;
  manage: (id: number) => void;
  mark: (list: ActivityItem[], unread: boolean) => Promise<void>;
}
function ItemDetails({ item, hub, draft, inspect, manage, mark, review, local }: ItemProps) {
  const watches = hub.data!.activity.watches;
  const target = {
    kind: item.kind === "pull" ? ("pull" as const) : ("issue" as const),
    name: item.name,
    number: item.number,
  };
  const direct = matchWatch(watches, target);
  const repo = matchWatch(watches, { kind: "repo", name: item.name, number: 0 });
  const archive = archiveForCommit(item, repo, hub.data!.archives);
  const linked = hub.data!.links.filter((l) => l.name.toLowerCase() === item.name.toLowerCase());
  const matching = linked.filter((l) => l.localHead && l.localHead === item.reference);
  const open = async () => {
    if ((await hub.run({ action: "openActivity", id: item.id })) !== undefined && item.unread)
      await mark([item], false);
  };
  return (
    <aside className="gh-details gh-watch-details">
      <button className="gh-text" onClick={() => inspect(item.name)} disabled={hub.busy}>
        <Icon name="github" size={15} />
        {item.name}
      </button>
      <h2>{item.title}</h2>
      <div className="gh-badges">
        <span className="accent">
          {typeName(item)} {item.number && item.kind !== "release" ? "#" + item.number : ""}
        </span>
        <span>{states[item.state] ?? item.state}</span>
        {itemRoles(item).map((role) => (
          <span key={role}>{role}</span>
        ))}
        {item.labels.map((label, i) => (
          <span key={i}>{label}</span>
        ))}
      </div>
      <section className="gh-asset">
        {item.change && <strong className="gh-change">{item.change}</strong>}
        {item.kind === "commit" && repo?.branch && <small>默认分支　{repo.branch}</small>}
        <small>GitHub 更新　{formatDate(item.updatedAt)}</small>
        <small>本机记录　{formatDate(item.changedAt)}</small>
        {(item.author || item.comments != null) && (
          <small>
            {item.author && "@" + item.author}
            {item.comments != null ? "　" + item.comments + " 条评论" : ""}
          </small>
        )}
        {(item.head || item.reference) && (
          <code title={item.head ?? item.reference}>
            {item.kind === "release" ? item.reference : (item.head ?? item.reference).slice(0, 12)}
          </code>
        )}
      </section>
      <div className="gh-actions">
        <button className="primary" disabled={hub.busy} onClick={() => void open()}>
          在 GitHub 打开 <Icon name="external" size={14} />
        </button>
        <button className="ghost" disabled={hub.busy} onClick={() => void mark([item], !item.unread)}>
          {item.unread ? "标为已读" : "标为未读"}
        </button>
      </div>
      <div className="gh-actions">
        {(item.kind === "pull" || item.kind === "issue") && !direct && (
          <button className="gh-text" onClick={() => draft({ target })} disabled={hub.busy}>
            <Icon name="plus" size={13} />
            关注此 {typeName(item)}
          </button>
        )}
        {!repo && (
          <button
            className="gh-text"
            onClick={() => draft({ target: { kind: "repo", name: item.name, number: 0 } })}
            disabled={hub.busy}
          >
            <Icon name="plus" size={13} />
            关注仓库
          </button>
        )}
      </div>
      {(archive || linked.length > 0) && (
        <section className="gh-asset">
          <h4>
            <Icon name="folder" size={14} />
            本地源码
          </h4>
          {archive && (
            <>
              <small title={archive.path}>
                ZIP　{archive.sha.slice(0, 12)} ·{" "}
                {archive.sha === item.reference ? "已保存此提交" : "与本次提交不同"}
              </small>
              {archive.sha !== item.reference && (
                <button className="ghost tiny" disabled={hub.busy} onClick={() => review(archive)}>
                  检查 ZIP 差异
                </button>
              )}
            </>
          )}
          {!!linked.length && (
            <>
              {item.kind === "commit" && (
                <small>
                  根据上次索引，{linked.length} 个本地仓库中有 {matching.length} 个 HEAD 与本次提交一致。
                </small>
              )}
              <button
                className="gh-text"
                disabled={hub.busy}
                title={linked.length === 1 ? linked[0].path : undefined}
                onClick={() => (linked.length === 1 ? local(linked[0].id) : inspect(item.name))}
              >
                {linked.length === 1
                  ? "本地详情" + (linked[0].localBranch ? " · " + linked[0].localBranch : "")
                  : "查看 " + linked.length + " 个本地副本"}
                <Icon name="chevron" size={12} />
              </button>
            </>
          )}
        </section>
      )}
      <section className="gh-asset">
        <h4>来自</h4>
        {watches
          .filter((w) => fromWatch(item, w.id))
          .map((w) => (
            <div className="gh-watch-source" key={w.id}>
              <button className="gh-text" onClick={() => manage(w.id)} disabled={hub.busy}>
                {subject(w)} <Icon name="settings" size={12} />
              </button>
              <small>{watchHint(w)}</small>
              {w.note && <small>{w.note}</small>}
            </div>
          ))}
      </section>
      <small>打开后仅标记本机已读。GitHub 通知保持原状。</small>
    </aside>
  );
}

export function ActivityPanel({
  related,
  hub,
  draft,
  connect,
  inspect,
  initial,
  dialogOpen,
  review,
  local,
}: Props) {
  const { activity, account, searchRate } = hub.data!;
  const watches = activity.watches.filter((w) => (w.kind === "related") === related);
  const all = visibleEvents(activity, related);
  const [mode, setMode] = useState<"all" | "unread" | "manage">("all");
  const [selected, setSelected] = useState(0);
  const [scope, setScope] = useState(related ? 0 : initial);
  const [text, setText] = useState("");
  const [role, setRole] = useState("");
  const [kind, setKind] = useState("");
  const [state, setState] = useState("");
  const [page, setPage] = useState(0);
  const query = text.trim().toLowerCase();
  const managing = mode === "manage";
  const people = watches[0];
  const current = watches.find((w) => w.id === scope);
  const filtered = watches.filter((w) =>
    [subject(w), w.note, kinds[w.kind]].join(" ").toLowerCase().includes(query),
  );
  const matching = all.filter((item) => {
    if (!related && current && !fromWatch(item, current.id)) return false;
    if (related && role && !item.sources.some(([, r]) => r === role)) return false;
    if (kind && item.kind !== kind) return false;
    if (state === "open" && !["open", "draft"].includes(item.state)) return false;
    if (state === "closed" && !["closed", "merged"].includes(item.state)) return false;
    return [
      item.name,
      item.title,
      item.author,
      "#" + item.number,
      ...item.labels,
      item.reference,
      item.change,
    ]
      .join(" ")
      .toLowerCase()
      .includes(query);
  });
  const unread = matching.filter((i) => i.unread);
  const rows = mode === "unread" ? unread : matching;
  const total = managing ? filtered.length : rows.length;
  const pages = Math.max(1, Math.ceil(total / pageSize));
  const at = Math.min(page, pages - 1);
  const segment = <T,>(list: T[]) => list.slice(at * pageSize, at * pageSize + pageSize);
  const watchRows = segment(filtered);
  const visible = segment(rows);
  const watch = watchRows.find((w) => w.id === selected) ?? watchRows[0];
  const item = visible.find((i) => i.id === selected) ?? visible[0];
  const errors = watches.filter((w) => w.error);
  const limited = watches.some((w) => w.truncated);
  function select(next: typeof mode, id = 0) {
    setMode(next);
    setText("");
    setKind("");
    setRole("");
    setState("");
    setPage(0);
    setScope(0);
    setSelected(id);
    if (next === "manage" && id)
      setPage(Math.max(0, Math.floor(watches.findIndex((w) => w.id === id) / pageSize)));
  }
  function manage(id: number) {
    if (id && !watches.some((w) => w.id === id)) {
      const other = activity.watches.find((w) => w.id === id);
      if (other) draft({ edit: other });
      return;
    }
    select("manage", id);
  }
  function switchMode(next: "all" | "unread") {
    if (managing) return select(next);
    setMode(next);
    setPage(0);
    setSelected(0);
  }
  function show(id: number) {
    select("all");
    if (!related) setScope(id);
  }
  async function mark(list: ActivityItem[], unread: boolean) {
    await hub.run({
      action: "markActivity",
      items: list.map((item) => [item.id, item.changedAt]),
      unread,
    });
  }
  const start = () => (related && !account ? connect() : draft(related ? { target: personal } : {}));
  const refresh = () =>
    void hub.run(
      { action: "refreshWatch", id: related ? people.id : managing ? null : (current?.id ?? null) },
      { label: "正在检查更新" },
    );
  const startTitle = related ? (account ? "获取相关事项" : "连接 GitHub") : "添加关注";
  const summary = related
    ? people
      ? intervals[people.minutes] +
        " · " +
        (people.successAt ? timeAgo(people.successAt) + "刷新" : "等待首次刷新")
      : "汇集与你相关的 Issue 和 PR"
    : watches.length + " 条本机关注 · " + watches.filter((w) => w.minutes > 0).length + " 条自动检查";
  const hasFilter = !!(scope || role || kind || text || state || mode === "unread");
  const searchBalance = related && restBalance(searchRate, Date.now());
  return (
    <>
      <header className="gh-top">
        <div>
          <h1>{related ? "与我相关" : "关注动态"}</h1>
          <p>
            {summary}
            {searchBalance ? " · 搜索配额 " + searchBalance : ""}
          </p>
        </div>
        <div className="gh-actions">
          {watches.length > 0 && (
            <button className="ghost" disabled={hub.busy} onClick={refresh}>
              <Icon name="refresh" size={14} />
              {related ? "刷新事项" : current && !managing ? "检查此项" : "检查全部"}
            </button>
          )}
          {related && people ? (
            <button className="ghost" disabled={hub.busy} onClick={() => manage(people.id)}>
              <Icon name="settings" size={14} />
              设置
            </button>
          ) : (
            <button className="primary" onClick={start} disabled={hub.busy}>
              <Icon name={related ? "github" : "plus"} size={15} />
              {startTitle}
            </button>
          )}
        </div>
      </header>
      {!dialogOpen && <ActivityNotice hub={hub} />}
      {!watches.length ? (
        <div className="gh-empty">
          <span>
            <Icon name={related ? "inbox" : "bell"} size={28} />
          </span>
          <h2>{related ? "集中查看需要跟进的事项" : "从一个仓库、Issue 或 PR 开始"}</h2>
          <p>
            {related
              ? "查找你创建、评论过、被指派、被提及和待你审查的事项。可一次查询，也可开启自动检查。"
              : "按需跟进版本、默认分支和讨论。自动检查只在应用运行时进行，不改变 GitHub Watch。"}
          </p>
          <button className="ghost" disabled={hub.busy} onClick={start}>
            {related ? (account ? "选择检查方式" : "连接账号后查询") : "添加第一条关注"}
          </button>
        </div>
      ) : (
        <>
          <div className="gh-controls gh-feed-controls">
            <div className="gh-tabs">
              <button aria-pressed={mode === "all"} onClick={() => switchMode("all")}>
                全部动态
              </button>
              <button aria-pressed={mode === "unread"} onClick={() => switchMode("unread")}>
                未读 {managing ? all.filter((i) => i.unread).length : unread.length}
              </button>
              <button aria-pressed={managing} onClick={() => manage(0)}>
                {related ? "查询设置" : "管理关注"}
              </button>
            </div>
            <div className="gh-search">
              <Icon name="search" size={15} />
              <input
                type="text"
                value={text}
                placeholder={managing ? "搜索仓库或备注" : "搜索标题、仓库、编号或标签"}
                aria-label="搜索关注动态"
                onChange={(e) => {
                  setText(e.target.value);
                  setPage(0);
                }}
              />
            </div>
          </div>
          {!managing && (
            <div className="gh-controls gh-feed-filter">
              {related ? (
                <select
                  value={role}
                  aria-label="与我的关系"
                  onChange={(e) => {
                    setRole(e.target.value);
                    setPage(0);
                  }}
                >
                  <option value="">所有关系</option>
                  {Object.entries(roles).map(([key, label]) => (
                    <option value={key} key={key}>
                      {label}
                    </option>
                  ))}
                </select>
              ) : (
                <select
                  value={scope}
                  aria-label="关注来源"
                  onChange={(e) => {
                    setScope(Number(e.target.value));
                    setPage(0);
                  }}
                >
                  <option value={0}>全部关注</option>
                  {watches.map((w) => (
                    <option value={w.id} key={w.id}>
                      {subject(w)}
                    </option>
                  ))}
                </select>
              )}
              <select
                value={kind}
                aria-label="动态类型"
                onChange={(e) => {
                  setKind(e.target.value);
                  setPage(0);
                }}
              >
                <option value="">全部类型</option>
                {(Object.keys(topics) as Topic[])
                  .filter((k) => !related || k === "issue" || k === "pull")
                  .map((k) => (
                    <option key={k} value={k}>
                      {topics[k]}
                    </option>
                  ))}
              </select>
              <select
                value={state}
                aria-label="事项状态"
                onChange={(e) => {
                  setState(e.target.value);
                  setPage(0);
                }}
              >
                <option value="">全部状态</option>
                <option value="open">进行中</option>
                <option value="closed">已结束</option>
              </select>
              <button
                className="gh-text"
                disabled={hub.busy || !unread.length}
                onClick={() => void mark(unread, false)}
              >
                标记筛选结果已读
              </button>
            </div>
          )}
          {errors.length > 0 && !managing && (
            <button className="gh-watch-error" onClick={() => manage(errors[0].id)}>
              {errors.length} 项未能更新 · {errors[0].error}　查看设置
            </button>
          )}
          {!total ? (
            <div className="gh-empty">
              <span>
                <Icon name="inbox" size={25} />
              </span>
              <h2>{hasFilter ? "没有匹配的动态" : "当前没有可显示的动态"}</h2>
              <p>
                {hasFilter
                  ? "试试清除筛选条件"
                  : "首次获取的内容会按已读保存，之后出现的变化会标为未读。"}
              </p>
              {hasFilter ? (
                <button className="ghost" onClick={() => select("all")}>
                  清除筛选
                </button>
              ) : (
                <button className="ghost" onClick={() => manage(0)}>
                  查看设置
                </button>
              )}
            </div>
          ) : (
            <div className="gh-columns">
              <div className="gh-list">
                <div className="gh-list-heading">
                  <span>
                    {managing ? "本机设置" : "最近更新"} · {total}
                  </span>
                  <small>
                    {managing
                      ? "仅本机"
                      : activity.truncated
                        ? "只加载最近 2,000 项"
                        : limited
                          ? "仅显示最近一批结果"
                          : "本机已读状态"}
                  </small>
                </div>
                <div
                  className="gh-list-items"
                  key={[at, role, kind, mode, state, text, scope].join(":")}
                >
                  {managing
                    ? watchRows.map((w) => (
                        <button
                          key={w.id}
                          className="gh-entry gh-activity-row"
                          aria-pressed={w === watch}
                          onClick={() => setSelected(w.id)}
                        >
                          <span className="gh-topic">{kinds[w.kind]}</span>
                          <span className="gh-entry-main">
                            <strong>{subject(w)}</strong>
                            <span className="gh-entry-desc">
                              {w.note && w.note + " · "}
                              {watchHint(w)}
                            </span>
                          </span>
                          {w.error ? (
                            <small className="gh-warning">检查失败</small>
                          ) : (
                            <Icon name="settings" size={15} />
                          )}
                        </button>
                      ))
                    : visible.map((row) => (
                        <button
                          className="gh-entry gh-activity-row"
                          key={row.id}
                          aria-pressed={row === item}
                          onClick={() => setSelected(row.id)}
                        >
                          <span className="gh-topic" data-unread={row.unread} data-kind={row.kind}>
                            {typeName(row)}
                          </span>
                          <span className="gh-entry-main">
                            <strong>{row.title || row.reference}</strong>
                            <span className="gh-entry-desc">
                              {row.name}
                              {row.kind === "issue" || row.kind === "pull"
                                ? " #" + row.number
                                : ""} · {row.unread && row.change ? row.change : states[row.state]}
                              {related && " · " + itemRoles(row).join(" / ")}
                            </span>
                          </span>
                          <small title={formatDate(row.updatedAt)}>{timeAgo(row.updatedAt)}</small>
                        </button>
                      ))}
                </div>
                {pages > 1 && (
                  <footer className="gh-pagination">
                    <button className="ghost tiny" disabled={!at} onClick={() => setPage(at - 1)}>
                      上一页
                    </button>
                    <span>
                      {at + 1} / {pages}
                    </span>
                    <button
                      className="ghost tiny"
                      disabled={at + 1 >= pages}
                      onClick={() => setPage(at + 1)}
                    >
                      下一页
                    </button>
                  </footer>
                )}
              </div>
              {managing ? (
                <WatchDetails
                  key={watch.id}
                  w={watch}
                  hub={hub}
                  draft={draft}
                  show={() => show(watch.id)}
                  inspect={inspect}
                />
              ) : (
                <ItemDetails
                  key={item.id}
                  item={item}
                  review={review}
                  local={local}
                  hub={hub}
                  draft={draft}
                  manage={manage}
                  inspect={inspect}
                  mark={mark}
                />
              )}
            </div>
          )}
        </>
      )}
    </>
  );
}
