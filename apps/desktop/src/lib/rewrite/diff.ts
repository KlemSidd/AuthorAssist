/** Word-level diff for the Selection rewrite preview (design § Selection rewrite). */

export type DiffPart = { kind: "same" | "del" | "ins"; text: string };

/** Words and the whitespace after them, so joining the parts gives the text back. */
export function tokens(text: string): string[] {
  return text.match(/\S+\s*|\s+/g) ?? [];
}

function push(out: DiffPart[], kind: DiffPart["kind"], text: string) {
  const last = out.at(-1);
  if (last && last.kind === kind) {
    last.text += text;
  } else {
    out.push({ kind, text });
  }
}

/**
 * The parts that turn `before` into `after`. A longest-common-subsequence
 * over words; a selection is at most 2,000 words, so the table stays small.
 * Words compare with their trailing whitespace, so a lost line break shows.
 */
export function wordDiff(before: string, after: string): DiffPart[] {
  const a = tokens(before);
  const b = tokens(after);
  const n = a.length;
  const m = b.length;
  const ka = a;
  const kb = b;
  // lcs[i][j] for the suffixes a[i..] and b[j..], flattened.
  const width = m + 1;
  const lcs = new Uint16Array((n + 1) * width);
  const at = (i: number, j: number) => lcs[i * width + j] ?? 0;
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      lcs[i * width + j] = ka[i] === kb[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
    }
  }
  const out: DiffPart[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (ka[i] === kb[j]) {
      push(out, "same", b[j] ?? "");
      i += 1;
      j += 1;
    } else if (at(i + 1, j) >= at(i, j + 1)) {
      push(out, "del", a[i] ?? "");
      i += 1;
    } else {
      push(out, "ins", b[j] ?? "");
      j += 1;
    }
  }
  for (; i < n; i += 1) push(out, "del", a[i] ?? "");
  for (; j < m; j += 1) push(out, "ins", b[j] ?? "");
  return out;
}
