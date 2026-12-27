import { useMemo, useState } from "react";
import { catalog, emptyEntry, filterEntries, githubSlug, restBalance } from "../../github";
import type { Archive, Entry, Rate, Snapshot, Sort, Tab } from "../../github";
import { formatDate, hueFor, initials, timeAgo } from "../../utils";
import { BrandMark } from "../BrandMark";
import { Icon } from "../Icon";
import type { IconName } from "../Icon";
import { ActivityNotice } from "./ActivityNotice";
import { Billing } from "./Billing";
import { EntryDetails } from "./EntryDetails";
import { GithubDialog } from "./GithubDialog";
import type { ActionDialog } from "./GithubDialog";
import type { Hub } from "./useGithub";
import { ActivityPanel } from "./ActivityPanel";
import { WatchDialog } from "./WatchDialog";
import type { WatchDraft } from "./WatchDialog";
import { managedRows, scopes, unreadCount, matchWatch } from "../../activity";
import type { Scope } from "../../activity";
import "./github.css";

interface Props {
  hub: Hub;
  home: string;
  initialName: string;
  onBack: (id?: number) => void;
}
const titles: Record<Tab, [string, IconName, string]> = {
  feed: ["关注动态", "bell", "仓库、Issue 和 PR 的本机关注"],
  related: ["与我相关", "inbox", "与你相关的 Issue 和 PR"],
  pins: ["隐秘 Star", "lock", "收藏、标签和备注仅保存在这台设备上"],
  saved: ["隐秘 Fork", "download", "本地克隆、源码 ZIP 和独立私有副本"],
  links: ["关联本地", "folder", "按主远端匹配已索引的 GitHub 仓库"],
  stars: ["GitHub Star", "star", "管理账号在 GitHub 上的 Star 关系"],
  repos: ["我的仓库", "github", "当前账号拥有的公开与私有仓库"],
  forks: ["Fork 同步", "branch", "比较和同步 GitHub 原生 fork 的默认分支"],
  billing: ["用量与账单", "bill", "查看 GitHub Actions 与 Git LFS 用量和费用"],
};
const pageSize = 50;

function RestQuota({ rate, guest }: { rate: Rate; guest: boolean }) {
  const now = Date.now();
  const balance = restBalance(rate, now);
  if (!balance) return null;
  const limited = !!rate.retryAt && rate.retryAt > now;
  const until = limited ? rate.retryAt : rate.resetAt;
  const scope = guest ? "匿名请求共享 IP 的配额" : "同一用户的 gh 和直连请求通常共享配额";
  return (
    <small
      className={limited ? "gh-warning" : undefined}
      title={
        scope +
        "。剩余次数 / 上限取自 GitHub 响应头，与 Actions 和 LFS 费用无关。上次读取 " +
        formatDate(rate.observedAt)
      }
    >
      {guest ? "匿名" : "账号"} REST {balance}
      {until && until > now ? " · " + formatDate(until).slice(-5) + (limited ? " 可重试" : " 重置") : ""}
    </small>
  );
}

