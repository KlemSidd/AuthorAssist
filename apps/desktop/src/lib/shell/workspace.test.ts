/**
 * Path helper for companion nwd. UI contracts live in Playwright (issue #52).
 */
import { describe, expect, it } from "vitest";
import { isCompendiumRel } from "../cm/docIo";

describe("companion nwd paths", () => {
  it("treats compendium/ paths as companion nwd", () => {
    expect(isCompendiumRel("compendium/characters/mara.nwd")).toBe(true);
    expect(isCompendiumRel("books/wake/content/aaaaaaaaaaaaa.nwd")).toBe(false);
  });
});
