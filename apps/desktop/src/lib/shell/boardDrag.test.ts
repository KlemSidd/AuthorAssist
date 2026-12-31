import { describe, expect, it } from "vitest";
import {
  boardDropPlan,
  boardDropWhere,
  type BoardDragItem,
  type BoardDropTarget,
} from "./boardDrag";

function item(
  handle: string,
  parent: string | null,
  order: number,
  itemType = "FILE",
  className = "NOVEL",
  layout: string | null = "DOCUMENT",
): BoardDragItem {
  return { handle, parent, order, itemType, class: className, layout };
}

const novel = item("novel", null, 0, "ROOT", "NOVEL", null);
const title = item("title", "novel", 0);
const ch1 = item("ch1", "novel", 1);
const sc1 = item("sc1", "ch1", 0);
const sc2 = item("sc2", "ch1", 1);
const act1 = item("act1", "novel", 2, "FOLDER", "NOVEL", null);
const ch2 = item("ch2", "act1", 0);
const sc3 = item("sc3", "ch2", 0);
const act2 = item("act2", "novel", 3, "FOLDER", "NOVEL", null);
const ch4 = item("ch4", "act2", 0);
const actEmpty = item("actE", "novel", 4, "FOLDER", "NOVEL", null);
const trash = item("trash", null, 1, "ROOT", "TRASH", null);
const archive = item("archive", null, 2, "ROOT", "ARCHIVE", null);
const note = item("note", "novel", 5, "FILE", "NOVEL", "NOTE");
const items = [
  novel,
  title,
  ch1,
  sc1,
  sc2,
  act1,
  ch2,
  sc3,
  act2,
  ch4,
  actEmpty,
  trash,
  archive,
  note,
];

function plan(
  dragged: string,
  role: "act" | "chapter" | "scene" | "title",
  target: BoardDropTarget,
  where: "before" | "after" | "append",
) {
  return boardDropPlan(items, "novel", "title", dragged, role, target, where);
}

describe("boardDropPlan", () => {
  it("moves a scene onto another chapter and before that chapter's scene", () => {
    expect(plan("sc1", "scene", { role: "chapter", handle: "ch2" }, "append")).toEqual({
      parent: "ch2",
      order: 1,
    });
    expect(plan("sc1", "scene", { role: "scene", handle: "sc3" }, "before")).toEqual({
      parent: "ch2",
      order: 0,
    });
  });

  it("moves a chapter across acts and into an empty act", () => {
    expect(plan("ch2", "chapter", { role: "chapter", handle: "ch4" }, "before")).toEqual({
      parent: "act2",
      order: 0,
    });
    expect(plan("ch1", "chapter", { role: "act", handle: "actE" }, "append")).toEqual({
      parent: "actE",
      order: 0,
    });
  });

  it("reorders an act and lands a chapter on the novel root between acts", () => {
    expect(plan("act2", "act", { role: "act", handle: "act1" }, "before")).toEqual({
      parent: "novel",
      order: 2,
    });
    expect(plan("ch2", "chapter", { role: "act", handle: "act2" }, "before")).toEqual({
      parent: "novel",
      order: 3,
    });
    expect(
      plan("act2", "act", { role: "band", bandChapters: ["ch1"] }, "before"),
    ).toEqual({
      parent: "novel",
      order: 1,
    });
  });

  it("reorders the title among sections and refuses nesting a chapter in it", () => {
    expect(plan("ch1", "chapter", { role: "title", handle: "title" }, "before")).toEqual({
      parent: "novel",
      order: 0,
    });
    expect(plan("act1", "act", { role: "title", handle: "title" }, "after")).toEqual({
      parent: "novel",
      order: 1,
    });
    expect(plan("title", "title", { role: "act", handle: "act2" }, "before")).toEqual({
      parent: "novel",
      order: 2,
    });
    expect(plan("ch1", "chapter", { role: "title", handle: "title" }, "append")).toBeNull();
    expect(plan("title", "title", { role: "act", handle: "act1" }, "append")).toBeNull();
    expect(plan("sc1", "scene", { role: "title", handle: "title" }, "append")).toBeNull();
  });

  it("refuses trash, archive, a note, and a cycle", () => {
    expect(plan("sc1", "scene", { role: "chapter", handle: "trash" }, "append")).toBeNull();
    expect(plan("ch1", "chapter", { role: "act", handle: "archive" }, "append")).toBeNull();
    expect(plan("sc1", "scene", { role: "chapter", handle: "note" }, "append")).toBeNull();
    expect(plan("act1", "act", { role: "chapter", handle: "ch2" }, "before")).toBeNull();
    expect(plan("sc1", "scene", { role: "scene", handle: "sc2" }, "before")).toBeNull();
    const nested = item("inner", "ch2", 1);
    expect(
      boardDropPlan(
        [...items, nested],
        "novel",
        "title",
        "ch2",
        "chapter",
        { role: "chapter", handle: "inner" },
        "before",
      ),
    ).toBeNull();
  });
});

describe("boardDropWhere", () => {
  it("appends a scene dropped on a chapter and splits act edges", () => {
    expect(boardDropWhere("scene", "chapter", 0.1)).toBe("append");
    expect(boardDropWhere("scene", "scene", 0.2)).toBe("before");
    expect(boardDropWhere("scene", "scene", 0.8)).toBe("after");
    expect(boardDropWhere("chapter", "act", 0.5)).toBe("append");
    expect(boardDropWhere("chapter", "act", 0.1)).toBe("before");
    expect(boardDropWhere("act", "act", 0.8)).toBe("after");
    expect(boardDropWhere("scene", "title", 0.5)).toBeNull();
    expect(boardDropWhere("chapter", "title", 0.1)).toBe("before");
    expect(boardDropWhere("chapter", "title", 0.5)).toBeNull();
    expect(boardDropWhere("chapter", "title", 0.9)).toBe("after");
    expect(boardDropWhere("title", "act", 0.2)).toBe("before");
    expect(boardDropWhere("title", "act", 0.8)).toBe("after");
  });
});
