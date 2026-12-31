import { CompletionContext } from "@codemirror/autocomplete";
import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { completeManuscript } from "./complete";

function optionsAt(doc: string, tags: string[]) {
  const state = EditorState.create({ doc });
  const context = new CompletionContext(state, doc.length, true);
  return completeManuscript(tags)(context);
}

describe("@ autocomplete from the book index", () => {
  it("offers keywords after @", () => {
    const r = optionsAt("@po", []);
    expect(r).not.toBeNull();
    const labels = r!.options.map((o) => o.label);
    expect(labels).toContain("@pov");
  });

  it("offers tags from the book index", () => {
    const r = optionsAt("@", ["Jane"]);
    const labels = r!.options.map((o) => o.label);
    expect(labels).toContain("@tag: Jane");
  });
});
