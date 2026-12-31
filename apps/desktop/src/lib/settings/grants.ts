import type { AgentGrantsView, AgentLevel, GrantStore, LibraryCaseDto, SurfaceGrants } from "../ipc.gen";

/**
 * What Settings → Agent permissions shows and sends
 * (docs/agent-grants-design.md). Rust says which levels each area has, in
 * order; nothing here lists them.
 */

/** `every` is the application. A work is one book of one universe. */
export type Scope = { kind: "every" } | { kind: "universe"; universe: string } | { kind: "work"; universe: string; work: string };

export const EVERY: Scope = { kind: "every" };

type Areas = Record<string, AgentLevel>;

export type AreaText = {
  name: string;
  help: string;
  /** What Act does here, where the level's own line is not enough. */
  act?: string;
};

const AREA_TEXT: Record<string, AreaText> = {
  Library: { name: "Library", help: "Universes, books, series, and Holdings." },
  Editing: {
    name: "Manuscript",
    help: "The text of your books, and your dictionary.",
    act: "Text changes and deletes still wait in your Inbox. Dictionary words are added at once.",
  },
  Compendium: {
    name: "Compendium",
    help: "Your pages on characters, places, objects, and lore.",
    act: "Page changes apply at once. Each one is in the Assistant panel's Activity tab, with Undo. Deletes, pictures, and changes to pages hidden from AI still wait in your Inbox.",
  },
  Inbox: {
    name: "Inbox (its own proposals)",
    help: "Changes waiting for you.",
    act: "The agent can accept or reject its own proposals, never anyone else's.",
  },
  Jobs: {
    name: "Jobs",
    help: "Extract, Check, Workshop, and Recap.",
    act: "The agent can start and stop jobs. What a job finds still waits in your Inbox.",
  },
  Metadata: {
    name: "Metadata",
    help: "Universe settings and each work's details.",
    act: "The agent can change universe settings at once, never a work's form, release dates, or members.",
  },
  Publishing: {
    name: "Publishing",
    help: "EPUB reading copies. There is nothing to read here.",
    act: "The agent can save an EPUB to a folder at once.",
  },
  Export: {
    name: "Export",
    help: "Copies of your work in other formats, and the attribution log.",
    act: "The agent can save copies to a folder at once.",
  },
  Import: {
    name: "Import",
    help: "Bringing in documents. There is nothing to read here.",
    act: "The agent can add a document to your universe at once.",
  },
  Remotes: {
    name: "Sync and backup",
    help: "Git, S3, and Google Drive.",
    act: "The agent can sync, back up, and restore at once. Restore replaces files on this computer.",
  },
  Planning: {
    name: "Planning",
    help: "Plans, steps, and scene lists.",
    act: "Plan changes apply at once. Each one is in the Assistant panel's Activity tab, with Undo.",
  },
  Attribution: {
    name: "Attribution",
    help: "The record of who wrote which text.",
    act: "The agent can change the paste setting at once.",
  },
  Diagnostics: { name: "Diagnostics", help: "Counts of what the app has done. None of your text." },
};

export function areaText(area: string): AreaText {
  return AREA_TEXT[area] ?? { name: area, help: "" };
}

export function levelName(level: AgentLevel): string {
  return level.charAt(0).toUpperCase() + level.slice(1);
}

function workKey(scope: { universe: string; work: string }): string {
  return `${scope.universe}/${scope.work}`;
}

/** The levels saved at this scope, and nothing inherited. */
export function savedAt(grants: GrantStore, scope: Scope): Areas {
  if (scope.kind === "every") return grants.application;
  if (scope.kind === "universe") return grants.universes[scope.universe] ?? {};
  return grants.books[workKey(scope)] ?? {};
}

/** The level this scope takes when nothing is saved in it, and where that comes from. */
export function inherited(side: SurfaceGrants, scope: Scope, area: string): { level: AgentLevel; from: "every" | "universe" } {
  const universe = scope.kind === "work" ? side.grants.universes[scope.universe]?.[area] : undefined;
  if (universe) return { level: universe, from: "universe" };
  const every = scope.kind === "every" ? undefined : side.grants.application[area];
  return { level: every ?? side.defaults[area] ?? "off", from: "every" };
}

