/**
 * Native config windows (issue #27). Settings / Diagnostics / Sync
 * configuration are child WebviewWindows, not the writing drawer.
 */

import { afterDelay } from "./windowClose";

export const CONFIG_KINDS = ["settings", "diagnostics", "sync-config"] as const;
export type ConfigKind = (typeof CONFIG_KINDS)[number];
export type AppWindowKind = ConfigKind | "export" | "import" | "work-settings";

export const CONFIG_TITLES: Record<AppWindowKind, string> = {
  settings: "Settings",
  diagnostics: "Diagnostics",
  "sync-config": "Sync",
  export: "Export",
  import: "Import",
  "work-settings": "Work settings",
};

const SIZES: Record<AppWindowKind, { width: number; height: number }> = {
  settings: { width: 780, height: 740 },
  diagnostics: { width: 720, height: 560 },
  "sync-config": { width: 640, height: 680 },
  export: { width: 560, height: 740 },
  import: { width: 560, height: 740 },
  "work-settings": { width: 560, height: 720 },
};

export function isConfigKind(value: string | null | undefined): value is ConfigKind {
  return !!value && (CONFIG_KINDS as readonly string[]).includes(value);
}

export function isAppWindowKind(value: string | null | undefined): value is AppWindowKind {
  return isConfigKind(value) || value === "export" || value === "import" || value === "work-settings";
}

export function parseConfigSearch(search: string): {
  kind: AppWindowKind | null;
  pane: string | null;
} {
  const q = new URLSearchParams(search.startsWith("?") ? search.slice(1) : search);
  const raw = q.get("aaWindow");
  return {
    kind: isAppWindowKind(raw) ? raw : null,
    pane: q.get("pane"),
  };
}

export function configWindowUrl(kind: AppWindowKind, pane?: string): string {
  const url = new URL(window.location.href);
  url.searchParams.set("aaWindow", kind);
  if (pane) {
    url.searchParams.set("pane", pane);
  } else {
    url.searchParams.delete("pane");
  }
  url.hash = "";
  return url.toString();
}

export async function openAppWindow(kind: AppWindowKind, pane?: string): Promise<void> {
  const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  const existing = await WebviewWindow.getByLabel(kind);
  if (existing) {
    await existing.show();
    await existing.setFocus();
    return;
  }
  const size = SIZES[kind];
  const created = new WebviewWindow(kind, {
    url: configWindowUrl(kind, pane),
    title: CONFIG_TITLES[kind],
    width: size.width,
    height: size.height,
    focus: true,
    parent: "main",
    resizable: true,
  });
  await new Promise<void>((resolve, reject) => {
    const timer = afterDelay(8000, () => reject(new Error("config-window-timeout")));
    void created.once("tauri://created", () => {
      timer.cancel();
      resolve();
    });
    void created.once("tauri://error", (e) => {
      timer.cancel();
      reject(e);
    });
  });
}

export async function openConfigWindow(kind: ConfigKind, pane?: string): Promise<void> {
  return openAppWindow(kind, pane);
}

export async function closeConfigWindows(): Promise<void> {
  const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  const labels: AppWindowKind[] = [...CONFIG_KINDS, "export", "import", "work-settings"];
  await Promise.all(
    labels.map(async (label) => {
      const w = await WebviewWindow.getByLabel(label);
      if (w) {
        await w.destroy();
      }
    }),
  );
}
