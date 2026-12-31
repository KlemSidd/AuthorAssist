import fs from "node:fs";
import { compile } from "svelte/compiler";
import type { Plugin } from "vite";

/**
 * Dev-only stand-in for vite-plugin-svelte's style cache.
 *
 * The plugin serves `*.svelte?svelte&type=style&lang.css` from a cache filled
 * when the component's JS is compiled. If the stylesheet is requested first
 * (a cold WebKit cache, or a slow compile such as WritingWindow), that cache
 * is empty and Vite reads the `.svelte` file as CSS. The style block is then
 * swallowed and the writing window lays out at its content height.
 *
 * On that miss, compile the same dev stylesheet. This plugin runs before the
 * upstream loader (`enforce: "pre"`) and steps aside when the upstream cache
 * already holds the stylesheet, so the upstream loader never reaches its
 * "failed to load virtual css module" warning on a cold start. Plugin 7 leaves `cssHash` to
 * Svelte, which hashes the absolute filename (`svelte-…`). Do not set a
 * custom hash here or the fallback class will not match the compiled
 * component. The plugin still appends ` *{}` while HMR is on so every element
 * receives that class. When the component file is gone, the stylesheet is empty.
 */

export function svelteStyleFilename(id: string): string | null {
  const file = id.split("?", 1)[0];
  if (!file.endsWith(".svelte")) {
    return null;
  }
  const query = new URLSearchParams(id.split("?")[1] ?? "");
  if (!query.has("svelte") || query.get("type") !== "style") {
    return null;
  }
  return file;
}

/** Source of a style virtual module, or null when that component is gone. */
export function readStyleSource(filename: string): string | null {
  try {
    return fs.readFileSync(filename, "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") {
      return null;
    }
    throw error;
  }
}

export function compileDevStyle(source: string, filename: string): string | null {
  // vite-plugin-svelte appends ` *{}` in dev so every element receives the
  // scope class. Match that or the served CSS drifts from the JS compile.
  const withScope = source.replace(/<style\b[^>]*>[\s\S]*?<\/style>/g, (block) =>
    block.replace("</style>", " *{}\n</style>"),
  );
  const compiled = compile(withScope, {
    filename,
    generate: "client",
    css: "external",
    dev: true,
  });
  const css = compiled.css?.code?.trim();
  return css ? compiled.css.code : null;
}

/** True when vite-plugin-svelte already holds compiled CSS for this component. */
export function hasCompiledCss(info: { meta?: Record<string, unknown> } | null | undefined): boolean {
  const svelte = info?.meta?.svelte as { css?: unknown } | undefined;
  return Boolean(svelte?.css);
}

export function svelteStyleCacheFallback(): Plugin {
  return {
    name: "svelte-style-cache-fallback",
    apply: "serve",
    enforce: "pre",
    async load(id) {
      const filename = svelteStyleFilename(id);
      if (!filename) {
        return null;
      }
      // Same lookup as the upstream loader: the bare filename, then the
      // resolved id (which may carry a `?v=` suffix).
      if (hasCompiledCss(this.getModuleInfo(filename))) {
        return null;
      }
      const resolved = await this.resolve(filename);
      if (resolved?.id && hasCompiledCss(this.getModuleInfo(resolved.id))) {
        return null;
      }
      const source = readStyleSource(filename);
      if (source == null) {
        return "";
      }
      const css = compileDevStyle(source, filename);
      // A component without a style block still needs an answer here, or the
      // upstream loader runs and warns about the empty cache.
      return css ?? "";
    },
  };
}
