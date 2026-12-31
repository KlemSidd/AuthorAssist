/** How to leave a document when switching the visible editor. */
export type LeavePlan = "clean" | "flush" | "keep-hidden";

/**
 * Frozen dirty buffers stay in the hidden host (jobs skip autosave).
 * Non-frozen dirty must flush with expected_hash before the next scene
 * is editable. Clean documents just hide.
 */
export function leavePlan(dirty: boolean, frozen: boolean): LeavePlan {
  if (!dirty) {
    return "clean";
  }
  if (frozen) {
    return "keep-hidden";
  }
  return "flush";
}

export function rememberOpen(open: string[], rel: string | null): string[] {
  if (!rel || open.includes(rel)) {
    return open;
  }
  return [...open, rel];
}

export function forgetOpen(open: string[], rel: string | null): string[] {
  if (!rel) {
    return open;
  }
  return open.filter((r) => r !== rel);
}
