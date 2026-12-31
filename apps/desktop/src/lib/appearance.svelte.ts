import { applyAppearance, readAppearance, APPEARANCE_KEY, type Appearance } from "./appearance";

export const appearanceState = $state({ current: readAppearance() });

export function setAppearance(next: Appearance): void {
  appearanceState.current = next;
  applyAppearance(next);
}

if (typeof window !== "undefined") {
  window.addEventListener("aa-appearance", (event) => {
    const next = (event as CustomEvent<Appearance>).detail;
    if (next === "dark" || next === "light") {
      appearanceState.current = next;
    }
  });
  window.addEventListener("storage", (event) => {
    if (event.key === APPEARANCE_KEY) {
      const next = readAppearance();
      appearanceState.current = next;
      applyAppearance(next, false);
    }
  });
}
