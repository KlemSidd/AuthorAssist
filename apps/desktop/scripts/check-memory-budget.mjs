/**
 * Manuscript memory ratchet. Cargo test runs this inside the existing test
 * job. There is no separate CI job. Clippy's disallowed-methods list is
 * workspace-wide, so it cannot tell a whole-book export from an interactive
 * read.
 *
 * An outline, a board, or one open scene does not load every scene body, and
 * the editor keeps one copy of the open scene.
 *
 * Ceilings match the code today so this check stays green. They are a
 * baseline, not the target. A higher count fails. The pull request that
 * removes a call lowers the number in the same change. Do not raise a ceiling
 * to make the check pass.
 *
 * Shrink work was epic #249:
 * - NwProject::open on the board, the index, list_docs, and one scene: #258
 *   (those ceilings are 0; export.rs, epub.rs, book_flow.rs, and holdings.rs stay until a
 *   profile says otherwise)
 * - extra doc.toString() copies of the open scene: #259
 *   (the editor keeps one copy of the open scene; spell reads that copy)
 *
 * The typesetting checks (#257, #294) left with typesetting (#562).
 */
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const errors = [];

/** Production calls to `NwProject::open`, which reads every scene body. */
const fullOpen = {
  "crates/universe/src/board.rs": 0,
  "crates/universe/src/book.rs": 0,
  // Word for typesetting (#563): a whole-book export, like epub.rs.
  "crates/universe/src/book_flow.rs": 1,
  "crates/universe/src/epub.rs": 3,
  "crates/universe/src/export.rs": 1,
  "crates/universe/src/holdings.rs": 18,
  "crates/universe/src/index.rs": 0,
  "crates/universe/src/items.rs": 0,
  "crates/universe/src/nwd.rs": 0,
  "crates/universe/src/orphans.rs": 0,
};

/**
 * `doc.toString()` materializes the open document. These files own one
 * scene, one sheet, or one patch. A new caller fails.
 */
const docString = {
  "apps/desktop/src/lib/cm/EditorHost.svelte": 1,
  "apps/desktop/src/lib/cm/spell.ts": 0,
  "apps/desktop/src/lib/cm/merge.ts": 1,
  "packages/nw-language/src/lint.ts": 1,
};

function fail(message) {
  errors.push(message);
}

function walk(dir, out) {
  for (const name of readdirSync(dir)) {
    if (name === "target" || name === "node_modules") {
      continue;
    }
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      walk(path, out);
      continue;
    }
    out.push(path);
  }
}

/**
 * Drop `#[cfg(test)]` items so a test helper in the middle of a file does not
 * hide the production code after it. A brace inside a string or a comment can
 * confuse the scan; the check fails closed when the depth goes negative.
 */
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
  while (i < lines.length && lines[i].trim() === "") {
    i += 1;
  }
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
    const code = stripCode(line);
    for (const ch of code) {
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
    if (sawBrace && depth === 0) {
      return i;
    }
    if (!sawBrace && (trimmed.endsWith(";") || trimmed.endsWith(","))) {
      return i;
    }
  }
  return i;
}

function stripCode(line) {
  let out = "";
  let inString = false;
  let escaped = false;
  for (let n = 0; n < line.length; n += 1) {
    const ch = line[n];
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }
    if (ch === '"') {
      inString = true;
      continue;
    }
    if (ch === "/" && line[n + 1] === "/") {
      break;
    }
    out += ch;
  }
  return out;
}

function rel(path) {
  return relative(repo, path).split(sep).join("/");
}

function rustSources() {
  const out = [];
  walk(join(repo, "crates"), out);
  walk(join(repo, "apps/desktop/src-tauri/src"), out);
  return out.filter((path) => path.endsWith(".rs") && !path.includes(`${sep}tests${sep}`));
}

function uiSources() {
  const out = [];
  walk(join(repo, "apps/desktop/src"), out);
  walk(join(repo, "packages"), out);
  return out.filter(
    (path) =>
      (path.endsWith(".ts") || path.endsWith(".svelte")) &&
      !path.endsWith(".test.ts") &&
      !path.endsWith(".gen.ts"),
  );
}

function count(text, needle) {
  let n = 0;
  let from = 0;
  while (from < text.length) {
    const at = text.indexOf(needle, from);
    if (at < 0) {
      return n;
    }
    n += 1;
    from = at + needle.length;
  }
  return n;
}

function checkFullOpen() {
  const seen = new Set();
  for (const path of rustSources()) {
    const name = rel(path);
    const n = count(production(readFileSync(path, "utf8"), name), "NwProject::open(");
    if (Object.hasOwn(fullOpen, name)) {
      seen.add(name);
      if (n !== fullOpen[name]) {
        fail(
          `${name} calls NwProject::open ${n} times; the ceiling is ${fullOpen[name]}. Lower the ceiling in the same change that removes a call.`,
        );
      }
    } else if (n > 0) {
      fail(
        `${name} calls NwProject::open ${n} times and is not on the ceiling list. Interactive reads use open_outline or one file.`,
      );
    }
  }
  for (const name of Object.keys(fullOpen)) {
    if (!seen.has(name)) {
      fail(`${name} is on the full-open ceiling list but has no production calls. Remove it.`);
    }
  }
}

function checkUi() {
  const seen = new Set();
  for (const path of uiSources()) {
    const name = rel(path);
    const text = readFileSync(path, "utf8");
    const n = count(text, "doc.toString()");
    if (Object.hasOwn(docString, name)) {
      seen.add(name);
      if (n !== docString[name]) {
        fail(
          `${name} materializes the editor document ${n} times; the ceiling is ${docString[name]}.`,
        );
      }
    } else if (n > 0) {
      fail(`${name} calls doc.toString(). Materialize the open scene in the editor that owns it.`);
    }
    if (text.includes("{@html")) {
      fail(`${name} mounts raw HTML with {@html}.`);
    }
  }
  for (const name of Object.keys(docString)) {
    if (!seen.has(name)) {
      fail(`${name} is on the doc.toString ceiling list but has no calls. Remove it.`);
    }
  }
}

checkFullOpen();
checkUi();

if (errors.length) {
  for (const message of errors) {
    console.error(message);
  }
  process.exit(1);
}
