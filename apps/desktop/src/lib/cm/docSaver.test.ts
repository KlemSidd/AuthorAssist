/** Serialized editor saves (issue #481). */
import { describe, expect, it } from "vitest";
import { DocSaver, type DocWrite } from "./docSaver";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

type WriteCall = { text: string; expected: string; clearLock: boolean };

function fakeWrite() {
  const calls: WriteCall[] = [];
  const pending: ReturnType<typeof deferred<{ hash: string }>>[] = [];
  const write: DocWrite = (text, expected, clearLock) => {
    calls.push({ text, expected, clearLock });
    const gate = deferred<{ hash: string }>();
    pending.push(gate);
    return gate.promise;
  };
  return { calls, pending, write };
}

async function tick(): Promise<void> {
  await Promise.resolve();
}

describe("DocSaver", () => {
  it("text typed during a write stays dirty", async () => {
    let buffer = "a";
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "",
      hash: "h0",
      current: () => buffer,
      write: io.write,
    });
    const saving = saver.save();
    await tick();
    buffer = "ab";
    io.pending[0]?.resolve({ hash: "h1" });
    await expect(saving).resolves.toEqual({ ok: true, wrote: true });
    expect(saver.dirty).toBe(true);
    expect(saver.hash).toBe("h1");
  });

  it("a save asked during a save waits, then writes with the new hash", async () => {
    let buffer = "a";
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "",
      hash: "h0",
      current: () => buffer,
      write: io.write,
    });
    const first = saver.save();
    await tick();
    buffer = "ab";
    const second = saver.save();
    await tick();
    expect(io.calls).toHaveLength(1);
    io.pending[0]?.resolve({ hash: "h1" });
    await first;
    await tick();
    expect(io.calls[1]).toEqual({ text: "ab", expected: "h1", clearLock: false });
    io.pending[1]?.resolve({ hash: "h2" });
    await expect(second).resolves.toEqual({ ok: true, wrote: true });
    expect(saver.dirty).toBe(false);
    expect(saver.hash).toBe("h2");
  });

  it("three saves in a row write at most twice", async () => {
    let buffer = "a";
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "",
      hash: "h0",
      current: () => buffer,
      write: io.write,
    });
    const first = saver.save();
    await tick();
    buffer = "ab";
    const second = saver.save();
    const third = saver.save();
    await tick();
    expect(io.calls).toHaveLength(1);
    io.pending[0]?.resolve({ hash: "h1" });
    await first;
    await tick();
    expect(io.calls).toHaveLength(2);
    io.pending[1]?.resolve({ hash: "h2" });
    await second;
    await third;
    expect(io.calls).toHaveLength(2);
    expect(saver.dirty).toBe(false);
  });

  it("a clean buffer does not write", async () => {
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "a",
      hash: "h0",
      current: () => "a",
      write: io.write,
    });
    await expect(saver.save()).resolves.toEqual({ ok: true, wrote: false });
    expect(io.calls).toHaveLength(0);
  });

  it("a failed write keeps the buffer dirty and the old hash", async () => {
    let buffer = "a";
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "",
      hash: "h0",
      current: () => buffer,
      write: io.write,
    });
    const first = saver.save();
    await tick();
    io.pending[0]?.reject({ code: "stale" });
    const failed = await first;
    expect(failed.ok).toBe(false);
    expect(saver.dirty).toBe(true);
    expect(saver.hash).toBe("h0");
    const second = saver.save();
    await tick();
    expect(io.calls[1]).toMatchObject({ text: "a", expected: "h0" });
    io.pending[1]?.resolve({ hash: "h1" });
    await expect(second).resolves.toEqual({ ok: true, wrote: true });
    expect(saver.dirty).toBe(false);
    expect(saver.hash).toBe("h1");
  });

  it("rebase after a stale save writes the dirty text over the new hash", async () => {
    let buffer = "mine";
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "disk",
      hash: "h0",
      current: () => buffer,
      write: io.write,
    });
    const first = saver.save();
    await tick();
    io.pending[0]?.reject({ code: "stale" });
    const failed = await first;
    expect(failed.ok).toBe(false);
    saver.rebase("h9");
    const second = saver.save();
    await tick();
    expect(io.calls[1]).toEqual({ text: "mine", expected: "h9", clearLock: false });
    io.pending[1]?.resolve({ hash: "h10" });
    await expect(second).resolves.toEqual({ ok: true, wrote: true });
    expect(saver.dirty).toBe(false);
    expect(saver.hash).toBe("h10");
  });

  it("force writes a clean buffer over the rebased hash", async () => {
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "mine",
      hash: "h0",
      current: () => "mine",
      write: io.write,
    });
    saver.rebase("h9");
    const saving = saver.save({ force: true });
    await tick();
    expect(io.calls[0]).toEqual({ text: "mine", expected: "h9", clearLock: false });
    io.pending[0]?.resolve({ hash: "h10" });
    await expect(saving).resolves.toEqual({ ok: true, wrote: true });
    expect(saver.dirty).toBe(false);
    expect(saver.hash).toBe("h10");
  });

  it("reset during a write ignores the late answer", async () => {
    let buffer = "a";
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "",
      hash: "h0",
      current: () => buffer,
      write: io.write,
    });
    const saving = saver.save();
    await tick();
    saver.reset("x", "hx");
    io.pending[0]?.resolve({ hash: "h1" });
    await saving;
    expect(saver.hash).toBe("hx");
    expect(saver.dirty).toBe(buffer !== "x");
  });

  it("clearLock is passed through", async () => {
    const io = fakeWrite();
    const saver = new DocSaver({
      text: "",
      hash: "h0",
      current: () => "a",
      write: io.write,
    });
    const saving = saver.save({ clearLock: true });
    await tick();
    expect(io.calls[0]).toEqual({ text: "a", expected: "h0", clearLock: true });
    io.pending[0]?.resolve({ hash: "h1" });
    await saving;
  });
});
