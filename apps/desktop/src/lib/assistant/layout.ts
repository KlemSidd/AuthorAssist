/**
 * Per-device layout of the Assistant panel (design § Assistant panel →
 * Placement). Kept in this browser's storage, never in the universe. Storage
 * can be missing or throw (private window, cleared site data), so every read
 * and write is guarded and the defaults always render.
 */

export const LAYOUT_KEY = "aa.assistant.layout.v2";
/** v1 opened Context by default, which squeezed the thread; its open sections are not carried over. */
export const LAYOUT_KEY_V1 = "aa.assistant.layout.v1";
export const MIN_WIDTH = 320;
export const DEFAULT_WIDTH = 400;

export type AssistantTab = "chat" | "activity" | "inbox";
export type Rail = "sessions" | "context";
export type Section = "context" | "model" | "report";

export type AssistantLayout = {
  /** The docked panel is open (Editor and Compendium). */
  open: boolean;
  /** Docked width in CSS pixels. */
  width: number;
  tab: AssistantTab;
  /** Chat view rails that are collapsed. */
  railsShut: Rail[];
  /** Docked sections that are open. */
  sectionsOpen: Section[];
  /** Sessions that follow the open document, and the attachment key they follow. */
  following: Record<string, string>;
};

export function defaults(): AssistantLayout {
  return {
    open: false,
    width: DEFAULT_WIDTH,
    tab: "chat",
    railsShut: [],
    // Closed, so the thread takes the docked panel's height.
    sectionsOpen: [],
    following: {},
  };
}

/** Half the window, never under the minimum. */
export function maxWidth(viewport: number): number {
  return Math.max(MIN_WIDTH, Math.floor(viewport / 2));
}

export function clampWidth(width: number, viewport: number): number {
  if (!Number.isFinite(width)) return DEFAULT_WIDTH;
  return Math.round(Math.min(Math.max(width, MIN_WIDTH), maxWidth(viewport)));
}

const RAILS: Rail[] = ["sessions", "context"];
const SECTIONS: Section[] = ["context", "model", "report"];

/** Parse stored JSON, keeping only known values. */
export function parseLayout(raw: string | null): AssistantLayout {
  const base = defaults();
  if (!raw) return base;
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return base;
  }
  if (!data || typeof data !== "object") return base;
  const d = data as Record<string, unknown>;
  const following: Record<string, string> = {};
  if (d.following && typeof d.following === "object") {
    for (const [k, v] of Object.entries(d.following as Record<string, unknown>)) {
      if (typeof v === "string") following[k] = v;
    }
  }
  return {
    open: typeof d.open === "boolean" ? d.open : base.open,
    width: typeof d.width === "number" && Number.isFinite(d.width) ? d.width : base.width,
    tab: d.tab === "activity" || d.tab === "inbox" ? d.tab : "chat",
    railsShut: Array.isArray(d.railsShut)
      ? RAILS.filter((r) => (d.railsShut as unknown[]).includes(r))
      : base.railsShut,
    sectionsOpen: Array.isArray(d.sectionsOpen)
      ? SECTIONS.filter((s) => (d.sectionsOpen as unknown[]).includes(s))
      : base.sectionsOpen,
    following,
  };
}

export function loadLayout(): AssistantLayout {
  try {
    const raw = localStorage.getItem(LAYOUT_KEY);
    if (raw != null) return parseLayout(raw);
    const old = localStorage.getItem(LAYOUT_KEY_V1);
    return old == null ? defaults() : { ...parseLayout(old), sectionsOpen: defaults().sectionsOpen };
  } catch {
    return defaults();
  }
}

export function saveLayout(layout: AssistantLayout): void {
  try {
    localStorage.setItem(LAYOUT_KEY, JSON.stringify(layout));
  } catch {
    // Storage unavailable: the layout lasts for this window only.
  }
}

export function toggled<T>(list: T[], item: T): T[] {
  return list.includes(item) ? list.filter((x) => x !== item) : [...list, item];
}
