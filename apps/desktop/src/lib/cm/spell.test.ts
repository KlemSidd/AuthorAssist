import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { applySpellSuggestion, diagnosticsFromHits } from "./spell";

describe("spelling diagnostics", () => {
  let view: EditorView | undefined;

  afterEach(() => {
    view?.destroy();
    view = undefined;
  });

  it("drops a hit that does not sit inside the document", () => {
    const diags = diagnosticsFromHits(
      [
        { from: 0, to: 3, word: "teh", suggestions: ["the", "teh"] },
        { from: 10, to: 12, word: "no", suggestions: [] },
      ],
      8,
    );
    expect(diags).toHaveLength(1);
    expect(diags[0]?.message).toContain("teh");
    expect(diags[0]?.actions?.map((action) => action.name)).toEqual(["the", "Add to dictionary"]);
  });

  it("records an accepted suggestion as a user edit", () => {
    let user = false;
    view = new EditorView({
      doc: "teh cat",
      extensions: [
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            user = update.transactions.some((tr) => tr.isUserEvent("input"));
          }
        }),
      ],
    });
    applySpellSuggestion(view, 0, 3, "the");
    expect(view.state.doc.toString()).toBe("the cat");
    expect(user).toBe(true);
  });
});
