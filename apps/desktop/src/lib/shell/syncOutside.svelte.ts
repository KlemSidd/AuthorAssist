/**
 * The only `$effect`. Sync with an outside system: a media query, CodeMirror,
 * or a load that follows a prop. Derive a value inline. Handle a user action
 * in the event handler.
 */
export function syncOutside(run: () => void | (() => void)): void {
  $effect(run);
}
