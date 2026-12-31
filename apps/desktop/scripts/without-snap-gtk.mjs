#!/usr/bin/env node
/**
 * VS Code from snap sets GTK_PATH / GIO_MODULE_DIR / LOCPATH into
 * /snap/code and /snap/core20. A GTK WebKit app then loads snap's
 * libpthread and dies with:
 *   undefined symbol: __libc_pthread_init, version GLIBC_PRIVATE
 *
 * Restore the pre-snap values (or unset) before launching Tauri.
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const KEYS = [
  "GTK_PATH",
  "GTK_EXE_PREFIX",
  "GTK_IM_MODULE_FILE",
  "GIO_MODULE_DIR",
  "GSETTINGS_SCHEMA_DIR",
  "LOCPATH",
  "XDG_DATA_HOME",
  "XDG_DATA_DIRS",
];

function cleanEnv(env) {
  const out = { ...env };
  for (const key of KEYS) {
    const orig = out[`${key}_VSCODE_SNAP_ORIG`];
    if (typeof orig === "string" && orig.length > 0) {
      out[key] = orig;
    } else {
      delete out[key];
    }
  }
  const here = path.dirname(fileURLToPath(import.meta.url));
  const bins = [
    path.join(here, "../node_modules/.bin"),
    path.join(here, "../../../node_modules/.bin"),
  ].filter((p) => {
    try {
      return fs.existsSync(p);
    } catch {
      return false;
    }
  });
  const pathKey = process.platform === "win32" ? "Path" : "PATH";
  const current = out[pathKey] ?? out.PATH ?? "";
  out[pathKey] = [...bins, current].filter(Boolean).join(path.delimiter);
  return out;
}

const args = process.argv.slice(2);
if (args.length === 0) {
  process.stderr.write("usage: without-snap-gtk <command> [args...]\n");
  process.exit(2);
}

const child = spawn(args[0], args.slice(1), {
  env: cleanEnv(process.env),
  stdio: "inherit",
  shell: process.platform === "win32",
});
child.on("error", (err) => {
  process.stderr.write(`${err.message}\n`);
  process.exit(1);
});
child.on("exit", (code, signal) => {
  if (signal) {
    process.exit(1);
  }
  process.exit(code ?? 1);
});
