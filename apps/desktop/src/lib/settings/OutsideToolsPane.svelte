<script lang="ts">
  import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/svelte/alert-dialog";
  import { NumberInput, NumberInputControl } from "@ui-sdk/svelte/number-input";
  import AaCheck from "../shell/AaCheck.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { onMount } from "svelte";
  import {
    formatInvokeError,
    outsideServerApprove,
    outsideServerPreview,
    outsideServerProbe,
    outsideServerRemove,
    outsideServerReplace,
    outsideServerSave,
    outsideServersList,
    type InvokeError,
    type OutsideConsent,
    type OutsideDraft,
    type OutsideProbeTool,
    type OutsideServer,
  } from "../ipc";

  let { onError }: { onError?: (err: InvokeError) => void } = $props();

  type EnvRow = { name: string; value: string };

  let rows = $state<OutsideServer[]>([]);
  let busy = $state(false);
  let label = $state("");
  let command = $state("");
  let argsText = $state("");
  let envRows = $state<EnvRow[]>([{ name: "", value: "" }]);
  let timeoutSecs = $state(60);
  let workshop = $state(true);
  /** Offer this server's approved tools to story chat too (off by default). */
  let storyChat = $state(false);
  let enabled = $state(true);
  let confirmEach = $state(false);
  let editingId = $state<string | null>(null);
  let consent = $state<OutsideConsent | null>(null);
  let pendingDraft = $state<OutsideDraft | null>(null);
  let probingId = $state<string | null>(null);
  let probed = $state<OutsideProbeTool[]>([]);
  let picked = $state<string[]>([]);

  const editing = $derived(rows.find((row) => row.id === editingId) ?? null);

  function fail(err: unknown) {
    onError?.(formatInvokeError(err));
  }

  function argsOf(text: string): string[] {
    return text
      .split("\n")
      .map((line) => line.trimEnd())
      .filter((line) => line.length > 0);
  }

  function envOf(entries: EnvRow[]): Record<string, string> {
    const env: Record<string, string> = {};
    for (const row of entries) {
      const name = row.name.trim();
      if (name) {
        env[name] = row.value;
      }
    }
    return env;
  }

  function draft(): OutsideDraft {
    return {
      label: label.trim(),
      command,
      args: argsOf(argsText),
      env: envOf(envRows),
      enabled,
      jobs: [...(workshop ? ["workshop"] : []), ...(storyChat ? ["story-chat"] : [])],
      timeoutSecs,
      approval: confirmEach ? "each-call" : "per-job",
    };
  }

  function resetForm() {
    label = "";
    command = "";
    argsText = "";
    envRows = [{ name: "", value: "" }];
    timeoutSecs = 60;
    workshop = true;
    storyChat = false;
    enabled = true;
    confirmEach = false;
    editingId = null;
    consent = null;
    pendingDraft = null;
  }

  function transportChanged(row: OutsideServer, next: OutsideDraft): boolean {
    const names = Object.keys(next.env).sort();
    const saved = [...row.envNames].sort();
    return (
      row.command !== next.command ||
      row.args.join("\n") !== next.args.join("\n") ||
      saved.join("\n") !== names.join("\n")
    );
  }

  async function load() {
    rows = await outsideServersList();
  }

  onMount(() => {
    void load().catch(fail);
  });

  async function review() {
    busy = true;
    try {
      const next = draft();
      const preview = await outsideServerPreview(next);
      if (editing && !transportChanged(editing, next)) {
        await commit(next, { ...preview, confirmed: true });
        return;
      }
      pendingDraft = next;
      consent = preview;
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function commit(next: OutsideDraft, agreed: OutsideConsent) {
    const saved = editingId
      ? await outsideServerReplace(editingId, next, agreed)
      : await outsideServerSave(next, agreed);
    await load();
    resetForm();
    if (probingId === saved.id) {
      probingId = null;
      probed = [];
      picked = [];
    }
  }

  async function confirmConsent() {
    if (!pendingDraft || !consent) {
      return;
    }
    busy = true;
    try {
      await commit(pendingDraft, { ...consent, confirmed: true });
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  function edit(row: OutsideServer) {
    editingId = row.id;
    label = row.label;
    command = row.command;
    argsText = row.args.join("\n");
    envRows = row.envNames.map((name) => ({ name, value: "" }));
    if (envRows.length === 0) {
      envRows = [{ name: "", value: "" }];
    }
    timeoutSecs = row.timeoutSecs;
    workshop = row.jobs.includes("workshop");
    storyChat = row.jobs.includes("story-chat");
    enabled = row.enabled;
    confirmEach = row.approval === "each-call";
    consent = null;
    pendingDraft = null;
  }

  async function remove(row: OutsideServer) {
    if (!window.confirm(`Remove ${row.label}?`)) {
      return;
    }
    busy = true;
    try {
      await outsideServerRemove(row.id);
      if (editingId === row.id) {
        resetForm();
      }
      if (probingId === row.id) {
        probingId = null;
        probed = [];
        picked = [];
      }
      await load();
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  async function probe(row: OutsideServer) {
    busy = true;
    try {
      const tools = await outsideServerProbe(row.id);
      probingId = row.id;
      probed = tools;
      picked = tools
        .filter((tool) => row.tools.some((pin) => pin.name === tool.name && pin.sha256 === tool.sha256))
        .map((tool) => tool.name);
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }

  function hashChanged(row: OutsideServer, tool: OutsideProbeTool): boolean {
    const pin = row.tools.find((saved) => saved.name === tool.name);
    return !!pin && pin.sha256 !== tool.sha256;
  }

  function togglePicked(name: string) {
    picked = picked.includes(name) ? picked.filter((item) => item !== name) : [...picked, name];
  }

  async function approve() {
    const row = rows.find((item) => item.id === probingId);
    if (!row) {
      return;
    }
    busy = true;
    try {
      const tools = probed
        .filter((tool) => picked.includes(tool.name))
        .map((tool) => ({ name: tool.name, sha256: tool.sha256 }));
      await outsideServerApprove(row.id, tools);
      await load();
      const saved = rows.find((item) => item.id === row.id);
      if (saved) {
        picked = probed
          .filter((tool) => saved.tools.some((pin) => pin.name === tool.name && pin.sha256 === tool.sha256))
          .map((tool) => tool.name);
      }
    } catch (err) {
      fail(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="outside aa-sheet" data-testid="outside-tools-pane">
  <h2>Outside tools</h2>
  <p class="aa-lede">
    Text you allow the agent to send to outside tools leaves AuthorAssist. A server runs only after
    you confirm its command. Each tool is approved on its own. Workshop is the only job.
  </p>

  {#if rows.length === 0}
    <p class="note">No outside tools yet.</p>
  {:else}
    <ul class="servers">
      {#each rows as row (row.id)}
        <li>
          <p><strong>{row.label}</strong></p>
          <p class="command">{row.command}</p>
          {#if row.args.length > 0}
            <p class="meta">{row.args.join(" ")}</p>
          {/if}
          <p class="meta">
            {row.enabled ? "Enabled" : "Disabled"}
            · {[row.jobs.includes("workshop") ? "Workshop" : "", row.jobs.includes("story-chat") ? "Story chat" : ""]
              .filter(Boolean)
              .join(", ") || "No job"}
            · {row.timeoutSecs}s
            · <span data-testid="outside-approval">{row.approval === "each-call" ? "Each call" : "Per job"}</span>
          </p>
          <p class="meta">
            Env: {row.envNames.length === 0 ? "none" : row.envNames.join(", ")}
          </p>
          <p class="meta">
            Tools: {row.tools.length === 0 ? "none approved" : row.tools.map((tool) => tool.name).join(", ")}
          </p>
          <div class="aa-actions">
            <Button class="tool" disabled={busy} onclick={() => edit(row)}>Edit</Button>
            <Button class="tool" disabled={busy} onclick={() => void probe(row)}>Probe</Button>
            <Button class="tool" disabled={busy} onclick={() => void remove(row)}>Remove</Button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  <h3>{editingId ? "Edit server" : "Add a server"}</h3>
  <form
    class="aa-fields"
    onsubmit={(event) => {
      event.preventDefault();
      void review();
    }}
  >
    <label>
      Label
      <Input bind:value={label} disabled={busy} autocomplete="off" />
    </label>
    <label>
      Command
      <Input bind:value={command} disabled={busy} autocomplete="off" spellcheck="false" />
    </label>
    <label>
      Arguments
      <Textarea bind:value={argsText} disabled={busy} rows={3} spellcheck="false"></Textarea>
    </label>
    {#each envRows as row, index (index)}
      <div class="env">
        <label>
          Env variable
          <Input bind:value={row.name} disabled={busy} autocomplete="off" spellcheck="false" />
        </label>
        <label>
          Env value
          <Input
            type="password"
            bind:value={row.value}
            disabled={busy}
            autocomplete="off"
            spellcheck="false"
          />
        </label>
      </div>
    {/each}
    <div class="aa-actions">
      <Button
        class="tool"
        disabled={busy}
        onclick={() => (envRows = [...envRows, { name: "", value: "" }])}
      >
        Add env
      </Button>
    </div>
    <label>
      Timeout seconds
      <NumberInput
        min={1}
        max={3600}
        format={{ useGrouping: false }}
        bind:value={
          () => timeoutSecs,
          (next) => {
            if (next !== null) timeoutSecs = next;
          }
        }
        disabled={busy}
      >
        <NumberInputControl />
      </NumberInput>
    </label>
    <label class="check aa-choice">
      <AaCheck bind:checked={enabled} disabled={busy} />
      Enabled
    </label>
    <label class="check aa-choice">
      <AaCheck bind:checked={workshop} disabled={busy} />
      Workshop
    </label>
    <label class="check aa-choice">
      <AaCheck bind:checked={storyChat} disabled={busy} />
      Story chat
    </label>
    <label class="check aa-choice">
      <AaCheck bind:checked={confirmEach} disabled={busy} />
      Confirm each call
    </label>
    <div class="aa-actions">
      <Button type="submit" class="primary" disabled={busy}>Review command</Button>
      {#if editingId}
        <Button class="tool" disabled={busy} onclick={resetForm}>Cancel edit</Button>
      {/if}
    </div>
  </form>

  <AlertDialog
    open={consent !== null}
    onOpenChange={(next) => {
      if (!next) {
        consent = null;
        pendingDraft = null;
      }
    }}
  >
    <AlertDialogBackdrop class="outside-consent-backdrop" />
    <AlertDialogContent class="outside-consent" data-testid="outside-consent">
    {#if consent}
      <AlertDialogTitle class="outside-consent-title">This runs code on this computer</AlertDialogTitle>
      <AlertDialogDescription>Confirm the exact command before it is saved. Env values stay in the app.</AlertDialogDescription>
      <pre>{consent.command}</pre>
      {#if consent.args.length > 0}
        <ul>
          {#each consent.args as arg, index (index)}
            <li><code>{arg}</code></li>
          {/each}
        </ul>
      {/if}
      <p>Env: {consent.envNames.length === 0 ? "none" : consent.envNames.join(", ")}</p>
      <div class="aa-actions">
        <Button class="primary" disabled={busy} onclick={() => void confirmConsent()}>
          Save server
        </Button>
        <AlertDialogClose class="tool" disabled={busy}>Cancel</AlertDialogClose>
      </div>
    {/if}
    </AlertDialogContent>
  </AlertDialog>

  {#if probingId}
    {const row = $derived(rows.find((item) => item.id === probingId))}
    <section data-testid="outside-probe">
      <h3>Tools</h3>
      {#if row && probed.some((tool) => hashChanged(row, tool))}
        <p class="banner" data-testid="outside-hash-changed">This tool changed. Approve it again.</p>
      {/if}
      {#if probed.length === 0}
        <p class="note">The server listed no tools.</p>
      {:else}
        <ul class="tools">
          {#each probed as tool (tool.name)}
            <li>
              <label>
                <AaCheck
                  checked={picked.includes(tool.name)}
                  disabled={busy}
                  onToggle={() => togglePicked(tool.name)}
                />
                {tool.name}
              </label>
              {#if tool.description}
                <p>{tool.description}</p>
              {/if}
              <pre>{JSON.stringify(tool.inputSchema, null, 2)}</pre>
            </li>
          {/each}
        </ul>
        <div class="aa-actions">
          <Button class="primary" disabled={busy} onclick={() => void approve()}>
            Approve selected
          </Button>
        </div>
      {/if}
    </section>
  {/if}
</div>

<style>
  .servers,
  .tools {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
  }

  .command,
  pre {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: var(--aa-font-mono, ui-monospace, monospace);
  }

  .meta,
  .note {
    margin: 0;
    color: var(--aa-ink-muted, inherit);
  }

  .env {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--aa-space-2);
  }

  .banner {
    border: 1px solid var(--aa-line, currentColor);
    padding: var(--aa-space-3);
  }

  :global(.outside-consent) {
    position: fixed;
    inset: 0;
    width: min(32rem, calc(100vw - 2rem));
    height: fit-content;
    max-height: calc(100dvh - 2rem);
    margin: auto;
    padding: var(--aa-space-4);
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    background: var(--aa-canvas);
    color: var(--aa-ink);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    box-shadow: var(--aa-shadow);
    outline: none;
  }

  :global(.outside-consent-backdrop) {
    position: fixed;
    inset: 0;
    background: var(--aa-scrim);
  }

  :global(.outside-consent-title) {
    margin: 0;
    font-size: var(--aa-text-md);
  }

  .banner {
    margin: 0;
  }
</style>
