import { describe, expect, it } from "vitest";
import { inlinePieces } from "./inline";

/** `text` with each mark wrapped in <b>, <i>, or <s> and hidden markers dropped. */
function shown(text: string): string {
  const pieces = inlinePieces(text);
  let out = "";
  for (let i = 0; i < text.length; i++) {
    for (const p of pieces) if (p.type === "mark" && p.from === i) out += `<${p.kind}>`;
    if (!pieces.some((p) => p.type === "hide" && p.from <= i && i < p.to)) out += text[i];
    const closing = pieces.filter((p) => p.type === "mark" && p.to === i + 1);
    for (const p of closing.reverse()) if (p.type === "mark") out += `</${p.kind}>`;
  }
  return out;
}

describe("inlinePieces follows prose.rs", () => {
  it("leaves a mid-word underscore literal", () => {
    expect(inlinePieces("snake_case word")).toEqual([]);
  });

  it("leaves a lone asterisk literal", () => {
    expect(inlinePieces("a * b")).toEqual([]);
    expect(inlinePieces("5 * 3 = 15")).toEqual([]);
  });

  it("reads shortcodes", () => {
    expect(shown("[i]shout[/i] now")).toBe("<i>shout</i> now");
  });

  it("reads underscore italic and double-star bold", () => {
    expect(shown("The tide _turned_ **hard**.")).toBe("The tide <i>turned</i> <b>hard</b>.");
  });

  it("keeps an escaped marker literal", () => {
    expect(inlinePieces("\\*not italic*").some((p) => p.type === "mark" && p.kind === "i")).toBe(false);
  });

  it("does not open a marker with no close on the line", () => {
    expect(inlinePieces("a **lonely marker")).toEqual([]);
  });

  it("reads the lines the exports are tested with", () => {
    // The same list as `EMPHASIS` in `crates/universe/src/prose.rs`.
    for (const [line, look] of [
      ["open some_page_here now", "open some_page_here now"],
      ["snake__case__name", "snake__case__name"],
      ["_italic_ and (_italic_)", "<i>italic</i> and (<i>italic</i>)"],
      ["__bold__ and **bold**", "<b>bold</b> and <b>bold</b>"],
      ["*see some_page here*", "<i>see some_page here</i>"],
      ["_a__b_ c", "<i>a__b</i> c"],
      ["*a** b", "*a** b"],
      ["été_là_bas", "été_là_bas"],
      ["What the f*** is this s***?", "What the f*** is this s***?"],
      ["Dear Mr. ____ and Mrs. ____, hello.", "Dear Mr. ____ and Mrs. ____, hello."],
      ["5 * 3 * 2 = 30", "5 * 3 * 2 = 30"],
      ["_see some_page here_", "<i>see some_page here</i>"],
      ["H[sub]2[/sub]O and the 5[sup]th[/sup] of [m]May[/m]", "H2O and the 5th of May"],
      ["A \\*starred\\* word", "A *starred* word"],
      ["[B]LOUD[/B]", "<b>LOUD</b>"],
      ["**bold**", "<b>bold</b>"],
      ["_italic_", "<i>italic</i>"],
      ["***both***", "<b><i>both</i></b>"],
      ["**a _b_** c", "<b>a <i>b</i></b> c"],
    ] as const) {
      expect(shown(line)).toBe(look);
    }
  });
});
