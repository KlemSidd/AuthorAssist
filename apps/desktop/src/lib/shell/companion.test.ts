/**
 * Phone / Chrome OS companion layout (issue #18).
 *
 * Narrow viewports stack the outline above the editor. Chromebook keyboards
 * still get the menubar. Touch targets grow.
 */
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

function src(rel: string) {
  return readFileSync(resolve(rel), "utf8");
}

describe("companion layout", () => {
  it("stacks nav and drawer under 720px", () => {
    const app = src("src/WritingWindow.svelte");
    expect(app).toContain("@media (max-width: 720px)");
    expect(app).toContain("flex-direction: column");
    expect(app).toContain("min-height: 2.4rem");
  });

  it("keeps git2-only on Android (no system git spawn)", () => {
    const git = src("../../crates/git-sync/src/lib.rs");
    expect(git).toContain("no system git on Android");
    expect(git).toContain('target_os = "android"');
  });

  it("checks in a Tauri Android project", () => {
    const manifest = src("src-tauri/gen/android/app/src/main/AndroidManifest.xml");
    expect(manifest).toContain("android.permission.INTERNET");
    const gradle = src("src-tauri/gen/android/app/build.gradle.kts");
    expect(gradle).toContain('applicationId = "io.authorassist.desktop"');
  });

  it("declares android on every window capability (Tauri platform ids)", () => {
    const dir = resolve("src-tauri/capabilities");
    const files = readdirSync(dir).filter((name) => name.endsWith(".json"));
    expect(files.length).toBeGreaterThan(0);
    expect(files).not.toContain("default.json");
    for (const name of files) {
      const cap = readFileSync(resolve(dir, name), "utf8");
      expect(cap).toContain('"android"');
      expect(cap).toContain('"macOS"');
      expect(cap).not.toContain('"macos"');
    }
  });
});
