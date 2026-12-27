import { useEffect, useRef, useState } from "react";
import { intervals, kinds, matchWatch, parseWatchInput, subject, topics } from "../../activity";
import type { Target, Watch, WatchKind, WatchSpec, Topic } from "../../activity";
import { Icon } from "../Icon";
import { ActivityNotice } from "./ActivityNotice";
import type { Hub } from "./useGithub";

export type WatchDraft = { target?: Target; edit?: Watch };
interface Props {
  hub: Hub;
  draft: WatchDraft;
  close: () => void;
  show: (id: number, related: boolean) => void;
}
export const personal: Target = { kind: "related", name: "", number: 0 };

export function WatchDialog({ hub, draft, close, show }: Props) {
  const { account, activity } = hub.data!;
  const { edit } = draft;
  const seed = edit ?? draft.target;
  const ref = useRef<HTMLDialogElement>(null);
  const [kind, setKind] = useState<WatchKind>(seed?.kind ?? "repo");
  const [address, setAddress] = useState(seed?.name ?? "");
  const [number, setNumber] = useState(seed?.number ? String(seed.number) : "");
  const [chosen, setChosen] = useState<Topic[]>(edit?.topics ?? ["release", "issue", "pull", "commit"]);
  const [minutes, setMinutes] = useState(edit?.minutes ?? (kind === "related" ? 0 : 30));
  const [muted, setMuted] = useState(edit?.muted ?? false);
  const [note, setNote] = useState(edit?.note ?? "");
  const [guest, setGuest] = useState(edit ? edit.account === 0 : !account);
  const related = kind === "related";
  const target = related ? personal : parseWatchInput(address, kind, number);
  const existing = target && !edit ? matchWatch(activity.watches, target) : null;
  const invalid = !target || !!existing || (kind === "repo" && !chosen.length);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  function onAddress(value: string) {
    const parsed = parseWatchInput(value);
    if (parsed && parsed.kind !== "repo") {
      setAddress(parsed.name);
      setNumber(String(parsed.number));
      setKind(parsed.kind);
    } else {
      setAddress(value);
    }
  }
  async function submit() {
    if (!target || invalid || hub.busy) return;
    const spec: WatchSpec = {
      kind: target.kind,
      name: target.name,
      number: target.number,
      minutes,
      muted,
      note,
      topics: kind === "repo" ? chosen : [],
    };
    if (edit) {
      const ok = await hub.run({ action: "configureWatch", id: edit.id, spec });
      if (ok !== undefined) close();
    } else {
      const id = await hub.run(
        { action: "follow", spec, guest },
        {
          label: "正在读取最近动态",
          success: related ? "已读取相关事项，首次结果已标为已读" : "已添加本机关注，首次结果已标为已读",
        },
      );
      if (id !== undefined) show(id, related);
    }
  }
  return (
    <dialog
      ref={ref}
      className="gh-modal gh-watch-dialog"
      aria-labelledby="watch-title"
      onCancel={(e) => {
        e.preventDefault();
        if (!hub.busy) close();
      }}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <header>
          <h2 id="watch-title">{edit ? "关注设置" : related ? "获取与我相关的事项" : "添加关注"}</h2>
          <button
            type="button"
            className="gh-icon"
            aria-label="关闭"
            onClick={close}
            disabled={hub.busy}
          >
            <Icon name="close" />
          </button>
        </header>
        <div className="gh-modal-body">
          <fieldset disabled={hub.busy}>
            {edit || related ? (
              <div className="gh-source">
                <strong>{subject(seed!)}</strong>
                <small>
                  {guest ? "匿名访问" : "使用 @" + account?.login} · {kinds[kind]}
                </small>
              </div>
            ) : (
              <>
                <label className="gh-field">
                  仓库、Issue 或 PR 地址
                  <input
                    autoFocus
                    value={address}
                    placeholder="owner/repo 或 GitHub 详情链接"
                    autoComplete="off"
                    onChange={(e) => onAddress(e.target.value)}
                  />
                </label>
                <div className="gh-watch-type">
                  <select
                    aria-label="关注类型"
                    value={kind}
                    onChange={(e) => setKind(e.target.value as WatchKind)}
                  >
                    <option value="repo">整个仓库</option>
                    <option value="issue">单个 Issue</option>
                    <option value="pull">单个 PR</option>
                  </select>
                  {kind !== "repo" && (
                    <input
                      aria-label="Issue 或 PR 编号"
                      type="number"
                      min="1"
                      step="1"
                      max="2147483647"
                      placeholder="编号"
                      value={number}
                      onChange={(e) => setNumber(e.target.value)}
                    />
                  )}
                </div>
                {address && !target && (
                  <small className="gh-warning">
                    请输入有效的 GitHub 仓库和对应编号。可直接粘贴 issues 或 pull 详情链接。
                  </small>
                )}
              </>
            )}
            {kind === "repo" && (
              <div className="gh-topic-grid">
                {(Object.keys(topics) as Topic[]).map((topic) => (
                  <label key={topic} className="gh-check">
                    <input
                      type="checkbox"
                      checked={chosen.includes(topic)}
                      onChange={() =>
                        setChosen((list) =>
                          list.includes(topic) ? list.filter((t) => t !== topic) : [...list, topic],
                        )
                      }
                    />
                    {topics[topic]}
                    {topic === "commit" ? "最新提交" : ""}
                  </label>
                ))}
              </div>
            )}
            {kind === "repo" && (
              <small>
                每次读取最近 50 条 Issue 和 PR、15 个 Release
                及默认分支最新提交中所选的类型。活跃仓库可能遗漏较早更新。
              </small>
            )}
            {related && (
              <p>
                查询我创建、被指派、被提及、评论过和待我审查的事项。各取最近 50
                条，合并重复结果。每次最多发出 5 个搜索请求。
              </p>
            )}
            <label className="gh-field">
              应用运行时检查更新
              <select value={minutes} onChange={(e) => setMinutes(Number(e.target.value))}>
                {Object.entries(intervals).map(([n, text]) => (
                  <option key={n} value={n}>
                    {text}
                  </option>
                ))}
              </select>
            </label>
            {!related && (
              <label className="gh-field">
                本机备注
                <input
                  placeholder="例如，等待新版本或问题修复"
                  maxLength={300}
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                />
              </label>
            )}
            {account && !edit && !related && (
              <label className="gh-check">
                <input type="checkbox" checked={!guest} onChange={(e) => setGuest(!e.target.checked)} />
                使用 @{account.login} 查询，支持有权限的私有仓库
              </label>
            )}
            <label className="gh-check">
              <input type="checkbox" checked={muted} onChange={(e) => setMuted(e.target.checked)} />
              静默，保留更新但不计入侧栏未读数
            </label>
            <p className="gh-tip">
              <Icon name="lock" />
              {!edit ? "保存后立即只读查询一次。" : ""}
              {guest ? "匿名访问使用 IP 配额。" : ""}关注和已读状态只存本机，不更改 GitHub Watch 或通知。
            </p>
            {existing && (
              <p className="gh-warning">
                已保存在本机。{" "}
                <button type="button" className="gh-text" onClick={() => show(existing.id, related)}>
                  查看这条关注
                </button>
              </p>
            )}
          </fieldset>
          <ActivityNotice hub={hub} />
        </div>
        <footer>
          <button type="button" className="ghost" onClick={close} disabled={hub.busy}>
            取消
          </button>
          <button className="primary" type="submit" disabled={invalid || hub.busy}>
            {edit ? "保存设置" : related ? "查询相关事项" : "关注并检查"}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
