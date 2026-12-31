/**
 * Word count for a `.nwd` body, matching `crates/nw-format/src/count.rs`
 * (FileFormatSpec 1.5 rules). Rust writes the saved count into
 * `nwProject.nwx`; the editor counts the open scene live with the same
 * rules, so book, act, and chapter totals do not jump on save.
 *
 * Headings count (without their `#` prefix). Comment (`%`) and meta (`@`)
 * lines are skipped. Alignment markers (`>`, `<`) and counting shortcodes
 * (`[b]`, `[i]`, `[footnote:…]`, …) are stripped. En and em dashes separate
 * words.
 */

const HEADING_PREFIXES = ["#### ", "###! ", "### ", "##! ", "## ", "#! ", "# "];

const SHORTCODES = new Set([
  "b",
  "/b",
  "i",
  "/i",
  "s",
  "/s",
  "u",
  "/u",
  "m",
  "/m",
  "sup",
  "/sup",
  "sub",
  "/sub",
  "br",
  "newpage",
  "new page",
  "vspace",
]);

const SHORTCODE_PREFIXES = ["footnote:", "field:", "vspace:", "newpage:", "new page:"];

function isCountShortcode(inner: string): boolean {
  const lower = inner.toLowerCase();
  return SHORTCODES.has(lower) || SHORTCODE_PREFIXES.some((p) => lower.startsWith(p));
}

/**
 * The line with counting shortcodes removed, and for each kept character
 * its offset in the original line.
 */
function stripShortcodes(line: string): { text: string; at: number[] } {
  let text = "";
  const at: number[] = [];
  let i = 0;
  while (i < line.length) {
    if (line[i] === "[" && (i === 0 || line[i - 1] !== "\\")) {
      const close = line.indexOf("]", i + 1);
      if (close >= 0 && isCountShortcode(line.slice(i + 1, close))) {
        i = close + 1;
        continue;
      }
    }
    text += line[i];
    at.push(i);
    i += 1;
  }
  return { text, at };
}

const SPACE = /\s/u;

/**
 * UTF-16 offset in `body` of the first character of each counted word.
 * `countWords(body)` is the length of this list.
 */
export function wordStarts(body: string): number[] {
  const out: number[] = [];
  let lineStart = 0;
  for (const raw of body.split("\n")) {
    const base = lineStart;
    lineStart += raw.length + 1;
    let start = 0;
    let end = raw.replace(/\s+$/u, "").length;
    if (end === 0) {
      continue;
    }
    const first = raw[0];
    if (first === "%" || first === "@") {
      continue;
    }
    if (first === ">") {
      while (start < end && raw[start] === ">") start += 1;
      while (start < end && raw[start] === " ") start += 1;
    }
    if (raw[end - 1] === "<") {
      while (end > start && raw[end - 1] === "<") end -= 1;
      while (end > start && raw[end - 1] === " ") end -= 1;
    }
    let line = raw.slice(start, end);
    let at: number[] | null = null;
    if (line.includes("[")) {
      const stripped = stripShortcodes(line);
      line = stripped.text;
      at = stripped.at;
    }
    let from = 0;
    if (line.startsWith("#")) {
      const prefix = HEADING_PREFIXES.find((p) => line.startsWith(p));
      if (prefix) {
        from = prefix.length;
      }
    }
    let inWord = false;
    for (let i = from; i < line.length; i += 1) {
      const ch = line[i] as string;
      const gap = SPACE.test(ch) || ch === "–" || ch === "—";
      if (!gap && !inWord) {
        out.push(base + start + (at ? (at[i] ?? i) : i));
      }
      inWord = !gap;
    }
  }
  return out;
}

export function countWords(body: string): number {
  return wordStarts(body).length;
}
