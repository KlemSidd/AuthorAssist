export type Appearance = "dark" | "light";

export const APPEARANCE_KEY = "aa-appearance";

export function readAppearance(): Appearance {
  try {
    return localStorage.getItem(APPEARANCE_KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

/** Paint the document. Pass persist=false when another window already wrote the choice. */
export function applyAppearance(next: Appearance, persist = true): void {
  const root = document.documentElement;
  root.classList.toggle("theme-dark", next === "dark");
  root.classList.toggle("theme-light", next === "light");
  root.style.colorScheme = next;
  const meta = document.querySelector('meta[name="color-scheme"]');
  if (meta) {
    meta.setAttribute("content", next);
  }
  if (persist) {
    try {
      localStorage.setItem(APPEARANCE_KEY, next);
    } catch {
      /* private mode */
    }
  }
  window.dispatchEvent(new CustomEvent<Appearance>("aa-appearance", { detail: next }));
}
