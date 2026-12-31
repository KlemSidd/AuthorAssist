const EDITABLE = "input, textarea, select, [contenteditable]:not([contenteditable='false'])";

/**
 * Native webview menus include Inspect Element, which opens DevTools and
 * breaks the writing UI. Block them except on real edit fields (copy/paste).
 *
 * Custom menus (NavTree) still work: they listen on the target and draw
 * our own menu after this preventDefault.
 */
export function shouldBlockNativeContextMenu(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) {
    return true;
  }
  return !target.closest(EDITABLE);
}

export function onNativeContextMenu(event: Event): void {
  if (shouldBlockNativeContextMenu(event.target)) {
    event.preventDefault();
  }
}
