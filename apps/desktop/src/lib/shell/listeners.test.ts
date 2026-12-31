import { describe, expect, it, vi } from "vitest";
import { listenerBag, type Unlisten } from "./listeners";

function deferred() {
  let resolve!: (off: Unlisten) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<Unlisten>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** Let settled promise callbacks run. */
const flush = () => Promise.resolve().then(() => Promise.resolve());

describe("listenerBag", () => {
  it("removes a listener registered before dispose, once", async () => {
    const bag = listenerBag();
    const off = vi.fn();
    bag.add(Promise.resolve(off));
    await flush();
    bag.dispose();
    bag.dispose();
    expect(off).toHaveBeenCalledTimes(1);
  });

  it("removes a listener whose registration finishes after dispose", async () => {
    const bag = listenerBag();
    const late = deferred();
    const off = vi.fn();
    bag.add(late.promise);
    bag.dispose();
    expect(off).not.toHaveBeenCalled();
    late.resolve(off);
    await flush();
    expect(off).toHaveBeenCalledTimes(1);
  });

  it("ignores a registration that fails", async () => {
    const bag = listenerBag();
    const failed = deferred();
    const off = vi.fn();
    bag.add(failed.promise);
    bag.add(Promise.resolve(off));
    failed.reject(new Error("no event bus"));
    await flush();
    expect(() => bag.dispose()).not.toThrow();
    expect(off).toHaveBeenCalledTimes(1);
  });
});
