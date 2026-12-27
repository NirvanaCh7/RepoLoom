import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, onScanProgress } from "./api";
import type { DoctorReport, FilterKey, IgnoredPath, Repo, RepoPage, Root, ScanProgress, Stats, ViewMode } from "./types";
import { Sidebar } from "./components/Sidebar";
import { Toolbar } from "./components/Toolbar";
import { RepoTable } from "./components/RepoTable";
import { RepoPagination } from "./components/RepoPagination";
import { RepoCards } from "./components/RepoCards";
import { RepoDetailPanel } from "./components/RepoDetailPanel";
import { DoctorPanel } from "./components/DoctorPanel";
import { SettingsPanel } from "./components/SettingsPanel";
import { BackupPanel } from "./components/BackupPanel";
import { GitHubWorkspace } from "./components/github/GitHubWorkspace";
import { useGithub } from "./components/github/useGithub";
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
const PAGE_SIZE = 100;
const EMPTY_PAGE: RepoPage = { repos: [], total: 0, withRemote: 0, offset: 0 };

function readViewMode(): ViewMode {
  try {
    return localStorage.getItem(VIEW_KEY) === "cards" ? "cards" : "list";
  } catch {
    return "list";
  }
}

export default function App() {
  const [roots, setRoots] = useState<Root[]>([]);
  const [page, setPage] = useState<RepoPage>(EMPTY_PAGE);
  const [offset, setOffset] = useState(0);
  const [pageLoading, setPageLoading] = useState(true);
  const [pageFailed, setPageFailed] = useState(false);
  const [baseFailed, setBaseFailed] = useState(false);
  const { repos } = page;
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
  const [canceling, setCanceling] = useState(false);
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
  const [github, setGithub] = useState<string | null>(null);
  const hub = useGithub(github !== null);
  const [ignored, setIgnored] = useState<IgnoredPath[]>([]);
  const [ignoredLoading, setIgnoredLoading] = useState(false);

  const autoScanned = useRef(false);
  const scanInFlight = useRef(false);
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
      setBaseFailed(false);
    } catch (error) {
      setBaseFailed(true);
      notify(String(error), "error");
    }
  }, [notify]);

  const runScan = useCallback(
    async (ids?: number[], startup = false) => {
      if (scanInFlight.current) return;
      scanInFlight.current = true;
      setScanning(true);
      setProgress(null);
      try {
        const summary = await api.scan(ids, startup);
        if (summary.canceled) {
          notify("已取消扫描，原索引保持不变");
          return;
        }
        if (summary.incompleteRoots.length > 0) {
          const [first] = summary.incompleteRoots;
          const count = summary.incompleteRoots.length;
          notify(`未完整读取 ${first}${count > 1 ? ` 等 ${count} 个目录` : ""}，已保留未确认的仓库`, "error");
        } else if (!startup || summary.added > 0 || summary.missing > 0) {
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
        scanInFlight.current = false;
        setScanning(false);
        setCanceling(false);
        setProgress(null);
      }
    },
    [loadBase, notify],
  );

  const cancelScan = async () => {
    setCanceling(true);
    try {
      await api.cancelScan();
    } catch (error) {
      setCanceling(false);
      notify(String(error), "error");
    }
  };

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
    if (search.trim() === debouncedSearch) return;
    const timer = window.setTimeout(() => {
      setOffset(0);
      setDebouncedSearch(search.trim());
    }, 220);
    return () => window.clearTimeout(timer);
  }, [search, debouncedSearch]);

  useEffect(() => {
    let canceled = false;
    setPageLoading(true);
    api
      .listRepoPage({
        search: debouncedSearch,
        favoriteOnly: filter === "favorite",
        dirtyOnly: filter === "dirty",
        status: filter === "missing" ? "missing" : "active",
        rootId: activeRootId,
        sort,
        limit: PAGE_SIZE,
        offset,
      })
      .then((result) => {
        if (canceled) return;
        setPage(result);
        setPageFailed(false);
        if (result.offset !== offset) setOffset(result.offset);
      })
      .catch((error) => {
        if (canceled) return;
        setPageFailed(true);
        notify(String(error), "error");
      })
      .finally(() => {
        if (!canceled) setPageLoading(false);
      });
    return () => {
      canceled = true;
    };
  }, [debouncedSearch, filter, activeRootId, sort, offset, tick, notify]);

  useEffect(() => {
    let disposed = false;
    let unProgress: UnlistenFn | undefined;
    onScanProgress((payload) => {
      if (scanInFlight.current) setProgress(payload);
    })
      .then((fn) => {
        if (disposed) fn();
        else unProgress = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unProgress?.();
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
    async (paths: string[], waitForIndex = false) => {
      if (scanInFlight.current) {
        notify("正在扫描，请在扫描结束后添加目录", "error");
        return 0;
      }
      const added = await api.addRoots(paths);
      await loadBase();
      if (added.length === 0) {
        notify("这些目录已经在监控列表中", "error");
        return 0;
      }
      notify(`已添加 ${added.length} 个目录，开始扫描…`);
      const scanned = runScan(added.map((root) => root.id));
      if (waitForIndex) await scanned;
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
        "清空 RepoLoom 的全部本地数据？\n\n将删除监控目录、仓库索引、扫描记录、设置，以及隐秘 Star、克隆快照、ZIP 记录、私有副本关联、关注、动态、已读状态和账单缓存。此操作无法撤销。\n\n磁盘上的仓库和 ZIP、GitHub 账号和远端仓库均不受影响。",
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
      await hub.reload();
      setRoots([]);
      setPage(EMPTY_PAGE);
      setOffset(0);
      setTick((value) => value + 1);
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
      if (activeRootId === root.id) {
        setActiveRootId(null);
        setOffset(0);
      }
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

  const handleFavorite = useCallback(async (repo: Repo) => {
    try {
      await api.toggleFavorite(repo.id);
      setTick((value) => value + 1);
    } catch (error) {
      notify(String(error), "error");
    }
  }, [notify]);

  const handleOpenMode = useCallback(async (id: number, mode: "finder" | "editor" | "terminal") => {
    try {
      await api.openRepo(id, mode);
    } catch (error) {
      notify(String(error), "error");
    }
  }, [notify]);

  const handleRefreshRow = useCallback(async (id: number) => {
    try {
      await api.refreshRepo(id);
      setTick((value) => value + 1);
      await loadBase();
    } catch (error) {
      notify(String(error), "error");
    }
  }, [loadBase, notify]);

  const handleRemove = useCallback(async (repo: Repo, scope: "index" | "git" | "directory") => {
    if (scanInFlight.current) {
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
      setTick((value) => value + 1);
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
  }, [loadBase, loadIgnored, notify, selectedId, settingsOpen]);

  const changeSort = useCallback((value: string) => {
    setOffset(0);
    setSort(value);
  }, []);

  const activeRoot = useMemo(
    () => roots.find((root) => root.id === activeRootId) ?? null,
    [roots, activeRootId],
  );

  const title = activeRoot ? shortenPath(activeRoot.path, home) : "全部仓库";
  const subtitle = `${page.total} 个${filter === "missing" ? "缺失" : ""}仓库${
    page.withRemote ? ` · ${page.withRemote} 个有远端` : ""
  }`;

  if (github !== null) {
    return (
      <GitHubWorkspace
        hub={hub}
        home={home}
        initialName={github}
        onBack={(id) => {
          setGithub(null);
          setSelectedId(id ?? null);
          setTick((value) => value + 1);
          void loadBase();
        }}
      />
    );
  }

  return (
    <div className="app">
      <Sidebar
        unread={hub.summary?.unread ?? 0}
        onGithub={() => setGithub("")}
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
        canceling={canceling}
        progress={progress}
        onSelectRoot={(id) => {
          setOffset(0);
          setActiveRootId(id);
        }}
        onAddRoot={handleAddRoot}
        onToggleRoot={handleToggleRoot}
        onRemoveRoot={handleRemoveRoot}
        onScanAll={() => void runScan()}
        onCancelScan={cancelScan}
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
          onFilter={(value) => {
            setOffset(0);
            setFilter(value);
          }}
          onSort={changeSort}
          onView={changeView}
          onScan={() => void runScan(activeRootId ? [activeRootId] : undefined)}
          onBackup={() => setBackupOpen(true)}
        />

        {pageFailed || (baseFailed && !rootsLoaded) ? (
          <div className="empty" role="alert">
            <h3>无法读取本地索引</h3>
            <button
              className="primary"
              onClick={() => {
                if (baseFailed) void loadBase();
                if (pageFailed) setTick((value) => value + 1);
              }}
            >
              重新读取
            </button>
          </div>
        ) : !rootsLoaded || (pageLoading && repos.length === 0) ? (
          <div className="empty" role="status">正在读取索引…</div>
        ) : roots.length === 0 && !stats?.total ? (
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
                  ? "正在扫描，完成后会更新仓库列表"
                  : "这些目录里还没有发现仓库"
                : "没有符合条件的仓库"}
            </h3>
            <p>
              {filter === "all" && !debouncedSearch
                ? "如果仓库在别的位置，可以继续添加监控目录。"
                : "换个关键词，或切换到其他筛选条件。"}
            </p>
            {filter === "all" && !debouncedSearch && !scanning && (
              <button className="primary" onClick={() => void runScan(activeRootId ? [activeRootId] : undefined)}>
                <Icon name="scan" size={16} />
                重新扫描
              </button>
            )}
          </div>
        ) : view === "cards" ? (
          <RepoCards
            key={page.offset}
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
            key={page.offset}
            repos={repos}
            selectedId={selectedId}
            home={home}
            sort={sort}
            onSort={changeSort}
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
          <RepoPagination
            total={pageFailed ? 0 : page.total}
            offset={page.offset}
            pageSize={PAGE_SIZE}
            loading={pageLoading}
            onChange={setOffset}
          />
          <span>{stats?.total ?? 0} 个仓库已归档</span>
        </footer>
      </main>

      <RepoDetailPanel
        key={selectedId}
        id={selectedId}
        home={home}
        onClose={() => setSelectedId(null)}
        onChanged={() => {
          setTick((value) => value + 1);
          void loadBase();
        }}
        onRemove={handleRemove}
        onGithub={(name) => {
          setSelectedId(null);
          setGithub(name);
        }}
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
            const added = await addPathsAndScan([path], true);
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
