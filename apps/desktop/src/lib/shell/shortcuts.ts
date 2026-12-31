/**
 * One desktop chord list. Menus and the command palette read it. The app
 * registers rows with `bind`. Undo, redo, and find stay on the list so the
 * Edit menu and the palette show CodeMirror's chords, and the app does not
 * register a second handler for them. The formatting chords (bold, italic,
 * headings, ...) are the editor keymap in `cm/format.ts`, listed here for the
 * same reason. The command palette chord is safe in
 * the editor. The collision record is the comment on issue #219.
 *
 * `keys` uses the UI SDK form: `mod` is Command on Apple platforms and
 * Control elsewhere.
 */
export type ShortcutDef = {
  id: string;
  action: string;
  keys: string;
  /** When the macOS chord differs. Redo is Cmd+Shift+Z there and Ctrl+Y elsewhere. */
  appleKeys?: string;
  /** False leaves the key with CodeMirror or the browser. */
  bind: boolean;
  /** The app action runs while a CodeMirror editor or a text field is focused. */
  runsWhileTyping: boolean;
};

export const shortcuts: readonly ShortcutDef[] = [
  {
    id: "commandPalette",
    action: "Command palette",
    keys: "mod+k",
    bind: true,
    runsWhileTyping: true,
  },
  { id: "books", action: "Editor", keys: "mod+1", bind: true, runsWhileTyping: true },
  { id: "compendium", action: "Compendium", keys: "mod+2", bind: true, runsWhileTyping: true },
  { id: "inbox", action: "Inbox", keys: "mod+3", bind: true, runsWhileTyping: true },
  { id: "board", action: "Board", keys: "mod+4", bind: true, runsWhileTyping: true },
  { id: "storyChat", action: "Story chat", keys: "mod+5", bind: true, runsWhileTyping: true },
  { id: "focus", action: "Focus", keys: "mod+\\", bind: true, runsWhileTyping: true },
  { id: "sync", action: "Sync actions", keys: "mod+shift+s", bind: true, runsWhileTyping: true },
  { id: "settings", action: "Settings", keys: "mod+,", bind: true, runsWhileTyping: true },
  { id: "undo", action: "Undo", keys: "mod+z", bind: false, runsWhileTyping: false },
  {
    id: "redo",
    action: "Redo",
    keys: "mod+y",
    appleKeys: "mod+shift+z",
    bind: false,
    runsWhileTyping: false,
  },
  { id: "find", action: "Find", keys: "mod+f", bind: false, runsWhileTyping: false },
  { id: "bold", action: "Bold", keys: "mod+b", bind: false, runsWhileTyping: false },
  { id: "italic", action: "Italic", keys: "mod+i", bind: false, runsWhileTyping: false },
  { id: "comment", action: "Comment", keys: "mod+/", bind: false, runsWhileTyping: false },
  { id: "body", action: "Body text", keys: "mod+alt+0", bind: false, runsWhileTyping: false },
  { id: "heading1", action: "Title heading", keys: "mod+alt+1", bind: false, runsWhileTyping: false },
  { id: "heading2", action: "Chapter heading", keys: "mod+alt+2", bind: false, runsWhileTyping: false },
  { id: "heading3", action: "Scene heading", keys: "mod+alt+3", bind: false, runsWhileTyping: false },
  { id: "heading4", action: "Section heading", keys: "mod+alt+4", bind: false, runsWhileTyping: false },
];

export function shortcutById(id: string): ShortcutDef {
  const row = shortcuts.find((item) => item.id === id);
  if (!row) {
    throw new Error(`unknown shortcut ${id}`);
  }
  return row;
}

/** The string `formatShortcut` should show for this platform. */
export function shortcutLabelKeys(row: ShortcutDef, apple: boolean): string {
  if (apple && row.appleKeys) {
    return row.appleKeys;
  }
  return row.keys;
}

export function boundShortcuts(): readonly ShortcutDef[] {
  return shortcuts.filter((item) => item.bind);
}
