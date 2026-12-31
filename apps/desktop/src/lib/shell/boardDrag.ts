import { inSubtree } from "./treeDrag";

export type BoardDragItem = {
  handle: string;
  parent?: string | null;
  order: number;
  itemType: string;
  class: string;
  layout?: string | null;
};

export type BoardDragRole = "act" | "chapter" | "scene" | "title";

export type BoardDropRole = BoardDragRole | "band";

export type BoardDropWhere = "before" | "after" | "append";

export type BoardDropTarget = {
  role: BoardDropRole;
  handle?: string | null;
  /** Chapter handles of a root-level band, in outline order. */
  bandChapters?: string[];
};

export type BoardDropPlan = {
  parent: string;
  order: number;
};

function siblings(items: BoardDragItem[], parent: string, except: string): BoardDragItem[] {
  return items
    .filter((item) => (item.parent ?? null) === parent && item.handle !== except)
    .sort((a, b) => a.order - b.order || a.handle.localeCompare(b.handle));
}

function withinNovel(items: BoardDragItem[], handle: string, novelRoot: string): boolean {
  if (handle === novelRoot) {
    return true;
  }
  let cur = handle;
  for (let n = 0; n < 64; n++) {
    const parent = items.find((item) => item.handle === cur)?.parent ?? null;
    if (!parent) {
      return false;
    }
    if (parent === novelRoot) {
      return true;
    }
    cur = parent;
  }
  return false;
}

function allowedParent(items: BoardDragItem[], parent: string, novelRoot: string): boolean {
  if (parent === novelRoot) {
    return true;
  }
  const item = items.find((row) => row.handle === parent);
  if (!item) {
    return false;
  }
  if (item.class === "TRASH" || item.class === "ARCHIVE" || item.itemType === "ROOT") {
    return false;
  }
  if (item.layout === "NOTE" || item.class !== "NOVEL") {
    return false;
  }
  if (item.itemType !== "FILE" && item.itemType !== "FOLDER") {
    return false;
  }
  return withinNovel(items, parent, novelRoot);
}

function gap(
  items: BoardDragItem[],
  parent: string,
  dragged: string,
  overHandle: string,
  where: "before" | "after",
): number | null {
  const rows = siblings(items, parent, dragged);
  const idx = rows.findIndex((row) => row.handle === overHandle);
  if (idx < 0) {
    return null;
  }
  return where === "before" ? idx : idx + 1;
}

function samePlace(items: BoardDragItem[], dragged: string, parent: string, order: number): boolean {
  const item = items.find((row) => row.handle === dragged);
  if (!item || (item.parent ?? null) !== parent) {
    return false;
  }
  const cur = items
    .filter((row) => (row.parent ?? null) === parent)
    .sort((a, b) => a.order - b.order || a.handle.localeCompare(b.handle))
    .findIndex((row) => row.handle === dragged);
  return cur === order;
}

/**
 * Parent and insert index for `item_move`. The index is among the new parent's
 * other children. A cycle, Trash, Archive, a note root, or a drop into the
 * title page returns null. The title moves among the other novel-root sections.
 */
