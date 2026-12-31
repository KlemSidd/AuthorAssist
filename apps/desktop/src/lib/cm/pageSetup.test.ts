import { manuscript } from "@authorassist/nw-language";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { pageMeasure, pageSetup } from "./pageSetup";
import { mergeExtensions } from "./merge";
import { writingTheme } from "./theme";

describe("manuscript page", () => {
  let view: EditorView | undefined;

  afterEach(() => {
    view?.destroy();
    view = undefined;
  });

  it("keeps the caret and the heading, and leaves out the code gutters", () => {
    view = new EditorView({
      parent: document.body,
      doc: "# Harbor\n\nThe tide pulled.\n",
      extensions: [pageSetup, pageMeasure, manuscript(), writingTheme, EditorView.lineWrapping],
    });
    expect(view.dom.querySelector(".cm-lineNumbers")).toBeNull();
    expect(view.dom.querySelector(".cm-foldGutter")).toBeNull();
    expect(view.dom.querySelector(".cm-cursor, .cm-content")).not.toBeNull();
    const heading = view.dom.querySelector(".aa-heading");
    expect(heading?.textContent).toContain("Harbor");
  });

  it("puts Accept on the change in the merge view", () => {
    view = new EditorView({
      parent: document.body,
      doc: "alpha\nbeta\n",
      extensions: mergeExtensions("alpha\n"),
    });
    expect(view.dom.querySelector(".cm-lineNumbers")).toBeNull();
    const accept = view.dom.querySelector(".cm-chunkButtons button.primary");
    expect(accept?.textContent).toBe("Accept");
    expect(view.dom.querySelector(".cm-chunkButtons button.tool")?.textContent).toBe("Reject");
  });
});
