import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { win32 } from "node:path";

// Native compilers can see either the regular user profile or its Windows
// 8.3 alias. Use cmd's %~s expansion so this also works with 8.3 disabled.
export function homePaths() {
  const home = homedir();
  if (process.platform !== "win32") return [home];
  if (!win32.isAbsolute(home) || /["\r\n]/.test(home)) throw new Error("Invalid user profile.");
  const short = execFileSync(
    win32.join(process.env.SystemRoot, "System32", "cmd.exe"),
    ["/d", "/u", "/v:off", "/c", 'for %I in ("%REPOLOOM_BUILD_HOME%") do @echo %~sI'],
    {
      encoding: "utf16le",
      windowsHide: true,
      windowsVerbatimArguments: true,
      env: { ...process.env, REPOLOOM_BUILD_HOME: home },
    },
  ).trim();
  if (!win32.isAbsolute(short)) throw new Error("Could not resolve Windows build paths.");
  return [...new Set([home, short])];
}

// Rust's --remap-path-prefix does not affect __FILE__ in C dependencies.
// MSVC needs deterministic mode for /pathmap to take effect.
export function msvcFlags(existing, roots) {
  const flags = [existing, "/experimental:deterministic"];
  for (const root of roots) {
    if (/["=\r\n]/.test(root)) throw new Error("Unsupported Windows build path.");
    flags.push(`/pathmap:"${root}=/home/builder"`);
  }
  return flags.filter(Boolean).join(" ");
}

export function containsHome(bytes, roots) {
  const prefixes = roots.map((root) => root.replaceAll("\\", "/").toLowerCase());
  const matches = (text) => {
    const normalized = text.replaceAll("\\", "/").toLowerCase();
    return prefixes.some((prefix) =>
      normalized.includes(prefix + "/") ||
      normalized.includes(prefix + "\0") ||
      normalized.endsWith(prefix)
    );
  };
  // Wide strings in an executable need not start on a two-byte boundary.
  return (
    matches(bytes.toString("utf8")) ||
    matches(bytes.toString("utf16le")) ||
    matches(bytes.toString("utf16le", 1))
  );
}

if (import.meta.main) {
  const path = process.argv[2];
  if (!path) throw new Error("Specify the uncompressed application executable.");
  if (containsHome(readFileSync(path), homePaths())) {
    console.error(
      "The application still contains the build user's home path. Do not distribute this build.",
    );
    process.exitCode = 1;
  } else {
    console.log("Checked the executable for build user paths.");
  }
}
