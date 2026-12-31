/**
 * Show sources: an opt-in overlay that tints book text that is not the
 * writer's own (`docs/addressing-ai.md` § Visibility). `user` text stays
 * unpainted. The editor holds the span map from Rust; this module keeps the
 * non-user spans mapped through each edit, so the overlay is right between
 * the batched attribution flushes, and replaces them whenever Rust answers.
 */

import { StateEffect, StateField, type Extension, type Transaction } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import type { AttributionSource, AttributionSpan } from "../ipc";
import { wordStarts } from "./wordCount";

export const SOURCE_ORDER: readonly AttributionSource[] = [
  "user",
  "tooling-llm",
  "paste",
  "imported",
  "compendium",
  "boilerplate",
  "tooling-software",
  "tooling-ai-ml",
];

export const SOURCE_LABELS: Record<AttributionSource, string> = {
  user: "Written here",
  paste: "Pasted",
  boilerplate: "Template",
  "tooling-software": "App rewrite",
  "tooling-ai-ml": "Automatic (not AI chat)",
  "tooling-llm": "AI, accepted",
  compendium: "From the Compendium",
  imported: "Imported",
};

const JOB_LABELS: Record<string, string> = {
  check: "Check",
  recap: "Recap",
  extract: "Extract",
  workshop: "Workshop",
  "git-merge": "Git merge",
  "story-chat": "Story chat",
  rewrite: "Rewrite",
};

/** Hover text for one span: the label plus where it came from. */
export function sourceDetail(span: AttributionSpan): string {
  const parts = [SOURCE_LABELS[span.source]];
  if (span.source === "tooling-llm") {
    if (span.job === "mcp" && span.origin) {
      let from = `From ${span.origin.connectionLabel} (MCP)`;
      if (span.origin.clientName) {
        from += `, reported as ${span.origin.clientName}`;
      }
      parts.push(from);
    } else if (span.job) {
      parts.push(JOB_LABELS[span.job] ?? span.job);
    }
    if (span.checkedAgainstCompendium) {
      parts.push("checked against the Compendium");
    }
    if (span.patchId) {
      parts.push(`patch ${span.patchId}`);
    }
  }
  if (span.source === "imported") {
    parts.push("came in by import, Git, or restore, or was here before this device saw it");
  }
  return parts.join(" · ");
}

/** A non-user span in CodeMirror (UTF-16) positions. */
export type SourceRange = { from: number; to: number; span: AttributionSpan };

/** Convert a Rust span map (Unicode scalar offsets) to UTF-16 ranges, dropping `user`. */
export function toRanges(text: string, spans: readonly AttributionSpan[]): SourceRange[] {
  const out: SourceRange[] = [];
  let scalar = 0;
  let utf16 = 0;
  const advance = (target: number) => {
    while (scalar < target && utf16 < text.length) {
      const cp = text.codePointAt(utf16) ?? 0;
      utf16 += cp > 0xffff ? 2 : 1;
      scalar += 1;
    }
    return utf16;
  };
  for (const span of spans) {
    const from = advance(span.start);
    const to = advance(span.end);
    if (span.source !== "user" && to > from) {
      out.push({ from, to, span });
    }
  }
  return out;
}

export const setSources = StateEffect.define<SourceRange[]>();

function insertedSource(tr: Transaction): AttributionSource | null {
  if (tr.isUserEvent("input.paste") || tr.isUserEvent("input.drop")) {
    return "paste";
  }
  return null;
}

function pasteSpan(): AttributionSpan {
  return { start: 0, end: 0, source: "paste", checkedAgainstCompendium: false };
}

/** Map ranges through one transaction; inserted text is the writer's (unpainted) unless pasted. */
export function mapRanges(ranges: SourceRange[], tr: Transaction): SourceRange[] {
  if (!tr.docChanged) {
    return ranges;
  }
  const inserted: { from: number; to: number }[] = [];
  tr.changes.iterChangedRanges((_fa, _ta, fromB, toB) => {
    if (toB > fromB) {
      inserted.push({ from: fromB, to: toB });
    }
  });
  let out: SourceRange[] = [];
  for (const r of ranges) {
    const from = tr.changes.mapPos(r.from, 1);
    const to = tr.changes.mapPos(r.to, -1);
    if (to <= from) {
      continue;
    }
    let pieces = [{ from, to }];
    for (const ins of inserted) {
      pieces = pieces.flatMap((p) => {
        if (ins.to <= p.from || ins.from >= p.to) {
          return [p];
        }
        const keep = [];
        if (ins.from > p.from) keep.push({ from: p.from, to: ins.from });
        if (ins.to < p.to) keep.push({ from: ins.to, to: p.to });
        return keep;
      });
    }
    out.push(...pieces.map((p) => ({ ...p, span: r.span })));
  }
  const source = insertedSource(tr);
  if (source) {
    out.push(...inserted.map((ins) => ({ ...ins, span: pasteSpan() })));
  }
  out = out.sort((a, b) => a.from - b.from);
  return out;
}

