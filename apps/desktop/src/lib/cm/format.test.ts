import { describe, expect, it } from "vitest";
import { EditorSelection, EditorState } from "@codemirror/state";
import { headingAtCursor, setHeading, toggleLinePrefix, toggleWrap, type WrapMark } from "./format";

function at(doc: string, anchor: number, head = anchor): EditorState {
  return EditorState.create({ doc, selection: EditorSelection.single(anchor, head) });
}

function run(state: EditorState, spec: ReturnType<typeof toggleWrap>): EditorState {
  return state.update(spec).state;
}

function sel(state: EditorState): string {
  const { from, to } = state.selection.main;
  return state.sliceDoc(from, to);
}

describe("toggleWrap", () => {
  it.each<[WrapMark, string]>([
    ["**", "a **big** day"],
    ["_", "a _big_ day"],
    ["~~", "a ~~big~~ day"],
  ])("wraps the selection in %s and unwraps it again", (mark, wrapped) => {
    const start = at("a big day", 2, 5);
    const once = run(start, toggleWrap(start, mark));
    expect(once.doc.toString()).toBe(wrapped);
    expect(sel(once)).toBe("big");
    const twice = run(once, toggleWrap(once, mark));
    expect(twice.doc.toString()).toBe("a big day");
    expect(sel(twice)).toBe("big");
  });

  it("unwraps a selection that includes the markers", () => {
    const s = at("a **big** day", 2, 9);
    const out = run(s, toggleWrap(s, "**"));
    expect(out.doc.toString()).toBe("a big day");
    expect(sel(out)).toBe("big");
  });

  it("takes the word under an empty cursor", () => {
    const s = at("a big day", 3);
    const out = run(s, toggleWrap(s, "_"));
    expect(out.doc.toString()).toBe("a _big_ day");
    expect(out.selection.main.head).toBe(4);
  });

  it("inserts a pair between words and puts the cursor inside", () => {
    const s = at("a  day", 2);
    const out = run(s, toggleWrap(s, "**"));
    expect(out.doc.toString()).toBe("a **** day");
    expect(out.selection.main.head).toBe(4);
  });

  it("marks the change as a format input", () => {
    const s = at("a big day", 2, 5);
    const tr = s.update(toggleWrap(s, "**"));
    expect(tr.isUserEvent("input")).toBe(true);
  });

  it.each<WrapMark>(["**", "_", "~~"])("wraps each paragraph in %s and leaves blank lines", (mark) => {
    const doc = "First paragraph.\n\nSecond paragraph.";
    const s = at(doc, 0, doc.length);
    const once = run(s, toggleWrap(s, mark));
    expect(once.doc.toString()).toBe(`${mark}First paragraph.${mark}\n\n${mark}Second paragraph.${mark}`);
    const selected = at(once.doc.toString(), 0, once.doc.length);
    const twice = run(selected, toggleWrap(selected, mark));
    expect(twice.doc.toString()).toBe(doc);
  });

  it.each<WrapMark>(["**", "_", "~~"])("keeps a heading mark when wrapping in %s", (mark) => {
    const doc = "### The Harbor";
    const s = at(doc, 0, doc.length);
    const once = run(s, toggleWrap(s, mark));
    expect(once.doc.toString()).toBe(`### ${mark}The Harbor${mark}`);
    expect(once.doc.toString().startsWith("### ")).toBe(true);
    const selected = at(once.doc.toString(), 0, once.doc.length);
    const twice = run(selected, toggleWrap(selected, mark));
    expect(twice.doc.toString()).toBe(doc);
  });

  it.each<WrapMark>(["**", "_", "~~"])("leaves tags and comments alone when wrapping in %s", (mark) => {
    const doc = "@pov: Jane\n%Synopsis: The first night\n% a note\nBody text.";
    const s = at(doc, 0, doc.length);
    const once = run(s, toggleWrap(s, mark));
    expect(once.doc.toString()).toBe(`@pov: Jane\n%Synopsis: The first night\n% a note\n${mark}Body text.${mark}`);
  });
});

describe("setHeading", () => {
  it("replaces the level instead of stacking prefixes", () => {
    const s = at("# Title\n", 3);
    const out = run(s, setHeading(s, 2));
    expect(out.doc.toString()).toBe("## Title\n");
    expect(headingAtCursor(out)).toBe(2);
  });

  it("turns a heading back into body text when chosen again", () => {
    const s = at("### Scene\n", 5);
    expect(run(s, setHeading(s, 3)).doc.toString()).toBe("Scene\n");
  });

  it("keeps the unnumbered marker", () => {
    const s = at("##! Prologue\n", 5);
    expect(run(s, setHeading(s, 3)).doc.toString()).toBe("###! Prologue\n");
  });

  it("sets body text to a heading and to body again with level 0", () => {
    const s = at("Plain\n", 1);
    const h = run(s, setHeading(s, 4));
    expect(h.doc.toString()).toBe("#### Plain\n");
    expect(run(h, setHeading(h, 0)).doc.toString()).toBe("Plain\n");
  });
});

describe("toggleLinePrefix", () => {
  it("comments every selected line and uncomments them", () => {
    const s = at("one\ntwo\nthree", 0, 7);
    const once = run(s, toggleLinePrefix(s, "% "));
    expect(once.doc.toString()).toBe("% one\n% two\nthree");
    const twice = run(once, toggleLinePrefix(once, "% "));
    expect(twice.doc.toString()).toBe("one\ntwo\nthree");
  });

  it("adds a synopsis line prefix", () => {
    const s = at("The first night", 0);
    expect(run(s, toggleLinePrefix(s, "%Synopsis: ")).doc.toString()).toBe("%Synopsis: The first night");
  });
});
