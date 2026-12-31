/**
 * Editor heap profile for a release.
 * The release workflow runs this script. npm test and ci.yml do not.
 *
 * One CodeMirror 6 document of about 15,000 words, outside the Tauri webview.
 * The ceiling is the retained-heap high-water of a scroll across that
 * document after one `doc.toString()`: the script forces a garbage
 * collection before the baseline and before every sample, so it measures
 * what the editor keeps, not garbage V8 has not collected yet. The viewport
 * stays a window for the whole scroll. A later change may lower the ceiling.
 * It may not raise it to go green.
 *
 * Measured 2026-12-02, Node 24.20, @codemirror/view 6.44.2, happy-dom 21.0.4.
 * 15,000 words, 120,000 bytes. Retained growth was 3.52–3.53 MB over three
 * runs; the scroll ended at viewport 117056..120000. The 2026-11-29 version
 * sampled `heapUsed` without collecting, so it read 9–35 MB depending on GC
 * timing and dependency versions, with the same retained memory.
 */

import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { EditorView } from "@codemirror/view";
import { Window } from "happy-dom";

const WORDS = 15_000;
const VIEW_HEIGHT = 480;
const VIEW_WIDTH = 640;
/**
 * Retained heap growth, in bytes, allowed while scrolling after one
 * `doc.toString()`. About one and a half times the 3.53 MB measured on
 * 2026-12-02.
 */
const SCROLL_GROWTH_MAX = 6_000_000;

// The measurement needs `gc()`. Run again with --expose-gc when it is missing,
// so `node apps/desktop/scripts/profile-editor.mjs` keeps working as is.
if (typeof globalThis.gc !== "function") {
  const again = spawnSync(
    process.execPath,
    ["--expose-gc", ...process.execArgv, fileURLToPath(import.meta.url), ...process.argv.slice(2)],
    { stdio: "inherit" },
  );
  process.exit(again.status ?? 1);
}
const collect = /** @type {() => void} */ (globalThis.gc);

const win = new Window({
  url: "https://authorassist.local/editor",
  width: 800,
  height: 600,
});

function install(name, value) {
  Object.defineProperty(globalThis, name, {
    value,
    configurable: true,
    writable: true,
  });
}

install("window", win);
install("document", win.document);
install("Window", Window);
install("HTMLElement", win.HTMLElement);
install("Node", win.Node);
install("Element", win.Element);
install("Text", win.Text);
install("DocumentFragment", win.DocumentFragment);
install("Range", win.Range);
install("MutationObserver", win.MutationObserver);
install("getComputedStyle", win.getComputedStyle.bind(win));
install("requestAnimationFrame", win.requestAnimationFrame.bind(win));
install("cancelAnimationFrame", win.cancelAnimationFrame.bind(win));

const LINE_WORDS = 8;
const LINE_HEIGHT = 24;

function scene(words) {
  const line = [];
  const lines = [];
  for (let i = 0; i < words; i += 1) {
    line.push("lantern");
    if (line.length === LINE_WORDS) {
      lines.push(line.join(" "));
      line.length = 0;
    }
  }
  if (line.length) lines.push(line.join(" "));
  return `${lines.join("\n")}\n`;
}

function rect(top, height) {
  return {
    top,
    left: 0,
    bottom: top + height,
    right: VIEW_WIDTH,
    width: VIEW_WIDTH,
    height,
    x: 0,
    y: top,
    toJSON() {
      return this;
    },
  };
}

const text = scene(WORDS);
const DOC_HEIGHT = text.split("\n").length * LINE_HEIGHT;
const host = document.createElement("div");
document.body.appendChild(host);

const view = new EditorView({
  parent: host,
  doc: text,
  extensions: [
    EditorView.lineWrapping,
    EditorView.theme({
      "&": { height: `${VIEW_HEIGHT}px`, width: `${VIEW_WIDTH}px` },
      ".cm-scroller": { overflow: "auto", height: "100%" },
    }),
  ],
});

