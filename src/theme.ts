export type ThemeMode = "system" | "light" | "dark";

export const THEME_KEY = "repoloom.theme";

const MODES: ThemeMode[] = ["system", "light", "dark"];

export function readThemeMode(): ThemeMode {
  try {
    const stored = localStorage.getItem(THEME_KEY);
    if (stored && (MODES as string[]).includes(stored)) return stored as ThemeMode;
  } catch {
    // Storage may be unavailable; system is the default.
  }
  return "system";
}

export function saveThemeMode(mode: ThemeMode): void {
  try {
    localStorage.setItem(THEME_KEY, mode);
  } catch {
    // Ignore quota/security errors: the theme still applies for this run.
  }
}

export function systemPrefersDark(): boolean {
  return typeof window !== "undefined" && window.matchMedia
    ? window.matchMedia("(prefers-color-scheme: dark)").matches
    : true;
}

export function resolveTheme(mode: ThemeMode): "light" | "dark" {
  if (mode === "system") return systemPrefersDark() ? "dark" : "light";
  return mode;
}

export function applyTheme(mode: ThemeMode): void {
  const resolved = resolveTheme(mode);
  const root = document.documentElement;
  root.dataset.theme = resolved;
  root.style.colorScheme = resolved;
  root.style.backgroundColor = resolved === "dark" ? "#0a0c0f" : "#f3f4f6";
}

export function nextThemeMode(mode: ThemeMode): ThemeMode {
  return mode === "system" ? "light" : mode === "light" ? "dark" : "system";
}

export function themeLabel(mode: ThemeMode): string {
  return mode === "system" ? "跟随系统" : mode === "light" ? "浅色" : "深色";
}

export function themeIcon(mode: ThemeMode): "monitor" | "sun" | "moon" {
  return mode === "system" ? "monitor" : mode === "light" ? "sun" : "moon";
}
