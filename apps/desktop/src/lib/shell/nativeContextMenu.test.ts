/**
 * LOCKED PRODUCT CONTRACT — no webview Inspect Element
 *
 * The WebKit/Chromium context menu's Inspect Element opens DevTools and
 * breaks the writing UI. That must not be reachable from any pane
 * (Compendium, editor, tree, switcher).
 *
 * Do not delete or skip this file to land a UI refactor.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import {
  onNativeContextMenu,
  shouldBlockNativeContextMenu,
} from "./nativeContextMenu";

describe("native webview Inspect Element must not be reachable", () => {
  it("blocks the native menu on ordinary UI (compendium, tree, chrome)", () => {
    const pane = document.createElement("section");
    pane.className = "compendium";
    const btn = document.createElement("button");
    pane.append(btn);
    document.body.append(pane);
    expect(shouldBlockNativeContextMenu(btn)).toBe(true);
    expect(shouldBlockNativeContextMenu(pane)).toBe(true);
    pane.remove();
  });

  it("still allows the native menu on text fields for copy/paste", () => {
    const input = document.createElement("input");
    const textarea = document.createElement("textarea");
    const editable = document.createElement("div");
    editable.setAttribute("contenteditable", "true");
    const inner = document.createElement("span");
    editable.append(inner);
    document.body.append(input, textarea, editable);
    expect(shouldBlockNativeContextMenu(input)).toBe(false);
    expect(shouldBlockNativeContextMenu(textarea)).toBe(false);
    expect(shouldBlockNativeContextMenu(inner)).toBe(false);
    input.remove();
    textarea.remove();
    editable.remove();
  });

  it("preventDefault on blocked targets", () => {
    const btn = document.createElement("button");
    const event = new Event("contextmenu", { cancelable: true });
    Object.defineProperty(event, "target", { value: btn });
    onNativeContextMenu(event);
    expect(event.defaultPrevented).toBe(true);
  });

  it("does not preventDefault on editable targets", () => {
    const input = document.createElement("input");
    const event = new Event("contextmenu", { cancelable: true });
    Object.defineProperty(event, "target", { value: input });
    onNativeContextMenu(event);
    expect(event.defaultPrevented).toBe(false);
  });

  it("main.ts installs the capture-phase contextmenu block", () => {
    const src = readFileSync(resolve("src/main.ts"), "utf8");
    expect(src).toMatch(/onNativeContextMenu/);
    expect(src).toMatch(/contextmenu/);
  });

  it("webview inspector is off so Inspect Element is not in remaining menus", () => {
    const conf = readFileSync(resolve("src-tauri/tauri.conf.json"), "utf8");
    expect(conf).toMatch(/"devtools"\s*:\s*false/);
  });

  it("Svelte Vite inspector overlay is disabled", () => {
    const src = readFileSync(resolve("vite.config.ts"), "utf8");
    expect(src).toMatch(/inspector:\s*false/);
  });
});
