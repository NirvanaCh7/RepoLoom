import { execFileSync } from "node:child_process";
import { cpSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const theme = process.argv[2];
if (theme !== "dark" && theme !== "light") {
  throw new Error("Usage: node scripts/generate-icons.mjs <dark|light>");
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const icons = join(root, "src-tauri", "icons");
const source = join(icons, `app-icon-${theme}.svg`);
const microSource = join(icons, `app-icon-micro${theme === "light" ? "-light" : ""}.svg`);
const temp = mkdtempSync(join(tmpdir(), "repoloom-icon-"));
const runTauriIcon = (input, output) => {
  execFileSync(process.platform === "win32" ? "pnpm.cmd" : "pnpm", ["tauri", "icon", input, "--output", output], {
    cwd: root,
    stdio: "inherit",
  });
};

try {
  runTauriIcon(source, icons);
  runTauriIcon(microSource, temp);

  // Preserve a dedicated, less dense drawing for menu bar, list, and Dock micro sizes.
  for (const name of ["32x32.png", "icon.icns", "icon.ico"]) {
    cpSync(join(temp, name), join(icons, name));
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
