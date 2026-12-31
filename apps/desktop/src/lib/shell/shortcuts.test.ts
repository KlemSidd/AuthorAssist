import { describe, expect, it } from "vitest";
import { boundShortcuts, shortcutById, shortcutLabelKeys, shortcuts } from "./shortcuts";

/** Keys CodeMirror or the browser already own. The app must not register them. */
const leftToEditor = ["mod+z", "mod+y", "mod+shift+z", "mod+f", "mod+a", "mod+c", "mod+x", "mod+v"];

describe("shortcut map", () => {
  it("binds the desktop actions and leaves the editor chords unbound", () => {
    expect(boundShortcuts().map((item) => [item.id, item.keys])).toEqual([
      ["commandPalette", "mod+k"],
      ["books", "mod+1"],
      ["compendium", "mod+2"],
      ["inbox", "mod+3"],
      ["board", "mod+4"],
      ["storyChat", "mod+5"],
      ["focus", "mod+\\"],
      ["sync", "mod+shift+s"],
      ["settings", "mod+,"],
    ]);
    expect(shortcuts.filter((item) => !item.bind).map((item) => item.id)).toEqual([
      "undo",
      "redo",
      "find",
      "bold",
      "italic",
      "comment",
      "body",
      "heading1",
      "heading2",
      "heading3",
      "heading4",
    ]);
  });

  it("keeps one chord per action, and leaves undo, find, and the clipboard alone", () => {
    const keys = shortcuts.flatMap((item) => [item.keys, item.appleKeys].filter(Boolean));
    expect(new Set(keys).size).toBe(keys.length);
    const bound = new Set(boundShortcuts().flatMap((item) => [item.keys, item.appleKeys].filter(Boolean)));
    for (const key of leftToEditor) {
      expect(bound.has(key)).toBe(false);
    }
  });

  it("matches the editor's format keymap", async () => {
    const { FORMAT_KEYS } = await import("../cm/format");
    const listed = shortcuts.filter((item) => !item.bind).map((item) => item.keys);
    for (const { key } of FORMAT_KEYS) {
      expect(listed).toContain(key.toLowerCase().replace(/-/g, "+"));
    }
  });

  it("shows macOS redo as Cmd+Shift+Z and Ctrl+Y elsewhere", () => {
    const redo = shortcutById("redo");
    expect(shortcutLabelKeys(redo, true)).toBe("mod+shift+z");
    expect(shortcutLabelKeys(redo, false)).toBe("mod+y");
    expect(shortcutLabelKeys(shortcutById("undo"), true)).toBe("mod+z");
  });
});
