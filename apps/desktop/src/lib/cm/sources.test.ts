import { describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import type { AttributionSpan } from "../ipc";
import { setSources, sharesOf, sourceDetail, sourcesField, toRanges, type SourceRange } from "./sources";
import { countWords, wordStarts } from "./wordCount";

function span(start: number, end: number, source: AttributionSpan["source"], extra: Partial<AttributionSpan> = {}): AttributionSpan {
  return { start, end, source, checkedAgainstCompendium: false, ...extra };
}

function plain(ranges: SourceRange[]) {
  return ranges.map((r) => [r.from, r.to, r.span.source]);
}

describe("toRanges", () => {
  it("drops user spans and keeps the rest", () => {
    const text = "Hello brave world";
    const ranges = toRanges(text, [span(0, 6, "user"), span(6, 12, "tooling-llm"), span(12, 17, "imported")]);
    expect(plain(ranges)).toEqual([
      [6, 12, "tooling-llm"],
      [12, 17, "imported"],
    ]);
  });

  it("converts scalar offsets to UTF-16 past an astral character", () => {
    const text = "a\u{1F600}b cd";
    // scalars: a=0 😀=1 b=2 ' '=3 c=4 d=5
    const ranges = toRanges(text, [span(0, 4, "user"), span(4, 6, "paste")]);
    expect(plain(ranges)).toEqual([[5, 7, "paste"]]);
    expect(text.slice(5, 7)).toBe("cd");
  });
});

describe("sourcesField", () => {
  function start(doc: string, ranges: SourceRange[]) {
    const s = EditorState.create({ doc, extensions: [sourcesField] });
    return s.update({ effects: setSources.of(ranges) }).state;
  }

  it("cuts typed text out of a tinted span", () => {
    const s = start("abcdef", [{ from: 0, to: 6, span: span(0, 6, "tooling-llm") }]);
    const next = s.update({ changes: { from: 3, insert: "XY" }, userEvent: "input.type" }).state;
    expect(plain(next.field(sourcesField))).toEqual([
      [0, 3, "tooling-llm"],
      [5, 8, "tooling-llm"],
    ]);
  });

  it("tints pasted text as pasted", () => {
    const s = start("abc", []);
    const next = s.update({ changes: { from: 3, insert: " pasted" }, userEvent: "input.paste" }).state;
    expect(plain(next.field(sourcesField))).toEqual([[3, 10, "paste"]]);
  });

  it("shrinks a span when its text is deleted", () => {
    const s = start("abcdef", [{ from: 2, to: 6, span: span(2, 6, "imported") }]);
    const next = s.update({ changes: { from: 1, to: 4 }, userEvent: "delete.selection" }).state;
    expect(plain(next.field(sourcesField))).toEqual([[1, 3, "imported"]]);
  });

  it("replaces everything when Rust sends a new map", () => {
    const s = start("abcdef", [{ from: 0, to: 6, span: span(0, 6, "paste") }]);
    const next = s.update({ effects: setSources.of([]) }).state;
    expect(next.field(sourcesField)).toEqual([]);
  });
});

describe("sharesOf", () => {
  it("counts each word by the source of its first character", () => {
    const text = "### Scene\n\nOne two three four\n%comment here\n";
    const four = text.indexOf("four");
    const two = text.indexOf("two");
    const ranges: SourceRange[] = [
      { from: two, to: two + 6, span: span(0, 0, "tooling-llm") },
      { from: four, to: four + 4, span: span(0, 0, "paste") },
    ];
    expect(sharesOf(text, ranges)).toEqual([
      { source: "user", words: 2 },
      { source: "tooling-llm", words: 2 },
      { source: "paste", words: 1 },
    ]);
  });
});

describe("wordStarts", () => {
  it.each([
    "### Opening\n\nHello tiny world.\n",
    "### Scene\n\n@pov: Jane\n%synopsis: skip me\nHello world.\n",
    "Jane Smith[br]\n42 Main Street[br]\n",
    ">> Centred text <<\n",
    "[i]soft[/i] words and [b]bold[/b]\n",
    "one—two–three  four\n",
    "#! Title Page\n##! Prologue\n",
  ])("lists one start per counted word in %j", (body) => {
    const starts = wordStarts(body);
    expect(starts.length).toBe(countWords(body));
    for (const at of starts) {
      expect(body[at]).toMatch(/\S/u);
    }
  });

  it("points at the word, not at markup before it", () => {
    const body = "### Opening\n>> Centred <<\n";
    const starts = wordStarts(body);
    expect(starts.map((at) => body.slice(at, at + 3))).toEqual(["Ope", "Cen"]);
  });
});

describe("sourceDetail", () => {
  it("names the MCP connection and the reported client", () => {
    const detail = sourceDetail(
      span(0, 1, "tooling-llm", {
        job: "mcp",
        patchId: "pat_1",
        origin: { kind: "mcp", connectionId: "c1", connectionLabel: "Desk Claude", clientName: "claude-code" },
      }),
    );
    expect(detail).toBe("AI, accepted · From Desk Claude (MCP), reported as claude-code · patch pat_1");
  });

  it("says Check text was checked against the Compendium", () => {
    expect(sourceDetail(span(0, 1, "tooling-llm", { job: "check", checkedAgainstCompendium: true }))).toBe(
      "AI, accepted · Check · checked against the Compendium",
    );
  });
});

describe("sourceDetail for jobs", () => {
  it("names an applied rewrite and a story chat paste", () => {
    const base = { start: 0, end: 4, source: "tooling-llm" as const, checkedAgainstCompendium: false };
    expect(sourceDetail({ ...base, job: "rewrite" } as never)).toBe("AI, accepted · Rewrite");
    expect(sourceDetail({ ...base, job: "story-chat" } as never)).toBe("AI, accepted · Story chat");
  });
});
