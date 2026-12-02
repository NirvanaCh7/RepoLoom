import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, onScanFinished, onScanProgress } from "./api";
import type { DoctorReport, FilterKey, IgnoredPath, Repo, Root, ScanProgress, Stats, ViewMode } from "./types";
import { Sidebar } from "./components/Sidebar";
import { Toolbar } from "./components/Toolbar";
import { RepoTable } from "./components/RepoTable";
import { RepoCards } from "./components/RepoCards";
import { RepoDetailPanel } from "./components/RepoDetailPanel";
import { DoctorPanel } from "./components/DoctorPanel";
import { SettingsPanel } from "./components/SettingsPanel";
import { BackupPanel } from "./components/BackupPanel";
import { SetupPanel } from "./components/SetupPanel";
import { Icon } from "./components/Icon";
import { shortenPath } from "./utils";
import { applyTheme, readThemeMode, saveThemeMode } from "./theme";
import type { ThemeMode } from "./theme";

interface Toast {
  id: number;
  message: string;
  kind: "error" | "ok";
}

const VIEW_KEY = "repoloom.view";

function readViewMode(): ViewMode {
  try {
    return localStorage.getItem(VIEW_KEY) === "cards" ? "cards" : "list";
  } catch {
    return "list";
  }
}

export default function App() {
  const [roots, setRoots] = useState<Root[]>([]);
  const [repos, setRepos] = useState<Repo[]>([]);
  const [stats, setStats] = useState<Stats | null>(null);
  const [home, setHome] = useState("");

  const [search, setSearch] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const [filter, setFilter] = useState<FilterKey>("all");
  const [activeRootId, setActiveRootId] = useState<number | null>(null);
  const [sort, setSort] = useState("recent");
  const [view, setView] = useState<ViewMode>(() => readViewMode());

  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const [tick, setTick] = useState(0);
  const [doctor, setDoctor] = useState<DoctorReport | null>(null);
  const [doctorOpen, setDoctorOpen] = useState(false);
  const [doctorLoading, setDoctorLoading] = useState(false);

  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [rootsLoaded, setRootsLoaded] = useState(false);
  const [onboarded, setOnboarded] = useState<boolean | null>(null);
  const [setupOpen, setSetupOpen] = useState(false);
  const [setupBusy, setSetupBusy] = useState(false);
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => readThemeMode());
  const [resetting, setResetting] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [backupOpen, setBackupOpen] = useState(false);
  const [ignored, setIgnored] = useState<IgnoredPath[]>([]);
  const [ignoredLoading, setIgnoredLoading] = useState(false);

  const autoScanned = useRef(false);
  const setupShown = useRef(false);
  const doctorAlerted = useRef(false);

  useEffect(() => {
    applyTheme(themeMode);
    if (themeMode !== "system" || !window.matchMedia) return;
    const query = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => applyTheme("system");
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, [themeMode]);

  const changeTheme = useCallback((mode: ThemeMode) => {
    setThemeMode(mode);
    saveThemeMode(mode);
  }, []);

  const changeView = useCallback((mode: ViewMode) => {
    setView(mode);
    try {
      localStorage.setItem(VIEW_KEY, mode);
    } catch {
      // A blocked localStorage must not prevent switching views.
    }
  }, []);

  const notify = useCallback((message: string, kind: "error" | "ok" = "ok") => {
    setToast({ id: Date.now(), message, kind });
  }, []);

  const loadIgnored = useCallback(
    async (announce = false) => {
      setIgnoredLoading(true);
      try {
        setIgnored(await api.listIgnored());
      } catch (error) {
        if (announce) notify(String(error), "error");
      } finally {
        setIgnoredLoading(false);
      }
    },
    [notify],
  );

  const loadDoctor = useCallback(
    async (announce = false) => {
      setDoctorLoading(true);
      try {
        const report = await api.doctor();
        setDoctor(report);
        const git = report.checks.find((check) => check.id === "git");
        if (git && git.status !== "ok" && !doctorAlerted.current) {
          doctorAlerted.current = true;
          notify("未找到可用的 git，扫描不可用。打开环境自检查看修复建议。", "error");
        }
      } catch (error) {
        if (announce) notify(String(error), "error");
      } finally {
        setDoctorLoading(false);
      }
    },
    [notify],
  );

  const loadBase = useCallback(async () => {
    try {
      const [rootList, statData] = await Promise.all([api.listRoots(), api.stats()]);
      setRoots(rootList);
      setStats(statData);
      setRootsLoaded(true);
    } catch (error) {
      notify(String(error), "error");
    }
  }, [notify]);

  const runScan = useCallback(
    async (ids?: number[], silent = false) => {
      setScanning(true);
      setProgress(null);
      try {
        const summary = await api.scan(ids);
        if (!silent || summary.added > 0 || summary.missing > 0) {
          notify(
            `扫描完成：新增 ${summary.added} · 更新 ${summary.updated} · 缺失 ${summary.missing}，用时 ${(
              summary.durationMs / 1000
            ).toFixed(1)}s`,
          );
        }
        setTick((value) => value + 1);
        await loadBase();
      } catch (error) {
        notify(String(error), "error");
      } finally {
        setScanning(false);
        setProgress(null);
      }
    },
    [loadBase, notify],
  );

  useEffect(() => {
    api
      .appInfo()
      .then((info) => setHome(info.home))
      .catch(() => setHome(""));
    api
      .suggestRoots()
      .then(setSuggestions)
      .catch(() => {});
    api
      .onboardingDone()
      .then(setOnboarded)
      .catch(() => setOnboarded(true));
    void loadBase();
    void loadDoctor(true);
  }, [loadBase, loadDoctor]);

  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedSearch(search.trim()), 220);
    return () => window.clearTimeout(timer);
  }, [search]);

  useEffect(() => {
    let canceled = false;
    api
      .listRepos({
        search: debouncedSearch,
        favoriteOnly: filter === "favorite",
        dirtyOnly: filter === "dirty",
        status: filter === "missing" ? "missing" : "active",
        rootId: activeRootId,
        sort,
      })
      .then((list) => {
        if (!canceled) setRepos(list);
      })
      .catch((error) => notify(String(error), "error"));
    return () => {
      canceled = true;
    };
  }, [debouncedSearch, filter, activeRootId, sort, tick, notify]);

  useEffect(() => {
    let unProgress: UnlistenFn | undefined;
    let unFinished: UnlistenFn | undefined;
    onScanProgress((payload) => setProgress(payload))
      .then((fn) => {
        unProgress = fn;
      })
      .catch(() => {});
    onScanFinished(() => {
      setScanning(false);
      setTick((value) => value + 1);
    })
      .then((fn) => {
        unFinished = fn;
      })
      .catch(() => {});
    return () => {
      unProgress?.();
      unFinished?.();
    };
  }, []);

  // Every launch: refresh the roots that are already registered (once per run).
  useEffect(() => {
    if (!rootsLoaded || autoScanned.current) return;
    autoScanned.current = true;
    if (roots.length > 0 && roots.some((root) => root.enabled)) {
      void runScan(undefined, true);
    }
  }, [rootsLoaded, roots.length, runScan]);

  // Only the very first launch (no roots, onboarding not done yet) shows the guide.
  useEffect(() => {
    if (!rootsLoaded || onboarded !== false || roots.length > 0 || setupShown.current) return;
    setupShown.current = true;
    setSetupOpen(true);
  }, [rootsLoaded, onboarded, roots.length]);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 3400);
    return () => window.clearTimeout(timer);
  }, [toast]);

  useEffect(() => {
    if (selectedId == null) return;
    const handler = (event: KeyboardEvent) => {
      if (event.key === "Escape") setSelectedId(null);
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [selectedId]);

  const finishOnboarding = useCallback(async () => {
    setSetupOpen(false);
    setOnboarded(true);
    try {
      await api.completeOnboarding();
    } catch {
      // The guide flag is a convenience; failing to persist it must not block use.
    }
  }, []);

  const addPathsAndScan = useCallback(
    async (paths: string[]) => {
      const added = await api.addRoots(paths);
      setTick((value) => value + 1);
      await loadBase();
      if (added.length === 0) {
        notify("这些目录已经在监控列表中", "error");
        return 0;
      }
      notify(`已添加 ${added.length} 个目录，开始扫描…`);
      void runScan(added.map((root) => root.id));
      return added.length;
    },
    [loadBase, notify, runScan],
  );

  const pickPaths = async (title: string): Promise<string[]> => {
    const selection = await open({ directory: true, multiple: true, title });
    if (!selection) return [];
    return Array.isArray(selection) ? selection : [selection];
  };

  const handleAddRoot = async () => {
    try {
      const paths = await pickPaths("选择要监控的目录");
      if (paths.length === 0) return;
      await addPathsAndScan(paths);
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const handleSetupSuggested = async () => {
    if (suggestions.length === 0) return;
    setSetupBusy(true);
    try {
      await addPathsAndScan(suggestions);
      await finishOnboarding();
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setSetupBusy(false);
    }
  };

  const handleResetData = async () => {
    try {
      const confirmed = await confirm(
        "清空 RepoLoom 的全部本地数据？\n\n包括监控目录、仓库索引、扫描记录和设置。磁盘上的 Git 仓库不会受影响，清空后会回到首次启动状态。",
        {
          title: "清空本地数据",
          kind: "warning",
          okLabel: "清空",
          cancelLabel: "取消",
        },
      );
      if (!confirmed) return;
      setResetting(true);
      await api.resetData();
      setRoots([]);
      setRepos([]);
      setStats(null);
      setSelectedId(null);
      setActiveRootId(null);
      setProgress(null);
      setScanning(false);
      setOnboarded(false);
      setSetupBusy(false);
      setSetupOpen(true);
      setSettingsOpen(false);
      setIgnored([]);
      notify("已清空本地数据，回到初始状态");
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setResetting(false);
    }
  };

  const handleSetupPick = async () => {
    try {
      const paths = await pickPaths("选择要监控的仓库目录");
      if (paths.length === 0) return;
      setSetupBusy(true);
      await addPathsAndScan(paths);
      await finishOnboarding();
    } catch (error) {
      notify(String(error), "error");
    } finally {
      setSetupBusy(false);
    }
  };

  const handleRemoveRoot = async (root: Root) => {
    const confirmed = window.confirm(
      `停止监控「${shortenPath(root.path, home)}」？已索引的仓库会保留在列表中。`,
    );
    if (!confirmed) return;
    try {
      await api.removeRoot(root.id, false);
      if (activeRootId === root.id) setActiveRootId(null);
      setTick((value) => value + 1);
      await loadBase();
      notify("已移除监控目录");
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const handleToggleRoot = async (root: Root) => {
    try {
      await api.setRootEnabled(root.id, !root.enabled);
      await loadBase();
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const handleFavorite = async (repo: Repo) => {
    try {
      const favorite = await api.toggleFavorite(repo.id);
      setRepos((list) =>
        list.map((item) => (item.id === repo.id ? { ...item, favorite } : item)),
      );
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const handleOpenMode = async (id: number, mode: "finder" | "editor" | "terminal") => {
    try {
      await api.openRepo(id, mode);
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const handleRefreshRow = async (id: number) => {
    try {
      const updated = await api.refreshRepo(id);
      setRepos((list) => list.map((item) => (item.id === updated.id ? updated : item)));
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const handleRemove = async (repo: Repo, scope: "index" | "git" | "directory") => {
    if (scanning) {
      notify("正在扫描，先停止扫描再移除仓库", "error");
      return;
    }
    const text =
      scope === "index"
        ? `移出索引并加入忽略名单：\n\n「${repo.path}」\n\n之后扫描不会再自动加回，磁盘文件不受影响。继续？`
        : scope === "git"
          ? `删除 .git 并移出索引：\n\n「${repo.name}」\n${repo.path}\n\n历史、分支、远端都会永久丢失，目录保留为普通文件夹。此操作不可恢复，继续？`
          : `删除整个目录：\n\n「${repo.path}」\n\n目录及其中所有文件都会被永久删除，此操作不可恢复。继续？`;
    try {
      const confirmed = await confirm(text, {
        title: scope === "index" ? "移出索引" : "删除确认",
        kind: "warning",
        okLabel: scope === "index" ? "移出" : "永久删除",
        cancelLabel: "取消",
      });
      if (!confirmed) return;
      await api.removeRepo(repo.id, scope);
      setRepos((list) => list.filter((item) => item.id !== repo.id));
      if (selectedId === repo.id) setSelectedId(null);
      await loadBase();
      if (settingsOpen) void loadIgnored();
      notify(
        scope === "index"
          ? "已移出索引，之后扫描不会自动加回"
          : scope === "git"
            ? "已删除 .git 并移出索引"
            : "已删除目录并移出索引",
      );
    } catch (error) {
      notify(String(error), "error");
    }
  };

  const activeRoot = useMemo(
    () => roots.find((root) => root.id === activeRootId) ?? null,
    [roots, activeRootId],
  );

  const title = activeRoot ? shortenPath(activeRoot.path, home) : "全部仓库";
  const subtitle = `${repos.length} 个${filter === "missing" ? "缺失" : ""}仓库${
    stats?.withRemote ? ` · ${stats.withRemote} 个有远端` : ""
  }`;

  return (
    <div className="app">
      <Sidebar
        roots={roots}
        stats={stats}
        doctor={doctor}
        resetting={resetting}
        onResetData={handleResetData}
        onOpenSettings={() => {
          setSettingsOpen(true);
          void loadIgnored();
        }}
        home={home}
        activeRootId={activeRootId}
        scanning={scanning}
        progress={progress}
        onSelectRoot={setActiveRootId}
        onAddRoot={handleAddRoot}
        onToggleRoot={handleToggleRoot}
        onRemoveRoot={handleRemoveRoot}
        onScanAll={() => void runScan()}
        onOpenDoctor={() => {
          setDoctorOpen(true);
          if (!doctor) void loadDoctor(true);
        }}
      />

      <main className="main">
        <Toolbar
          title={title}
          subtitle={subtitle}
          search={search}
          filter={filter}
          sort={sort}
          view={view}
          scanning={scanning}
          onSearch={setSearch}
          onFilter={setFilter}
          onSort={setSort}
          onView={changeView}
          onScan={() => void runScan(activeRootId ? [activeRootId] : undefined)}
          onBackup={() => setBackupOpen(true)}
        />

        {roots.length === 0 ? (
          <div className="empty">
            <div className="empty-mark">
              <Icon name="scan" size={26} />
            </div>
            <h3>先告诉 RepoLoom 去哪里找仓库</h3>
            <p>选择一个或多个文件夹，它会递归扫描其中的 .git 目录，建立本地索引。</p>
            <button className="primary" onClick={handleAddRoot}>
              <Icon name="plus" size={16} />
              添加监控目录
            </button>
          </div>
        ) : repos.length === 0 ? (
          <div className="empty">
            <div className="empty-mark">
              <Icon name={filter === "all" ? "branch" : "search"} size={26} />
            </div>
            <h3>
              {filter === "all" && !debouncedSearch
                ? scanning
                  ? "正在扫描，仓库会陆续出现"
                  : "这些目录里还没有发现仓库"
                : "没有符合条件的仓库"}
            </h3>
            <p>
              {filter === "all" && !debouncedSearch
                ? "如果仓库在别的位置，可以继续添加监控目录。"
                : "换个关键词，或切换到其他筛选条件。"}
            </p>
            {filter === "all" && !debouncedSearch && !scanning && (
              <button className="primary" onClick={() => void runScan()}>
                <Icon name="scan" size={16} />
                重新扫描
              </button>
            )}
          </div>
        ) : view === "cards" ? (
          <RepoCards
            repos={repos}
            selectedId={selectedId}
            home={home}
            onSelect={setSelectedId}
            onFavorite={handleFavorite}
            onOpenMode={handleOpenMode}
            onRefresh={handleRefreshRow}
            onRemove={handleRemove}
          />
        ) : (
          <RepoTable
            repos={repos}
            selectedId={selectedId}
            home={home}
            sort={sort}
            onSort={setSort}
            onSelect={setSelectedId}
            onFavorite={handleFavorite}
            onOpenMode={handleOpenMode}
            onRefresh={handleRefreshRow}
            onRemove={handleRemove}
          />
        )}

        <footer className="main-foot">
          <span>
            <span className="status-dot" /> 本地索引 · SQLite
          </span>
          <span>{stats?.total ?? 0} 个仓库已归档</span>
        </footer>
      </main>

      <RepoDetailPanel
        id={selectedId}
        home={home}
        onClose={() => setSelectedId(null)}
        onChanged={(repo) => {
          setRepos((list) => list.map((item) => (item.id === repo.id ? repo : item)));
        }}
        onRemove={handleRemove}
        notify={notify}
      />

      {backupOpen && (
        <BackupPanel
          home={home}
          onClose={() => setBackupOpen(false)}
          onChanged={() => {
            setTick((value) => value + 1);
            void loadBase();
          }}
          onIndexPath={async (path) => {
            const added = await addPathsAndScan([path]);
            return added;
          }}
          notify={notify}
        />
      )}

      {setupOpen && (
        <SetupPanel
          suggestions={suggestions}
          home={home}
          busy={setupBusy}
          onScanSuggested={handleSetupSuggested}
          onPickFolders={handleSetupPick}
          onSkip={() => void finishOnboarding()}
        />
      )}

      {settingsOpen && (
        <SettingsPanel
          themeMode={themeMode}
          onTheme={changeTheme}
          home={home}
          ignored={ignored}
          ignoredLoading={ignoredLoading}
          onUnignore={async (path) => {
            try {
              await api.unignorePath(path);
              setIgnored((list) => list.filter((item) => item.path !== path));
              notify("已解除忽略，下次扫描会重新加入");
            } catch (error) {
              notify(String(error), "error");
            }
          }}
          doctor={doctor}
          onOpenDoctor={() => {
            setSettingsOpen(false);
            setDoctorOpen(true);
            if (!doctor) void loadDoctor(true);
          }}
          onResetData={handleResetData}
          resetting={resetting}
          onClose={() => setSettingsOpen(false)}
        />
      )}

      {doctorOpen && (
        <DoctorPanel
          report={doctor}
          loading={doctorLoading}
          onClose={() => setDoctorOpen(false)}
          onRefresh={() => void loadDoctor(true)}
        />
      )}

      {toast && (
        <div className={`toast ${toast.kind}`} key={toast.id}>
          <Icon name={toast.kind === "error" ? "close" : "check"} size={14} />
          {toast.message}
        </div>
      )}
    </div>
  );
}
