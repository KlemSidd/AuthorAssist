/**
 * Webview, capability, and work.json boundaries.
 *
 * Run from `npm run check` and from `cargo test -p authorassist --test it webview_boundary::`.
 * There is no separate CI job. The error names the fix.
 *
 * The webview has no disk and no process spawn. Rust is the only writer.
 * Each window has one capability file. Only the window that opens the config
 * windows may create a webview. `work.json` is user-IPC only.
 *
 * No Rust file, test code included, runs the `kill`, `pkill`, or `killall`
 * program with a negative pid. procps turns `kill -KILL -1234` into kill(-1),
 * which signals every process the user owns and ends the desktop login.
 */
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const desktop = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(desktop, "../..");
const errors = [];

const CREATE = "core:webview:allow-create-webview-window";

function fail(message) {
  errors.push(message);
}

function walk(dir, pred, out) {
  let names;
  try {
    names = readdirSync(dir);
  } catch (err) {
    if (err && err.code === "ENOENT") return;
    throw err;
  }
  for (const name of names) {
    if (name === "target" || name === "node_modules") continue;
    const path = join(dir, name);
    // A generated Android jni symlink can point at a library that is not built.
    const st = statSync(path, { throwIfNoEntry: false });
    if (!st) continue;
    if (st.isDirectory()) {
      walk(path, pred, out);
      continue;
    }
    if (pred(name)) out.push(path);
  }
}

