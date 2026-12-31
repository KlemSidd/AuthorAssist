/**
 * Saved providers, shared by the Assistant panel, the chat, and the Activity
 * tab. Settings → LLM is its own window, so the list is read again when this
 * window regains focus: a writer who saves a key there and comes back sees
 * the chat, not the setup guide.
 */
import { settingsProvidersList, type ProviderStatus } from "../ipc";

export const modelAccess = $state<{ providers: ProviderStatus[] | null; error: string | null }>({
  providers: null,
  error: null,
});

let inFlight: Promise<void> | null = null;

export function refreshModelAccess(): Promise<void> {
  inFlight ??= settingsProvidersList()
    .then((list) => {
      modelAccess.providers = list;
      modelAccess.error = null;
    })
    .catch((e: unknown) => {
      // Keep the last good list; an unreadable list must not hide the chat.
      modelAccess.providers ??= [];
      modelAccess.error = e instanceof Error ? e.message : String((e as { message?: unknown })?.message ?? e);
    })
    .finally(() => {
      inFlight = null;
    });
  return inFlight;
}

let watching = 0;
const onFocus = () => void refreshModelAccess();

/** Read the list now and on every window focus. Returns the stop function. */
export function watchModelAccess(): () => void {
  void refreshModelAccess();
  if (watching++ === 0) window.addEventListener("focus", onFocus);
  return () => {
    if (--watching === 0) window.removeEventListener("focus", onFocus);
  };
}
