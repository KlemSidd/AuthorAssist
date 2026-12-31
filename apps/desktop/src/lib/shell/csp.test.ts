/**
 * Production CSP must not let the webview fetch arbitrary http(s).
 * LLM / git / remotes originate in Rust (`connect-src` is IPC only).
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

describe("Tauri CSP", () => {
  const conf = JSON.parse(readFileSync(resolve("src-tauri/tauri.conf.json"), "utf8")) as {
    app: {
      withGlobalTauri: boolean;
      security: {
        csp: Record<string, string> | null;
        assetProtocol?: { enable?: boolean; scope?: string[] };
      };
    };
    build: { devUrl: string };
  };

  it("is set (not null) and withGlobalTauri is false", () => {
    expect(conf.app.withGlobalTauri).toBe(false);
    expect(conf.app.security.csp).toBeTruthy();
    expect(typeof conf.app.security.csp).toBe("object");
  });

  it("connect-src is IPC only — no arbitrary http(s)", () => {
    const connect = conf.app.security.csp?.["connect-src"] ?? "";
    expect(connect).toMatch(/\bipc:/);
    expect(connect).toContain("http://ipc.localhost");
    for (const token of connect.split(/\s+/)) {
      expect(["http:", "https:", "*"]).not.toContain(token);
    }
  });

  it("default-src does not allow arbitrary http(s)", () => {
    const def = conf.app.security.csp?.["default-src"] ?? "";
    for (const token of def.split(/\s+/)) {
      expect(["http:", "https:", "*"]).not.toContain(token);
    }
  });

  it("documents Vite devUrl for tauri dev (CSP meta is production HTML only)", () => {
    expect(conf.build.devUrl).toBe("http://localhost:1420");
  });

  it("asset protocol is jailed to compendium images", () => {
    expect(conf.app.security.assetProtocol?.enable).toBe(true);
    const scope = conf.app.security.assetProtocol?.scope ?? [];
    expect(scope).toEqual([
      "$APPDATA/universes/**/compendium/**/*.png",
      "$APPDATA/universes/**/compendium/**/*.jpg",
      "$APPDATA/universes/**/compendium/**/*.jpeg",
      "$APPDATA/universes/**/compendium/**/*.webp",
      "$APPDATA/universes/**/compendium/**/*.gif",
    ]);
    expect(scope).not.toContain("$APPDATA/universes/**");
    for (const entry of scope) {
      expect(entry).not.toContain("chats/story");
    }
  });
});
