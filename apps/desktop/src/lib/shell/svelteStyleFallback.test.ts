import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { compile } from "svelte/compiler";
import {
  compileDevStyle,
  hasCompiledCss,
  readStyleSource,
  svelteStyleFilename,
} from "../../../vite/svelteStyleFallback";

const desktopRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

describe("svelte style cache fallback", () => {
  it("recognizes a style virtual module and ignores the component itself", () => {
    const file = path.join(desktopRoot, "src/WritingWindow.svelte");
    expect(svelteStyleFilename(`${file}?svelte&type=style&lang.css`)).toBe(file);
    expect(svelteStyleFilename(file)).toBeNull();
  });

  it("steps aside only when the upstream style cache already holds the CSS", () => {
    expect(hasCompiledCss({ meta: { svelte: { css: { code: ".a{}" } } } })).toBe(true);
    expect(hasCompiledCss({ meta: { svelte: {} } })).toBe(false);
    expect(hasCompiledCss({ meta: {} })).toBe(false);
    expect(hasCompiledCss(null)).toBe(false);
  });

  it("returns null when the component file is gone", () => {
    expect(readStyleSource(path.join(desktopRoot, "src/lib/export/PublishPane.svelte"))).toBeNull();
  });

  it("compiles WritingWindow layout rules when the style cache is empty", () => {
    const file = path.join(desktopRoot, "src/WritingWindow.svelte");
    const source = fs.readFileSync(file, "utf8");
    const css = compileDevStyle(source, file);
    expect(css).toMatch(/\.workspace\.svelte-[a-zA-Z0-9_-]+/);
    expect(css).toContain("position: fixed");
    expect(css).toContain("bottom: 0");
    expect(css).not.toContain("<script");
    const scope = css?.match(/svelte-[a-zA-Z0-9_-]+/)?.[0];
    const withScope = source.replace(/<style\b[^>]*>[\s\S]*?<\/style>/g, (block) =>
      block.replace("</style>", " *{}\n</style>"),
    );
    const js = compile(withScope, {
      filename: file,
      generate: "client",
      css: "external",
      dev: true,
    }).js.code;
    expect(js).toContain(scope);
  });

  it("pins the launch frame to the window", () => {
    const css = fs.readFileSync(path.join(desktopRoot, "src/app.css"), "utf8");
    expect(css).toMatch(/html,\s*body,\s*#app\s*\{[^}]*position:\s*fixed/);
    const library = fs.readFileSync(
      path.join(desktopRoot, "src/lib/shell/Switcher.svelte"),
      "utf8",
    );
    expect(library).not.toContain("100vh");
    expect(library).toContain("height: 100%");
  });
});
