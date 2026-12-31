import { describe, expect, it } from "vitest";
import { parseValue } from "./parseValue";

describe("parseValue", () => {
  it("keeps 007 as the writer typed it", () => {
    expect(parseValue("007")).toBe("007");
  });

  it("keeps leading zeros, hex, and exponents as text", () => {
    expect(parseValue("02134")).toBe("02134");
    expect(parseValue("0x1F")).toBe("0x1F");
    expect(parseValue("1e3")).toBe("1e3");
    expect(parseValue("Infinity")).toBe("Infinity");
    expect(parseValue("12345678901234567890")).toBe("12345678901234567890");
  });

  it("still reads a plain number, boolean, and JSON", () => {
    expect(parseValue("7")).toBe(7);
    expect(parseValue("true")).toBe(true);
    expect(parseValue("[1]")).toEqual([1]);
  });
});