export function boardDropPlan(
  items: BoardDragItem[],
  novelRoot: string,
  titleHandle: string | null,
  draggedHandle: string,
  draggedRole: BoardDragRole,
  target: BoardDropTarget,
  where: BoardDropWhere,
): BoardDropPlan | null {
  if (!items.some((item) => item.handle === draggedHandle)) {
    return null;
  }

  const parentOf = (handle: string) =>
    items.find((item) => item.handle === handle)?.parent ?? null;

  let parent: string | null = null;
  let order: number | null = null;

  if (draggedRole === "scene") {
    if (target.role === "scene" && target.handle && (where === "before" || where === "after")) {
      parent = parentOf(target.handle);
      order = parent ? gap(items, parent, draggedHandle, target.handle, where) : null;
    } else if (target.role === "chapter" && target.handle && where === "append") {
      parent = target.handle;
      order = siblings(items, parent, draggedHandle).length;
    }
  } else if (draggedRole === "chapter") {
    if (target.role === "chapter" && target.handle && (where === "before" || where === "after")) {
      parent = parentOf(target.handle);
      order = parent ? gap(items, parent, draggedHandle, target.handle, where) : null;
    } else if (target.role === "act" && target.handle && where === "append") {
      parent = target.handle;
      order = siblings(items, parent, draggedHandle).length;
    } else if (
      (target.role === "act" || target.role === "title") &&
      target.handle &&
      (where === "before" || where === "after")
    ) {
      parent = novelRoot;
      order = gap(items, novelRoot, draggedHandle, target.handle, where);
    } else if (target.role === "band" && (where === "before" || where === "after")) {
      const edge = bandEdge(target.bandChapters ?? [], where);
      if (edge) {
        parent = novelRoot;
        order = gap(items, novelRoot, draggedHandle, edge.handle, edge.where);
      }
    }
  } else if (
    (target.role === "act" || target.role === "title") &&
    target.handle &&
    (where === "before" || where === "after")
  ) {
    parent = novelRoot;
    order = gap(items, novelRoot, draggedHandle, target.handle, where);
  } else if (target.role === "band" && (where === "before" || where === "after")) {
    const edge = bandEdge(target.bandChapters ?? [], where);
    if (edge) {
      parent = novelRoot;
      order = gap(items, novelRoot, draggedHandle, edge.handle, edge.where);
    }
  } else if (
    target.role === "chapter" &&
    target.handle &&
    (where === "before" || where === "after") &&
    parentOf(target.handle) === novelRoot
  ) {
    parent = novelRoot;
    order = gap(items, novelRoot, draggedHandle, target.handle, where);
  }

  if (!parent || order == null) {
    return null;
  }
  if (titleHandle && (parent === titleHandle || (draggedRole === "title" && parent !== novelRoot))) {
    return null;
  }
  if (!allowedParent(items, parent, novelRoot) || inSubtree(items, parent, draggedHandle)) {
    return null;
  }
  if (samePlace(items, draggedHandle, parent, order)) {
    return null;
  }
  return { parent, order };
}

function bandEdge(
  chapters: string[],
  where: "before" | "after",
): { handle: string; where: "before" | "after" } | null {
  const handle = where === "before" ? chapters[0] : chapters[chapters.length - 1];
  if (!handle) {
    return null;
  }
  return { handle, where };
}

/** Where a card drop lands. A scene dropped on a chapter card always appends. */
export function boardDropWhere(
  draggedRole: BoardDragRole,
  targetRole: BoardDropRole,
  yRatio: number,
): BoardDropWhere | null {
  if (targetRole === "title") {
    if (draggedRole === "scene") {
      return null;
    }
    if (yRatio < 0.25) {
      return "before";
    }
    if (yRatio > 0.75) {
      return "after";
    }
    return null;
  }
  if (draggedRole === "title") {
    if (targetRole === "act" || targetRole === "band" || targetRole === "chapter") {
      return yRatio < 0.5 ? "before" : "after";
    }
    return null;
  }
  if (draggedRole === "scene") {
    if (targetRole === "scene") {
      return yRatio < 0.5 ? "before" : "after";
    }
    if (targetRole === "chapter") {
      return "append";
    }
    return null;
  }
  if (draggedRole === "chapter" && targetRole === "act") {
    if (yRatio < 0.25) {
      return "before";
    }
    if (yRatio > 0.75) {
      return "after";
    }
    return "append";
  }
  if (
    (draggedRole === "chapter" || draggedRole === "act") &&
    (targetRole === "chapter" || targetRole === "act" || targetRole === "band")
  ) {
    return yRatio < 0.5 ? "before" : "after";
  }
  return null;
}

export function bandKey(
  bookId: string,
  band: { act?: { handle: string } | null; chapters: { card: { handle: string } }[] },
): string {
  if (band.act) {
    return `${bookId}:${band.act.handle}`;
  }
  const ids = band.chapters.map((chapter) => chapter.card.handle).join(",") || "empty";
  return `${bookId}:root:${ids}`;
}
