/**
 * Keep-mounted editor host (issue #9).
 *
 * Switching documents must not destroy EditorView. Frozen dirty stays in a
 * hidden host. Non-frozen dirty flushes before the next scene is editable.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { forgetOpen, leavePlan, rememberOpen } from "./keepMounted";

function src(rel: string) {
  return readFileSync(resolve(rel), "utf8");
}

describe("leavePlan", () => {
  it("hides a clean document without writing", () => {
    expect(leavePlan(false, false)).toBe("clean");
    expect(leavePlan(false, true)).toBe("clean");
  });

  it("flushes non-frozen dirty before the next scene is editable", () => {
    expect(leavePlan(true, false)).toBe("flush");
  });

  it("keeps frozen dirty in the hidden host", () => {
    expect(leavePlan(true, true)).toBe("keep-hidden");
  });
});

describe("open session list", () => {
  it("adds a rel once and drops it on trash", () => {
    const one = rememberOpen([], "books/a/content/aaaaaaaaaaaaa.nwd");
    const two = rememberOpen(one, "books/a/content/aaaaaaaaaaaaa.nwd");
    expect(two).toEqual(one);
    expect(forgetOpen(two, "books/a/content/aaaaaaaaaaaaa.nwd")).toEqual([]);
  });
});

describe("workspace keeps EditorHost mounted", () => {
  it("App does not destroy EditorHost when activeRel is empty", () => {
    const app = src("src/WritingWindow.svelte");
    expect(app).toContain("EditorWorkspace");
    expect(app).not.toMatch(/\{#if activeRel\}\s*<EditorHost/);
  });

  it("switching Books/Compendium workspaces does not {#if}-destroy EditorWorkspace", () => {
    const app = src("src/WritingWindow.svelte");
    expect(app).toContain("bind:this={editorHost}");
    expect(app).not.toContain("bind:this={compEditors}");
    expect(app).toContain("compSheet?.entry.nwd");
    const editorAt = app.indexOf("<EditorWorkspace");
    expect(editorAt).toBeGreaterThan(-1);
    const before = app.slice(0, editorAt);
    const lastWsIf = Math.max(
      before.lastIndexOf('{#if writingWs === "books"}'),
      before.lastIndexOf('{#if writingWs === "compendium"}'),
    );
    if (lastWsIf >= 0) {
      expect(before.lastIndexOf("{/if}")).toBeGreaterThan(lastWsIf);
    }
  });

  it("EditorWorkspace hides inactive hosts instead of {#if}-destroying them", () => {
    const pool = src("src/lib/cm/EditorWorkspace.svelte");
    expect(pool).toContain("{#each openRels as path (path)}");
    expect(pool).toContain("visible={path === activeRel && workspaceVisible}");
    expect(pool).toContain("rememberOpen(kept, activeRel)");
    expect(pool).not.toMatch(/\{#if path === activeRel\}/);
  });

  it("EditorHost measures again when shown after hide", () => {
    const host = src("src/lib/cm/EditorHost.svelte");
    expect(host).toContain("requestMeasure");
    expect(host).toContain("prepareSwitch");
  });
});
