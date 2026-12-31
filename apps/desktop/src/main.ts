import { mount } from "svelte";
import MergeHarness from "./MergeHarness.svelte";
import { applyAppearance, readAppearance } from "./lib/appearance";
import { onNativeContextMenu } from "./lib/shell/nativeContextMenu";
import { isConfigKind, parseConfigSearch } from "./lib/shell/configWindows";
import "./app.css";
import "./lib/appearance.svelte";

applyAppearance(readAppearance(), false);

document.addEventListener("contextmenu", onNativeContextMenu, true);

const app = document.getElementById("app");
if (!app) {
  throw new Error("#app missing");
}
const target: HTMLElement = app;

const harness =
  new URLSearchParams(location.search).has("merge-harness") ||
  location.hash === "#merge-harness";

const boot = parseConfigSearch(location.search);

// Dynamic import stays inside a function. The production Vite target is
// es2020, which rejects top-level await. Child windows still load only
// their pane, so the writing window's state and listeners are not constructed.
async function mountRoot(): Promise<void> {
  if (harness) {
    mount(MergeHarness, { target });
  } else if (boot.kind === "export") {
    const { default: ExportPane } = await import("./lib/export/ExportPane.svelte");
    mount(ExportPane, { target });
  } else if (boot.kind === "import") {
    const { default: ImportPane } = await import("./lib/export/ImportPane.svelte");
    mount(ImportPane, { target });
  } else if (boot.kind === "work-settings") {
    const { default: WorkSettings } = await import("./lib/forms/WorkSettings.svelte");
    mount(WorkSettings, { target, props: { bookId: boot.pane ?? "" } });
  } else if (isConfigKind(boot.kind)) {
    const { default: ConfigShell } = await import("./lib/settings/ConfigShell.svelte");
    mount(ConfigShell, {
      target,
      props: { kind: boot.kind, pane: boot.pane ?? undefined },
    });
  } else {
    const { default: WritingWindow } = await import("./WritingWindow.svelte");
    mount(WritingWindow, { target });
  }
}

void mountRoot();