function checkWebviewImports() {
  const files = [];
  walk(join(desktop, "src"), (name) => /\.(ts|svelte)$/.test(name), files);
  const specRe = /(?:\bfrom\s*|\bimport\s*(?:[^'";]*?\s+from\s*)?|\brequire\s*\()\s*['"]([^'"]+)['"]/g;
  for (const path of files) {
    if (/\.(test|spec)\.(ts|svelte)$/.test(path)) continue;
    const text = readFileSync(path, "utf8");
    for (const match of text.matchAll(specRe)) {
      const spec = match[1];
      const banned =
        spec === "node:fs" ||
        spec.startsWith("node:fs/") ||
        spec === "node:child_process" ||
        spec.startsWith("node:child_process/") ||
        spec.startsWith("@tauri-apps/plugin-fs") ||
        spec.startsWith("@tauri-apps/plugin-shell") ||
        spec.startsWith("tauri-plugin-fs") ||
        spec.startsWith("tauri-plugin-shell");
      if (!banned) continue;
      const rel = relative(repo, path);
      fail(
        `${rel} imports ${spec}. The webview has no disk and no process spawn. Rust is the only writer. Delete the import and call a Tauri command.`,
      );
    }
  }
}

function windowLabels() {
  const conf = JSON.parse(readFileSync(join(desktop, "src-tauri/tauri.conf.json"), "utf8"));
  const openers = new Set();
  for (const win of conf.app?.windows ?? []) {
    if (typeof win.label === "string" && win.label !== "") openers.add(win.label);
  }
  const shell = readFileSync(join(desktop, "src/lib/shell/configWindows.ts"), "utf8");
  const kinds = shell.match(/CONFIG_KINDS\s*=\s*\[([\s\S]*?)\]/);
  if (!kinds) {
    fail("configWindows.ts is missing CONFIG_KINDS. Keep the child window labels in that array.");
  }
  const alias = shell.match(/type AppWindowKind\s*=\s*([^\n]+)/);
  if (!alias) {
    fail("configWindows.ts is missing AppWindowKind. Keep every child window label in that type.");
  }
  const labels = new Set(openers);
  const chunks = [kinds?.[1] ?? "", alias?.[1] ?? ""];
  for (const chunk of chunks) {
    for (const match of chunk.matchAll(/"([^"]+)"/g)) labels.add(match[1]);
  }
  return { labels, openers };
}

function checkCapabilities() {
  const dir = join(desktop, "src-tauri/capabilities");
  const { labels, openers } = windowLabels();
  const files = readdirSync(dir).filter((name) => name.endsWith(".json")).sort();
  if (files.includes("default.json")) {
    fail(
      "capabilities/default.json grants every window from one file. Replace it with one capability file per window.",
    );
  }
  const owner = new Map();
  for (const name of files) {
    if (name === "default.json") continue;
    const path = join(dir, name);
    let parsed;
    try {
      parsed = JSON.parse(readFileSync(path, "utf8"));
    } catch (err) {
      fail(`${name} is not valid JSON (${err}). One window, one capability file.`);
      continue;
    }
    const windows = parsed.windows;
    if (!Array.isArray(windows) || windows.length !== 1 || typeof windows[0] !== "string") {
      fail(`${name} must name exactly one window. Split a shared grant into one file per window.`);
      continue;
    }
    const label = windows[0];
    if (label.includes("*") || label.includes("?")) {
      fail(`${name} uses a window glob (${label}). Name the window exactly, in its own file.`);
      continue;
    }
    if (owner.has(label)) {
      fail(
        `${label} is named in ${owner.get(label)} and ${name}. Each window belongs in exactly one capability file.`,
      );
    } else {
      owner.set(label, name);
    }
    if (!labels.has(label)) {
      fail(
        `${name} names unknown window ${label}. Use a label from tauri.conf.json or configWindows.ts, or remove the file.`,
      );
    }
    const text = readFileSync(path, "utf8");
    const creates = text.includes(CREATE);
    if (openers.has(label) && !creates) {
      fail(
        `${name} is the window that opens config windows and is missing ${CREATE}. Add that permission only on this window.`,
      );
    }
    if (!openers.has(label) && creates) {
      fail(
        `${name} has ${CREATE}. Only the window that opens the config windows may create a webview. Remove that permission.`,
      );
    }
  }
  for (const label of labels) {
    if (!owner.has(label)) {
      fail(
        `${label} has no capability file. Add capabilities/${label}.json that names only that window.`,
      );
    }
  }
}

function production(text, file) {
  const lines = text.split("\n");
  const out = [];
  let i = 0;
  while (i < lines.length) {
    if (/^\s*#\[cfg\(test\)\]\s*$/.test(lines[i])) {
      i = skipItem(lines, i + 1, file);
      continue;
    }
    out.push(lines[i]);
    i += 1;
  }
  return out.join("\n");
}

function skipItem(lines, i, file) {
  while (i < lines.length && lines[i].trim() === "") i += 1;
  let depth = 0;
  let sawBrace = false;
  const start = i;
  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();
    if (!sawBrace && depth === 0 && trimmed.startsWith("#[")) {
      i += 1;
      continue;
    }
    for (const ch of stripCode(line)) {
      if (ch === "{") {
        depth += 1;
        sawBrace = true;
      } else if (ch === "}") {
        depth -= 1;
        if (depth < 0) {
          fail(`${file}: could not strip a cfg(test) item near line ${start + 1}`);
          return i + 1;
        }
      }
    }
    i += 1;
    if (sawBrace && depth === 0) return i;
    if (!sawBrace && (trimmed.endsWith(";") || trimmed.endsWith(","))) return i;
  }
  return i;
}

function stripCode(line) {
  let out = "";
  let inString = false;
  let escaped = false;
  for (const ch of line) {
    if (inString) {
      if (escaped) escaped = false;
      else if (ch === "\\") escaped = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
      continue;
    }
    if (ch === "/" && out.endsWith("/")) {
      out = out.slice(0, -1);
      break;
    }
    out += ch;
  }
  return out;
}

function stripComments(text) {
  return text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "");
}

function balanced(text, openIndex) {
  let depth = 0;
  let mode = "code";
  for (let i = openIndex; i < text.length; i += 1) {
    const ch = text[i];
    if (mode === "string") {
      if (ch === "\\") {
        i += 1;
        continue;
      }
      if (ch === '"') mode = "code";
      continue;
    }
    if (mode === "char") {
      if (ch === "\\") {
        i += 1;
        continue;
      }
      if (ch === "'") mode = "code";
      continue;
    }
    if (ch === '"') {
      mode = "string";
      continue;
    }
    if (ch === "'") {
      mode = "char";
      continue;
    }
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return text.slice(openIndex, i + 1);
      if (depth < 0) return null;
    }
  }
  return null;
}

function functionBodies(text) {
  const map = new Map();
  const re = /\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b/g;
  for (const match of text.matchAll(re)) {
    const name = match[1];
    const brace = text.indexOf("{", match.index);
    if (brace < 0) continue;
    if (text.slice(match.index, brace).includes(";")) continue;
    const body = balanced(text, brace);
    if (!body) continue;
    const list = map.get(name) ?? [];
    list.push(body);
    map.set(name, list);
  }
  return map;
}

