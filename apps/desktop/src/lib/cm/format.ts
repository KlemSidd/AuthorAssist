/**
 * Formatting commands for the manuscript editor. Each writes FileFormatSpec
 * 1.5 markup that the highlighter and the exporters already read
 * (`crates/universe/src/prose.rs`): `**bold**`, `_italic_`,
 * `#`–`####` headings, `%` comments, and `%Synopsis:`.
 *
 * Every command toggles: applied twice, the text is back where it started.
 * Changes carry the `input` user event, so attribution records them as the
 * writer's own edits (they are, the same as typing the markers).
 */

import { EditorSelection, type ChangeSpec, type EditorState, type SelectionRange, type TransactionSpec } from "@codemirror/state";

export type WrapMark = "**" | "_" | "~~";

const HEADING_RE = /^(#{1,4})(!?)[ \t]+/;

/** Heading level of a line: 1–4, or 0 for body text. */
export function headingLevel(line: string): number {
  const m = HEADING_RE.exec(line);
  return m ? (m[1]?.length ?? 0) : 0;
}

/** Heading level of the line holding the main cursor. */
export function headingAtCursor(state: EditorState): number {
  return headingLevel(state.doc.lineAt(state.selection.main.head).text);
}

function isMetaLine(text: string): boolean {
  const t = text.trimStart();
  return t.startsWith("@") || t.startsWith("%");
}

function headingPrefixLen(text: string): number {
  return HEADING_RE.exec(text)?.[0].length ?? 0;
}

function lineBody(state: EditorState, from: number, to: number): { from: number; to: number } | null {
  const line = state.doc.lineAt(from);
  if (isMetaLine(line.text) || line.text.trim() === "") {
    return null;
  }
  const start = Math.max(from, line.from + headingPrefixLen(line.text));
  const end = Math.min(to, line.to);
  if (from === to) {
    return { from: start, to: start };
  }
  return start < end ? { from: start, to: end } : null;
}

function wrappedBody(state: EditorState, mark: WrapMark, from: number, to: number): boolean {
  const inner = state.sliceDoc(from, to);
  const n = mark.length;
  return inner.length >= 2 * n && inner.startsWith(mark) && inner.endsWith(mark);
}

function wrapOne(
  state: EditorState,
  mark: WrapMark,
  from: number,
  to: number,
  empty: boolean,
  head: number,
): { changes: ChangeSpec[]; range: SelectionRange } {
  const n = mark.length;
  const before = state.sliceDoc(Math.max(0, from - n), from);
  const after = state.sliceDoc(to, to + n);
  if (before === mark && after === mark) {
    return {
      changes: [
        { from: from - n, to: from },
        { from: to, to: to + n },
      ],
      range: empty ? EditorSelection.range(head - n, head - n) : EditorSelection.range(from - n, to - n),
    };
  }
  const inner = state.sliceDoc(from, to);
  if (inner.length >= 2 * n && inner.startsWith(mark) && inner.endsWith(mark)) {
    return {
      changes: [
        { from, to: from + n },
        { from: to - n, to },
      ],
      range: EditorSelection.range(from, to - 2 * n),
    };
  }
  if (from === to) {
    return {
      changes: [{ from, insert: mark + mark }],
      range: EditorSelection.range(from + n, from + n),
    };
  }
  return {
    changes: [
      { from, insert: mark },
      { from: to, insert: mark },
    ],
    range: empty ? EditorSelection.range(head + n, head + n) : EditorSelection.range(from + n, to + n),
  };
}

/** Wrap or unwrap each selection in `mark`. An empty selection takes the word under it. */
export function toggleWrap(state: EditorState, mark: WrapMark): TransactionSpec {
  const spec = state.changeByRange((range) => {
    let { from, to } = range;
    if (from === to) {
      const word = state.wordAt(from);
      if (word) {
        ({ from, to } = word);
      }
    }
    const first = state.doc.lineAt(from);
    const last = state.doc.lineAt(to);
    if (first.number === last.number) {
      const body = lineBody(state, from, to);
      if (!body) {
        return { range };
      }
      return wrapOne(state, mark, body.from, body.to, range.empty, range.head);
    }
    const bodies: { from: number; to: number }[] = [];
    for (let n = first.number; n <= last.number; n += 1) {
      const line = state.doc.line(n);
      const body = lineBody(state, line.from, line.to);
      if (body && body.from < body.to) {
        bodies.push(body);
      }
    }
    const unwrap =
      bodies.length > 0 && bodies.every((body) => wrappedBody(state, mark, body.from, body.to));
    const changes: ChangeSpec[] = [];
    for (const body of bodies) {
      if (unwrap) {
        const n = mark.length;
        changes.push({ from: body.from, to: body.from + n }, { from: body.to - n, to: body.to });
      } else if (!wrappedBody(state, mark, body.from, body.to)) {
        changes.push(...wrapOne(state, mark, body.from, body.to, false, body.to).changes);
      }
    }
    const n = mark.length;
    const added = bodies.filter((body) => !wrappedBody(state, mark, body.from, body.to)).length;
    const delta = unwrap ? -bodies.length * 2 * n : added * 2 * n;
    return {
      changes,
      range: EditorSelection.range(range.from, Math.max(range.from, range.to + delta)),
    };
  });
  return { ...spec, userEvent: "input.format", scrollIntoView: true };
}

function selectedLines(state: EditorState): number[] {
  const out = new Set<number>();
  for (const range of state.selection.ranges) {
    const first = state.doc.lineAt(range.from).number;
    const last = state.doc.lineAt(range.to).number;
    for (let n = first; n <= last; n += 1) {
      out.add(n);
    }
  }
  return [...out].sort((a, b) => a - b);
}

/**
 * Set the heading level of the selected lines (0 = body text). Choosing the
 * level a line already has turns it back into body text. An unnumbered
 * marker (`##!`) is kept when the level changes.
 */
export function setHeading(state: EditorState, level: number): TransactionSpec {
  const lines = selectedLines(state).map((n) => state.doc.line(n));
  const all = lines.length > 0 && lines.every((line) => headingLevel(line.text) === level);
  const target = all ? 0 : level;
  const changes = lines.flatMap((line): ChangeSpec[] => {
    const m = HEADING_RE.exec(line.text);
    const prefix = target === 0 ? "" : `${"#".repeat(target)}${m?.[2] ?? ""} `;
    const oldLen = m ? m[0].length : 0;
    if (line.text.slice(0, oldLen) === prefix) {
      return [];
    }
    return [{ from: line.from, to: line.from + oldLen, insert: prefix }];
  });
  return { changes, userEvent: "input.format", scrollIntoView: true };
}

/** Add `prefix` to the selected lines, or remove it when every line has it. */
export function toggleLinePrefix(state: EditorState, prefix: string): TransactionSpec {
  const lines = selectedLines(state).map((n) => state.doc.line(n));
  const has = (text: string) => text.toLowerCase().startsWith(prefix.toLowerCase());
  const all = lines.length > 0 && lines.every((line) => has(line.text));
  const changes = lines.flatMap((line): ChangeSpec[] => {
    if (all) {
      return [{ from: line.from, to: line.from + prefix.length }];
    }
    return has(line.text) ? [] : [{ from: line.from, insert: prefix }];
  });
  return { changes, userEvent: "input.format", scrollIntoView: true };
}

export type FormatCommand =
  | { kind: "wrap"; mark: WrapMark }
  | { kind: "heading"; level: number }
  | { kind: "prefix"; prefix: string };

export function applyFormat(state: EditorState, cmd: FormatCommand): TransactionSpec {
  switch (cmd.kind) {
    case "wrap":
      return toggleWrap(state, cmd.mark);
    case "heading":
      return setHeading(state, cmd.level);
    case "prefix":
      return toggleLinePrefix(state, cmd.prefix);
  }
}

export const BOLD: FormatCommand = { kind: "wrap", mark: "**" };
export const ITALIC: FormatCommand = { kind: "wrap", mark: "_" };
export const COMMENT: FormatCommand = { kind: "prefix", prefix: "% " };
export const SYNOPSIS: FormatCommand = { kind: "prefix", prefix: "%Synopsis: " };

export function heading(level: number): FormatCommand {
  return { kind: "heading", level };
}

/** Editor chords for the format commands (CodeMirror key names). */
export const FORMAT_KEYS: readonly { key: string; cmd: FormatCommand }[] = [
  { key: "Mod-b", cmd: BOLD },
  { key: "Mod-i", cmd: ITALIC },
  { key: "Mod-/", cmd: COMMENT },
  { key: "Mod-Alt-0", cmd: heading(0) },
  { key: "Mod-Alt-1", cmd: heading(1) },
  { key: "Mod-Alt-2", cmd: heading(2) },
  { key: "Mod-Alt-3", cmd: heading(3) },
  { key: "Mod-Alt-4", cmd: heading(4) },
];
