import { describe, expect, it } from "vitest";
import type { ItemDto } from "../ipc";
import { countWords } from "../cm/wordCount";
import { actOf, chapterOf, wordTotals } from "./wordTotals";

function item(
  handle: string,
  parent: string | null,
  itemType: string,
  heading: string | null,
  wordCount: number | null,
  cls = "NOVEL",
): ItemDto {
  return { handle, parent, order: 0, itemType, class: cls, name: handle, heading, wordCount };
}

const book: ItemDto[] = [
  item("novel", null, "ROOT", null, null),
  item("title", "novel", "FILE", "H1", 4),
  item("act1", "novel", "FOLDER", null, null),
  item("ch1", "act1", "FILE", "H2", 2),
  item("s1", "ch1", "FILE", "H3", 100),
  item("s2", "ch1", "FILE", "H3", 50),
  item("ch2", "act1", "FILE", "H2", 2),
  item("s3", "ch2", "FILE", "H3", 30),
  item("notes", null, "ROOT", null, null, "CHARACTER"),
  item("n1", "notes", "FILE", "H1", 999, "CHARACTER"),
  item("trash", null, "ROOT", null, null, "TRASH"),
  item("t1", "trash", "FILE", "H3", 500, "TRASH"),
];

describe("wordTotals", () => {
  it("rolls scenes into chapters, acts, and the book", () => {
    const t = wordTotals(book);
    expect(t.byHandle.get("s1")).toBe(100);
    expect(t.byHandle.get("ch1")).toBe(152);
    expect(t.byHandle.get("ch2")).toBe(32);
    expect(t.byHandle.get("act1")).toBe(184);
    expect(t.book).toBe(188);
  });

  it("leaves notes and trash out of the book total", () => {
    const t = wordTotals(book);
    expect(t.byHandle.get("notes")).toBe(999);
    expect(t.byHandle.get("trash")).toBe(500);
    expect(t.book).toBe(188);
  });

  it("uses the open scene's live count", () => {
    const t = wordTotals(book, { handle: "s2", words: 75 });
    expect(t.byHandle.get("ch1")).toBe(177);
    expect(t.book).toBe(213);
  });

  it("finds the chapter and act of a scene", () => {
    expect(chapterOf(book, "s3")?.handle).toBe("ch2");
    expect(chapterOf(book, "ch1")?.handle).toBe("ch1");
    expect(chapterOf(book, "title")).toBeNull();
    expect(actOf(book, "s1")?.handle).toBe("act1");
    expect(actOf(book, "title")).toBeNull();
  });
});

describe("countWords", () => {
  it("matches the Rust counting rules", () => {
    expect(countWords("### Opening\n\nHello tiny world.\n")).toBe(4);
    expect(countWords("### Scene\n\n@pov: Jane\n%synopsis: skip me\nHello world.\n")).toBe(3);
    expect(countWords("Jane Smith[br]\n42 Main Street[br]\n")).toBe(5);
    expect(countWords("one—two–three")).toBe(3);
    expect(countWords(">> Centred <<\n")).toBe(1);
    expect(countWords("[i]soft[/i] words\n")).toBe(2);
    expect(countWords("#! Title Page\n##! Prologue\n")).toBe(3);
  });
});
