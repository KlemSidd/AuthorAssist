/**
 * One document's save state. Saves run one at a time; a save asked for while
 * another runs waits for it, then writes only if the buffer still differs from
 * what is on disk. "Dirty" means the live text differs from the last text a
 * write confirmed — never a flag that a late write can clear.
 */
export type DocWrite = (
  text: string,
  expectedHash: string,
  clearLock: boolean,
) => Promise<{ hash: string }>;

export type SaveResult = { ok: true; wrote: boolean } | { ok: false; error: unknown };

export class DocSaver {
  #write: DocWrite;
  #current: () => string;
  #savedText: string;
  #hash: string;
  #inFlight: Promise<unknown> | null = null;
  #generation = 0;
  /** Settles when every `save` requested so far has finished. Never rejects. */
  #chain: Promise<void> = Promise.resolve();

  constructor(opts: { text: string; hash: string; current: () => string; write: DocWrite }) {
    this.#write = opts.write;
    this.#current = opts.current;
    this.#savedText = opts.text;
    this.#hash = opts.hash;
  }

  /** Hash of the file as of the last confirmed read or write. */
  get hash(): string {
    return this.#hash;
  }

  /** True while the live buffer differs from the last confirmed text. */
  get dirty(): boolean {
    return this.#current() !== this.#savedText;
  }

  /** True while a write is in flight. */
  get busy(): boolean {
    return this.#inFlight !== null;
  }

  /** A fresh document (load / replaceClean): text and hash are what is on disk. */
  reset(text: string, hash: string): void {
    this.#generation += 1;
    this.#savedText = text;
    this.#hash = hash;
  }

  /** The file on disk changed and the writer keeps the buffer: the next save overwrites that version. */
  rebase(hash: string): void {
    this.#hash = hash;
    this.#generation += 1;
  }

  /** Resolves when no write is in flight. Never rejects. */
  async idle(): Promise<void> {
    let pending = this.#chain;
    for (;;) {
      await pending;
      if (this.#chain === pending) {
        return;
      }
      pending = this.#chain;
    }
  }

  /**
   * `force` writes even when the buffer matches the last confirmed text.
   * Keep my edits uses that after a save already confirmed the buffer and
   * Accept then replaced the file.
   */
  async save(opts?: { clearLock?: boolean; force?: boolean }): Promise<SaveResult> {
    // Take a place on the chain before awaiting. Two saves that wake from the
    // same write would otherwise both see it finished and write again.
    const clearLock = opts?.clearLock ?? false;
    const force = opts?.force ?? false;
    const run = this.#chain.then(() => this.#writeOnce(clearLock, force));
    this.#chain = run.then(
      () => {},
      () => {},
    );
    return run;
  }

  async #writeOnce(clearLock: boolean, force: boolean): Promise<SaveResult> {
    if (!this.dirty && !force) {
      return { ok: true, wrote: false };
    }
    const text = this.#current();
    const expected = this.#hash;
    const generation = this.#generation;
    const pending = this.#write(text, expected, clearLock);
    this.#inFlight = pending;
    try {
      const ack = await pending;
      if (generation === this.#generation) {
        this.#hash = ack.hash;
        this.#savedText = text;
      }
      return { ok: true, wrote: true };
    } catch (error) {
      return { ok: false, error };
    } finally {
      if (this.#inFlight === pending) {
        this.#inFlight = null;
      }
    }
  }
}
