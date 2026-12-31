import { describe, expect, it } from "vitest";
import { manuscriptLanguage } from "./language";

function tokenNames(src: string): string[] {
  const tree = manuscriptLanguage.parser.parse(src);
  const names: string[] = [];
  tree.iterate({
    enter(node) {
      if (node.name !== "Document") {
        names.push(node.name);
      }
    },
  });
  return names;
}

describe("manuscript StreamLanguage", () => {
  it("marks %%~ recovery as meta, not a comment", () => {
    const names = tokenNames("%%~name: Opening\nHello\n");
    expect(names).toContain("meta");
    expect(names[0]).toBe("meta");
  });

  it("marks % comments and keeps %~ as comment body", () => {
    const names = tokenNames("%synopsis: A beat\n%~ ignored\nplain\n");
    expect(names).toContain("comment");
    expect(names).not.toContain("meta");
  });

  it("marks headings and @ keywords", () => {
    const names = tokenNames("### Scene\n@pov: Jane\n@char: John, Jane\n");
    expect(names).toContain("heading");
    expect(names).toContain("keyword");
  });

  it("does not treat %% without tilde as recovery", () => {
    const names = tokenNames("%%not-recovery\ntext\n");
    expect(names).not.toContain("meta");
  });
});

describe("inline emphasis follows inlinePieces", () => {
  it("leaves literal markers plain", () => {
    expect(tokenNames("snake_case_name stays\n")).not.toContain("emphasis");
    expect(tokenNames("2 * 3 = 6\n")).not.toContain("emphasis");
    expect(tokenNames("a **lonely marker\n")).not.toContain("strong");
    expect(tokenNames("\\*literal*\n")).not.toContain("emphasis");
  });

  it("marks real pairs, shortcodes, and nesting", () => {
    const pair = tokenNames("The **tide** pulled _hard_.\n");
    expect(pair).toContain("strong");
    expect(pair).toContain("emphasis");
    expect(tokenNames("[i]shout[/i] now\n")).toContain("emphasis");
    const nested = tokenNames("**very _much_ so**\n");
    expect(nested).toContain("strong");
    expect(nested).toContain("emphasis");
  });

  it("does not carry an open marker to the next line", () => {
    expect(tokenNames("an _open\nnext line\n")).not.toContain("emphasis");
  });

  it("keeps operators", () => {
    expect(tokenNames("a << b\n")).toContain("operator");
  });
});

