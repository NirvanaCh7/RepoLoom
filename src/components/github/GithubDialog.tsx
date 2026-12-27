import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type { Archive, ArchivePreview, Link, PrivateCopy, Tab } from "../../github";
import { githubSlug } from "../../github";
import { Icon } from "../Icon";
import { ActivityNotice } from "./ActivityNotice";
import { ArchiveDiff } from "./ArchiveDiff";
import type { Hub } from "./useGithub";

export type ActionDialog =
  | { kind: "pin" | "save"; name: string; authenticated?: boolean }
  | { kind: "publish"; link: Link }
  | { kind: "syncCopy"; copy: PrivateCopy }
  | { kind: "diff"; archive: Archive; preview: ArchivePreview };

export interface DialogProps {
  dialog: ActionDialog;
  hub: Hub;
  close: () => void;
  select: (tab: Tab, name: string) => void;
}

export function GithubDialog(props: DialogProps) {
  const { dialog, hub, close } = props;
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const modal = ref.current!;
    modal.showModal();
    return () => modal.close();
  }, []);
  // Diff previews have a separate cleanup path for their temporary file.
  const archive = dialog.kind === "diff";
  return (
    <dialog
      ref={ref}
      className={archive ? "gh-modal gh-diff" : "gh-modal"}
      aria-labelledby="gh-modal-title"
      onCancel={(e) => {
        e.preventDefault();
        if (!hub.busy) {
          if (archive) ref.current?.querySelector<HTMLButtonElement>("[data-dismiss]")?.click();
          else close();
        }
      }}
    >
      {dialog.kind === "diff" ? (
        <ArchiveDiff hub={hub} archive={dialog.archive} preview={dialog.preview} close={close} />
      ) : (
        <EditDialog {...props} dialog={dialog} />
      )}
    </dialog>
  );
}

