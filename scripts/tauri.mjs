import { homedir } from "node:os";
import { resolve } from "node:path";
import { homePaths, msvcFlags } from "./build-paths.mjs";

// Dependency panic locations can embed the builder's home directory even
// after stripping the binary. Keep source paths usable in debug sessions.
if (process.argv[2] === "build" && !process.argv.includes("--debug")) {
  const separator = "\x1f";
  const flags = process.env.CARGO_ENCODED_RUSTFLAGS?.split(separator)
    ?? process.env.RUSTFLAGS?.split(/\s+/) ?? [];
  for (const [path, label] of [
    [homedir(), "/home/builder"],
    [process.env.CARGO_HOME, "/cargo"],
    [process.env.RUSTUP_HOME, "/rustup"],
    [process.cwd(), "/repoloom"],
  ]) {
    if (!path) continue;
    const root = resolve(path);
    for (const prefix of new Set([root, root.replaceAll("\\", "/")])) {
      flags.push(`--remap-path-prefix=${prefix}=${label}`);
    }
  }
  process.env.CARGO_ENCODED_RUSTFLAGS = flags.filter(Boolean).join(separator);
  if (process.platform === "win32" && !process.argv.some((arg) => arg.includes("-windows-gnu"))) {
    process.env._CL_ = msvcFlags(process.env._CL_, homePaths());
  }
}

await import("@tauri-apps/cli/tauri.js");