export const sourcesField = StateField.define<SourceRange[]>({
  create: () => [],
  update(ranges, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setSources)) {
        return effect.value;
      }
    }
    return mapRanges(ranges, tr);
  },
});

const markCache = new Map<string, Decoration>();

function markFor(span: AttributionSpan): Decoration {
  const title = sourceDetail(span);
  const key = `${span.source}\u0000${title}`;
  let mark = markCache.get(key);
  if (!mark) {
    mark = Decoration.mark({
      class: `aa-src aa-src-${span.source}`,
      attributes: { title, "data-source": span.source },
    });
    markCache.set(key, mark);
  }
  return mark;
}

function build(view: EditorView): DecorationSet {
  const ranges = view.state.field(sourcesField, false) ?? [];
  const marks = [];
  for (const { from: vf, to: vt } of view.visibleRanges) {
    for (const r of ranges) {
      if (r.to <= vf || r.from >= vt) {
        continue;
      }
      marks.push(markFor(r.span).range(Math.max(r.from, vf), Math.min(r.to, vt)));
    }
  }
  return Decoration.set(marks, true);
}

const overlayPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = build(view);
    }
    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        update.startState.field(sourcesField, false) !== update.state.field(sourcesField, false)
      ) {
        this.decorations = build(update.view);
      }
    }
  },
  { decorations: (v) => v.decorations },
);

const overlayTheme = EditorView.baseTheme({
  ".aa-src": { borderRadius: "2px" },
  ".aa-src-tooling-llm": { backgroundColor: "color-mix(in srgb, var(--aa-src-llm) 30%, transparent)" },
  ".aa-src-paste": { backgroundColor: "color-mix(in srgb, var(--aa-src-paste) 30%, transparent)" },
  ".aa-src-imported": { backgroundColor: "color-mix(in srgb, var(--aa-src-imported) 30%, transparent)" },
  ".aa-src-compendium": { backgroundColor: "color-mix(in srgb, var(--aa-src-compendium) 30%, transparent)" },
  ".aa-src-boilerplate": { backgroundColor: "color-mix(in srgb, var(--aa-src-boilerplate) 30%, transparent)" },
  ".aa-src-tooling-software": { backgroundColor: "color-mix(in srgb, var(--aa-src-software) 30%, transparent)" },
  ".aa-src-tooling-ai-ml": { backgroundColor: "color-mix(in srgb, var(--aa-src-software) 30%, transparent)" },
});

/** The overlay itself. Put it in a compartment and swap in `[]` to turn it off. */
export function sourcesOverlay(): Extension {
  return [overlayPlugin, overlayTheme];
}

export type SourceShare = { source: AttributionSource; words: number };

/** Words by source; a word belongs to its first character's source. `ranges` are sorted and disjoint. */
export function sharesOf(text: string, ranges: readonly SourceRange[]): SourceShare[] {
  const counts = new Map<AttributionSource, number>();
  let i = 0;
  for (const at of wordStarts(text)) {
    while (i < ranges.length && (ranges[i]?.to ?? 0) <= at) {
      i += 1;
    }
    const r = ranges[i];
    const source: AttributionSource = r && r.from <= at && at < r.to ? r.span.source : "user";
    counts.set(source, (counts.get(source) ?? 0) + 1);
  }
  return SOURCE_ORDER.filter((s) => (counts.get(s) ?? 0) > 0).map((source) => ({
    source,
    words: counts.get(source) ?? 0,
  }));
}

const SHOW_KEY = "aa.showSources";

export function loadShowSources(): boolean {
  try {
    return localStorage.getItem(SHOW_KEY) === "1";
  } catch {
    return false;
  }
}

export function saveShowSources(on: boolean) {
  try {
    localStorage.setItem(SHOW_KEY, on ? "1" : "0");
  } catch {
    // Per-device convenience only.
  }
}