export function effective(side: SurfaceGrants, scope: Scope, area: string): AgentLevel {
  return savedAt(side.grants, scope)[area] ?? inherited(side, scope, area).level;
}

/** `grants` with this scope's levels replaced. An empty scope is removed. */
function withAreas(grants: GrantStore, scope: Scope, areas: Areas): GrantStore {
  if (scope.kind === "every") return { ...grants, application: areas };
  const put = (map: Record<string, Areas>, key: string) => {
    const next = { ...map };
    if (Object.keys(areas).length === 0) delete next[key];
    else next[key] = areas;
    return next;
  };
  return scope.kind === "universe"
    ? { ...grants, universes: put(grants.universes, scope.universe) }
    : { ...grants, books: put(grants.books, workKey(scope)) };
}

/** `null` clears the area, so it uses the settings above. */
export function withLevel(grants: GrantStore, scope: Scope, area: string, level: AgentLevel | null): GrantStore {
  const areas = { ...savedAt(grants, scope) };
  if (level === null) delete areas[area];
  else areas[area] = level;
  return withAreas(grants, scope, areas);
}

/** Everything in this scope uses the settings above. */
export function cleared(grants: GrantStore, scope: Scope): GrantStore {
  return withAreas(grants, scope, {});
}

/**
 * Read for every area above Read, saved here so a later change above cannot
 * raise it. An area that is Off stays as it is. `null` when nothing is above
 * Read.
 */
export function allToRead(side: SurfaceGrants, scope: Scope): GrantStore | null {
  const areas = { ...savedAt(side.grants, scope) };
  let lowered = false;
  for (const [area, levels] of Object.entries(side.offered)) {
    const read = levels.indexOf("read");
    if (read === levels.length - 1) continue;
    if (scope.kind === "work" && side.universeOnly.includes(area) && !savedAt(side.grants, scope)[area]) continue;
    const at = levels.indexOf(effective(side, scope, area));
    if (at > read) lowered = true;
    if (at >= read) areas[area] = "read";
  }
  return lowered ? withAreas(side.grants, scope, areas) : null;
}

/** Every area the writer can set on this surface is Off for every universe. */
export function allOff(side: SurfaceGrants): boolean {
  return Object.entries(side.offered).every(([area, levels]) => levels.length === 1 || effective(side, EVERY, area) === "off");
}

export type Choice = { value: string; label: string };
export const INHERIT = "inherit";

export type Cell =
  | { kind: "none" }
  /** One level, and nothing to change. */
  | { kind: "fixed"; level: AgentLevel }
  /** A work has no level of its own here: calls use the universe's. */
  | { kind: "universe"; level: AgentLevel }
  | {
      kind: "choice";
      value: string;
      options: Choice[];
      /** Off here is not a level the area offers: a damaged file left it. */
      damaged: boolean;
    };

/** What the page shows for one area on one surface. */
export function cell(side: SurfaceGrants, scope: Scope, area: string): Cell {
  const levels = side.offered[area];
  if (!levels) return { kind: "none" };
  const saved = savedAt(side.grants, scope)[area];
  const level = effective(side, scope, area);
  const inherits = scope.kind !== "every";
  // The surface always works at an area's only level. Nothing checks a saved
  // one, so an Off there would promise something that does not happen.
  if (levels.length === 1 && levels[0]) return { kind: "fixed", level: levels[0] };
  if (scope.kind === "work" && side.universeOnly.includes(area) && !saved) return { kind: "universe", level };
  const options: Choice[] = [];
  if (inherits) {
    const above = inherited(side, scope, area);
    const where = above.from === "universe" ? "the universe" : "every universe";
    options.push({ value: INHERIT, label: `Same as ${where} (${levelName(above.level)})` });
  }
  const current = saved ?? (inherits ? null : level);
  if (current && !levels.includes(current)) options.push({ value: current, label: levelName(current) });
  for (const offer of levels) options.push({ value: offer, label: levelName(offer) });
  return { kind: "choice", value: current ?? INHERIT, options, damaged: !levels.includes(level) };
}

