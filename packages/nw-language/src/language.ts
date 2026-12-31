import { HighlightStyle, StreamLanguage, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";
import type { StreamParser } from "@codemirror/language";
import { inlinePieces, type InlineKind, type LinePiece } from "./inline";

const REF_KEYS =
  /^(tag|pov|focus|char|plot|time|location|object|entity|custom|mention|story)\b/i;

/** Inline styling comes from the line itself (`inlinePieces`), so no state carries. */
type State = Record<string, never>;

const TOKEN: Record<InlineKind, string> = { b: "strong", i: "emphasis", s: "strikethrough" };

// The parser asks for every token of a line in turn; tokenize the line once.
let cachedLine: string | null = null;
let cachedPieces: LinePiece[] = [];
/** Sorted piece boundaries and operator starts, for the next stop after `pos`. */
let cachedStops: number[] = [];

const OPERATOR_RE = /<<|>>|<>|></g;

function piecesFor(line: string): LinePiece[] {
  if (line !== cachedLine) {
    cachedLine = line;
    cachedPieces = inlinePieces(line);
    const stops = new Set<number>();
    for (const p of cachedPieces) {
      stops.add(p.from);
      stops.add(p.to);
    }
    for (const m of line.matchAll(OPERATOR_RE)) stops.add(m.index);
    cachedStops = [...stops].sort((a, b) => a - b);
  }
  return cachedPieces;
}

/** The first stop after `pos`, or the line end. Binary search. */
function nextStop(pos: number, end: number): number {
  let lo = 0;
  let hi = cachedStops.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((cachedStops[mid] ?? end) <= pos) lo = mid + 1;
    else hi = mid;
  }
  return cachedStops[lo] ?? end;
}

const parser: StreamParser<State> = {
  name: "manuscript",
  startState: () => ({}),
  token(stream) {
    if (stream.sol()) {
      if (stream.match("%%~")) {
        stream.skipToEnd();
        return "meta";
      }
      if (stream.match(/^(#{1,4}!?[ \t]|#{1,4}!?$)/)) {
        stream.skipToEnd();
        return "header";
      }
      if (stream.match(/^%(synopsis|short)[:]/i) || stream.match(/^%(story|note)\./i)) {
        stream.skipToEnd();
        return "comment";
      }
      if (stream.match("%")) {
        stream.skipToEnd();
        return "comment";
      }
      if (stream.match(/^@/)) {
        if (stream.match(REF_KEYS)) {
          return "keyword";
        }
        stream.eatWhile(/[A-Za-z]/);
        return "keyword";
      }
    }

    const pos = stream.pos;
    const pieces = piecesFor(stream.string);
    const hide = pieces.find((p) => p.type === "hide" && p.from === pos);
    if (hide) {
      // A marker takes the style of the text it opens or closes.
      const mark =
        pieces.find((p) => p.type === "mark" && p.from === hide.to) ??
        pieces.find((p) => p.type === "mark" && p.to === hide.from);
      stream.pos = Math.max(hide.to, pos + 1);
      return mark && mark.type === "mark" ? TOKEN[mark.kind] : null;
    }
    if (stream.match(/^(<<|>>|<>|><)/)) {
      return "operator";
    }
    const kinds = new Set<InlineKind>();
    for (const p of pieces) {
      if (p.type === "mark" && p.from <= pos && pos < p.to) kinds.add(p.kind);
    }
    // Stop at the next piece edge or operator so each is styled on its own.
    stream.pos = Math.max(nextStop(pos, stream.string.length), pos + 1);
    const names = (["s", "b", "i"] as const).filter((k) => kinds.has(k)).map((k) => TOKEN[k]);
    return names.length > 0 ? names.join(" ") : null;
  },
};

export const manuscriptLanguage = StreamLanguage.define(parser);

const highlight = HighlightStyle.define([
  { tag: t.heading, class: "aa-heading", color: "var(--aa-ink)", fontWeight: "600" },
  { tag: t.comment, color: "var(--aa-ok)", fontStyle: "italic" },
  { tag: t.meta, color: "var(--aa-faint)" },
  { tag: t.keyword, color: "var(--aa-muted)" },
  { tag: t.strong, fontWeight: "700" },
  { tag: t.emphasis, fontStyle: "italic" },
  { tag: t.strikethrough, textDecoration: "line-through" },
  { tag: t.operator, color: "var(--aa-faint)" },
]);

/** CodeMirror 6 extension: dialect highlighting. Recovery headers are `%%~` only. */
export function manuscript() {
  return [manuscriptLanguage, syntaxHighlighting(highlight)];
}
