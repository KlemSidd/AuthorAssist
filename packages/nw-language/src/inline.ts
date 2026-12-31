/**
 * Inline bold / italic / strike pairs. The one TypeScript copy of the rule;
 * Formatted view and the Source highlighter both use it.
 *
 * Inline pairs follow `crates/universe/src/prose.rs`: a marker opens only
 * when text follows it directly, closes only when text comes directly before
 * it, empty pairs stay literal, `_` inside a word stays literal, and a
 * backslash escapes the next mark. Shortcodes are hidden, never printed.
 */

export type InlineKind = "b" | "i" | "s";

export type LinePiece =
  | { type: "hide"; from: number; to: number }
  | { type: "mark"; from: number; to: number; kind: InlineKind };

type Marker = { text: string; kind: InlineKind | "x"; close: string };

/** Longest first so `**` wins over `*`. */
const MARKERS: Marker[] = [
  { text: "**", kind: "b", close: "**" },
  { text: "__", kind: "b", close: "__" },
  { text: "~~", kind: "s", close: "~~" },
  { text: "[sub]", kind: "x", close: "[/sub]" },
  { text: "[/sub]", kind: "x", close: "" },
  { text: "[sup]", kind: "x", close: "[/sup]" },
  { text: "[/sup]", kind: "x", close: "" },
  { text: "[b]", kind: "b", close: "[/b]" },
  { text: "[/b]", kind: "b", close: "" },
  { text: "[i]", kind: "i", close: "[/i]" },
  { text: "[/i]", kind: "i", close: "" },
  { text: "[u]", kind: "i", close: "[/u]" },
  { text: "[/u]", kind: "i", close: "" },
  { text: "[s]", kind: "s", close: "[/s]" },
  { text: "[/s]", kind: "s", close: "" },
  { text: "[m]", kind: "x", close: "[/m]" },
  { text: "[/m]", kind: "x", close: "" },
  { text: "_", kind: "i", close: "_" },
  { text: "*", kind: "i", close: "*" },
];

function isWordChar(ch: string | undefined): boolean {
  return !!ch && /[\p{L}\p{N}]/u.test(ch);
}

function isSpace(ch: string | undefined): boolean {
  return !ch || /\s/u.test(ch);
}

function markerAt(text: string, i: number): Marker | undefined {
  return MARKERS.find((m) => text.slice(i, i + m.text.length).toLowerCase() === m.text);
}

function canOpen(marker: Marker, prev: string | undefined, next: string | undefined): boolean {
  if (marker.text.startsWith("[")) return true;
  return !isSpace(next) && !isWordChar(prev);
}

function canClose(marker: string, prev: string | undefined, next: string | undefined): boolean {
  if (marker.startsWith("[")) return true;
  return !isSpace(prev) && !isWordChar(next);
}

function isEscape(text: string, i: number): boolean {
  return text[i] === "\\" && !!text[i + 1] && "*_~#\\".includes(text[i + 1]!);
}

/** Whether `close` follows `from` with wrappable text before a valid close. */
function closesLater(text: string, close: string, from: number): boolean {
  let i = from;
  let sawText = false;
  while (i < text.length) {
    if (isEscape(text, i)) {
      sawText = true;
      i += 2;
      continue;
    }
    const marker = markerAt(text, i);
    if (marker) {
      if (marker.text === close.toLowerCase() || marker.text === close) {
        if (!sawText) return false;
        if (canClose(close, text[i - 1], text[i + marker.text.length])) return true;
      }
      i += marker.text.length;
      continue;
    }
    if (!"* _~".includes(text[i]!)) sawText = true;
    i += 1;
  }
  return false;
}

/** Inline bold / italic / strike pairs in `text`, offset by `base`. */
export function inlinePieces(text: string, base = 0): LinePiece[] {
  const out: LinePiece[] = [];
  const open: Partial<Record<InlineKind | "x", { from: number; to: number; marker: Marker; filled: boolean }>> = {};
  let i = 0;
  while (i < text.length) {
    if (isEscape(text, i)) {
      out.push({ type: "hide", from: base + i, to: base + i + 1 });
      for (const slot of Object.values(open)) if (slot) slot.filled = true;
      i += 2;
      continue;
    }
    if (text.slice(i, i + 4).toLowerCase() === "[br]") {
      out.push({ type: "hide", from: base + i, to: base + i + 4 });
      i += 4;
      continue;
    }
    const closing = Object.values(open)
      .filter((slot) => {
        if (!slot) return false;
        const close = slot.marker.close;
        if (close === "_" && text.startsWith("__", i)) return false;
        if (close === "*" && text.startsWith("**", i) && !text.startsWith("***", i)) return false;
        return text.slice(i, i + close.length).toLowerCase() === close;
      })
      .sort((a, b) => (b?.to ?? 0) - (a?.to ?? 0))[0];
    const marker = closing
      ? MARKERS.find((m) => m.text === closing.marker.close)
      : markerAt(text, i);
    if (!marker) {
      for (const slot of Object.values(open)) if (slot) slot.filled = true;
      i += 1;
      continue;
    }
    const end = i + marker.text.length;
    const current = open[marker.kind];
    const closes =
      current &&
      (current.marker.close.toLowerCase() === marker.text ||
        (marker.close === "" && current.marker.close.toLowerCase() === marker.text));
    if (closes && current && current.filled && canClose(marker.text, text[i - 1], text[end])) {
      if (i > current.to) {
        out.push({ type: "hide", from: base + current.from, to: base + current.to });
        if (marker.kind !== "x") {
          out.push({ type: "mark", from: base + current.to, to: base + i, kind: marker.kind });
        }
        out.push({ type: "hide", from: base + i, to: base + end });
      }
      delete open[marker.kind];
      i = end;
      continue;
    }
    if (!current && marker.close !== "" && canOpen(marker, text[i - 1], text[end]) && closesLater(text, marker.close, end)) {
      open[marker.kind] = { from: i, to: end, marker, filled: false };
      i = end;
      continue;
    }
    for (const slot of Object.values(open)) if (slot) slot.filled = true;
    i = end;
  }
  return out.sort((a, b) => a.from - b.from || a.to - b.to);
}
