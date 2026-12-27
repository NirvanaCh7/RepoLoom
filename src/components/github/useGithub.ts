import { useCallback, useEffect, useRef, useState } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import { api, onGithubProgress } from "../../api";
import type { Request, Result, Snapshot } from "../../github";

export type Hub = ReturnType<typeof useGithub>;

interface Options {
  guest?: boolean;
  label?: string;
  success?: string;
}

export function useGithub() {
  const [data, setData] = useState<Snapshot | null>(null);
  const [status, setStatus] = useState("");
  const [stopping, setStopping] = useState(false);
  const [notice, setNotice] = useState<{ message: string; error: boolean } | null>(null);
  const running = useRef(false);
  const generation = useRef(0);
  const say = useCallback((message: string, error = false) => setNotice({ message, error }), []);
  const reload = useCallback(async () => {
    const id = ++generation.current;
    try {
      const next = await api.github({ action: "snapshot" });
      if (id === generation.current) setData(next);
    } catch (error) {
      if (id === generation.current) say(String(error), true);
    }
  }, [say]);
  useEffect(() => {
    void reload();
    let active = true;
    const cleanup = onGithubProgress((message) => {
      if (active && running.current) setStatus(message);
    }).catch(() => undefined);
    return () => {
      active = false;
      generation.current++;
      void cleanup.then((fn) => fn?.());
    };
  }, [reload]);

  async function run<R extends Request>(
    request: R,
    options: Options = {},
  ): Promise<Result<R> | undefined> {
    if (running.current) return;
    running.current = true;
    setStatus(options.label ?? "正在处理");
    setNotice(null);
    const localOnly = ["open", "revealArchive", "localLfs", "archivePatch", "stageArchive"].includes(
      request.action,
    );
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
