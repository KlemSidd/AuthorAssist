/** Options for a last-chance save before the window goes away. */
export type SaveNow = (opts?: { evenIfFrozen?: boolean }) => Promise<boolean>;

/** Tauri CloseRequested event: only `preventDefault` is required. */
export type CloseRequestedLike = { preventDefault: () => void };

export type DestroyWindow = () => Promise<void>;

/** A timer owned by this module. `cancel` drops it before it runs. */
export type Delay = { cancel: () => void };

/**
 * The only timer. Autosave, the command palette, and a window timeout call
 * this instead of `setTimeout`.
 */
export function afterDelay(ms: number, fn: () => void): Delay {
  const handle = setTimeout(fn, ms);
  return {
    cancel() {
      clearTimeout(handle);
    },
  };
}

export type WindowCloseOpts = {
  saveNow?: SaveNow;
  closeUniverse?: () => Promise<void>;
  timeoutMs?: number;
};

/**
 * Best-effort flush + universe lock release. Never throws.
 *
 * Do not call this *from* the CloseRequested handler's promise: Tauri waits
 * for that promise on the same event loop that delivers invoke replies, so
 * awaiting `universe_close` / `nwd_write` deadlocks (Rust finishes, JS never
 * sees the reply, the window stays up). Use {@link beginCloseRequested}.
 */
export async function prepareWindowClose(
  opts: WindowCloseOpts,
): Promise<"ok" | "timed-out"> {
  const timeoutMs = opts.timeoutMs ?? 2000;

  const timed = async <T>(p: Promise<T>): Promise<T> => {
    let handle: Delay | undefined;
    try {
      return await Promise.race([
        p,
        new Promise<T>((_, reject) => {
          handle = afterDelay(timeoutMs, () => reject(new Error("timeout")));
        }),
      ]);
    } finally {
      handle?.cancel();
    }
  };

  try {
    await timed(opts.saveNow?.({ evenIfFrozen: true }) ?? Promise.resolve(true));
  } catch {
    /* still close */
  }

  try {
    await timed(opts.closeUniverse?.() ?? Promise.resolve());
    return "ok";
  } catch {
    return "timed-out";
  }
}

export type BeginCloseRequestedOpts = WindowCloseOpts & {
  destroyWindow: DestroyWindow;
  /** Test seam. Production uses {@link afterDelay} so CloseRequested returns first. */
  defer?: (fn: () => void) => void;
};

/**
 * Defer title-bar close so IPC can run, then destroy the window.
 *
 * `preventDefault` here *defers* close; it does not cancel it. A failed or
 * hung save must not veto close. `Window.destroy` does not re-emit
 * CloseRequested. Native `Destroyed` still runs `close_open_universe`.
 */
export function beginCloseRequested(
  event: CloseRequestedLike,
  opts: BeginCloseRequestedOpts,
): void {
  event.preventDefault();
  const defer =
    opts.defer ??
    ((fn) => {
      afterDelay(0, fn);
    });
  defer(() => {
    void (async () => {
      await prepareWindowClose(opts);
      try {
        await opts.destroyWindow();
      } catch {
        /* already gone */
      }
    })();
  });
}
