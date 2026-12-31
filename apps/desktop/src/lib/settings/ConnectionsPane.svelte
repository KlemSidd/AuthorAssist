<script lang="ts">
  import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/svelte/tabs";
  import { NumberInput, NumberInputControl } from "@ui-sdk/svelte/number-input";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { onMount } from "svelte";
  import { flags, refreshFlags, saveFlags } from "../flags.svelte";
  import {
    agentGrantsGet,
    formatInvokeError,
    mcpConnectionCreate,
    mcpConnectionReveal,
    mcpConnectionRevoke,
    mcpConnectionUpdate,
    mcpConnectionsList,
    type InvokeError,
  } from "../ipc";
  import {
    BRIDGE_COMMAND,
    clientSnippets,
    emptyTools,
    SNIPPET_CLIENTS,
    type ClientSnippet,
    type SnippetClient,
  } from "../mcp/snippets";
  import type { AgentGrantsView } from "../ipc.gen";
  import { connectionSummary } from "./grants";

  let {
    onError,
    onAgentPermissions,
  }: {
    onError?: (err: InvokeError) => void;
    /** Open Settings → Agent permissions, where the levels are set. */
    onAgentPermissions?: () => void;
  } = $props();

  type Row = {
    id: string;
    label: string;
    universeId: string;
    tools: Record<string, string>;
    createdAt: string;
  };

  let rows = $state<Row[]>([]);
  let label = $state("");
  let grants = $state.raw<AgentGrantsView | null>(null);
  let editingId = $state<string | null>(null);
  let revealed = $state<{
    snippets: Record<SnippetClient, ClientSnippet>;
    command: string;
    token: string;
    label: string;
    fresh: boolean;
  } | null>(null);
  let snippetClient = $state<SnippetClient>("claude-desktop");
  let copyNote = $state("");

  function currentFlags(patch: { mcpServer?: boolean; mcpServerHttp?: boolean; mcpHttpPort?: number } = {}) {
    return {
      jobsEnabled: flags.jobsEnabled,
      workshopEnabled: flags.workshopEnabled,
      githubEasyButton: flags.githubEasyButton,
      mcpServer: patch.mcpServer ?? flags.mcpServer,
      mcpClient: flags.mcpClient,
      mcpServerHttp: patch.mcpServerHttp ?? flags.mcpServerHttp,
      mcpHttpPort: patch.mcpHttpPort ?? flags.mcpHttpPort,
      storyChatEnabled: flags.storyChatEnabled,
    };
  }
  let busy = $state(false);
  let message = $state("");

  function fail(err: unknown) {
    onError?.(formatInvokeError(err));
  }

  async function load() {
    try {
      await refreshFlags();
      rows = await mcpConnectionsList();
      grants = await agentGrantsGet();
    } catch (err) {
      fail(err);
    }
  }

  onMount(() => {
    void load();
  });

  function resetDraft() {
    label = "";
    editingId = null;
  }

  async function onServerToggle(checked: boolean) {
    busy = true;
    message = "";
    try {
      await saveFlags(currentFlags({ mcpServer: checked }));
      message = checked ? "The MCP server is listening." : "The MCP server is off.";
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function onHttpToggle(checked: boolean) {
    busy = true;
    message = "";
    try {
      await saveFlags(currentFlags({ mcpServerHttp: checked }));
      message = checked
        ? "Loopback HTTP is listening on 127.0.0.1."
        : "Loopback HTTP is off.";
    } catch (err) {
      message = formatInvokeError(err).message;
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function onHttpPort(port: number) {
    busy = true;
    message = "";
    try {
      await saveFlags(currentFlags({ mcpHttpPort: port }));
      message = `Loopback HTTP is listening on 127.0.0.1:${port}.`;
    } catch (err) {
      message = formatInvokeError(err).message;
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function createConnection() {
    busy = true;
    message = "";
    revealed = null;
    try {
      const created = await mcpConnectionCreate(label.trim(), "", emptyTools());
      const command = created.command || BRIDGE_COMMAND;
      snippetClient = "claude-desktop";
      copyNote = "";
      revealed = {
        command,
        snippets: clientSnippets(created.token, command),
        token: created.token,
        label: created.connection.label,
        fresh: true,
      };
      resetDraft();
      rows = await mcpConnectionsList();
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function showConfiguration(row: Row) {
    busy = true;
    message = "";
    try {
      const shown = await mcpConnectionReveal(row.id);
      const command = shown.command || BRIDGE_COMMAND;
      snippetClient = "claude-desktop";
      copyNote = "";
      revealed = {
        command,
        snippets: clientSnippets(shown.token, command),
        token: shown.token,
        label: row.label,
        fresh: false,
      };
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  function startEdit(row: Row) {
    revealed = null;
    editingId = row.id;
    label = row.label;
  }

  async function saveEdit() {
    if (!editingId) {
      return;
    }
    busy = true;
    message = "";
    try {
      await mcpConnectionUpdate(editingId, label.trim(), null);
      resetDraft();
      rows = await mcpConnectionsList();
      message = "Connection updated.";
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function revoke(row: Row) {
    if (!window.confirm(`Revoke ${row.label}? This connection's token stops working.`)) {
      return;
    }
    busy = true;
    message = "";
    revealed = null;
    try {
      await mcpConnectionRevoke(row.id);
      if (editingId === row.id) {
        resetDraft();
      }
      rows = await mcpConnectionsList();
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  function dismissSnippet() {
    revealed = null;
    copyNote = "";
  }

  function chooseClient(next: SnippetClient) {
    snippetClient = next;
    copyNote = "";
  }

  function snippetBody(): string {
    if (!revealed) {
      return "";
    }
    return revealed.snippets[snippetClient].text;
  }

  async function copySnippet() {
    const text = snippetBody();
    if (text === "") {
      return;
    }
    copyNote = (await writeClipboard(text)) ? "Copied." : "Could not copy. Select the text and copy it.";
  }

  async function writeClipboard(text: string): Promise<boolean> {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      /* The webview may refuse the async clipboard. Fall back to a selection. */
    }
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.left = "-9999px";
      document.body.appendChild(area);
      area.focus();
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      return ok;
    } catch {
      return false;
    }
  }

</script>

{#snippet power(title: string, detail: string, on: boolean, disabled: boolean, flip: (next: boolean) => void)}
  <div class="switch-row">
    <div class="switch-copy">
      <p class="switch-title">{title}</p>
      <p class="note">{detail}</p>
    </div>
    <Button
      class="toggle"
      role="switch"
      aria-checked={on}
      aria-label={title}
      {disabled}
      onclick={() => flip(!on)}
    >
      <span class={{ active: !on }}>Off</span>
      <span class={{ active: on }}>On</span>
    </Button>
  </div>
{/snippet}

<div class="connections aa-sheet" data-testid="connections-pane">
  <h2>MCP server</h2>
  <p class="aa-lede">
    One connection serves the whole app. The outside agent lists your universes after it connects
    and can switch.
  </p>
  {@render power(
    "Listen for outside apps",
    "On lets an outside app connect. Off leaves saved connections closed.",
    flags.mcpServer,
    busy,
    (next) => void onServerToggle(next),
  )}
  {#if flags.mcpServer}
    {@render power(
      "Loopback HTTP",
      "On also listens at 127.0.0.1. Off keeps the local socket only.",
      flags.mcpServerHttp,
      busy,
      (next) => void onHttpToggle(next),
    )}
    {#if flags.mcpServerHttp}
      <label class="port">
        HTTP port
        <NumberInput
          min={1024}
          max={65535}
          format={{ useGrouping: false }}
          value={flags.mcpHttpPort}
          disabled={busy}
          onValueCommit={(next) => {
            if (next !== null && next !== flags.mcpHttpPort) void onHttpPort(next);
          }}
        >
          <NumberInputControl />
        </NumberInput>
      </label>
      <p class="note">
        Listens on 127.0.0.1 only. Each request needs that connection's bearer token.
      </p>
    {/if}
  {/if}
  {#if !flags.mcpServer}
    <p class="note">The server is off. Saved connections cannot connect until you turn it on.</p>
  {/if}

  <h3>Connections</h3>

  {#if revealed}
    <div class="once" data-testid="connection-snippet">
      <p class="msg">
        {#if revealed.fresh}
          Copy this into the tool you want to connect. You can open it again from this connection.
        {:else}
          Configuration for {revealed.label}. Paste it into another tool.
        {/if}
      </p>
      <p class="msg">
        This is how a Claude, ChatGPT, Gemini, Grok, or Copilot subscription reaches this universe: through that
        vendor's own app. AuthorAssist never signs in to your subscription.
      </p>
      <Tabs
        class="aa-contents"
        value={snippetClient}
        onValueChange={(next) => {
          const client = SNIPPET_CLIENTS.find((row) => row.id === next);
          if (client) chooseClient(client.id);
        }}
      >
        <TabsList class="client-pick" aria-label="Where to paste">
          {#each SNIPPET_CLIENTS as client (client.id)}
            <TabsTab value={client.id} data-testid={`client-${client.id}`}>{client.label}</TabsTab>
          {/each}
        </TabsList>
        <TabsPanel class="aa-contents" value={snippetClient}>
          <p class="dest" data-testid="connection-where">{revealed.snippets[snippetClient].where}</p>
          <pre class="snippet-json" data-testid="connection-json">{snippetBody()}</pre>
        </TabsPanel>
      </Tabs>
      <div class="aa-actions">
        <Button class="primary" onclick={() => void copySnippet()}
          >{revealed.snippets[snippetClient].kind === "command" ? "Copy command" : "Copy"}</Button
        >
        <Button class="tool" onclick={dismissSnippet}>Done</Button>
      </div>
      {#if copyNote}
        <p class="msg" data-testid="copy-note">{copyNote}</p>
      {/if}
      {#if flags.mcpServerHttp}
        <p class="note" data-testid="connection-http">http://127.0.0.1:{flags.mcpHttpPort}/mcp</p>
        <p class="note">Authorization: Bearer {revealed.token}</p>
      {/if}
      {#if revealed.command === BRIDGE_COMMAND}
        <p class="note">
          The command is authorassist-mcp on PATH. A desktop bundle fills in the installed path.
        </p>
      {:else}
        <p class="note">The command is the bridge installed beside AuthorAssist.</p>
      {/if}
    </div>
  {/if}

  {#if rows.length === 0}
    <p class="meta">No connections yet.</p>
  {:else}
    <ul class="rows">
      {#each rows as row (row.id)}
        <li data-testid="connection-row">
          <div>
            <strong>{row.label}</strong>
            <span class="meta">Created {row.createdAt}</span>
            <span class="meta">Uses the permissions below.</span>
          </div>
          <div class="row-actions">
            <Button
              class="tool"
              disabled={busy}
              aria-label={`Show configuration for ${row.label}`}
              onclick={() => void showConfiguration(row)}
            >
              Show configuration
            </Button>
            <Button class="tool" disabled={busy} onclick={() => startEdit(row)}>Edit</Button>
            <Button class="danger" disabled={busy} onclick={() => void revoke(row)}>Revoke</Button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  <form
    class="aa-fields"
    onsubmit={(e) => {
      e.preventDefault();
      void (editingId ? saveEdit() : createConnection());
    }}
  >
    <h3>{editingId ? "Edit connection" : "Add a connection"}</h3>
    <label>
      Label
      <Input bind:value={label} maxlength={80} disabled={busy} autocomplete="off" />
    </label>
    <div class="aa-actions">
      {#if editingId}
        <Button class="tool" disabled={busy} onclick={resetDraft}>Cancel</Button>
        <Button type="submit" class="primary" disabled={busy || label.trim() === ""}>Save</Button>
      {:else}
        <Button type="submit" class="primary" disabled={busy || label.trim() === ""}>
          Create connection
        </Button>
      {/if}
    </div>
  </form>
  {#if message}
    <p class="msg">{message}</p>
  {/if}

  <h3>What connections may do</h3>
  {#if grants}
    <p class="aa-lede" data-testid="connections-may">{connectionSummary(grants)}</p>
  {/if}
  <p class="note">
    Every connection shares these permissions. Change them in
    <Button class="linkish" onclick={() => onAgentPermissions?.()}>Agent permissions</Button>.
  </p>
</div>

<style>
  .connections {
    width: min(40rem, 100%);
  }

  h3 {
    margin: 0;
    font-size: var(--aa-text-md);
    font-weight: 600;
  }

  .note,
  .meta,
  .msg {
    margin: 0;
    font-size: var(--aa-text-sm);
  }

  .note,
  .meta {
    color: var(--aa-faint);
  }

  .msg {
    color: var(--aa-faint);
  }

  .switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  .switch-copy {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 0;
  }

  .switch-title {
    margin: 0;
    font-size: var(--aa-text-md);
    font-weight: 600;
    color: var(--aa-ink);
  }

  * :global(.toggle) {
    display: grid;
    grid-template-columns: 1fr 1fr;
    flex: 0 0 auto;
    width: 8.75rem;
    min-height: 2.75rem;
    padding: 0.2rem;
    border: 1px solid var(--aa-hairline);
    border-radius: 999px;
    background: var(--aa-sunken);
    font-size: var(--aa-text-md);
    font-weight: 600;
  }

  * :global(.toggle:hover:not(:disabled)) {
    background: var(--aa-sunken);
  }

  :global(.toggle) span {
    display: grid;
    place-items: center;
    min-height: 2.25rem;
    border-radius: 999px;
    color: var(--aa-faint);
  }

  :global(.toggle) span.active {
    background: var(--aa-accent);
    color: var(--aa-accent-ink);
  }

  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .rows li {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--aa-space-3);
    align-items: center;
    padding: var(--aa-space-2) 0;
  }

  .rows strong {
    display: block;
  }

  .rows .meta {
    display: block;
  }

  .row-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }

  * :global(input),
  pre {
    font: inherit;
    color: var(--aa-ink);
    background: var(--aa-sunken);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.45em 0.6em;
    width: 100%;
  }

  pre {
    margin: 0;
    font-size: var(--aa-text-sm);
    line-height: 1.35;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 14rem;
    overflow: auto;
  }

  * :global(.client-pick) {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }

  * :global(.client-pick) :global(button) {
    border: 1px solid var(--aa-hairline);
    color: var(--aa-muted);
  }

  * :global(.client-pick) :global(button[aria-selected="true"]),
  * :global(.client-pick) :global(button[aria-selected="true"]:hover) {
    background: var(--aa-accent);
    border-color: var(--aa-accent);
    color: var(--aa-accent-ink);
    font-weight: 600;
  }

  .dest {
    margin: 0;
    font-size: var(--aa-text-sm);
    font-weight: 600;
    color: var(--aa-ink);
  }

  .snippet-json {
    background: var(--aa-raised);
    user-select: text;
    cursor: text;
  }

  .snippet-json::selection {
    background: var(--aa-accent);
    color: var(--aa-accent-ink);
  }

  .port {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    max-width: 8rem;
  }

  .once {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    background: var(--aa-sunken);
    border-radius: var(--aa-radius-md);
    padding: var(--aa-space-3);
  }
</style>
