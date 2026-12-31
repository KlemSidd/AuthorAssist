/**
 * A closing window always closes (`windowClose.test.ts`), so fields that wait
 * for the writer's choice cannot be saved then. They stay in this install's
 * webview storage until the universe opens again. One sheet is open at a time,
 * so one copy per universe is enough.
 */
import type { CompendiumRead } from "../ipc";

const key = (universeId: string) => `aa-unsaved-sheet:${universeId}`;

/** Keep this copy, or forget the last one when everything is saved. */
export function keepUnsavedSheet(universeId: string, copy: CompendiumRead | null): void {
  try {
    if (copy) {
      localStorage.setItem(key(universeId), JSON.stringify(copy));
    } else {
      localStorage.removeItem(key(universeId));
    }
  } catch {
    /* storage is full or off */
  }
}

/** The copy the last window kept. It is handed over once. */
export function takeUnsavedSheet(universeId: string): CompendiumRead | null {
  try {
    const raw = localStorage.getItem(key(universeId));
    localStorage.removeItem(key(universeId));
    const copy = raw ? (JSON.parse(raw) as Partial<CompendiumRead>) : null;
    return copy?.entry?.id && copy.entry.nwd && copy.entryHash ? (copy as CompendiumRead) : null;
  } catch {
    return null;
  }
}