function Row({
  row,
  active,
  tab,
  choose,
}: {
  row: Entry;
  active: boolean;
  tab: Tab;
  choose: () => void;
}) {
  const [owner, name] = row.name.split("/");
  const { repo, pin, archives, copies, links } = row;
  const saved = [
    links.some((l) => l.clonedAt != null) ? "Git 克隆" : "",
    archives.length ? archives.length + " 份 ZIP" : "",
    copies.length ? "私有副本" : "",
  ]
    .filter(Boolean)
    .join(" · ");
  const description =
    tab === "saved"
      ? saved
      : tab === "links"
        ? links[0]?.path
        : (tab === "pins" && [pin?.tags, pin?.note].filter(Boolean).join(" · ")) ||
          repo?.description ||
          saved ||
          repo?.branch ||
          "仅本机记录";
  const hue = hueFor(owner);
  return (
    <button className="gh-entry" aria-pressed={active} onClick={choose}>
      <span
        className="gh-initials"
        style={{ color: "hsl(" + hue + " 54% 54%)", background: "hsl(" + hue + " 65% 60% / 0.14)" }}
      >
        {initials(owner)}
      </span>
      <span className="gh-entry-main">
        <span className="gh-entry-name">
          <span>{owner} / </span>
          <strong>{name}</strong>
        </span>
        <span className="gh-entry-desc">{description}</span>
      </span>
      <span className="gh-entry-side">
        {tab === "pins" ? (
          timeAgo(pin?.savedAt)
        ) : tab === "saved" ? (
          copies.some((c) => c.lastError || !c.syncedAt) ? (
            <span className="gh-warning">待处理</span>
          ) : archives.some((a) => !a.exists) ? (
            <span className="gh-warning">文件缺失</span>
          ) : (
            <Icon name={archives.length ? "zip" : "branch"} size={14} />
          )
        ) : tab === "links" ? (
          links.length + " 个副本"
        ) : repo?.private ? (
          <>
            <Icon name="lock" size={13} />
            Private
          </>
        ) : repo?.fork ? (
          <>
            <Icon name="branch" size={13} />
            Fork
          </>
        ) : repo?.stars != null ? (
          <>
            <Icon name="star" size={13} />
            {repo.stars.toLocaleString()}
          </>
        ) : null}
      </span>
    </button>
  );
}

export function GitHubWorkspace(props: Props) {
  const { hub, onBack } = props;
  if (!hub.data)
    return (
      <div className="app gh-loading">
        <ActivityNotice hub={hub} />
        {hub.notice ? (
          <>
            <button className="ghost" onClick={() => onBack()}>
              本地仓库
            </button>
            <button className="primary" onClick={() => void hub.reload()}>
              重新读取
            </button>
          </>
        ) : (
          <span>正在读取本机记录…</span>
        )}
      </div>
    );
  return <LoadedWorkspace {...props} data={hub.data} />;
}

