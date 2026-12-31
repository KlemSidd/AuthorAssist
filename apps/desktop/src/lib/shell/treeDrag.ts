/** Drop placement relative to the row under the pointer. */
export type DropWhere = "before" | "after" | "inside";

export type TreeItem = {
  handle: string;
  parent?: string | null;
  order: number;
  itemType: string;
  class: string;
};

export type DropPlan = {
  parent: string;
  order: number;
};

export function canDrag(item: Pick<TreeItem, "itemType" | "class">): boolean {
  if (item.class === "TRASH" && item.itemType === "ROOT") {
    return false;
  }
  return item.itemType === "FILE" || item.itemType === "FOLDER";
}

export function dropEdge(yRatio: number): DropWhere {
  if (yRatio < 0.25) {
    return "before";
  }
  if (yRatio > 0.75) {
    return "after";
  }
  return "inside";
}

export function inSubtree(items: TreeItem[], handle: string, ancestor: string): boolean {
  if (handle === ancestor) {
    return true;
  }
  const by = new Map(items.map((i) => [i.handle, i]));
  let cur: string | undefined = handle;
  for (let n = 0; n < 64; n++) {
    const p: string | undefined = cur ? (by.get(cur)?.parent ?? undefined) : undefined;
    if (!p) {
      return false;
    }
    if (p === ancestor) {
      return true;
    }
    cur = p;
  }
  return false;
}

function siblings(items: TreeItem[], parent: string | null, except: string): string[] {
  return items
    .filter((i) => (i.parent ?? null) === parent && i.handle !== except)
    .sort((a, b) => a.order - b.order)
    .map((i) => i.handle);
}

/**
 * Parent + order for `item_move`. `null` means do not drop (cycle, ROOT-as-sibling
 * for FILE/FOLDER, or a no-op).
 */
export function dropPlan(
  items: TreeItem[],
  draggedHandle: string,
  overHandle: string,
  where: DropWhere,
): DropPlan | null {
  const dragged = items.find((i) => i.handle === draggedHandle);
  const over = items.find((i) => i.handle === overHandle);
  if (!dragged || !over || !canDrag(dragged)) {
    return null;
  }
  if (draggedHandle === overHandle) {
    return null;
  }
  if (inSubtree(items, overHandle, draggedHandle)) {
    return null;
  }

  let parent: string | null;
  if (where === "inside") {
    parent = overHandle;
  } else {
    parent = over.parent ?? null;
    if (!parent) {
      return null;
    }
  }

  const sibs = siblings(items, parent, draggedHandle);
  let order: number;
  if (where === "inside") {
    order = sibs.length;
  } else {
    const idx = sibs.indexOf(overHandle);
    if (idx < 0) {
      return null;
    }
    order = where === "before" ? idx : idx + 1;
  }

  if ((dragged.parent ?? null) === parent) {
    const cur = items
      .filter((i) => (i.parent ?? null) === parent)
      .sort((a, b) => a.order - b.order)
      .findIndex((i) => i.handle === draggedHandle);
    if (cur === order) {
      return null;
    }
  }

  return { parent, order };
}
