/** Classify book-editor changes for the attribution log (issue #15). */

export type AttributionSource =
  | "boilerplate"
  | "user"
  | "paste"
  | "tooling-software"
  | "tooling-ai-ml"
  | "tooling-llm"
  | "compendium"
  | "imported";

export type AttributionOp =
  | "insert"
  | "delete"
  | "replace"
  | "undo"
  | "redo";

export type AttributionChange = {
  from: number;
  to: number;
  insertLen: number;
  source: AttributionSource;
  op?: AttributionOp;
  /**
   * `story-chat`: a paste of story chat text (design § Story chat).
   * `rewrite`: an applied Selection rewrite (design § Selection rewrite).
   */
  job?: "story-chat" | "rewrite";
  sessionId?: string;
};

export type Span = {
  start: number;
  end: number;
  source: AttributionSource;
};

export type Slice = { source: AttributionSource; len: number };

/**
 * Last text copied out of the story chat pane. Pasting it into a book editor
 * records `tooling-llm` with `job: "story-chat"` (docs/addressing-ai.md).
 */
export const chatCopyStash: {
  current: { text: string; sessionId: string } | null;
} = { current: null };

function squash(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

/** True when `inserted` is story chat text: the copied text, or a run of at least 12 characters of it. */
export function fromStoryChat(inserted: string): { sessionId: string } | null {
  const stash = chatCopyStash.current;
  if (!stash) {
    return null;
  }
  const want = squash(inserted);
  const have = squash(stash.text);
  if (!want || !have) {
    return null;
  }
  if (want === have || (want.length >= 12 && have.includes(want))) {
    return { sessionId: stash.sessionId };
  }
  return null;
}

/** Last book-editor copy/cut, shared across keep-mounted hosts. */
export const copyStash: {
  current: { path: string; text: string; slices: Slice[] } | null;
} = { current: null };

export function scalarLen(text: string): number {
  let n = 0;
  for (const _ of text) {
    n += 1;
  }
  return n;
}

/** Convert a UTF-16 offset (CodeMirror) to a Unicode scalar offset. */
export function utf16ToScalar(text: string, utf16: number): number {
  let n = 0;
  let i = 0;
  const cap = Math.min(utf16, text.length);
  while (i < cap) {
    const cp = text.codePointAt(i) ?? 0;
    n += 1;
    i += cp > 0xffff ? 2 : 1;
  }
  return n;
}

const SURROGATE = /[\uD800-\uDFFF]/;

/**
 * UTF-16 → scalar offsets for one text. Without surrogates the offsets are
 * equal, so the editor skips the walk from offset 0 on every keystroke.
 */
export function scalarOffsets(text: string): (utf16: number) => number {
  if (!SURROGATE.test(text)) {
    return (utf16) => Math.min(Math.max(utf16, 0), text.length);
  }
  return (utf16) => utf16ToScalar(text, utf16);
}

/** True when `text` holds a UTF-16 surrogate. Run on loads and on inserted text, never on a whole document per keystroke. */
export function hasSurrogate(text: string): boolean {
  return SURROGATE.test(text);
}

/**
 * UTF-16 → scalar offsets for a document the editor tracks with a surrogate
 * flag (#597). Without surrogates the offsets are equal and no text is read.
 * With them, `prefix(to)` supplies the first `to` UTF-16 units (a rope slice,
 * not a copy of the whole document) and the conversion walks that prefix.
 */
export function offsetConverter(
  surrogates: boolean,
  length: number,
  prefix: (to: number) => string,
): (utf16: number) => number {
  if (!surrogates) {
    return (utf16) => Math.min(Math.max(utf16, 0), length);
  }
  return (utf16) => {
    const to = Math.min(Math.max(utf16, 0), length);
    return utf16ToScalar(prefix(to), to);
  };
}

export function classifyUserEvent(isUserEvent: (name: string) => boolean): AttributionSource | "undo" | "redo" {
  if (isUserEvent("input.paste") || isUserEvent("input.drop")) {
    return "paste";
  }
  if (isUserEvent("undo")) {
    return "undo";
  }
  if (isUserEvent("redo")) {
    return "redo";
  }
  return "user";
}

export function sliceSpans(spans: Span[], from: number, to: number): Slice[] {
  const out: Slice[] = [];
  for (const span of spans) {
    const a = Math.max(span.start, from);
    const b = Math.min(span.end, to);
    if (a < b) {
      out.push({ source: span.source, len: b - a });
    }
  }
  return out;
}

export function slicesToInserts(from: number, slices: Slice[]): AttributionChange[] {
  let at = from;
  const out: AttributionChange[] = [];
  for (const slice of slices) {
    out.push({
      from: at,
      to: at,
      insertLen: slice.len,
      source: slice.source,
      op: "insert",
    });
    at += slice.len;
  }
  return out;
}

/**
 * Paste of copied book text. Positions are offsets in the text before the
 * paste. A selection is deleted first so the map stays the length of the text.
 */
export function pasteOver(from: number, to: number, slices: Slice[]): AttributionChange[] {
  const out: AttributionChange[] = [];
  if (to > from) {
    out.push({ from, to, insertLen: 0, source: "user", op: "delete" });
  }
  for (const slice of slices) {
    out.push({
      from,
      to: from,
      insertLen: slice.len,
      source: slice.source,
      op: "insert",
    });
  }
  return out;
}
