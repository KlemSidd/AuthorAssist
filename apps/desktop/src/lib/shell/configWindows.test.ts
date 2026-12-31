/**
 * Config windows (issue #27): native child windows, not the writing drawer.
 */
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { CONFIG_KINDS, isConfigKind, parseConfigSearch } from "./configWindows";

function src(rel: string) {
  return readFileSync(resolve(rel), "utf8");
}

describe("config window query", () => {
  it("parses aaWindow kinds and pane", () => {
    expect(parseConfigSearch("?aaWindow=settings&pane=flags")).toEqual({
      kind: "settings",
      pane: "flags",
    });
    expect(parseConfigSearch("aaWindow=diagnostics")).toEqual({
      kind: "diagnostics",
      pane: null,
    });
    expect(parseConfigSearch("")).toEqual({ kind: null, pane: null });
    expect(parseConfigSearch("?aaWindow=inbox")).toEqual({ kind: null, pane: null });
    expect(parseConfigSearch("?aaWindow=export")).toEqual({ kind: "export", pane: null });
    expect(parseConfigSearch("?aaWindow=import")).toEqual({ kind: "import", pane: null });
    expect(parseConfigSearch("?aaWindow=publish")).toEqual({ kind: null, pane: null });
  });

  it("accepts only the three config labels", () => {
    for (const k of CONFIG_KINDS) {
      expect(isConfigKind(k)).toBe(true);
    }
    expect(isConfigKind("main")).toBe(false);
    expect(isConfigKind("settings")).toBe(true);
    expect(isConfigKind("export")).toBe(false);
  });
});

describe("child windows do not boot the writing shell", () => {
  it("main mounts one pane and does not subscribe to replica events", () => {
    const main = src("src/main.ts");
    expect(main).toContain('await import("./WritingWindow.svelte")');
    expect(main).toContain('await import("./lib/settings/ConfigShell.svelte")');
    expect(main).toContain('await import("./lib/export/ExportPane.svelte")');
    expect(main).toContain('await import("./lib/export/ImportPane.svelte")');
    expect(main).not.toContain("PublishPane");
    expect(main).not.toContain("listen(");
    expect(main).not.toContain("universeListRecents");
  });

  it("only the writing window subscribes, and it unsubscribes", () => {
    const writing = src("src/WritingWindow.svelte");
    expect(writing).toContain('listen<FsChanged>("fs:changed"');
    expect(writing).toContain('listen<JobEvent>("job:event"');
    expect(writing).toContain("unlistenFs.then");
    expect(writing).toContain("unlistenJob.then");
    expect(writing).not.toContain("parseConfigSearch");
    expect(writing).toContain("NavTree");
  });
});

describe("writing window does not use a settings drawer", () => {
  it("Tools menu opens native config windows", () => {
    const app = src("src/WritingWindow.svelte");
    expect(app).toContain("openConfigWindow");
    expect(app).not.toContain('togglePanel("settings")');
    expect(app).not.toContain('panel === "settings"');
  });

  it("gives each window its own capability and create permission only to main", () => {
    const dir = resolve("src-tauri/capabilities");
    const files = readdirSync(dir).filter((name) => name.endsWith(".json"));
    const byName = Object.fromEntries(
      files.map((name) => [name, readFileSync(resolve(dir, name), "utf8")]),
    );
    for (const label of ["main", "settings", "diagnostics", "sync-config", "export", "import"]) {
      const cap = byName[`${label}.json`];
      expect(cap, label).toBeTruthy();
      expect(cap).toContain(`"${label}"`);
      expect(cap).toContain("core:window:allow-destroy");
    }
    expect(byName["main.json"]).toContain("core:webview:allow-create-webview-window");
    for (const label of ["settings", "diagnostics", "sync-config", "export", "import"]) {
      expect(byName[`${label}.json`]).not.toContain("core:webview:allow-create-webview-window");
    }
  });

  it("Destroyed releases locks only for the main window", () => {
    const lib = src("src-tauri/src/lib.rs");
    expect(lib).toContain("WindowEvent::Destroyed");
    expect(lib).toContain("aa_engine::window_closed");
    expect(lib).toContain('label() != "main"');
    // The engine's teardown is the same lock release as the universe_close command.
    const engine = src("../../crates/aa-engine/src/lib.rs");
    expect(engine).toMatch(/pub fn window_closed[\s\S]*close_open_universe/);
  });
});