export type UniverseRow = { id: string; name: string; works: { id: string; title: string }[] };

/**
 * The universes to choose from, the open one first. One that has saved levels
 * and is no longer on this computer is listed too, so its levels can be seen
 * and cleared. The same goes for a work.
 */
export function universeRows(view: AgentGrantsView | null, cases: LibraryCaseDto[], open: UniverseRow | null): UniverseRow[] {
  const rows: UniverseRow[] = cases.map((item) => ({
    id: item.id,
    name: item.id === open?.id ? `${item.name} (open)` : item.name,
    works: item.shelves.flatMap((shelf) => shelf.books.map((book) => ({ id: book.id, title: book.title }))),
  }));
  if (open && !rows.some((row) => row.id === open.id)) rows.push({ ...open, name: `${open.name} (open)` });
  rows.sort((a, b) => Number(b.id === open?.id) - Number(a.id === open?.id));
  const row = (id: string) => {
    let found = rows.find((item) => item.id === id);
    if (!found) {
      found = { id, name: `Universe no longer listed (${id})`, works: [] };
      rows.push(found);
    }
    return found;
  };
  for (const { grants } of view ? [view.panel, view.mcp] : []) {
    for (const id of Object.keys(grants.universes)) row(id);
    for (const key of Object.keys(grants.books)) {
      const { universe, work } = splitKey(key);
      const works = row(universe).works;
      if (!works.some((item) => item.id === work)) works.push({ id: work, title: `Work no longer listed (${work})` });
    }
  }
  return rows;
}

function splitKey(key: string): { universe: string; work: string } {
  const at = key.indexOf("/");
  return { universe: key.slice(0, at), work: key.slice(at + 1) };
}

/** The universes and works with levels of their own on either surface. */
export function ownScopes(view: AgentGrantsView): Scope[] {
  const both = [view.panel.grants, view.mcp.grants];
  const universes = new Set(both.flatMap((grants) => Object.keys(grants.universes)));
  const works = new Set(both.flatMap((grants) => Object.keys(grants.books)));
  return [
    ...[...universes].map((universe): Scope => ({ kind: "universe", universe })),
    ...[...works].map((key): Scope => ({ kind: "work", ...splitKey(key) })),
  ];
}

export function sameScope(a: Scope, b: Scope): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function list(names: string[]): string {
  if (names.length < 3) return names.join(" and ");
  return `${names.slice(0, -1).join(", ")}, and ${names[names.length - 1]}`;
}

/** What connections may do now, in every universe, for the MCP server page. */
export function connectionSummary(view: AgentGrantsView): string {
  const side = view.mcp;
  if (side.problem) return "Connections can do nothing now. The permissions file could not be read, so every area is Off.";
  const at: Record<AgentLevel, string[]> = { off: [], read: [], propose: [], act: [] };
  for (const area of view.areas) {
    if (side.offered[area]) at[effective(side, EVERY, area)].push(areaText(area).name);
  }
  let text: string;
  if (at.propose.length + at.act.length === 0) {
    if (at.read.length === 0) text = "Connections can do nothing now. Every area is Off.";
    else if (at.off.length === 0) text = "Connections can read every area and change nothing.";
    else text = `Connections can read, and change nothing. Off: ${list(at.off)}.`;
  } else {
    const parts = [];
    if (at.act.length > 0) parts.push(`act in ${list(at.act)}`);
    if (at.propose.length > 0) parts.push(`propose changes in ${list(at.propose)}`);
    if (at.read.length > 0) parts.push(at.read.length > 3 ? `only read the other ${at.read.length} areas` : `only read ${list(at.read)}`);
    text = `Connections can ${list(parts)}.`;
    if (at.off.length > 0) text += ` Off: ${list(at.off)}.`;
  }
  const own = Object.keys(side.grants.universes).length + Object.keys(side.grants.books).length;
  if (own > 0) text += own === 1 ? " One universe or work has its own settings." : ` ${own} universes or works have their own settings.`;
  return text;
}
