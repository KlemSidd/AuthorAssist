import { describe, expect, it } from "vitest";
import { tokens, wordDiff } from "./diff";

describe("rewrite word diff", () => {
  it("keeps the whitespace so the parts rebuild both texts", () => {
    const before = "I walk to the harbor.\n\nThe tide is low.";
    const after = "I walked to the harbor.\n\nThe tide was low.";
    const parts = wordDiff(before, after);
    expect(parts.filter((p) => p.kind !== "ins").map((p) => p.text).join("")).toBe(before);
    expect(parts.filter((p) => p.kind !== "del").map((p) => p.text).join("")).toBe(after);
    expect(tokens(before).join("")).toBe(before);
  });

  it("marks only the changed words", () => {
    const parts = wordDiff("I walk to the harbor.", "I walked to the harbor.");
    expect(parts).toEqual([
      { kind: "same", text: "I " },
      { kind: "del", text: "walk " },
      { kind: "ins", text: "walked " },
      { kind: "same", text: "to the harbor." },
    ]);
  });

  it("handles empty sides", () => {
    expect(wordDiff("", "New words")).toEqual([{ kind: "ins", text: "New words" }]);
    expect(wordDiff("Old words", "")).toEqual([{ kind: "del", text: "Old words" }]);
  });

  it("shows a lost trailing line break", () => {
    const parts = wordDiff("Mara cut the rope.\n", "Mara cut the rope.");
    expect(parts.some((p) => p.kind !== "same")).toBe(true);
  });
});