function LoadedWorkspace({ home, initialName, onBack, hub, data }: Props & { data: Snapshot }) {
  const { busy } = hub;
  const [tab, setTab] = useState<Tab>(() =>
    initialName
      ? "links"
      : unreadCount(data.activity, false)
        ? "feed"
        : unreadCount(data.activity, true)
          ? "related"
          : "pins",
  );
  const [search, setSearch] = useState(initialName);
  const [sort, setSort] = useState<Sort>("default");
  const [picked, setPicked] = useState(initialName.toLowerCase());
  const [dialog, setDialog] = useState<ActionDialog | null>(null);
  const [page, setPage] = useState(0);
  const [actionsRepo, setActionsRepo] = useState("");
  const [watchDraft, setWatchDraft] = useState<WatchDraft | null>(null);
  const [focus, setFocus] = useState(0);
  const [scope, setScope] = useState<Scope>("all");
  const lists = useMemo(() => catalog(data), [data]);
  const rows = useMemo(
    () =>
      tab === "billing" || tab === "feed" || tab === "related"
        ? []
        : filterEntries(managedRows(lists[tab], scope, data.activity.watches), search, sort),
    [tab, lists, search, sort, data, scope],
  );
  const { account, rate } = data;
  const activity = data.activity;
  const openWatch = (d: WatchDraft) => {
    hub.clear();
    setWatchDraft(d);
  };
  const kind = tab === "stars" ? "stars" : tab === "repos" || tab === "forks" ? "repos" : null;
  const synced = kind === "stars" ? data.starsSynced : data.reposSynced;
  const totalPages = Math.max(1, Math.ceil(rows.length / pageSize));
  const currentPage = Math.min(page, totalPages - 1);
  const visible = rows.slice(currentPage * pageSize, (currentPage + 1) * pageSize);
  const exact = githubSlug(search);
  const manual =
    exact && !visible.some((r) => r.name.toLowerCase() === exact.toLowerCase())
      ? (lists.byName.get(exact.toLowerCase()) ?? emptyEntry(exact))
      : null;
  const selected =
    manual ??
    visible.find((e) => e.name.toLowerCase() === (picked || exact?.toLowerCase())) ??
    visible[0];
  const select = (next: Tab, name = "") => {
    setFocus(0);
    setScope("all");
    setTab(next);
    setPicked(name.toLowerCase());
    setSearch("");
    setSort("default");
    setPage(0);
    setActionsRepo("");
  };
  const open = (value: ActionDialog) => {
    hub.clear();
    setDialog(value);
  };
  const review = async (item: Archive) => {
    const preview = await hub.run(
      { action: "checkArchive", path: item.path },
      { guest: !item.authenticated, label: "正在核对默认分支 SHA" },
    );
    if (!preview) return;
    if (preview.base === preview.head) hub.say("上游 SHA 与本地记录相同，无需下载");
    else open({ kind: "diff", archive: item, preview });
  };
  const connect = async () => {
    const result = await hub.run({ action: "connect" }, { label: "正在读取本机 GitHub 凭据" });
    if (result) {
      hub.say("已连接 @" + result.login + "，选择「我的仓库」或「GitHub Star」后点刷新");
      if (account && account.id !== result.id) select("repos");
    }
  };
  const disconnect = async () => {
    if (
      !(await hub.ask(
        "断开 GitHub 连接",
        "清除本机的账号列表缓存和在线账单缓存。账号关注和动态会保留并暂停检查，匿名关注照常运行。保留隐秘 Star、克隆、私有副本关联及导入报告，不退出 gh。",
        "断开连接",
      ))
    )
      return;
    const result = await hub.run(
      { action: "disconnect" },
      { success: "已断开连接，保留本机收藏和源码记录" },
    );
    if (result !== undefined) select("pins");
  };
  const refresh = () =>
    kind && void hub.run({ action: "refresh", kind }, { label: "正在刷新 GitHub 列表" });
  function navigation(keys: Tab[]) {
    return keys.map((key) => (
      <button
        key={key}
        className="gh-nav"
        aria-current={key === tab ? "page" : undefined}
        disabled={busy}
        onClick={() => {
          select(key);
          hub.clear();
        }}
      >
        <Icon name={titles[key][1]} size={17} />
        <span>{titles[key][0]}</span>
        {key === "feed" || key === "related" ? (
          unreadCount(activity, key === "related") > 0 ? (
            <small className="gh-unread">{unreadCount(activity, key === "related")}</small>
          ) : null
        ) : (
          key !== "billing" && (
            <small>
              {!account && ["repos", "stars", "forks"].includes(key) ? "—" : lists[key].length}
            </small>
          )
        )}
      </button>
    ));
  }
  const add = () => open({ kind: tab === "saved" ? "save" : "pin", name: exact ?? "" });
  return (
    <div className="app gh">
      <aside className="sidebar gh-sidebar">
        <div className="brand">
          <BrandMark className="brand-mark" />
          <div className="brand-text">
            <h1>RepoLoom</h1>
            <p>GitHub 工作台</p>
          </div>
        </div>
        <button className="gh-switch" disabled={busy} onClick={() => onBack()}>
          <Icon name="chevron" size={14} />
          <span>返回本地仓库</span>
        </button>
        <nav aria-label="GitHub 导航">
          <h3>本机</h3>
          {navigation(["pins", "saved", "links", "feed"])}
          <h3>GitHub</h3>
          {navigation(["related", "stars", "repos", "forks", "billing"])}
        </nav>
        <div className="gh-account">
          <div className="gh-user">
            <Icon name="github" size={20} />
            <strong>{account ? "@" + account.login : "未连接账号"}</strong>
            {account && <span>{account.source}</span>}
          </div>
          {account && <RestQuota rate={rate} guest={false} />}
          <RestQuota rate={data.guestRate} guest={true} />
          {account ? (
            <>
              {!rate.observedAt && (
                <small>显示本机缓存 · 上次连接 {formatDate(account.checkedAt)}</small>
              )}
              <div className="gh-actions">
                <button className="gh-text" onClick={() => void connect()} disabled={busy}>
                  重新连接
                </button>
                <button className="gh-text" onClick={() => void disconnect()} disabled={busy}>
                  断开连接
                </button>
              </div>
            </>
          ) : (
            <>
              <small>使用 gh auth login 或环境变量 GH_TOKEN。隐秘收藏无需登录。</small>
              <button className="ghost" onClick={() => void connect()} disabled={busy}>
                <Icon name="github" />
                连接 GitHub
              </button>
            </>
          )}
        </div>
      </aside>
      <main className="gh-main">
        {tab === "feed" || tab === "related" ? (
          <ActivityPanel
            key={[tab, focus, account?.id].join(":")}
            hub={hub}
            related={tab === "related"}
            draft={openWatch}
            initial={focus}
            dialogOpen={!!watchDraft || !!dialog}
            review={review}
            local={onBack}
            connect={() => void connect()}
            inspect={(name) => {
              select("links", name);
              setSearch(name);
              hub.clear();
            }}
          />
        ) : (
          <>
            <header className="gh-top">
              <div>
                <h1>{titles[tab][0]}</h1>
                <p>
                  {titles[tab][2]}
                  {kind && synced ? " · " + timeAgo(synced) + "刷新" : ""}
                </p>
              </div>
              {kind ? (
                <button
                  className="primary"
                  disabled={busy}
                  onClick={() => (account ? refresh() : void connect())}
                >
                  <Icon name={account ? "refresh" : "github"} size={16} />
                  {!account ? "连接 GitHub" : kind === "stars" ? "刷新 Star" : "刷新仓库"}
                </button>
              ) : (
                tab !== "billing" && (
                  <button className="primary" disabled={busy} onClick={add}>
                    <Icon name="plus" />
                    {tab === "saved" ? "保存源码" : "添加隐秘 Star"}
                  </button>
                )
              )}
            </header>
            {!dialog && !watchDraft && <ActivityNotice hub={hub} />}
            {tab === "billing" ? (
              <Billing key={account?.id ?? "guest"} hub={hub} home={home} actionsRepo={actionsRepo} />
            ) : (
              <>
                <div className="gh-controls">
                  <div className="gh-search">
                    <Icon name="search" />
                    <input
                      type="text"
                      value={search}
                      placeholder="搜索列表、标签或输入 owner/repo、GitHub 地址"
                      aria-label="搜索仓库或输入地址"
                      onChange={(e) => {
                        setSearch(e.target.value);
                        setPicked("");
                        setPage(0);
                      }}
                    />
                    {search && (
                      <button
                        aria-label="清空搜索"
                        className="gh-icon"
                        onClick={() => {
                          setSearch("");
                          setPage(0);
                        }}
                      >
                        <Icon name="close" size={14} />
                      </button>
                    )}
                  </div>
                  {(tab === "repos" || tab === "stars") && (
                    <select
                      aria-label="仓库筛选"
                      value={scope}
                      onChange={(e) => {
                        setScope(e.target.value as Scope);
                        setPage(0);
                        setPicked("");
                      }}
                    >
                      {Object.entries(scopes).map(([key, title]) => (
                        <option value={key} key={key}>
                          {title}
                        </option>
                      ))}
                    </select>
                  )}
                  <select
                    value={sort}
                    aria-label="仓库排序"
                    onChange={(e) => {
                      setSort(e.target.value as Sort);
                      setPage(0);
                      setPicked("");
                    }}
                  >
                    <option value="default">默认排序</option>
                    <option value="name">仓库名称</option>
                    <option value="updated">最近推送</option>
                    <option value="stars">Star 数量</option>
                  </select>
                </div>
                {!selected ? (
                  <div className="gh-empty">
                    <span>
                      <Icon name={titles[tab][1]} size={30} />
                    </span>
                    <h2>
                      {search
                        ? "没有找到匹配项"
                        : kind
                          ? !account
                            ? "连接账号以管理 GitHub 仓库"
                            : synced
                              ? "列表中暂时没有仓库"
                              : "尚未刷新列表"
                          : tab === "saved"
                            ? "保存一份源码到本机"
                            : tab === "links"
                              ? "尚无已关联的 GitHub 仓库"
                              : "把感兴趣的仓库留在本机"}
                    </h2>
                    <p>
                      {search
                        ? "试试输入 owner/repo，或粘贴完整 GitHub 仓库地址"
                        : kind
                          ? "只有在你点击刷新时才获取仓库列表。"
                          : tab === "links"
                            ? "扫描以 GitHub 为主远端的本地仓库后，会在此关联。"
                            : tab === "saved"
                              ? "克隆完整 Git 仓库或下载带 SHA 的 ZIP。需要时再推到独立私有仓库。"
                              : "无需账号，直接粘贴 GitHub 地址，添加标签与备注。没有公开 Star 记录。"}
                    </p>
                    {search ? (
                      <button className="ghost" onClick={() => setSearch("")}>
                        清空搜索
                      </button>
                    ) : !kind && tab !== "links" ? (
                      <button className="ghost" onClick={add} disabled={busy}>
                        <Icon name={tab === "saved" ? "download" : "lock"} />
                        {tab === "saved" ? "选择保存方式" : "添加第一条收藏"}
                      </button>
                    ) : null}
                  </div>
                ) : (
                  <div className="gh-columns">
                    <div className="gh-list">
                      <div className="gh-list-heading">
                        <span>{manual ? "输入的仓库" : "仓库"}</span>
                        <small>{manual ? "未联网" : rows.length + " 项"}</small>
                      </div>
                      <div
                        className="gh-list-items"
                        key={tab + ":" + currentPage + ":" + sort + ":" + search}
                      >
                        {(manual ? [manual] : visible).map((row) => (
                          <Row
                            key={row.name}
                            tab={tab}
                            row={row}
                            active={selected === row}
                            choose={() => setPicked(row.name.toLowerCase())}
                          />
                        ))}
                      </div>
                      {!manual && totalPages > 1 && (
                        <footer className="gh-pagination">
                          <button
                            className="ghost tiny"
                            disabled={currentPage === 0}
                            onClick={() => setPage(currentPage - 1)}
                          >
                            上一页
                          </button>
                          <span>
                            {currentPage + 1} / {totalPages}
                          </span>
                          <button
                            className="ghost tiny"
                            disabled={currentPage + 1 >= totalPages}
                            onClick={() => setPage(currentPage + 1)}
                          >
                            下一页
                          </button>
                        </footer>
                      )}
                    </div>
                    <EntryDetails
                      key={[tab, selected.name, account?.id, data.reposSynced, data.starsSynced].join(
                        ":",
                      )}
                      hub={hub}
                      row={selected}
                      home={home}
                      tab={tab}
                      open={open}
                      local={onBack}
                      review={review}
                      watch={() => {
                        const target = { kind: "repo" as const, name: selected.name, number: 0 };
                        const track = matchWatch(activity.watches, target);
                        if (track) {
                          select("feed");
                          setFocus(track.id);
                          hub.clear();
                        } else openWatch({ target });
                      }}
                      actions={() => {
                        select("billing");
                        setActionsRepo(selected.name);
                        hub.clear();
                      }}
                    />
                  </div>
                )}
              </>
            )}
          </>
        )}
      </main>
      {watchDraft && (
        <WatchDialog
          draft={watchDraft}
          hub={hub}
          close={() => setWatchDraft(null)}
          show={(id, related) => {
            setWatchDraft(null);
            select(related ? "related" : "feed");
            setFocus(id);
          }}
        />
      )}
      {dialog && (
        <GithubDialog hub={hub} dialog={dialog} close={() => setDialog(null)} select={select} />
      )}
    </div>
  );
}
