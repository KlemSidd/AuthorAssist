<script lang="ts">
  import { syncOutside } from "../shell/syncOutside.svelte";
  import { Toolbar, ToolbarButton } from "@ui-sdk/svelte/toolbar";
  import DiagnosticsPanel from "../diag/DiagnosticsPanel.svelte";
  import SettingsPanel from "./SettingsPanel.svelte";
  import SyncPanel from "../sync/SyncPanel.svelte";
  import type { InvokeError } from "../ipc";
  import type { ConfigKind } from "../shell/configWindows";
  import AppearanceChoice from "../shell/AppearanceChoice.svelte";

  let {
    kind,
    pane = "llm",
  }: {
    kind: ConfigKind;
    pane?: string;
  } = $props();

  type SettingsPane =
    | "llm"
    | "sync"
    | "universe"
    | "flags"
    | "attribution"
    | "backup"
    | "connections"
    | "outside"
    | "agents"
    | "methods"
    | "file";
  const panes: SettingsPane[] = [
    "llm",
    "sync",
    "universe",
    "flags",
    "attribution",
    "backup",
    "connections",
    "outside",
    "agents",
    "methods",
    "file",
  ];
  const labels: Record<SettingsPane, string> = {
    llm: "LLM",
    sync: "Sync",
    universe: "Universe",
    flags: "Flags",
    attribution: "Attribution",
    backup: "Backup",
    connections: "MCP server",
    outside: "Outside tools",
    agents: "Agent permissions",
    methods: "Writing methods",
    file: "Settings file",
  };
  const groups: { title: string; panes: SettingsPane[] }[] = [
    { title: "Writing model", panes: ["llm"] },
    { title: "Sync", panes: ["sync"] },
    { title: "Backup", panes: ["backup"] },
    { title: "Planning", panes: ["methods"] },
    { title: "AI agents", panes: ["agents", "connections", "outside"] },
    { title: "App behavior", panes: ["universe", "flags", "attribution"] },
    { title: "Settings file", panes: ["file"] },
  ];

  let chosen = $state<SettingsPane | null>(null);
  const tab = $derived(
    chosen ?? (panes.includes(pane as SettingsPane) ? (pane as SettingsPane) : "llm"),
  );
  let error = $state<InvokeError | null>(null);
  let narrow = $state(false);

  syncOutside(() => {
    const query = window.matchMedia("(max-width: 720px)");
    const apply = () => {
      narrow = query.matches;
    };
    apply();
    query.addEventListener("change", apply);
    return () => query.removeEventListener("change", apply);
  });

  function onError(err: InvokeError) {
    error = err;
  }
</script>

<div class="shell">
  <header>
    <h1>
      {kind === "settings" ? "Settings" : kind === "diagnostics" ? "Diagnostics" : "Sync"}
    </h1>
    <AppearanceChoice />
  </header>
  {#if error}
    <p class="error" role="alert">{error.message}</p>
  {/if}
  {#if kind === "settings"}
    <div class="frame">
      <nav class="rail" aria-label="Settings">
        <Toolbar orientation={narrow ? "horizontal" : "vertical"} aria-label="Settings">
          {#each groups as group (group.title)}
            {const only = $derived(group.panes[0])}
            {#if group.panes.length !== 1 || only === undefined || labels[only] !== group.title}
              <p class="nav-label">{group.title}</p>
            {/if}
            {#each group.panes as p (p)}
              <ToolbarButton
                class={tab === p ? "nav-row selected" : "nav-row"}
                aria-current={tab === p ? "page" : undefined}
                onclick={() => (chosen = p)}
              >
                {labels[p]}
              </ToolbarButton>
            {/each}
          {/each}
        </Toolbar>
      </nav>
      <div class="body">
        {#if tab === "sync"}
          <SyncPanel surface="config" heading {onError} />
        {:else}
          <SettingsPanel pane={tab} {onError} onNavigate={(p) => (chosen = p)} />
        {/if}
      </div>
    </div>
  {:else if kind === "sync-config"}
    <div class="body">
      <SyncPanel surface="config" {onError} />
    </div>
  {:else}
    <div class="body">
      <DiagnosticsPanel {onError} />
    </div>
  {/if}
</div>

<style>
  .shell {
    height: 100%;
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    background: var(--aa-canvas);
    color: var(--aa-ink);
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--aa-space-3);
    padding: var(--aa-space-4) var(--aa-space-4);
    border-bottom: 1px solid var(--aa-hairline);
  }

  h1 {
    margin: 0;
    font-size: var(--aa-text-lg);
    font-weight: 600;
  }

  .frame {
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .rail {
    flex: 0 0 14rem;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-1);
    padding: var(--aa-space-3) var(--aa-space-2);
    border-right: 1px solid var(--aa-hairline);
    overflow: auto;
  }

  .rail :global([role="toolbar"]) {
    display: contents;
  }

  .body {
    flex: 1;
    min-width: 0;
    overflow: auto;
    padding: var(--aa-space-4) var(--aa-space-4) var(--aa-space-6);
  }

  .error {
    color: var(--aa-danger);
    margin: var(--aa-space-2) var(--aa-space-4);
    font-size: var(--aa-text-sm);
  }

  @media (max-width: 720px) {
    .frame {
      flex-direction: column;
    }

    .rail {
      flex: 0 0 auto;
      flex-direction: row;
      flex-wrap: nowrap;
      width: 100%;
      border-right: none;
      border-bottom: 1px solid var(--aa-hairline);
      overflow-x: auto;
    }

    .rail :global(p.nav-label) {
      display: none;
    }

    .rail :global(button.nav-row) {
      width: auto;
      flex: 0 0 auto;
    }
  }
</style>
