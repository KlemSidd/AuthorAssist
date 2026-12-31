/** A Library change to the series shelves of one universe. */
export type SeriesAction =
  | { kind: "create"; name: string }
  | { kind: "rename"; seriesId: string; name: string }
  | { kind: "remove"; seriesId: string; name: string }
  /** `seriesId` null takes the book off every shelf; `index` null is the end. */
  | { kind: "place"; bookId: string; seriesId: string | null; index: number | null };
