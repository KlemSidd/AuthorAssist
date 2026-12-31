/**
 * Every app-data file, folder, keychain slot, and webview storage key the
 * code names has a row in `docs/data-inventory.md` (issue #413). A new
 * settings file is no longer a silent exception: this fails until someone
 * writes down what it holds and whether it syncs or exports.
 *
 * It reads source code only, never an app-data folder. Candidates:
 * - Rust string literals ending in .json, .jsonl, .txt, .log, or .sock in
 *   apps/desktop/src-tauri/src and crates/<name>/src (not `tests/` folders);
 * - `const <NAME>_DIR: &str = "..."` in the same files;
 * - `const SLOT` / `const <NAME>_SLOT` keychain slots in crates/aa-engine/src;
 * - `const <NAME>_KEY` in webview files that use localStorage or sessionStorage.
 * Rust test modules (`#[cfg(test)]` or `#[cfg(all(test, ...))]` on a `mod … {`
 * block) are skipped; a `#[cfg(test)]` on anything else is not.
 * `--report` lists candidates and exits 0.
 *
 * Run from `npm run check` and from `cargo test -p authorassist --test it app_data::`.
 * There is no separate CI job. The error names the fix.
 */
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const desktop = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(desktop, "../..");
const report = process.argv.includes("--report");

function walk(dir, keep, out) {
  if (!existsSync(dir)) return out;
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      if (name === "tests" || name === "node_modules" || name === "target") continue;
      walk(path, keep, out);
    } else if (keep(name)) {
      out.push(path);
    }
  }
  return out;
}

/**
 * The text with every test module blanked out. A test module is a
 * `#[cfg(test)]` or `#[cfg(all(test, ...))]` attribute followed by
 * `mod <name> {`; its body runs to the matching brace. Newlines are kept so
 * line numbers still point at the source.
 */
function nonTest(text) {
  const attr = /^[ \t]*#\[cfg\((?:all\()?test\b[^\]]*\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/gm;
  let out = "";
  let from = 0;
  for (let m = attr.exec(text); m; m = attr.exec(text)) {
    if (m.index < from) continue;
    let depth = 1;
    let i = m.index + m[0].length;
    while (i < text.length && depth > 0) {
      const ch = text[i];
      if (ch === "{") depth += 1;
      else if (ch === "}") depth -= 1;
      i += 1;
    }
    out += text.slice(from, m.index) + text.slice(m.index, i).replace(/[^\n]/g, " ");
    from = i;
    attr.lastIndex = i;
  }
  return out + text.slice(from);
}

function lineOf(text, index) {
  return text.slice(0, index).split("\n").length;
}

/** name -> { kind, where } for the first place each candidate appears. */
const candidates = new Map();
function add(name, kind, path, text, index) {
  if (candidates.has(name)) return;
  candidates.set(name, { kind, where: `${relative(repo, path)}:${lineOf(text, index)}` });
}

const rustRoots = [join(desktop, "src-tauri/src")];
for (const crate of readdirSync(join(repo, "crates"))) rustRoots.push(join(repo, "crates", crate, "src"));
const rustFiles = rustRoots.flatMap((root) => walk(root, (n) => n.endsWith(".rs"), []));

const fileRe = /"([a-z0-9][a-z0-9._-]*\.(?:json|jsonl|txt|log|sock))"/g;
const dirRe = /const [A-Z0-9_]*_DIR: &str = "([^"]+)";/g;
const slotRe = /const (?:[A-Z0-9_]+_)?SLOT: &str = "([^"]+)";/g;
const engineSrc = join(repo, "crates/aa-engine/src");
for (const path of rustFiles) {
  const text = nonTest(readFileSync(path, "utf8"));
  for (const m of text.matchAll(fileRe)) add(m[1], "file", path, text, m.index);
  for (const m of text.matchAll(dirRe)) add(m[1], "dir", path, text, m.index);
  if (path.startsWith(engineSrc)) {
    for (const m of text.matchAll(slotRe)) add(m[1], "keychain slot", path, text, m.index);
  }
}

const keyRe = /(?:export )?const [A-Z0-9_]*_KEY(?:_V\d+)? = "([^"]+)"/g;
const webFiles = walk(
  join(desktop, "src"),
  (n) => (n.endsWith(".ts") || n.endsWith(".svelte")) && !n.endsWith(".test.ts"),
  [],
);
for (const path of webFiles) {
  const text = readFileSync(path, "utf8");
  if (!/localStorage|sessionStorage/.test(text)) continue;
  for (const m of text.matchAll(keyRe)) add(m[1], "storage key", path, text, m.index);
}

if (report) {
  const byKind = new Map();
  for (const [name, info] of candidates) {
    if (!byKind.has(info.kind)) byKind.set(info.kind, []);
    byKind.get(info.kind).push(`${name}  (${info.where})`);
  }
  for (const [kind, rows] of byKind) {
    console.log(`${kind} (${rows.length}):`);
    for (const row of rows.sort()) console.log(`  ${row}`);
  }
  process.exit(0);
}

const doc = join(repo, "docs/data-inventory.md");
if (!existsSync(doc)) {
  console.error("docs/data-inventory.md is missing. Write the inventory (issue #413).");
  process.exit(1);
}
const listed = new Set(
  [...readFileSync(doc, "utf8").matchAll(/^\|\s*`([^`]+)`\s*\|/gm)].map((m) => m[1]),
);

const missing = [...candidates].filter(([name]) => !listed.has(name));
if (missing.length > 0) {
  console.error("App data the inventory does not list:");
  for (const [name, info] of missing) {
    console.error(`  ${info.kind} ${name} (${info.where}): add a row for \`${name}\` to docs/data-inventory.md`);
  }
  process.exit(1);
}
