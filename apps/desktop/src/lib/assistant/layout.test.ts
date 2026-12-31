import { beforeEach, describe, expect, it } from "vitest";
import {
  clampWidth,
  defaults,
  LAYOUT_KEY,
  LAYOUT_KEY_V1,
  loadLayout,
  MIN_WIDTH,
  parseLayout,
  saveLayout,
  toggled,
} from "./layout";

describe("assistant layout", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("starts collapsed, with every section closed so the thread has the height", () => {
    const d = defaults();
    expect(d.open).toBe(false);
    expect(d.railsShut).toEqual([]);
    expect(d.sectionsOpen).toEqual([]);
  });

  it("carries a v1 layout over without its open sections", () => {
    localStorage.setItem(LAYOUT_KEY_V1, JSON.stringify({ open: true, width: 480, tab: "activity", sectionsOpen: ["context"] }));
    const back = loadLayout();
    expect(back.open).toBe(true);
    expect(back.width).toBe(480);
    expect(back.tab).toBe("activity");
    expect(back.sectionsOpen).toEqual([]);
  });

  it("remembers the Inbox tab", () => {
    expect(parseLayout(JSON.stringify({ tab: "inbox" })).tab).toBe("inbox");
  });

  it("keeps the width between 320 px and half the window", () => {
    expect(clampWidth(100, 1600)).toBe(MIN_WIDTH);
    expect(clampWidth(1200, 1600)).toBe(800);
    expect(clampWidth(500, 1600)).toBe(500);
    expect(clampWidth(500, 500)).toBe(MIN_WIDTH);
    expect(clampWidth(Number.NaN, 1600)).toBe(400);
  });

  it("round-trips through storage and drops unknown values", () => {
    saveLayout({ ...defaults(), open: true, width: 512, railsShut: ["sessions"], following: { s1: "item:b/h" } });
    const back = loadLayout();
    expect(back.open).toBe(true);
    expect(back.width).toBe(512);
    expect(back.railsShut).toEqual(["sessions"]);
    expect(back.following).toEqual({ s1: "item:b/h" });
    const odd = parseLayout(JSON.stringify({ tab: "nope", railsShut: ["x", "context"], sectionsOpen: "all", following: { a: 1 } }));
    expect(odd.tab).toBe("chat");
    expect(odd.railsShut).toEqual(["context"]);
    expect(odd.sectionsOpen).toEqual([]);
    expect(odd.following).toEqual({});
  });

  it("falls back to defaults on broken storage", () => {
    localStorage.setItem(LAYOUT_KEY, "{not json");
    expect(loadLayout()).toEqual(defaults());
  });

  it("toggles an item in a list", () => {
    expect(toggled(["a"], "b")).toEqual(["a", "b"]);
    expect(toggled(["a", "b"], "a")).toEqual(["b"]);
  });
});
