import { describe, expect, it } from "vitest";
import type { ItemDto } from "../ipc.gen";
import { contextTree, flattenTree, keyDiff, levelOf } from "./view";

function item(handle: string, parent: string | null, order: number, extra: Partial<ItemDto> = {}): ItemDto {
  return { handle, parent, order, itemType: "FILE", class: "NOVEL", name: handle, ...extra };
}

describe("story chat view", () => {
  it("flattens the outline in story order", () => {
    const rows = flattenTree([
      item("s2", "c1", 1, { heading: "H3" }),
      item("c1", "root", 0, { itemType: "FOLDER" }),
      item("s1", "c1", 0, { heading: "H3" }),
    ]);
    expect(rows.map((r) => `${r.depth}:${r.item.handle}`)).toEqual(["0:c1", "1:s1", "1:s2"]);
  });

  it("maps headings to level slots and skips notes", () => {
    expect(levelOf(item("a", null, 0, { itemType: "FOLDER" }))).toBe("group");
    expect(levelOf(item("b", null, 0, { heading: "H2" }))).toBe("unit");
    expect(levelOf(item("c", null, 0, { layout: "NOTE" }))).toBeNull();
    expect(levelOf(item("d", null, 0, { class: "PLOT" }))).toBeNull();
  });

  it("builds the picker tree from attachable items only", () => {
    const tree = contextTree([
      item("root", null, 0, { class: "NOVEL", itemType: "ROOT" }),
      item("part", "root", 0, { itemType: "FOLDER" }),
      item("c1", "part", 0, { heading: "H2" }),
      item("note", "c1", 0, { layout: "NOTE" }),
      item("s1", "c1", 1, { heading: "H3" }),
      item("c2", "root", 1, { heading: "H2" }),
    ]);
    const show = (nodes: ReturnType<typeof contextTree>): string[] =>
      nodes.map((n) => (n.children.length ? `${n.item.handle}(${show(n.children).join(",")})` : n.item.handle));
    expect(show(tree)).toEqual(["part(c1(s1))", "c2"]);
  });

  it("diffs key lists", () => {
    expect(keyDiff(["a", "b"], ["b", "c"])).toEqual({ added: ["c"], removed: ["a"] });
    expect(keyDiff([], [])).toEqual({ added: [], removed: [] });
  });
});
