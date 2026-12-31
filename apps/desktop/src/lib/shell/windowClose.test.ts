/**
 * LOCKED PRODUCT CONTRACT — title-bar close (X)
 *
 * Required outcomes. Do not rewrite these to match a helper's internals
 * unless the product rule itself changes:
 *
 * - X always proceeds. A failed or hung save must not veto close.
 * - Close still attempts to release the universe (universe_close IPC).
 * - A hung release must not throw out of the close path.
 * - CloseRequested must return without awaiting IPC. Awaiting invoke
 *   there deadlocks Tauri's event loop: Rust can drop the session
 *   ("No universe open") while the window stays up.
 * - preventDefault may *defer* close only if destroy() always follows.
 *
 * Do not delete or skip this file to land a UI refactor.
 */
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { afterDelay, beginCloseRequested, prepareWindowClose } from "./windowClose";

describe("window close must not leave the universe locked", () => {
  it("still releases the universe when save reports failure", async () => {
    let released = false;
    await prepareWindowClose({
      saveNow: async () => false,
      closeUniverse: async () => {
        released = true;
      },
    });
    expect(released).toBe(true);
  });

  it("still releases the universe when save never returns", async () => {
    let released = false;
    await prepareWindowClose({
      timeoutMs: 20,
      saveNow: () => new Promise(() => {}),
      closeUniverse: async () => {
        released = true;
      },
    });
    expect(released).toBe(true);
  });

  it("does not throw when universe_close never returns", async () => {
    await expect(
      prepareWindowClose({
        timeoutMs: 20,
        saveNow: async () => true,
        closeUniverse: () => new Promise(() => {}),
      }),
    ).resolves.toBeDefined();
  });
});

describe("CloseRequested must not await IPC", () => {
  it("prevents default and returns without starting IPC", () => {
    const calls: string[] = [];
    beginCloseRequested(
      {
        preventDefault: () => {
          calls.push("prevent");
        },
      },
      {
        closeUniverse: async () => {
          calls.push("close");
        },
        destroyWindow: async () => {
          calls.push("destroy");
        },
        defer: () => {
          calls.push("defer-queued");
        },
      },
    );
    expect(calls).toEqual(["prevent", "defer-queued"]);
  });

  it("destroys the window after deferred cleanup", async () => {
    const order: string[] = [];
    beginCloseRequested(
      { preventDefault: () => {} },
      {
        closeUniverse: async () => {
          order.push("close");
        },
        destroyWindow: async () => {
          order.push("destroy");
        },
        defer: (fn) => fn(),
      },
    );
    expect(order).toEqual([]);
    await new Promise<void>((r) => {
      afterDelay(0, r);
    });
    expect(order).toEqual(["close", "destroy"]);
  });

  it("still destroys when universe_close never returns", async () => {
    let destroyed = false;
    beginCloseRequested(
      { preventDefault: () => {} },
      {
        timeoutMs: 20,
        closeUniverse: () => new Promise(() => {}),
        destroyWindow: async () => {
          destroyed = true;
        },
        defer: (fn) => fn(),
      },
    );
    await new Promise<void>((r) => {
      afterDelay(50, r);
    });
    expect(destroyed).toBe(true);
  });

  it("still destroys when save reports failure", async () => {
    let destroyed = false;
    beginCloseRequested(
      { preventDefault: () => {} },
      {
        saveNow: async () => false,
        closeUniverse: async () => {},
        destroyWindow: async () => {
          destroyed = true;
        },
        defer: (fn) => fn(),
      },
    );
    await new Promise<void>((r) => {
      afterDelay(0, r);
    });
    expect(destroyed).toBe(true);
  });

  it("WritingWindow CloseRequested defers close then destroy without awaiting IPC in the handler", () => {
    const src = readFileSync(resolve("src/WritingWindow.svelte"), "utf8");
    const start = src.indexOf("onCloseRequested");
    expect(start).toBeGreaterThan(-1);
    const slice = src.slice(start, start + 1200);
    expect(slice).toMatch(/beginCloseRequested/);
    expect(slice).toMatch(/destroyWindow/);
    expect(slice).toMatch(/universeClose/);
    expect(slice).not.toMatch(/onCloseRequested\(\s*async/);
    expect(slice).not.toMatch(/await prepareWindowClose/);
    expect(slice).not.toMatch(/await universeClose/);
  });

  it("capabilities allow Window.destroy so deferred close can finish", () => {
    const dir = resolve("src-tauri/capabilities");
    const files = readdirSync(dir).filter((name) => name.endsWith(".json"));
    expect(files.length).toBeGreaterThan(0);
    for (const name of files) {
      const cap = readFileSync(resolve(dir, name), "utf8");
      expect(cap).toMatch(/core:window:allow-destroy/);
    }
  });
});
