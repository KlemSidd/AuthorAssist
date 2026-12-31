/**
 * Every command the UI invokes must be on the Tauri handler.
 * Handler commands with no UI caller are warnings (Rust-only helpers may exist).
 *
 * Run from `npm run check` and from `cargo test -p authorassist --test it ipc_seam::`.
 */
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function walk(dir, out) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      walk(path, out);
      continue;
    }
    if (!/\.(ts|svelte)$/.test(name) || name.endsWith(".test.ts") || name === "ipc.gen.ts") {
      continue;
    }
    out.push(path);
  }
}

const files = [];
walk(join(root, "src"), files);

const ui = new Map();
const invokeRe = /invoke(?:<[^;]*?>)?\(\s*"([a-zA-Z0-9_]+)"/g;
for (const path of files) {
  const text = readFileSync(path, "utf8");
  for (const match of text.matchAll(invokeRe)) {
    const prev = ui.get(match[1]);
    ui.set(match[1], prev ?? path);
  }
}

// The engine's command registry (`crates/aa-engine/src/registry.rs`); the desktop forwards
// every invoke to it.
const registry = readFileSync(join(root, "../../crates/aa-engine/src/registry.rs"), "utf8");
const block = registry.match(/command_list!\[([\s\S]*?)\]/);
if (!block) {
  console.error("command_list! not found in crates/aa-engine/src/registry.rs");
  process.exit(1);
}
const handler = new Set([...block[1].matchAll(/::([a-z][a-z0-9_]*)\s*,/g)].map((m) => m[1]));

const missing = [...ui.keys()].filter((cmd) => !handler.has(cmd)).sort();
if (missing.length > 0) {
  console.error("UI invoke is missing from the engine registry (command_list! in crates/aa-engine/src/registry.rs):");
  for (const cmd of missing) {
    console.error(`  ${cmd}  (${ui.get(cmd)})`);
  }
  process.exit(1);
}

const extra = [...handler].filter((cmd) => !ui.has(cmd)).sort();
for (const cmd of extra) {
  console.warn(`warning: handler command has no UI caller: ${cmd}`);
}

if (ui.size === 0) {
  console.error("no invoke() commands found under src/");
  process.exit(1);
}