// happy-dom does not lay the editor out. A zero-size box keeps the first
// estimated page on screen, and a box tied to the measured height never
// settles. Report one fixed line height and a 480px window. This does not
// turn virtualization off.
function elementHeight(elt) {
  const cls = elt.classList;
  if (!cls) return LINE_HEIGHT;
  if (cls.contains("cm-editor") || cls.contains("cm-scroller")) return VIEW_HEIGHT;
  if (cls.contains("cm-content")) return DOC_HEIGHT;
  return LINE_HEIGHT;
}

const proto = win.HTMLElement.prototype;
Object.defineProperty(proto, "clientWidth", { configurable: true, get: () => VIEW_WIDTH });
Object.defineProperty(proto, "offsetWidth", { configurable: true, get: () => VIEW_WIDTH });
Object.defineProperty(proto, "clientHeight", { configurable: true, get() { return elementHeight(this); } });
Object.defineProperty(proto, "offsetHeight", { configurable: true, get() { return elementHeight(this); } });
proto.getBoundingClientRect = function elementRect() {
  const top = this.classList?.contains("cm-content") ? -view.scrollDOM.scrollTop : 0;
  return rect(top, elementHeight(this));
};

view.contentDOM.style.whiteSpace = "pre-wrap";
view.scrollDOM.style.overflow = "auto";
Object.defineProperty(view.scrollDOM, "scrollHeight", {
  configurable: true,
  get: () => DOC_HEIGHT,
});

// A requestAnimationFrame scheduled after the first paint does not flush
// here, so the script measures on the call.
view.measure();

const copy = view.state.doc.toString();
if (copy.split(/\s+/).filter(Boolean).length < WORDS) {
  console.error(`the document has fewer than ${WORDS} words`);
  view.destroy();
  await win.happyDOM.abort();
  process.exit(1);
}

collect();
collect();
const afterString = process.memoryUsage().heapUsed;

function windowed() {
  const span = view.viewport.to - view.viewport.from;
  return span > 0 && span < copy.length / 2;
}

if (!windowed()) {
  console.error(
    `viewport is not a window (${view.viewport.from}..${view.viewport.to} of ${copy.length})`,
  );
  view.destroy();
  await win.happyDOM.abort();
  process.exit(1);
}

const max = Math.max(0, DOC_HEIGHT - VIEW_HEIGHT);
let peak = afterString;
let moved = false;
let reachedEnd = false;
for (let top = 0; top <= max; top += VIEW_HEIGHT) {
  view.scrollDOM.scrollTop = top;
  view.measure();
  if (view.viewport.from > 1_000) moved = true;
  if (view.viewport.to > copy.length * 0.9) reachedEnd = true;
  collect();
  peak = Math.max(peak, process.memoryUsage().heapUsed);
}

const afterScroll = process.memoryUsage().heapUsed;
const growth = Math.max(0, peak - afterString);
console.log(
  `words=${WORDS} bytes=${copy.length} heap_after_string=${afterString} heap_after_scroll=${afterScroll} growth=${growth} viewport=${view.viewport.from}..${view.viewport.to} moved=${moved} reached=${reachedEnd} scroll=${view.scrollDOM.scrollTop} content=${view.contentHeight} doc=${DOC_HEIGHT}`,
);
if (!moved || !reachedEnd) {
  console.error("the scroll never crossed the document");
  view.destroy();
  await win.happyDOM.abort();
  process.exit(1);
}

const stillWindowed = windowed();
view.destroy();
await win.happyDOM.abort();

if (!stillWindowed) {
  console.error("the scroll did not keep a window on the document");
  process.exit(1);
}
if (growth > SCROLL_GROWTH_MAX) {
  console.error(
    `scroll grew the heap by ${growth} bytes; the ceiling is ${SCROLL_GROWTH_MAX}`,
  );
  process.exit(1);
}
