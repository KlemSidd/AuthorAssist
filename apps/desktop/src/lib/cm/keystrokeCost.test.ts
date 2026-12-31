/**
 * What one keystroke costs on a long scene (#501). Logs timings so a
 * regression shows up, and gates the offset conversion the editor runs per
 * changed range.
 */
import { describe, expect, it } from "vitest";
import { hasSurrogate, offsetConverter, scalarOffsets, utf16ToScalar } from "./attribution";
import { countWords } from "./wordCount";

const PARAGRAPH =
  "The tide pulled at the pilings while the harbor lamps burned low, and nobody on the quay spoke of the ship. ";

/** About 15,000 words. */
const body = PARAGRAPH.repeat(Math.ceil(15000 / PARAGRAPH.split(" ").length));
/** The same with one emoji near the start, so offsets need the slow path. */
const withEmoji = `🌊 ${body}`;

function time(run: () => void): number {
  const start = performance.now();
  run();
  return performance.now() - start;
}

describe("keystroke cost on a 15,000-word scene", () => {
  it("logs the reference offset loop and the word count", () => {
    let last = 0;
    const loop = time(() => {
      for (let i = 0; i < 1000; i++) last = utf16ToScalar(body, body.length - (i % 50));
    });
    let words = 0;
    const count = time(() => {
      for (let i = 0; i < 100; i++) words = countWords(body);
    });
    console.log(`utf16ToScalar x1000: ${loop.toFixed(1)} ms; countWords x100: ${count.toFixed(1)} ms`);
    expect(typeof last).toBe("number");
    expect(words).toBeGreaterThan(14000);
  });

  it("converts offsets in constant time without surrogates", () => {
    const toScalar = scalarOffsets(body);
    let last = 0;
    const fast = time(() => {
      for (let i = 0; i < 1000; i++) last = toScalar(body.length - (i % 50));
    });
    console.log(`scalarOffsets x1000: ${fast.toFixed(2)} ms`);
    expect(last).toBe(body.length - (999 % 50));
    // Wide bound: a loaded runner must not fail this. The old loop took ~185 ms.
    expect(fast).toBeLessThan(50);
  });

  it("matches the reference on both bodies", () => {
    for (const text of [body, withEmoji]) {
      const toScalar = scalarOffsets(text);
      for (let i = 0; i < 50; i++) {
        const offset = Math.floor((i / 50) * (text.length + 10)) - 5;
        expect(toScalar(offset)).toBe(utf16ToScalar(text, offset));
      }
    }
  });
});

describe("offsetConverter with a tracked surrogate flag (#597)", () => {
  it("reads no text when the flag is false", () => {
    let reads = 0;
    const toScalar = offsetConverter(false, body.length, () => {
      reads += 1;
      return body;
    });
    expect(toScalar(10)).toBe(10);
    expect(toScalar(-3)).toBe(0);
    expect(toScalar(body.length + 9)).toBe(body.length);
    expect(reads).toBe(0);
  });

  it("matches utf16ToScalar through a prefix when the flag is true", () => {
    expect(hasSurrogate(body)).toBe(false);
    expect(hasSurrogate(withEmoji)).toBe(true);
    const toScalar = offsetConverter(true, withEmoji.length, (to) => withEmoji.slice(0, to));
    for (let i = 0; i < 50; i++) {
      const offset = Math.floor((i / 50) * (withEmoji.length + 10)) - 5;
      expect(toScalar(offset)).toBe(utf16ToScalar(withEmoji, offset));
    }
    // An offset between the two halves of a pair counts the pair once, as the reference does.
    expect(toScalar(1)).toBe(utf16ToScalar(withEmoji, 1));
  });
});