function EditDialog({
  dialog,
  hub,
  close,
  select,
}: DialogProps & { dialog: Exclude<ActionDialog, { kind: "diff" }> }) {
  const data = hub.data!;
  const { account } = data;
  const sync = dialog.kind === "syncCopy" ? dialog.copy : null;
  const link = dialog.kind === "publish" ? dialog.link : null;
  const publishing = !!(sync || link);
  const recordedLicense = (link?.license ?? sync?.license)?.trim();
  const license =
    recordedLicense && !/^(NOASSERTION|NONE)$/i.test(recordedLicense) ? recordedLicense : null;
  const [name, setName] = useState("name" in dialog ? dialog.name : (link?.name ?? sync?.source ?? ""));
  const slug = githubSlug(name);
  const pin = data.pins.find((p) => p.name.toLowerCase() === slug?.toLowerCase());
  const [mode, setMode] = useState<"git" | "zip">("git");
  const [auth, setAuth] = useState(!!(account && "authenticated" in dialog && dialog.authenticated));
  const [lfs, setLfs] = useState(sync?.lfs ?? false);
  const [disable, setDisable] = useState(!sync);
  const [target, setTarget] = useState(
    sync?.target.split("/")[1] ?? (slug?.split("/")[1] ?? "") + "-private",
  );
  const existing =
    link &&
    account &&
    data.copies.find(
      (copy) => copy.target.toLowerCase() === (account.login + "/" + target.trim()).toLowerCase(),
    );
  const title = publishing
    ? sync
      ? sync.syncedAt
        ? "同步私有副本"
        : "重试私有推送"
      : "推到独立私有仓库"
    : dialog.kind === "pin"
      ? pin
        ? "编辑隐秘 Star"
        : "添加隐秘 Star"
      : "隐秘 Fork";
  const button = publishing
    ? sync
      ? "确认推送"
      : "创建并推送"
    : dialog.kind === "pin"
      ? "保存到本机"
      : mode === "git"
        ? "选择目录并克隆"
        : "选择目录并下载";
  const isZip = dialog.kind === "save" && mode === "zip";

  async function submit(form: HTMLFormElement) {
    if (!slug || hub.busy || existing) return;
    if (dialog.kind === "pin") {
      const values = new FormData(form);
      const result = await hub.run(
        {
          action: "pin",
          name: slug,
          note: String(values.get("note") ?? ""),
          tags: String(values.get("tags") ?? ""),
        },
        { success: "已保存到本机，GitHub Star 未改动" },
      );
      if (result !== undefined) {
        select("pins", result);
        close();
      }
      return;
    }
    if (dialog.kind === "save") {
      try {
        const dir = await open({
          directory: true,
          multiple: false,
          title: isZip ? "选择 ZIP 保存目录" : "选择克隆的上级目录",
        });
        if (!dir || typeof dir !== "string") return;
        const result = isZip
          ? await hub.run(
              { action: "archive", name: slug, dir },
              { guest: !auth, label: "正在读取默认分支 SHA" },
            )
          : await hub.run(
              { action: "clone", name: slug, dir, lfs },
              {
                guest: !auth,
                label: "正在核对源仓库",
                success: "已克隆并加入本地索引。需要云端副本时，点击「推到私有仓库」",
              },
            );
        if (result !== undefined) {
          select("saved", slug);
          close();
        }
      } catch (error) {
        hub.say(String(error), true);
      }
      return;
    }
    if (!account) return;
    const result = sync
      ? await hub.run(
          { action: "syncCopy", id: sync.targetId, lfs, disable },
          { label: "正在准备私有副本" },
        )
      : link?.clonedAt
        ? await hub.run(
            {
              action: "publish",
              options: {
                path: link.path,
                source: link.name,
                savedAt: link.clonedAt,
                target: target.trim(),
                lfs,
              },
            },
            { label: "正在准备克隆快照" },
          )
        : undefined;
    if (result !== undefined) {
      select("saved", slug);
      close();
    }
  }

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void submit(e.currentTarget);
      }}
    >
      <header>
        <h2 id="gh-modal-title">{title}</h2>
        <button type="button" className="gh-icon" disabled={hub.busy} onClick={close} aria-label="关闭">
          <Icon name="close" />
        </button>
      </header>
      <div className="gh-modal-body">
        <fieldset disabled={hub.busy}>
          {publishing ? (
            <div className="gh-source">
              <span>源仓库</span>
              <strong>{slug}</strong>
              {link && (
                <small>
                  {link.path} · {link.refCount} 个引用
                </small>
              )}
              <small className={license ? undefined : "gh-warning"}>
                {license
                  ? `克隆时识别的许可证 · ${license}，请以实际文件为准`
                  : "未识别到许可证。请先核对授权，公开可读不代表允许独立重推。"}
              </small>
            </div>
          ) : (
            <label className="gh-field">
              GitHub 仓库
              <input
                autoFocus={!name}
                value={name}
                placeholder="owner/repo 或 HTTPS、SSH 地址"
                autoComplete="off"
                onChange={(e) => setName(e.target.value)}
                readOnly={"name" in dialog && !!dialog.name}
              />
              {name && !slug && (
                <small className="gh-warning">请输入 GitHub 仓库地址，不含凭据、查询参数或子路径</small>
              )}
            </label>
          )}
          {dialog.kind === "pin" && (
            <div key={slug?.toLowerCase() ?? ""} className="gh-form-flow">
              <label className="gh-field">
                标签
                <input
                  name="tags"
                  maxLength={300}
                  autoFocus={!!name}
                  defaultValue={pin?.tags ?? ""}
                  placeholder="工具，学习，待研究"
                />
              </label>
              <label className="gh-field">
                备注
                <textarea
                  name="note"
                  maxLength={4000}
                  defaultValue={pin?.note ?? ""}
                  placeholder="为什么收藏这个仓库？"
                  rows={4}
                />
              </label>
              <p className="gh-tip">
                <Icon name="lock" />
                仅写入本机数据库，不联网，不改变 GitHub 的 Star 或 Watch。
              </p>
            </div>
          )}
          {dialog.kind === "save" && (
            <>
              <div className="gh-choices">
                <button type="button" aria-pressed={!isZip} onClick={() => setMode("git")}>
                  <Icon name="branch" size={18} />
                  <strong>Git 克隆</strong>
                  <small>提交历史、分支和标签，可再推到私有仓库</small>
                </button>
                <button type="button" aria-pressed={isZip} onClick={() => setMode("zip")}>
                  <Icon name="zip" size={18} />
                  <strong>源码 ZIP</strong>
                  <small>只存默认分支快照，按 SHA 检查更新</small>
                </button>
              </div>
              {account && (
                <label className="gh-check">
                  <input type="checkbox" checked={auth} onChange={(e) => setAuth(e.target.checked)} />
                  使用 @{account.login} 身份访问源仓库
                </label>
              )}
              {!auth && <small>不带账号凭据请求公开仓库。GitHub 仍能收到网络请求。</small>}
              {isZip ? (
                <p className="gh-tip">
                  不含 .git，不自动解压。更新前可逐文件查看差异，确认后另存新版。LFS 文件可能只有指针。
                </p>
              ) : (
                <p className="gh-tip">
                  先克隆到新目录，不创建 GitHub fork。可稍后从克隆记录创建独立私有副本。
                </p>
              )}
            </>
          )}
          {publishing && (
            <>
              {sync ? (
                <div className="gh-source">
                  <span>私有目标</span>
                  <strong>{sync.target}</strong>
                </div>
              ) : (
                <label className="gh-field">
                  新建 Private 仓库
                  <div className="gh-target">
                    <span>{account?.login} /</span>
                    <input
                      value={target}
                      onChange={(e) => setTarget(e.target.value)}
                      maxLength={100}
                      required
                      autoFocus
                    />
                  </div>
                </label>
              )}
              {existing && (
                <p className="gh-warning">
                  {existing.target} 已关联到 {existing.source}。
                  <button
                    type="button"
                    className="gh-text"
                    onClick={() => {
                      select("saved", existing.source);
                      close();
                    }}
                  >
                    {existing.syncedAt ? "查看现有副本" : "转到重试私有推送"}
                  </button>
                </p>
              )}
              <label className="gh-check">
                <input
                  type="checkbox"
                  checked={disable}
                  disabled={!sync}
                  onChange={(e) => setDisable(e.target.checked)}
                />
                推送前关闭目标仓库的 GitHub Actions
              </label>
              <small>
                {disable
                  ? "会同时停用目标仓库的手动和自动工作流，保留 CI 文件。"
                  : "仅当目标 Actions 已停用时推送。"}{" "}
                无法确认私有状态或 Actions 状态时会停止。
              </small>
              <p className="gh-tip">
                {sync?.syncedAt
                  ? "将从源仓库重新拉取上游。"
                  : "只推送克隆时的分支和标签，不上传后来的本地提交或未提交文件。"}
                不强推，不删除目标引用。
                请确认有权将源码和提交历史复制到该账号，遵守组织规则并保留许可与署名。
              </p>
            </>
          )}
          {dialog.kind !== "pin" && !isZip && (
            <>
              <label className="gh-check">
                <input type="checkbox" checked={lfs} onChange={(e) => setLfs(e.target.checked)} />
                {publishing ? "传输全部引用的 Git LFS 对象" : "下载当前工作区的 Git LFS 大文件"}
              </label>
              <small>
                {lfs
                  ? "需要 git-lfs，可能增加 GitHub 存储或带宽费用。"
                  : "默认仅保留 LFS 指针。含 LFS 的仓库推送时可能需要勾选此项。"}
              </small>
            </>
          )}
        </fieldset>
        <ActivityNotice hub={hub} />
      </div>
      <footer>
        <button type="button" disabled={hub.busy} className="ghost" onClick={close}>
          取消
        </button>
        <button
          type="submit"
          className="primary"
          disabled={
            hub.busy ||
            !slug ||
            !!existing ||
            (publishing &&
              (!account ||
                !githubSlug(account.login + "/" + target.trim()) ||
                target.trim().toLowerCase().endsWith(".git")))
          }
        >
          {button}
        </button>
      </footer>
    </form>
  );
}
