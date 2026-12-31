/**
 * Word totals for the open book: scene, chapter, act, and book. Built from
 * the per-file `wordCount` already saved in `nwProject.nwx`, so no scene
 * body is read. The open scene's live count replaces its saved one, so the
 * totals move while the writer types.
 */

import type { ItemDto } from "../ipc";

export type LiveCount = { handle: string; words: number } | null;

export type WordTotals = {
  /** Words in this item and everything under it, by handle. */
  byHandle: Map<string, number>;
  /** Words under the book's Novel root (manuscript only, not notes or trash). */
  book: number;
};

function ownWords(item: ItemDto, live: LiveCount): number {
  if (item.itemType !== "FILE") {
    return 0;
  }
  if (live && live.handle === item.handle) {
    return live.words;
  }
  return item.wordCount ?? 0;
}

export function wordTotals(items: ItemDto[], live: LiveCount = null): WordTotals {
  const kids = new Map<string | null, ItemDto[]>();
  for (const item of items) {
    const parent = item.parent ?? null;
    const list = kids.get(parent);
    if (list) {
      list.push(item);
    } else {
      kids.set(parent, [item]);
    }
  }
  const byHandle = new Map<string, number>();
  const seen = new Set<string>();
  const total = (item: ItemDto): number => {
    const known = byHandle.get(item.handle);
    if (known !== undefined) {
      return known;
    }
    if (seen.has(item.handle)) {
      return 0;
    }
    seen.add(item.handle);
    let sum = ownWords(item, live);
    for (const child of kids.get(item.handle) ?? []) {
      sum += total(child);
    }
    byHandle.set(item.handle, sum);
    return sum;
  };
  let book = 0;
  for (const item of items) {
    const n = total(item);
    if (item.itemType === "ROOT" && item.class === "NOVEL") {
      book += n;
    }
  }
  return { byHandle, book };
}

function ancestors(items: ItemDto[], handle: string): ItemDto[] {
  const byHandle = new Map(items.map((item) => [item.handle, item]));
  const out: ItemDto[] = [];
  let at = byHandle.get(handle);
  const seen = new Set<string>();
  while (at && !seen.has(at.handle)) {
    seen.add(at.handle);
    out.push(at);
    at = at.parent ? byHandle.get(at.parent) : undefined;
  }
  return out;
}

/** The chapter (H2 file) the item belongs to: itself or the nearest H2 above it. */
export function chapterOf(items: ItemDto[], handle: string): ItemDto | null {
  return ancestors(items, handle).find((i) => i.itemType === "FILE" && i.heading === "H2") ?? null;
}

/** The act (folder in the manuscript) the item belongs to, if any. */
export function actOf(items: ItemDto[], handle: string): ItemDto | null {
  return ancestors(items, handle).find((i) => i.itemType === "FOLDER") ?? null;
}

export function formatWords(n: number): string {
  return n.toLocaleString("en-US");
}
