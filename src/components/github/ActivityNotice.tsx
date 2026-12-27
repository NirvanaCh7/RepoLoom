import { Icon } from "../Icon";
import type { Hub } from "./useGithub";

export function ActivityNotice({ hub }: { hub: Hub }) {
  const { busy, stopping, status, notice } = hub;
  if (busy)
    return (
      <div className="gh-notice" role="status">
        <span className="spinner" />
        <span>{stopping ? "正在停止，等待当前请求结束…" : status}</span>
        <button className="ghost tiny" onClick={() => void hub.cancel()} disabled={stopping}>
          停止
        </button>
      </div>
    );
  if (!notice) return null;
  return (
    <div
      className={"gh-notice " + (notice.error ? "error" : "ok")}
      role={notice.error ? "alert" : "status"}
    >
      <Icon name={notice.error ? "more" : "check"} />
      <span>{notice.message}</span>
      <button className="gh-icon" aria-label="关闭提示" onClick={hub.clear}>
        <Icon name="close" size={15} />
      </button>
    </div>
  );
}
