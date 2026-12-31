import { describe, expect, it } from "vitest";
import { inlinePieces, lineLook, type LinePiece } from "./formatted";

/** The line as Formatted view shows it: hidden ranges removed, marks wrapped. */
function shown(line: string): string {
  const look = lineLook(line);
  const hidden = look.pieces.filter((p): p is Extract<LinePiece, { type: "hide" }> => p.type === "hide");
  const marks = look.pieces.filter((p): p is Extract<LinePiece, { type: "mark" }> => p.type === "mark");
  let out = "";
  for (let i = 0; i <= line.length; i += 1) {
    for (const m of marks) {
      if (m.to === i) out += `</${m.kind}>`;
    }
    for (const m of marks) {
      if (m.from === i) out += `<${m.kind}>`;
    }
    if (i < line.length && !hidden.some((h) => h.from <= i && i < h.to)) {
      out += line[i];
    }
  }
  return (look.block ? `[${look.block.kind}${look.block.label ? ` ${look.block.label}` : ""}] ` : "") + out;
}

describe("Formatted view", () => {
  it("hides bold and italic markers and marks the text", () => {
    expect(shown("The **tide** pulled _hard_ at *dawn*.")).toBe("The <b>tide</b> pulled <i>hard</i> at <i>dawn</i>.");
  });

  it("nests italic inside bold", () => {
    expect(shown("**very _much_ so**")).toBe("<b>very <i>much</i> so</b>");
  });

  it("reads novelWriter shortcodes like print does", () => {
    expect(shown("[b]bold[/b] and [i]soft[/i] and [u]under[/u]")).toBe("<b>bold</b> and <i>soft</i> and <i>under</i>");
  });

  it("leaves an unmatched marker and a mid-word underscore alone", () => {
    expect(shown("a **lonely marker")).toBe("a **lonely marker");
    expect(shown("snake_case_name stays")).toBe("snake_case_name stays");
    expect(shown("2 * 3 = 6")).toBe("2 * 3 = 6");
  });

  it("keeps escaped markers literal", () => {
    expect(inlinePieces("\\*not italic\\*")).toEqual([
      { type: "hide", from: 0, to: 1 },
      { type: "hide", from: 12, to: 13 },
    ]);
    expect(shown("\\*not italic\\*")).toBe("*not italic*");
  });

  it("shows headings without their hashes", () => {
    expect(shown("# Title Page")).toBe("[h1] Title Page");
    expect(shown("##! Prologue")).toBe("[h2] Prologue");
    expect(shown("### The _harbor_")).toBe("[h3] The <i>harbor</i>");
    expect(shown("#### Aside")).toBe("[h4] Aside");
    expect(shown("#hashtag")).toBe("#hashtag");
  });

  it("labels synopsis lines and quiets comments", () => {
    expect(shown("%Synopsis: The first night")).toBe("[synopsis Synopsis] The first night");
    expect(shown("% short: Under the pier")).toBe("[synopsis Short] Under the pier");
    expect(shown("% a note to self")).toBe("[comment] a note to self");
  });

  it("draws a scene break and leaves tags alone", () => {
    expect(shown("***")).toBe("[break] ");
    expect(shown("* * *")).toBe("[break] ");
    expect(shown("@pov: Jane")).toBe("@pov: Jane");
  });

  it.each([
    ["What the f*** is this s***?", "What the f*** is this s***?"],
    ["Dear Mr. ____ and Mrs. ____, hello.", "Dear Mr. ____ and Mrs. ____, hello."],
    ["5 * 3 * 2 = 30", "5 * 3 * 2 = 30"],
    [">> THE END <<", "THE END"],
    ["[newpage]", ""],
    ["H[sub]2[/sub]O", "H2O"],
    ["A \\*starred\\* word", "A *starred* word"],
  ])("Formatted view of %s", (line, want) => {
    expect(shown(line).replace(/^\[[^\]]+\] /, "")).toBe(want);
  });
});
