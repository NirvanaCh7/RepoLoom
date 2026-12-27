import { useCallback, useEffect, useRef, useState } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import { api, onGithubProgress } from "../../api";
import type { Request, Result, Snapshot } from "../../github";
import { watchDelay } from "../../activity";
import type { WatchSummary } from "../../activity";

export type Hub = ReturnType<typeof useGithub>;

interface Options {
  guest?: boolean;
  label?: string;
  success?: string;
}

export function useGithub(visible: boolean) {
  const [data, setData] = useState<Snapshot | null>(null);
  const [status, setStatus] = useState("");
  const [stopping, setStopping] = useState(false);
  const [notice, setNotice] = useState<{ message: string; error: boolean } | null>(null);
  const [summary, setSummary] = useState<WatchSummary | null>(null);
  const showing = useRef(visible);
  showing.current = visible;
  const running = useRef(false);
  const generation = useRef(0);
  const say = useCallback((message: string, error = false) => setNotice({ message, error }), []);
  const reload = useCallback(async () => {
    const id = ++generation.current;
    try {
      if (!showing.current) {
        const info = await api.github({ action: "watchStatus" });
        if (id === generation.current) {
          setSummary(info);
          setData(null);
        }
        return;
      }
      const next = await api.github({ action: "snapshot" });
      if (id === generation.current) {
        setData(next);
        setSummary(next.activity.summary);
      }
    } catch (error) {
      if (id === generation.current) say(String(error), true);
    }
  }, [say]);
  useEffect(() => {
    setNotice(null);
    void reload();
    return () => {
      generation.current++;
    };
  }, [visible, reload]);
  useEffect(() => {
    let active = true;
    const cleanup = onGithubProgress((message) => {
      if (active && running.current) setStatus(message);
    }).catch(() => undefined);
    return () => {
      active = false;
      void cleanup.then((fn) => fn?.());
    };
  }, [reload]);

  // Stay active in the local-repositories view as well. The backend checks
  // the persisted due date and scope again; no timer means no network work.
  useEffect(() => {
    const delay = watchDelay(summary?.nextAt ?? null, Date.now());
    if (delay == null || status) return;
    const check = async () => {
      if (running.current) return;
      if (document.querySelector("dialog[open]")) {
        setSummary((prev) => (prev ? { ...prev } : prev));
        return;
      }
      running.current = true;
      setStatus("正在检查关注动态");
      try {
        const result = await api.github({ action: "watchTick" });
        setSummary(result);
      } catch (error) {
        if (showing.current) say(String(error), true);
      } finally {
        if (showing.current) await reload();
        running.current = false;
        setStatus("");
        setStopping(false);
      }
    };
    const timer = window.setTimeout(() => void check(), delay);
    return () => window.clearTimeout(timer);
  }, [summary, status, reload, say]);

  async function run<R extends Request>(
    request: R,
    options: Options = {},
  ): Promise<Result<R> | undefined> {
    if (running.current) return;
    running.current = true;
    setStatus(options.label ?? "正在处理");
    setNotice(null);
    const localOnly = [
      "open",
      "openActivity",
      "openRun",
      "revealArchive",
      "localLfs",
      "archivePatch",
      "stageArchive",
    ].includes(request.action);
    try {
      const result = await api.github(request, options.guest ? null : (data?.account?.id ?? null));
      if (options.success) say(options.success);
      else if (typeof result === "string" && !["clone", "pin"].includes(request.action)) say(result);
      return result;
    } catch (error) {
      say(String(error), true);
      return;
    } finally {
      if (!localOnly) await reload();
      running.current = false;
      setStatus("");
      setStopping(false);
    }
  }
  async function cancel() {
    setStopping(true);
    try {
      await api.cancelGithub();
    } catch (error) {
      say(String(error), true);
      setStopping(false);
    }
  }
  async function ask(title: string, message: string, okLabel: string) {
    try {
      return await confirm(message, { title, kind: "warning", okLabel, cancelLabel: "取消" });
    } catch (error) {
      say(String(error), true);
      return false;
    }
  }
  return {
    data,
    summary,
    status,
    busy: !!status,
    stopping,
    notice,
    clear: () => setNotice(null),
    say,
    run,
    cancel,
    ask,
    reload,
  };
}
