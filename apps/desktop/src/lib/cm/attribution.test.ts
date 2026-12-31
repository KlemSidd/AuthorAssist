import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import {
  chatCopyStash,
  classifyUserEvent,
  fromStoryChat,
  scalarLen,
  sliceSpans,
  pasteOver,
  slicesToInserts,
  utf16ToScalar,
  scalarOffsets,
} from "./attribution";

function src(rel: string) {
  return readFileSync(resolve(rel), "utf8");
}

describe("scalar offsets", () => {
  it("counts code points not UTF-16 units", () => {
    expect(scalarLen("a👍b")).toBe(3);
    expect(utf16ToScalar("a👍b", 0)).toBe(0);
    expect(utf16ToScalar("a👍b", 1)).toBe(1);
    expect(utf16ToScalar("a👍b", 3)).toBe(2);
    expect(utf16ToScalar("a👍b", 4)).toBe(3);
  });
});

describe("classifyUserEvent", () => {
  it("distinguishes paste, undo, and typing", () => {
    expect(classifyUserEvent((n) => n === "input.paste")).toBe("paste");
    expect(classifyUserEvent((n) => n === "input.drop")).toBe("paste");
    expect(classifyUserEvent((n) => n === "undo")).toBe("undo");
    expect(classifyUserEvent((n) => n === "input.type")).toBe("user");
  });
});

describe("inherit slices", () => {
  it("splits a copy into sourced inserts", () => {
    const slices = sliceSpans(
      [
        { start: 0, end: 5, source: "user" },
        { start: 5, end: 10, source: "tooling-llm" },
      ],
      3,
      8,
    );
    expect(slices).toEqual([
      { source: "user", len: 2 },
      { source: "tooling-llm", len: 3 },
    ]);
    expect(slicesToInserts(20, slices)[0]).toMatchObject({ from: 20, insertLen: 2, source: "user" });
  });

  it("records the replaced range when pasting over a selection", () => {
    const slices = [{ source: "user" as const, len: 15 }];
    expect(pasteOver(18, 33, slices)).toEqual([
      { from: 18, to: 33, insertLen: 0, source: "user", op: "delete" },
      { from: 18, to: 18, insertLen: 15, source: "user", op: "insert" },
    ]);
    expect(pasteOver(18, 33, [
      { source: "tooling-llm", len: 15 },
      { source: "user", len: 15 },
    ]).every((change) => change.to === change.from || change.to > change.from)).toBe(true);
  });
});

describe("book editor wiring", () => {
  it("filters paste when disablePaste is on and does not track Compendium hosts", () => {
    const host = src("src/lib/cm/EditorHost.svelte");
    expect(host).toContain("input.paste");
    expect(host).toContain("attributionBlockedPaste");
    expect(host).toContain("attributionApply");
    const compendium = src("src/lib/compendium/CompendiumSheet.svelte");
    expect(compendium).not.toContain("attributionApply");
  });
});

describe("story chat paste", () => {
  it("matches the copied answer or a long run of it", () => {
    chatCopyStash.current = {
      text: "The midpoint arrives too late.\nMove the reveal to chapter four.",
      sessionId: "story_1",
    };
    expect(fromStoryChat("The midpoint arrives too late. Move the reveal to chapter four.")).toEqual({
      sessionId: "story_1",
    });
    expect(fromStoryChat("Move the reveal")).toEqual({ sessionId: "story_1" });
    expect(fromStoryChat("the")).toBeNull();
    expect(fromStoryChat("Something the writer typed elsewhere.")).toBeNull();
    chatCopyStash.current = null;
    expect(fromStoryChat("Move the reveal")).toBeNull();
  });
});

describe("scalarOffsets", () => {
  it("matches utf16ToScalar for every kind of text and offset", () => {
    const cases: [string, number][] = [
      ["plain ascii text", 6],
      ["café naïve", 7],
      ["🌊 before", 4],
      ["after 🌊", 8],
      ["a 🌊 b 🌊 c", 9],
      ["anything", 0],
      ["short", 99],
      ["short", -3],
    ];
    for (const [text, offset] of cases) {
      expect(scalarOffsets(text)(offset), `${text} @ ${offset}`).toBe(utf16ToScalar(text, offset));
    }
  });
});

