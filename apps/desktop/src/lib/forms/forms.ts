/**
 * Forms (design § Forms). Preset metadata for New work, and the label
 * helpers every surface uses. A work with no `work.json` is a novel, and
 * every string these helpers return for it is today's string.
 */
import type {
  LengthCategory,
  LengthScheme,
  NodeRole,
  WorkForm,
  WorkLevelKind,
  WorkMeta,
  WorkPreset,
} from "../ipc";

export type PresetInfo = {
  preset: WorkPreset;
  label: string;
  description: string;
  /** SFWA band, half-open. */
  band: string;
};

export const PRESETS: readonly PresetInfo[] = [
  {
    preset: "novel",
    label: "Novel",
    description: "A title page, chapters, and scenes.",
    band: "40,000 words or more",
  },
  {
    preset: "novella",
    label: "Novella",
    description: "A title page, chapters, and scenes.",
    band: "17,500 to 39,999 words",
  },
  {
    preset: "novelette",
    label: "Novelette",
    description: "A title page and scenes. Sections are optional.",
    band: "7,500 to 17,499 words",
  },
  {
    preset: "short-story",
    label: "Short story",
    description: "A title page and scenes.",
    band: "Under 7,500 words",
  },
  {
    preset: "flash",
    label: "Flash",
    description: "A title page and one piece.",
    band: "Under 1,000 words",
  },
  {
    preset: "serial",
    label: "Serial",
    description: "Seasons, episodes, and scenes. Release order is tracked per episode.",
    band: "A target per episode",
  },
  {
    preset: "collection",
    label: "Collection (written as one)",
    description: "One project with a folder per story.",
    band: "No band",
  },
  {
    preset: "compiled-collection",
    label: "Collection (compiled)",
    description: "Lists works you already have. Copies no text.",
    band: "No band",
  },
  {
    preset: "custom",
    label: "Custom",
    description: "Starts like a novel. You name the levels.",
    band: "Your own target",
  },
];

export function presetInfo(preset: WorkPreset): PresetInfo {
  return PRESETS.find((row) => row.preset === preset) ?? PRESETS[0]!;
}

/** Today's novel labels. Used when a book has no `work.json`. */
export const NOVEL_LABELS: Record<WorkLevelKind, string> = {
  group: "Act",
  title: "Title page",
  unit: "Chapter",
  scene: "Scene",
  section: "Section",
};

export const LEVEL_KINDS: readonly WorkLevelKind[] = ["group", "title", "unit", "scene", "section"];

/** The label for one level, falling back to today's novel word. */
export function levelLabel(work: WorkMeta | null | undefined, kind: WorkLevelKind): string {
  const label = work?.levels[kind]?.label?.trim();
  return label && label.length > 0 ? label : NOVEL_LABELS[kind];
}

/** Whether the work uses a level. A novel uses every level. */
export function levelUsed(work: WorkMeta | null | undefined, kind: WorkLevelKind): boolean {
  return work ? work.levels[kind]?.use !== false : true;
}

const FORM_NAMES: Record<WorkForm, string> = {
  novel: "Novel",
  novella: "Novella",
  novelette: "Novelette",
  "short-story": "Short story",
  flash: "Flash",
  serial: "Serial",
  collection: "Collection",
  custom: "Custom",
};

export function formName(form: WorkForm): string {
  return FORM_NAMES[form];
}

const CATEGORY_NAMES: Record<LengthCategory, string> = {
  flash: "Flash",
  "short-story": "Short story",
  novelette: "Novelette",
  novella: "Novella",
  novel: "Novel",
};

export function categoryName(category: LengthCategory): string {
  return CATEGORY_NAMES[category];
}

/**
 * Length category from counted words. Half-open SFWA bands at 7,500,
 * 17,500 and 40,000. Flash is under 1,000 (or 1,500). `none` shows nothing.
 */
export function lengthCategory(words: number, scheme: LengthScheme): LengthCategory | null {
  if (scheme === "none") {
    return null;
  }
  const flash = scheme === "flash-1500" ? 1500 : 1000;
  if (words < flash) return "flash";
  if (words < 7500) return "short-story";
  if (words < 17500) return "novelette";
  if (words < 40000) return "novella";
  return "novel";
}

const ROLE_NAMES: Record<NodeRole, string> = {
  "front-matter": "Front matter",
  "back-matter": "Back matter",
  recap: "Recap",
  "author-note": "Author note",
  story: "Story",
  plan: "Plan note",
};

export function roleName(role: NodeRole): string {
  return ROLE_NAMES[role];
}

type LevelSource = { [K in WorkLevelKind]: { label: string; use: boolean } } | null | undefined;

/**
 * The label for running text ("New scene", "This act starts with a
 * chapter."). Today's novel words stay lowercase, so a book with no
 * `work.json` reads exactly as before. A writer's own label is used as written.
 */
export function levelWord(levels: LevelSource, kind: WorkLevelKind): string {
  const label = levels?.[kind]?.label?.trim();
  if (!label || label === NOVEL_LABELS[kind]) {
    return NOVEL_LABELS[kind].toLowerCase();
  }
  return label;
}

/** The label as a heading or chip ("Act", "Episode"). */
export function levelTitle(levels: LevelSource, kind: WorkLevelKind): string {
  const label = levels?.[kind]?.label?.trim();
  return label && label.length > 0 ? label : NOVEL_LABELS[kind];
}

/** Level is offered in menus: the work turns it on, or the outline has one. */
export function levelOffered(
  levels: LevelSource,
  inUse: readonly WorkLevelKind[] | null | undefined,
  kind: WorkLevelKind,
): boolean {
  if (!levels) {
    return true;
  }
  return levels[kind]?.use !== false || (inUse ?? []).includes(kind);
}

/** "approx." word badge with the Hugo 20% note. */
export const APPROX_TOOLTIP =
  "SFWA length bands. Approximate: Hugo lets a work move to a category whose limit it is within 20% of.";

export function wordsWithTarget(words: number, target: number | null | undefined): string {
  const w = words.toLocaleString("en-US");
  return target ? `${w} / ${target.toLocaleString("en-US")} words` : `${w} words`;
}
