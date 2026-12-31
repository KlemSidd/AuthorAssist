/** Pure helpers for the story chat pane. */
import type { ItemDto, WorkLevelKind } from "../ipc.gen";

/** Outline items in story order (pre-order), with depth. */
export function flattenTree(items: ItemDto[]): { item: ItemDto; depth: number }[] {
  const kids = new Map<string, ItemDto[]>();
  const handles = new Set(items.map((i) => i.handle));
  const roots: ItemDto[] = [];
  for (const item of items) {
    if (item.parent && handles.has(item.parent)) {
      const list = kids.get(item.parent) ?? [];
      list.push(item);
      kids.set(item.parent, list);
    } else {
      roots.push(item);
    }
  }
  const byOrder = (a: ItemDto, b: ItemDto) => a.order - b.order;
  const out: { item: ItemDto; depth: number }[] = [];
  const walk = (list: ItemDto[], depth: number) => {
    for (const item of [...list].sort(byOrder)) {
      out.push({ item, depth });
      walk(kids.get(item.handle) ?? [], depth + 1);
    }
  };
  walk(roots, 0);
  return out;
}

/** Level slot of an outline item: a folder is a group, a file's first heading picks the rest. */
export function levelOf(item: ItemDto): WorkLevelKind | null {
  if (item.itemType === "FOLDER") {
    return "group";
  }
  if (item.itemType !== "FILE" || item.class !== "NOVEL" || item.layout === "NOTE") {
    return null;
  }
  switch (item.heading) {
    case "H1":
      return "title";
    case "H2":
      return "unit";
    case "H3":
      return "scene";
    case "H4":
      return "section";
    default:
      return "scene";
  }
}

/** One attachable outline item and the attachable items under it. */
export type ContextNode = { item: ItemDto; children: ContextNode[] };

/**
 * The outline as the context picker's tree: only items a chat can attach
 * (a level per {@link levelOf}). An item that is not a level, like the Novel
 * root, passes its children up to its own parent.
 */
export function contextTree(items: ItemDto[]): ContextNode[] {
  const kids = new Map<string, ItemDto[]>();
  const handles = new Set(items.map((i) => i.handle));
  const roots: ItemDto[] = [];
  for (const item of items) {
    if (item.parent && handles.has(item.parent)) {
      const list = kids.get(item.parent) ?? [];
      list.push(item);
      kids.set(item.parent, list);
    } else {
      roots.push(item);
    }
  }
  const build = (list: ItemDto[]): ContextNode[] => {
    const out: ContextNode[] = [];
    for (const item of [...list].sort((a, b) => a.order - b.order)) {
      const children = build(kids.get(item.handle) ?? []);
      if (levelOf(item)) {
        out.push({ item, children });
      } else {
        out.push(...children);
      }
    }
    return out;
  };
  return build(roots);
}

/** What changed between two key lists, keeping the order of `next`. */
export function keyDiff(prev: readonly string[], next: readonly string[]): { added: string[]; removed: string[] } {
  const before = new Set(prev);
  const after = new Set(next);
  return {
    added: next.filter((key) => !before.has(key)),
    removed: prev.filter((key) => !after.has(key)),
  };
}

/** A rough token count for display (about 3.5 bytes per token). The pack report has the real estimate. */
export function tokens(bytes: number): string {
  return Math.ceil(bytes / 3.5).toLocaleString();
}
