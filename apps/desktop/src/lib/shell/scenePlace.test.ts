import { describe, expect, it } from "vitest";
import { scenePlaceLabel, type OutlineRow } from "./scenePlace";

function row(
  handle: string,
  parent: string | null,
  order: number,
  heading: string | null,
  name: string,
  itemType = "FILE",
  className = "NOVEL",
): OutlineRow {
  return { handle, parent, order, itemType, class: className, heading, name };
}

const outline: OutlineRow[] = [
  row("novel", null, 0, null, "Novel", "ROOT"),
  row("title", "novel", 0, "H1", "The Harbor Road"),
  row("prologue", "novel", 1, null, "Prologue", "FOLDER"),
  row("pro-ch", "prologue", 0, "H2", "Prologue"),
  row("tobin", "pro-ch", 0, "H3", "Tobin"),
  row("act", "novel", 2, null, "Act 1", "FOLDER"),
  row("ch1", "act", 0, "H2", "Chapter 1"),
  row("mara1", "ch1", 0, "H3", "Mara"),
  row("ines", "ch1", 1, "H3", "Ines"),
  row("wren", "ch1", 2, "H3", "Wren"),
  row("ch2", "act", 1, "H2", "Chapter 2"),
  row("voss", "ch2", 0, "H3", "Voss"),
  row("mara2", "ch2", 1, "H3", "Mara"),
  row("tobin2", "ch2", 2, "H3", "Tobin"),
  row("trash", null, 1, null, "Trash", "ROOT", "TRASH"),
  row("gone", "trash", 0, "H3", "Cut"),
];

describe("scenePlaceLabel", () => {
  it("numbers scenes inside their chapter, not across the book", () => {
    expect(scenePlaceLabel(outline, "mara1")).toBe("scene 1 of Chapter 1");
    expect(scenePlaceLabel(outline, "wren")).toBe("scene 3 of Chapter 1");
    expect(scenePlaceLabel(outline, "voss")).toBe("scene 1 of Chapter 2");
    expect(scenePlaceLabel(outline, "tobin2")).toBe("scene 3 of Chapter 2");
  });

  it("keeps a prologue on its own heading", () => {
    expect(scenePlaceLabel(outline, "tobin")).toBe("scene 1 of Prologue");
  });

  it("does not number a chapter that holds scene files", () => {
    expect(scenePlaceLabel(outline, "ch1")).toBeNull();
    expect(scenePlaceLabel(outline, "title")).toBeNull();
  });

  it("treats a chapter file with no scenes as its one scene", () => {
    const only = [
      row("novel", null, 0, null, "Novel", "ROOT"),
      row("ch", "novel", 0, "H2", "Chapter 4"),
    ];
    expect(scenePlaceLabel(only, "ch")).toBe("scene 1 of Chapter 4");
  });

  it("numbers a scene that has no chapter", () => {
    const loose = [
      row("novel", null, 0, null, "Novel", "ROOT"),
      row("a", "novel", 0, "H3", "Opening"),
      row("b", "novel", 1, "H3", "Close"),
    ];
    expect(scenePlaceLabel(loose, "b")).toBe("scene 2");
  });

  it("ignores trash", () => {
    expect(scenePlaceLabel(outline, "gone")).toBeNull();
  });
});
