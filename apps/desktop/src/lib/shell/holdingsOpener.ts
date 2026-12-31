let opener: HTMLElement | null = null;

function canTakeFocus(node: HTMLElement): boolean {
  return node.matches("button, a[href], input, select, textarea, [tabindex]");
}

/** Remember the outline control that opened Holdings, so the dialog can return there. */
export function rememberHoldingsOpener(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) {
    opener = null;
    return;
  }
  if (!canTakeFocus(target)) {
    target.tabIndex = -1;
  }
  opener = target;
}

export function holdingsReturnFocus(): HTMLElement {
  if (opener?.isConnected) {
    return opener;
  }
  return document.body;
}
