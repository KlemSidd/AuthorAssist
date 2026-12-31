import { describe, expect, it } from "vitest";
import { canPickFolder } from "./folderPicker";

describe("canPickFolder", () => {
  it("is false only on Android", () => {
    expect(canPickFolder("Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36")).toBe(false);
    expect(canPickFolder("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15")).toBe(true);
  });
});
