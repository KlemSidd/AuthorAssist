/** One outline row. Enough to place a scene under its chapter. */
export type OutlineRow = {
  handle: string;
  parent?: string | null;
  order: number;
  itemType: string;
  class: string;
  heading?: string | null;
  name: string;
};

/**
 * Where a scene file sits in the outline, for the story line.
 * The stored scene clock stays the book-wide `sceneOrder`.
 * An H2 is the chapter. An H3 under it is scene 1, 2, 3 of that chapter.
 */
export function scenePlaceLabel(items: OutlineRow[], handle: string): string | null {
  const byHandle = new Map(items.map((item) => [item.handle, item]));
  const trash = new Set<string>();

  function markTrash(id: string) {
    if (trash.has(id)) {
      return;
    }
    trash.add(id);
    for (const item of items) {
      if ((item.parent ?? null) === id) {
        markTrash(item.handle);
      }
    }
  }

  for (const item of items) {
    if (item.class === "TRASH") {
      markTrash(item.handle);
    }
  }

  const item = byHandle.get(handle);
  if (!item || trash.has(handle) || item.itemType !== "FILE") {
    return null;
  }

  function childrenOf(parent: string): OutlineRow[] {
    return items
      .filter((row) => (row.parent ?? null) === parent && !trash.has(row.handle))
      .sort((a, b) => a.order - b.order);
  }

  function chapterOf(start: OutlineRow): OutlineRow | null {
    let current: OutlineRow | undefined = start;
    const seen = new Set<string>();
    while (current && !seen.has(current.handle)) {
      seen.add(current.handle);
      if (current.itemType === "FILE" && current.heading === "H2") {
        return current;
      }
      const parentId: string | null = current.parent ?? null;
      current = parentId ? byHandle.get(parentId) : undefined;
    }
    return null;
  }

  function scenesUnder(chapterHandle: string): OutlineRow[] {
    const scenes: OutlineRow[] = [];
    const walk = (id: string) => {
      for (const child of childrenOf(id)) {
        if (child.itemType === "FILE" && child.heading === "H2") {
          continue;
        }
        if (child.itemType === "FILE" && child.heading === "H3") {
          scenes.push(child);
        }
        walk(child.handle);
      }
    };
    walk(chapterHandle);
    return scenes;
  }

  function looseScenes(): OutlineRow[] {
    const scenes: OutlineRow[] = [];
    const walk = (parent: string | null) => {
      const kids = items
        .filter((row) => (row.parent ?? null) === parent && !trash.has(row.handle))
        .sort((a, b) => a.order - b.order);
      for (const child of kids) {
        if (child.itemType === "FILE" && child.heading === "H3" && !chapterOf(child)) {
          scenes.push(child);
        }
        walk(child.handle);
      }
    };
    walk(null);
    return scenes;
  }

  if (item.heading === "H3") {
    const chapter = chapterOf(item);
    if (!chapter) {
      const index = looseScenes().findIndex((scene) => scene.handle === handle);
      return index < 0 ? null : `scene ${index + 1}`;
    }
    const index = scenesUnder(chapter.handle).findIndex((scene) => scene.handle === handle);
    if (index < 0) {
      return null;
    }
    const title = chapter.name.trim() || "chapter";
    return `scene ${index + 1} of ${title}`;
  }

  if (item.heading === "H2" && scenesUnder(item.handle).length === 0) {
    const title = item.name.trim() || "chapter";
    return `scene 1 of ${title}`;
  }

  return null;
}
