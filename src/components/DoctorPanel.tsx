import type { DoctorReport, ToolCheck } from "../types";
import { Icon } from "./Icon";

interface DoctorPanelProps {
  report: DoctorReport | null;
  loading: boolean;
  onClose: () => void;
  onRefresh: () => void;
}

const STATUS_TEXT: Record<ToolCheck["status"], string> = {
  ok: "正常",
  warn: "注意",
  error: "异常",
  missing: "缺失",
};

export function DoctorPanel({ report, loading, onClose, onRefresh }: DoctorPanelProps) {
  const passed = report ? report.checks.filter((check) => check.status === "ok").length : 0;
  const errors = report?.checks.filter((check) => check.status === "error").length ?? 0;

  return (
    <>
      <div className="modal-backdrop" onClick={onClose} />
      <div className="modal doctor">
        <header className="modal-head">
          <div>
            <h2>环境自检</h2>
            <p>检查 Git、非裸仓库推送、可选工具及本地索引状态</p>
          </div>
          <button className="icon-btn close" onClick={onClose} title="关闭">
            <Icon name="close" size={16} />
          </button>
        </header>

        <div className="modal-body">
          {!report && loading && <div className="drawer-loading">正在检测本地工具…</div>}

          {report?.checks.map((check) => (
            <div className="check-row" key={check.id}>
              <span className={`check-dot ${check.status}`} />
              <div className="check-main">
                <div className="check-title">
                  <span className="check-label">{check.label}</span>
                  <span className={check.required ? "check-req required" : "check-req"}>
                    {check.required ? "必需" : "可选"}
                  </span>
                  {check.version && <span className="check-version">{check.version}</span>}
                  <span className={`check-state ${check.status}`}>{STATUS_TEXT[check.status]}</span>
                </div>
                {check.path && <div className="check-path">{check.path}</div>}
                {check.detail && <div className="check-detail">{check.detail}</div>}
              </div>
            </div>
          ))}
        </div>

        <footer className="modal-foot">
          <span>
            {report
              ? `${passed}/${report.checks.length} 项通过` +
                (report.warnings > 0 ? ` · ${report.warnings} 项注意` : "") +
                (errors > 0 ? ` · ${errors} 项异常` : "") +
                (report.missing > 0 ? ` · ${report.missing} 项缺失` : "")
              : "等待检测"}
          </span>
          <button className="ghost tiny" onClick={onRefresh} disabled={loading}>
            <Icon name="refresh" size={13} />
            {loading ? "检测中…" : "重新检测"}
          </button>
        </footer>
      </div>
    </>
  );
}
