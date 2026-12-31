import { describe, expect, it } from "vitest";
import type { AttributionReport, ItemDto } from "../ipc";
import { bookAgg, rollupReport, totalWords, unchangedPct, wordRows } from "./report";

function item(handle: string, parent: string | null, itemType: string, wordCount: number | null = null, cls = "NOVEL"): ItemDto {
  return { handle, parent, order: 0, itemType, class: cls, name: handle, wordCount, heading: null };
}

const items: ItemDto[] = [
  item("novel", null, "ROOT"),
  item("act", "novel", "FOLDER"),
  item("ch1", "act", "FILE", 2),
  item("s1", "ch1", "FILE", 10),
  item("s2", "ch1", "FILE", 5),
  item("notes", null, "ROOT", null, "CHARACTER"),
  item("n1", "notes", "FILE", 50, "CHARACTER"),
];

const report: AttributionReport = {
  bookId: "the-wake",
  files: [
    {
      path: "books/the-wake/content/ch1.nwd",
      handle: "ch1",
      words: [{ source: "boilerplate", words: 2 }],
      scalars: [{ source: "boilerplate", scalars: 12 }],
      entered: [{ source: "boilerplate", scalars: 12 }],
      stale: false,
    },
    {
      path: "books/the-wake/content/s1.nwd",
      handle: "s1",
      words: [
        { source: "user", words: 6 },
        { source: "tooling-llm", words: 4 },
      ],
      scalars: [
        { source: "user", scalars: 30 },
        { source: "tooling-llm", scalars: 20 },
      ],
      entered: [
        { source: "user", scalars: 30 },
        { source: "tooling-llm", scalars: 80 },
      ],
      stale: false,
    },
  ],
};

describe("rollupReport", () => {
  it("adds scenes into chapters and acts, counting untracked scenes as imported", () => {
    const rolled = rollupReport(items, report);
    const ch1 = rolled.get("ch1")!;
    expect(wordRows(ch1)).toEqual([
      { source: "user", words: 6 },
      { source: "tooling-llm", words: 4 },
      { source: "imported", words: 5 },
      { source: "boilerplate", words: 2 },
    ]);
    expect(ch1.untrackedWords).toBe(5);
    expect(totalWords(rolled.get("act")!)).toBe(17);
  });

  it("gives the book only the manuscript", () => {
    const rolled = rollupReport(items, report);
    expect(totalWords(bookAgg(items, rolled))).toBe(17);
  });

  it("reports how much of each source is unchanged", () => {
    const rolled = rollupReport(items, report);
    const s1 = rolled.get("s1")!;
    expect(unchangedPct(s1, "tooling-llm")).toBe(25);
    expect(unchangedPct(s1, "user")).toBe(100);
    expect(unchangedPct(s1, "paste")).toBeNull();
  });

  it("works with no report yet", () => {
    const rolled = rollupReport(items, null);
    expect(wordRows(rolled.get("novel")!)).toEqual([{ source: "imported", words: 17 }]);
  });
});
