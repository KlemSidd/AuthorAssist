import { describe, expect, it } from "vitest";
import { diagnosticsFor } from "./lint";

describe("tag uniqueness lint", () => {
  it("flags duplicate @tag in the current document", () => {
    const text = "### Scene\n\n@tag: Jane\n@tag: Jane\n";
    const diags = diagnosticsFor(text, [], "aaaaaaaaaaaaa");
    const dups = diags.filter((d) => d.message.includes("not unique"));
    expect(dups.length).toBe(2);
  });

  it("flags a tag already defined in another file", () => {
    const text = "### Scene\n\n@tag: Jane\n";
    const diags = diagnosticsFor(
      text,
      [{ name: "Jane", handle: "bbbbbbbbbbbbb" }],
      "aaaaaaaaaaaaa",
    );
    expect(diags.some((d) => d.message.includes("not unique"))).toBe(true);
  });

  it("flags unknown references", () => {
    const text = "### Scene\n\n@tag: Jane\n@char: Ghost, Jane\n";
    const diags = diagnosticsFor(text, [], "aaaaaaaaaaaaa");
    expect(diags.some((d) => d.message === 'Unknown tag "Ghost"')).toBe(true);
    expect(diags.some((d) => d.message === 'Unknown tag "Jane"')).toBe(false);
  });

  it("treats a same-file definition as known even if it follows the ref", () => {
    const text = "### Scene\n\n@pov: Jane\n@tag: Jane\n";
    const diags = diagnosticsFor(text, [], "aaaaaaaaaaaaa");
    expect(diags.some((d) => d.message.includes("Unknown"))).toBe(false);
  });

  it("does not flag a tag defined only in this file as a duplicate", () => {
    const text = "### Scene\n\n@tag: Jane | Jane Smith\n@pov: Jane\n";
    const diags = diagnosticsFor(text, [], "aaaaaaaaaaaaa");
    expect(diags).toEqual([]);
  });
});
