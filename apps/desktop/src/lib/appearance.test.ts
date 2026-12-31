import { afterEach, describe, expect, it } from "vitest";
import { APPEARANCE_KEY, applyAppearance, readAppearance } from "./appearance";

afterEach(() => {
  localStorage.clear();
  document.documentElement.className = "";
});

describe("appearance", () => {
  it("defaults to dark and paints the light theme on request", () => {
    expect(readAppearance()).toBe("dark");
    applyAppearance("light");
    expect(readAppearance()).toBe("light");
    expect(document.documentElement.classList.contains("theme-light")).toBe(true);
    expect(document.documentElement.classList.contains("theme-dark")).toBe(false);
    expect(document.documentElement.style.colorScheme).toBe("light");
    expect(localStorage.getItem(APPEARANCE_KEY)).toBe("light");
  });

  it("can follow another window without writing again", () => {
    applyAppearance("light");
    applyAppearance("dark", false);
    expect(document.documentElement.classList.contains("theme-dark")).toBe(true);
    expect(localStorage.getItem(APPEARANCE_KEY)).toBe("light");
  });
});
