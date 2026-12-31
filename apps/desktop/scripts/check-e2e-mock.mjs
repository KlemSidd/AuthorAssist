/**
 * The Playwright IPC mock (`e2e/mock-tauri.js`) stays honest against the real
 * Tauri handler. A mock case for a command the handler no longer has fails.
 * A UI command left unmocked on purpose needs an entry with a reason in
 * `scripts/e2e-mock-allow.json`, and that entry must go once a case exists.
 * Other UI commands with no case are warnings: the mock throws on them at
 * run time, and `e2e/fixtures.ts` fails any spec that reaches one.
 *
 * Run from `npm run check` and from `cargo test -p authorassist --test it e2e_mock::`.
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

const ui = new Set();
const invokeRe = /invoke(?:<[^;]*?>)?\(\s*"([a-zA-Z0-9_]+)"/g;
for (const path of files) {
  for (const match of readFileSync(path, "utf8").matchAll(invokeRe)) ui.add(match[1]);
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

const mockText = readFileSync(join(root, "e2e/mock-tauri.js"), "utf8");
const mocked = new Set([...mockText.matchAll(/case "([^"]+)":/g)].map((m) => m[1]));

const allow = JSON.parse(readFileSync(join(root, "scripts/e2e-mock-allow.json"), "utf8"));
const failures = [];

for (const cmd of [...mocked].sort()) {
  if (!cmd.includes(":") && !handler.has(cmd)) {
    failures.push(`mock-tauri.js has a case for ${cmd}, which is not in the engine registry`);
  }
}

const allowed = new Set();
for (const entry of allow) {
  if (!entry || typeof entry.command !== "string" || !entry.reason || !String(entry.reason).trim()) {
    failures.push(`e2e-mock-allow.json entry needs a command and a reason: ${JSON.stringify(entry)}`);
    continue;
  }
  if (mocked.has(entry.command)) {
    failures.push(`e2e-mock-allow.json lists ${entry.command}, which now has a mock case; remove the entry`);
  }
  allowed.add(entry.command);
}

if (failures.length > 0) {
  for (const msg of failures) console.error(msg);
  process.exit(1);
}

const unmocked = [...ui].filter((cmd) => !mocked.has(cmd) && !allowed.has(cmd)).sort();
if (unmocked.length > 0) {
  console.warn(`warning: ${unmocked.length} UI commands have no mock-tauri case (a spec that reaches one fails):`);
  console.warn(`  ${unmocked.join(" ")}`);
}
