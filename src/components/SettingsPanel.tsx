import { lazy, Suspense, useState } from "react";
import type { DoctorReport, IgnoredPath } from "../types";
import type { ThemeMode } from "../theme";
import { Icon } from "./Icon";
import { shortenPath } from "../utils";

const LicensePanel = lazy(() => import("./LicensePanel"));

interface SettingsPanelProps {
  themeMode: ThemeMode;
  onTheme: (mode: ThemeMode) => void;
  home: string;
  ignored: IgnoredPath[];
  ignoredLoading: boolean;
  onUnignore: (path: string) => void;
  doctor: DoctorReport | null;
  onOpenDoctor: () => void;
  onResetData: () => void;
  resetting: boolean;
  onClose: () => void;
}

const THEMES: { value: ThemeMode; label: string; icon: "monitor" | "sun" | "moon" }[] = [
  { value: "system", label: "跟随系统", icon: "monitor" },
  { value: "light", label: "浅色", icon: "sun" },
  { value: "dark", label: "深色", icon: "moon" },
];

const REASONS: Record<string, string> = {
  index: "手动移出",
  git: "已删 .git",
  directory: "已删目录",
};

export function SettingsPanel({
  themeMode,
  onTheme,
  home,
  ignored,
  ignoredLoading,
  onUnignore,
  doctor,
  onOpenDoctor,
  onResetData,
  resetting,
  onClose,
}: SettingsPanelProps) {
  const passed = doctor ? doctor.checks.filter((check) => check.status === "ok").length : 0;
  const [licenses, setLicenses] = useState(false);

  if (licenses) {
    return (
      <>
        <div className="modal-backdrop" onClick={onClose} />
        <div className="modal settings">
          <header className="modal-head">
            <h2>开源许可与第三方声明</h2>
            <button className="icon-btn close" onClick={onClose} aria-label="关闭">
              <Icon name="close" size={16} />
            </button>
          </header>
          <Suspense fallback={<p className="modal-body">正在读取许可…</p>}>
            <LicensePanel />
          </Suspense>
          <footer className="modal-foot">
            <span>所有声明均随应用提供，可离线查看</span>
            <button className="ghost tiny" onClick={() => setLicenses(false)}>返回设置</button>
          </footer>
        </div>
      </>
    );
  }

  return (
    <>
      <div className="modal-backdrop" onClick={onClose} />
      <div className="modal settings">
        <header className="modal-head">
          <div>
            <h2>设置</h2>
            <p>外观、忽略名单与本地维护</p>
          </div>
          <button className="icon-btn close" onClick={onClose} title="关闭">
            <Icon name="close" size={16} />
          </button>
        </header>

        <div className="modal-body settings-body">
          <section className="settings-section">
            <header className="settings-head">
              <span>外观</span>
            </header>
            <div className="segmented">
              {THEMES.map((item) => (
                <button
                  key={item.value}
                  className={themeMode === item.value ? "segmented-item active" : "segmented-item"}
                  onClick={() => onTheme(item.value)}
                >
                  <Icon name={item.icon} size={13} />
                  {item.label}
                </button>
              ))}
            </div>
            <p className="settings-note">默认跟随系统深浅色，选择会记忆在本机。</p>
          </section>

          <section className="settings-section">
            <header className="settings-head">
              <span>忽略名单</span>
              <span className="count">{ignored.length} 条</span>
            </header>
            {ignoredLoading && <p className="settings-note">正在读取…</p>}
            {!ignoredLoading && ignored.length === 0 && (
              <p className="settings-note">
                没有忽略的仓库。移出索引、删除 .git 或删除目录时会自动记录，扫描不再加回。
              </p>
            )}
            {ignored.length > 0 && (
              <ul className="ignore-list">
                {ignored.map((item) => (
                  <li key={item.path}>
                    <div className="ignore-main">
                      <span className="ignore-path" title={item.path}>
                        {shortenPath(item.path, home)}
                      </span>
                      <span className="ignore-reason">
                        {REASONS[item.reason ?? ""] ?? item.reason ?? "已忽略"}
                      </span>
                    </div>
                    <button className="ghost tiny" onClick={() => onUnignore(item.path)}>
                      解除
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <p className="settings-note">解除后，下次扫描会重新发现并加入索引。</p>
          </section>

          <section className="settings-section">
            <header className="settings-head">
              <span>维护</span>
            </header>
            <div className="settings-row">
              <div>
                <span className="settings-row-title">环境自检</span>
                <span className="settings-row-detail">
                  {doctor ? `${passed}/${doctor.checks.length} 项正常` : "尚未检测"}
                </span>
              </div>
              <button className="ghost tiny" onClick={onOpenDoctor}>
                <Icon name="check" size={13} />
                打开
              </button>
            </div>
            <div className="settings-row">
              <div>
                <span className="settings-row-title">清空本地数据</span>
                <span className="settings-row-detail">
                  删除本地索引、设置、隐秘收藏、源码关联、关注动态和账单记录，保留磁盘文件与远端仓库
                </span>
              </div>
              <button className="ghost tiny danger" onClick={onResetData} disabled={resetting}>
                <Icon name="trash" size={13} />
                {resetting ? "清空中…" : "清空"}
              </button>
            </div>
          </section>
        </div>

        <footer className="modal-foot">
          <button className="ghost tiny" onClick={() => setLicenses(true)}>开源许可与第三方声明</button>
          <button className="ghost tiny" onClick={onClose}>
            关闭
          </button>
        </footer>
      </div>
    </>
  );
}
