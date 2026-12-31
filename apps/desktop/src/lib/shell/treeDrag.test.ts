import { describe, expect, it } from "vitest";
import { canDrag, dropEdge, dropPlan, inSubtree, type TreeItem } from "./treeDrag";

function item(
  handle: string,
  parent: string | null,
  order: number,
  itemType = "FILE",
  className = "NOVEL",
): TreeItem {
  return { handle, parent, order, itemType, class: className };
}

const novel = item("novel", null, 0, "ROOT", "NOVEL");
const title = item("title", "novel", 0);
const ch1 = item("ch1", "novel", 1);
const sc1 = item("sc1", "ch1", 0);
const sc2 = item("sc2", "ch1", 1);
const ch2 = item("ch2", "novel", 2);
const trash = item("trash", null, 1, "ROOT", "TRASH");
const tree = [novel, title, ch1, sc1, sc2, ch2, trash];

describe("canDrag", () => {
  it("allows FILE and FOLDER, not Trash root", () => {
    expect(canDrag(ch1)).toBe(true);
    expect(canDrag(item("acts", "novel", 0, "FOLDER", "NOVEL"))).toBe(true);
    expect(canDrag(novel)).toBe(false);
    expect(canDrag(trash)).toBe(false);
  });
});

describe("dropEdge", () => {
  it("splits the row into before / inside / after", () => {
    expect(dropEdge(0.1)).toBe("before");
    expect(dropEdge(0.5)).toBe("inside");
    expect(dropEdge(0.9)).toBe("after");
  });
});

describe("dropPlan", () => {
  it("reorders siblings", () => {
    expect(dropPlan(tree, "ch2", "ch1", "before")).toEqual({ parent: "novel", order: 1 });
    expect(dropPlan(tree, "title", "ch2", "after")).toEqual({ parent: "novel", order: 2 });
  });

  it("nests a scene under a chapter", () => {
    expect(dropPlan(tree, "title", "ch1", "inside")).toEqual({ parent: "ch1", order: 2 });
  });

  it("appends when dropping inside a parent", () => {
    expect(dropPlan(tree, "sc2", "novel", "inside")).toEqual({ parent: "novel", order: 3 });
  });

  it("rejects cycles and self", () => {
    expect(dropPlan(tree, "ch1", "ch1", "inside")).toBeNull();
    expect(dropPlan(tree, "ch1", "sc1", "inside")).toBeNull();
    expect(dropPlan(tree, "ch1", "sc1", "before")).toBeNull();
    expect(inSubtree(tree, "sc1", "ch1")).toBe(true);
  });

  it("does not parent a FILE under None (before/after a ROOT)", () => {
    expect(dropPlan(tree, "ch1", "novel", "before")).toBeNull();
    expect(dropPlan(tree, "ch1", "trash", "after")).toBeNull();
  });

  it("allows drop into Trash", () => {
    expect(dropPlan(tree, "ch2", "trash", "inside")).toEqual({ parent: "trash", order: 0 });
  });

  it("skips a no-op sibling drop", () => {
    expect(dropPlan(tree, "ch1", "title", "after")).toBeNull();
    expect(dropPlan(tree, "ch1", "ch2", "before")).toBeNull();
  });
});
