import { describe, expect, it } from "vitest";
import { formatOpened } from "./opened";

describe("formatOpened", () => {
  it("formats a timestamp in the given locale", () => {
    expect(formatOpened("2026-09-10T00:00:00Z", "en-US", "UTC")).toBe("Sep 10, 2026");
  });

  it("leaves a missing or unreadable stamp blank", () => {
    expect(formatOpened("")).toBe("");
    expect(formatOpened("t1")).toBe("");
  });
});
