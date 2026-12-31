/**
 * Attribution report roll-up (`docs/addressing-ai.md` § Visibility). Rust
 * returns words, surviving scalars, and entered scalars per tracked scene;
 * this folds them up the outline the webview already has, so a chapter, an
 * act, and the book each get a breakdown. No scene text is involved.
 */

import type { AttributionReport, AttributionSource, ItemDto } from "../ipc";
import { SOURCE_ORDER } from "../cm/sources";

export type SourceRow = { source: AttributionSource; words: number };

export type Agg = {
  words: Map<AttributionSource, number>;
  surviving: Map<AttributionSource, number>;
  entered: Map<AttributionSource, number>;
  /** Scenes whose body changed outside this device's log (counted as imported). */
  stale: number;
  /** Words in scenes this device has never tracked (counted as imported). */
  untrackedWords: number;
};

function empty(): Agg {
  return { words: new Map(), surviving: new Map(), entered: new Map(), stale: 0, untrackedWords: 0 };
}

function bump(map: Map<AttributionSource, number>, source: AttributionSource, n: number) {
  if (n > 0) {
    map.set(source, (map.get(source) ?? 0) + n);
  }
}

function merge(into: Agg, from: Agg) {
  for (const [s, n] of from.words) bump(into.words, s, n);
  for (const [s, n] of from.surviving) bump(into.surviving, s, n);
  for (const [s, n] of from.entered) bump(into.entered, s, n);
  into.stale += from.stale;
  into.untrackedWords += from.untrackedWords;
}

/**
 * Breakdown for every item, keyed by handle. A manuscript file with no span
 * map counts its saved nwx words as imported: that is what the app records
 * the first time it sees the file.
 */
export function rollupReport(items: readonly ItemDto[], report: AttributionReport | null): Map<string, Agg> {
  const byHandle = new Map((report?.files ?? []).map((f) => [f.handle, f]));
  const kids = new Map<string | null, ItemDto[]>();
  for (const item of items) {
    const parent = item.parent ?? null;
    kids.set(parent, [...(kids.get(parent) ?? []), item]);
  }
  const out = new Map<string, Agg>();
  const seen = new Set<string>();
  const visit = (item: ItemDto): Agg => {
    const done = out.get(item.handle);
    if (done) {
      return done;
    }
    const agg = empty();
    if (seen.has(item.handle)) {
      return agg;
    }
    seen.add(item.handle);
    if (item.itemType === "FILE") {
      const file = byHandle.get(item.handle);
      if (file) {
        for (const w of file.words) bump(agg.words, w.source, w.words);
        for (const c of file.scalars) bump(agg.surviving, c.source, c.scalars);
        for (const c of file.entered) bump(agg.entered, c.source, c.scalars);
        if (file.stale) agg.stale += 1;
      } else if ((item.wordCount ?? 0) > 0) {
        bump(agg.words, "imported", item.wordCount ?? 0);
        agg.untrackedWords += item.wordCount ?? 0;
      }
    }
    for (const child of kids.get(item.handle) ?? []) {
      merge(agg, visit(child));
    }
    out.set(item.handle, agg);
    return agg;
  };
  for (const item of items) {
    visit(item);
  }
  return out;
}

/** Book total: every Novel root. */
export function bookAgg(items: readonly ItemDto[], rolled: Map<string, Agg>): Agg {
  const agg = empty();
  for (const item of items) {
    if (item.itemType === "ROOT" && item.class === "NOVEL") {
      const row = rolled.get(item.handle);
      if (row) merge(agg, row);
    }
  }
  return agg;
}

export function wordRows(agg: Agg): SourceRow[] {
  return SOURCE_ORDER.filter((s) => (agg.words.get(s) ?? 0) > 0).map((source) => ({
    source,
    words: agg.words.get(source) ?? 0,
  }));
}

export function totalWords(agg: Agg): number {
  let n = 0;
  for (const v of agg.words.values()) n += v;
  return n;
}

/**
 * Share of what entered under `source` that is still there, 0–100, or null
 * when nothing entered under it.
 */
export function unchangedPct(agg: Agg, source: AttributionSource): number | null {
  const entered = agg.entered.get(source) ?? 0;
  if (entered === 0) {
    return null;
  }
  const surviving = Math.min(agg.surviving.get(source) ?? 0, entered);
  return Math.round((surviving / entered) * 100);
}
