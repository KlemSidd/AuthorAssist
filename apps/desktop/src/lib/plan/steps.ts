/** Plain-language step help for the Plan view (docs/snowflake-design.md). */

export const STEP_GOALS: Record<string, string> = {
  sentence: "The whole story in one sentence.",
  paragraph: "Grow the sentence into a paragraph: a setup, the disasters, and an ending.",
  characters: "A one-page sheet for each major character: motivation, goal, conflict, epiphany.",
  page: "Grow each sentence of the paragraph into a paragraph.",
  "character-synopses": "Each major character's story, told from their point of view.",
  "four-pages": "Grow each paragraph of the one-page synopsis to about a page.",
  charts: "A full chart for each character, and how they change by the end.",
  scenes: "List the scenes: whose point of view, and what happens.",
  narratives: "A few paragraphs per scene, with its essential conflict.",
  draft: "Build the outline from the scene list, then write.",
};

/** Steps whose content lives on Compendium character sheets. */
export const CHARACTER_STEPS = new Set(["characters", "character-synopses", "charts"]);

export function goalFor(id: string): string {
  return STEP_GOALS[id] ?? "A step you added to your plan.";
}

export function hoursText(hours: number | null | undefined): string {
  if (hours === null || hours === undefined) return "";
  if (hours < 8) return `${hours} h`;
  const days = Math.round(hours / 8);
  return days >= 5 ? `~${Math.round(days / 5)} wk` : `~${days} d`;
}

const HIDE_HOURS_KEY = "aa.plan.hideHours";
const NAV_MODE_KEY = "aa.nav.mode";

/** Per-device preference reads are guarded: storage can be missing or throw. */
function read(key: string): string | null {
  try {
    return globalThis.localStorage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    globalThis.localStorage?.setItem(key, value);
  } catch {
    // Best effort: the choice just isn't remembered.
  }
}

export function loadHideHours(): boolean {
  return read(HIDE_HOURS_KEY) === "1";
}

export function saveHideHours(hide: boolean): void {
  write(HIDE_HOURS_KEY, hide ? "1" : "0");
}

export type NavMode = "outline" | "plan";

export function loadNavMode(): NavMode {
  return read(NAV_MODE_KEY) === "plan" ? "plan" : "outline";
}

export function saveNavMode(mode: NavMode): void {
  write(NAV_MODE_KEY, mode);
}
