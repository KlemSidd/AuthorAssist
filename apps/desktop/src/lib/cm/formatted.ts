/**
 * Formatted view: show FileFormatSpec 1.5 markup as formatting instead of
 * symbols. The document text never changes. CodeMirror hides `**`, `_`,
 * `#`, `%Synopsis:` and the rest with decorations on every line, the cursor
 * line included: Formatted view never shows markup. Source view shows it all.
 *
 * Inline pairs follow `crates/universe/src/prose.rs`: a marker opens only
 * when its close follows on the same line, and `_` inside a word stays
 * literal. What the page shows is what print, EPUB, Word, and ODT render.
 */

import { type Extension, type Range } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { inlinePieces, type InlineKind, type LinePiece } from "@authorassist/nw-language";

export { inlinePieces, type InlineKind, type LinePiece };

export type LineLook = {
  /** Line class: heading level, synopsis, comment, or scene break. */
  block: { kind: "h1" | "h2" | "h3" | "h4" | "synopsis" | "comment" | "break"; label?: string } | null;
  /** Offsets within the line. Sorted by `from`. */
  pieces: LinePiece[];
};

const HEADING_RE = /^(#{1,4})(!?)[ \t]+/;
const SYNOPSIS_RE = /^%\s*(synopsis|short)\s*:\s*/i;
const COMMENT_RE = /^%(?!%)\s?/;
const BREAK_RE = /^(\*\*\*|\* \* \*|---)\s*$/;

/** How one line looks in Formatted view. */
export function lineLook(line: string): LineLook {
  if (BREAK_RE.test(line)) {
    return { block: { kind: "break" }, pieces: [{ type: "hide", from: 0, to: line.length }] };
  }
  const layout = line.trim().toLowerCase();
  if (layout === "[newpage]" || layout === "[new page]" || layout === "[vspace]" || /^\[vspace:.+\]$/.test(layout)) {
    return { block: null, pieces: [{ type: "hide", from: 0, to: line.length }] };
  }
  const syn = SYNOPSIS_RE.exec(line);
  if (syn) {
    const label = syn[1]?.toLowerCase() === "short" ? "Short" : "Synopsis";
    return { block: { kind: "synopsis", label }, pieces: [{ type: "hide", from: 0, to: syn[0].length }] };
  }
  if (line.startsWith("@")) {
    return { block: null, pieces: [] };
  }
  const comment = COMMENT_RE.exec(line);
  if (comment && line.startsWith("%")) {
    return { block: { kind: "comment" }, pieces: [{ type: "hide", from: 0, to: comment[0].length }] };
  }
  const head = HEADING_RE.exec(line);
  if (head) {
    const level = head[1]?.length ?? 1;
    const kind = `h${level}` as "h1" | "h2" | "h3" | "h4";
    return {
      block: { kind },
      pieces: [{ type: "hide", from: 0, to: head[0].length }, ...inlinePieces(line.slice(head[0].length), head[0].length)],
    };
  }
  const pieces = inlinePieces(line);
  const trimmed = line.trim();
  if (trimmed.startsWith(">>") && trimmed.endsWith("<<") && trimmed.length > 4) {
    const from = line.indexOf(">>");
    const to = line.lastIndexOf("<<");
    let innerFrom = from + 2;
    let innerTo = to;
    while (innerFrom < innerTo && line[innerFrom] === " ") innerFrom += 1;
    while (innerTo > innerFrom && line[innerTo - 1] === " ") innerTo -= 1;
    pieces.push({ type: "hide", from, to: innerFrom });
    pieces.push({ type: "hide", from: innerTo, to: to + 2 });
  }
  return { block: null, pieces: pieces.sort((a, b) => a.from - b.from || a.to - b.to) };
}

const hide = Decoration.replace({});
const marks: Record<InlineKind, Decoration> = {
  b: Decoration.mark({ class: "aa-fmt-b" }),
  i: Decoration.mark({ class: "aa-fmt-i" }),
  s: Decoration.mark({ class: "aa-fmt-s" }),
};
const lineDecos = new Map<string, Decoration>();

function lineDeco(kind: string, label?: string): Decoration {
  const key = `${kind}:${label ?? ""}`;
  let deco = lineDecos.get(key);
  if (!deco) {
    deco = Decoration.line({
      class: `aa-fmt-line aa-fmt-${kind}`,
      attributes: label ? { "data-label": label } : {},
    });
    lineDecos.set(key, deco);
  }
  return deco;
}

type Built = { decorations: DecorationSet; hidden: DecorationSet };

function build(view: EditorView): Built {
  const { state } = view;
  const ranges: Range<Decoration>[] = [];
  const hidden: Range<Decoration>[] = [];
  let lastLine = 0;
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = state.doc.lineAt(pos);
      pos = line.to + 1;
      if (line.number <= lastLine) {
        continue;
      }
      lastLine = line.number;
      if (line.length === 0) {
        continue;
      }
      const look = lineLook(line.text);
      if (look.block) {
        ranges.push(lineDeco(look.block.kind, look.block.label).range(line.from));
      }
      for (const piece of look.pieces) {
        if (piece.to <= piece.from) {
          continue;
        }
        const deco = piece.type === "hide" ? hide : marks[piece.kind];
        const range = deco.range(line.from + piece.from, line.from + piece.to);
        ranges.push(range);
        if (piece.type === "hide") {
          hidden.push(range);
        }
      }
    }
  }
  return { decorations: Decoration.set(ranges, true), hidden: Decoration.set(hidden, true) };
}

const plugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    hidden: DecorationSet;
    constructor(view: EditorView) {
      ({ decorations: this.decorations, hidden: this.hidden } = build(view));
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged) {
        ({ decorations: this.decorations, hidden: this.hidden } = build(update.view));
      }
    }
  },
  {
    decorations: (v) => v.decorations,
    // Hidden markers are atomic: the cursor and Backspace never land inside invisible text.
    provide: (p) => EditorView.atomicRanges.of((view) => view.plugin(p)?.hidden ?? Decoration.none),
  },
);

const theme = EditorView.baseTheme({
  ".aa-fmt-b": { fontWeight: "700" },
  ".aa-fmt-i": { fontStyle: "italic" },
  ".aa-fmt-s": { textDecoration: "line-through" },
  ".aa-fmt-h1": { fontSize: "1.6em", fontWeight: "600", textAlign: "center", lineHeight: "1.35" },
  ".aa-fmt-h2": { fontSize: "1.35em", fontWeight: "600", lineHeight: "1.35" },
  ".aa-fmt-h3": { fontSize: "1.15em", fontWeight: "600" },
  ".aa-fmt-h4": { fontSize: "1em", fontWeight: "600", fontStyle: "italic" },
  ".aa-fmt-h1 .aa-heading, .aa-fmt-h2 .aa-heading, .aa-fmt-h3 .aa-heading, .aa-fmt-h4 .aa-heading": {
    fontSize: "inherit",
  },
  ".aa-fmt-synopsis, .aa-fmt-comment": {
    fontFamily: "var(--aa-font-ui)",
    fontSize: "var(--aa-text-sm)",
    color: "var(--aa-muted)",
    borderLeft: "2px solid var(--aa-hairline)",
    paddingLeft: "0.6em !important",
  },
  ".aa-fmt-synopsis::before": {
    content: "attr(data-label)",
    marginRight: "0.5em",
    fontWeight: "600",
    color: "var(--aa-faint)",
    textTransform: "uppercase",
    fontSize: "0.85em",
    letterSpacing: "0.04em",
  },
  ".aa-fmt-comment": { fontStyle: "italic" },
  ".aa-fmt-break": { textAlign: "center", color: "var(--aa-faint)" },
  ".aa-fmt-break::before": { content: '"* * *"', letterSpacing: "0.4em" },
});

/** The Formatted view. Put it in a compartment and swap in `[]` for Source view. */
export function formattedView(): Extension {
  return [plugin, theme];
}

export type EditorLook = "formatted" | "source";

const LOOK_KEY = "aa.editorLook";

export function loadEditorLook(): EditorLook {
  try {
    return localStorage.getItem(LOOK_KEY) === "source" ? "source" : "formatted";
  } catch {
    return "formatted";
  }
}

export function saveEditorLook(look: EditorLook) {
  try {
    localStorage.setItem(LOOK_KEY, look);
  } catch {
    // Per-device convenience only.
  }
}