function macroSeeds(text) {
  const seeds = [];
  const re = /\bportable!\s*\(/g;
  for (const match of text.matchAll(re)) {
    let depth = 0;
    let mode = "code";
    let end = -1;
    for (let i = match.index; i < text.length; i += 1) {
      const ch = text[i];
      if (mode === "string") {
        if (ch === "\\") {
          i += 1;
          continue;
        }
        if (ch === '"') mode = "code";
        continue;
      }
      if (ch === '"') {
        mode = "string";
        continue;
      }
      if (ch === "(") depth += 1;
      else if (ch === ")") {
        depth -= 1;
        if (depth === 0) {
          end = i;
          break;
        }
      }
    }
    if (end < 0) continue;
    const block = text.slice(match.index, end + 1);
    if (!block.includes('"propose_')) continue;
    for (const call of block.matchAll(/\b(execute_[A-Za-z0-9_]+)\b/g)) seeds.push(call[1]);
  }
  return seeds;
}

function checkWorkJson() {
  const files = [];
  const crates = join(repo, "crates");
  for (const name of readdirSync(crates)) {
    const src = join(crates, name, "src");
    if (statSync(src, { throwIfNoEntry: false })?.isDirectory()) {
      walk(src, (file) => file.endsWith(".rs"), files);
    }
  }
  walk(join(desktop, "src-tauri/src"), (file) => file.endsWith(".rs"), files);

  const bodies = new Map();
  const seeds = new Set();
  for (const path of files) {
    const rel = relative(repo, path);
    const text = stripComments(production(readFileSync(path, "utf8"), rel));
    for (const [name, list] of functionBodies(text)) {
      if (name.startsWith("propose_")) seeds.add(name);
      const prev = bodies.get(name) ?? [];
      prev.push(...list);
      bodies.set(name, prev);
    }
    for (const name of macroSeeds(text)) seeds.add(name);
  }

  const queue = [...seeds];
  const seen = new Set();
  while (queue.length > 0) {
    const name = queue.shift();
    if (seen.has(name)) continue;
    seen.add(name);
    for (const body of bodies.get(name) ?? []) {
      if (/work\.json|\bwork_json\b/.test(body)) {
        fail(
          `${name} writes work.json or takes a path to it. work.json is user-IPC only. Remove that path from the propose tool. A user command is the only writer.`,
        );
      }
      for (const call of body.matchAll(/\b((?:propose_|execute_|assert_)[A-Za-z0-9_]+)\s*\(/g)) {
        queue.push(call[1]);
      }
    }
  }
}

/**
 * Every `Command::new("kill")` (or pkill/killall) call, tests included. A
 * negative pid argument (`format!("-{pid}")`, `"-1"`, `&format!("-{}", ..)`)
 * fails. Use libc `kill(-pgid, sig)` guarded by `pgid > 1` instead.
 */
function checkKillCommands() {
  const files = [];
  for (const name of readdirSync(join(repo, "crates"))) {
    const dir = join(repo, "crates", name);
    if (statSync(dir).isDirectory()) walk(dir, (file) => file.endsWith(".rs"), files);
  }
  walk(join(desktop, "src-tauri"), (file) => file.endsWith(".rs"), files);
  const call = /Command::new\(\s*"(?:\/(?:usr\/)?bin\/)?(?:kill|pkill|killall)"\s*\)/g;
  for (const path of files) {
    const text = readFileSync(path, "utf8");
    for (const match of text.matchAll(call)) {
      const tail = text.slice(match.index, match.index + 400);
      const end = tail.search(/\.(?:status|output|spawn)\s*\(/);
      const args = end < 0 ? tail : tail.slice(0, end);
      if (/"-\{|"-\d|format!\(\s*"-/.test(args.replace(/"-(?:TERM|KILL|INT|HUP|0|9|15|s|n)"/g, ""))) {
        fail(
          `${relative(repo, path)} runs ${match[0]} with a negative pid. procps reads it as kill(-1) and ends the desktop login. Signal the group with libc kill(-pgid, sig) when pgid > 1.`,
        );
      }
    }
  }
}

checkWebviewImports();
checkCapabilities();
checkWorkJson();
checkKillCommands();

if (errors.length > 0) {
  for (const message of errors) console.error(message);
  process.exit(1);
}
