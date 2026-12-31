<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import MergeHost from "../cm/MergeHost.svelte";
  import SignIn from "./SignIn.svelte";
  import { onDestroy } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { listenerBag } from "../shell/listeners";
  import {
    formatInvokeError,
    githubCreatePrivateRepo,
    syncAbortMerge,
    syncCommitMerge,
    syncConflictFiles,
    syncResolveFile,
    syncRun,
    syncSetIdentity,
    syncSetRemote,
    syncStatus,
    type ConflictedPath,
    type InvokeError,
    type SyncChip,
    type DirtyFile,
    type SyncMode,
    type SyncStatus,
  } from "../ipc";

  let {
    onError,
    onSynced,
    flushEditors,
    surface = "all",
    heading = false,
    onNeedConfig,
  }: {
    onError?: (err: InvokeError) => void;
    onSynced?: () => void;
    flushEditors?: () => Promise<DirtyFile[]>;
    /** `config` = remote/identity/GitHub; `actions` = Get latest / Save / merge. */
    surface?: "all" | "config" | "actions";
    /** Settings already has its own window title. The Sync window does not repeat it. */
    heading?: boolean;
    onNeedConfig?: () => void;
  } = $props();

  let status = $state<SyncStatus | null>(null);
  let message = $state("");
  let busy = $state(false);
  let identName = $state("");
  let identEmail = $state("");
  let remoteUrl = $state("");
  let conflicts = $state<ConflictedPath[]>([]);
  let selected = $state<string | null>(null);
  let live = $state("");
  let signIn = $state<ReturnType<typeof SignIn> | null>(null);

  const chipLabel: Record<SyncChip, string> = {
    off: "Off",
    ahead: "Ahead",
    behind: "Behind",
    conflict: "Conflict",
    synced: "Synced",
  };

  const current = $derived(conflicts.find((c) => c.path === selected) ?? conflicts[0] ?? null);

  function bookCount(raw: string): string {
    try {
      const parsed = JSON.parse(raw) as { books?: unknown[] };
      return String(parsed.books?.length ?? "?");
    } catch {
      return "?";
    }
  }

  async function createPrivate() {
    busy = true;
    try {
      const repo = await githubCreatePrivateRepo();
      if (!repo.private) {
        onError?.({
          code: "github-public-forbidden",
          message: "GitHub refused to create a public repo from the easy button.",
        });
        return;
      }
      remoteUrl = repo.cloneUrl;
      message = `Private repo ready: ${repo.htmlUrl}`;
      await refresh();
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  // Overlapping refreshes (a universe switch mid-load): only the last lands.
  let refreshTicket = 0;
  async function refresh() {
    const mine = ++refreshTicket;
    try {
      await signIn?.refresh();
      const next = await syncStatus();
      if (mine !== refreshTicket) return;
      status = next;
      // A stale refresh never lands (ticket above), so this is the open
      // universe's remote. A switch clears the field first.
      if (next.remoteUrl) {
        remoteUrl = next.remoteUrl;
      }
      if (status.chip === "conflict") {
        conflicts = await syncConflictFiles();
        selected = conflicts[0]?.path ?? null;
        if (conflicts.length === 0) {
          status = await syncStatus();
          onSynced?.();
        }
      } else {
        conflicts = [];
        selected = null;
      }
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  let pendingMode = $state<SyncMode>("sync");
  let leaseHeld = $state(false);

  async function run(mode: SyncMode, steal = false) {
    busy = true;
    message = "";
    pendingMode = mode;
    if (!steal) {
      leaseHeld = false;
    }
    try {
      const dirty = (await flushEditors?.()) ?? [];
      const report = await syncRun(mode, steal, dirty);
      message = report.message;
      status = report.status;
      conflicts = report.conflicts;
      selected = conflicts[0]?.path ?? null;
      leaseHeld = false;
      if (conflicts.length === 0) {
        onSynced?.();
      }
    } catch (e) {
      const err = formatInvokeError(e);
      if (err.code === "identity-required") {
        status = await syncStatus();
      }
      if (err.code === "lease-held") {
        leaseHeld = true;
      }
      if (err.code === "ssh-host-unknown") {
        await signIn?.checkHost();
      }
      onError?.(err);
    } finally {
      busy = false;
    }
  }

  async function saveIdentity() {
    busy = true;
    try {
      await syncSetIdentity(identName, identEmail);
      await refresh();
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function saveRemote() {
    busy = true;
    try {
      await syncSetRemote(remoteUrl);
      await refresh();
      message = "Remote saved. Sign in to GitHub, or save HTTPS credentials or an SSH key below.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function resolveCurrent(text: string, side?: "ours" | "theirs") {
    if (!current) {
      return;
    }
    busy = true;
    try {
      await syncResolveFile(current.path, text, side);
      conflicts = await syncConflictFiles();
      selected = conflicts[0]?.path ?? null;
      if (conflicts.length === 0) {
        const report = await syncCommitMerge();
        message = report.message;
        status = report.status;
        onSynced?.();
      }
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function abort() {
    busy = true;
    try {
      await syncAbortMerge();
      await refresh();
      message = "Merge aborted.";
      onSynced?.();
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  syncOutside(() => {
    void refresh();
  });

  // An MCP client opened another universe: drop the old universe's remote
  // and identity from the form, then show the new one's.
  const switchListeners = listenerBag();
  switchListeners.add(
    listen("universe:switched", () => {
      remoteUrl = "";
      identName = "";
      identEmail = "";
      void refresh();
    }),
  );

  onDestroy(() => {
    switchListeners.dispose();
  });
</script>

<div class="sync">
  {#if surface !== "config"}
  <div class="row">
    {#if status}
      <span class="chip {status.chip}">{chipLabel[status.chip]}</span>
    {/if}
    <Button disabled={busy} onclick={() => void run("sync")}>Sync</Button>
    <Button disabled={busy} onclick={() => void run("get-latest")}>Get latest</Button>
    <Button disabled={busy} onclick={() => void run("save-to-remote")}>
      Save to remote
    </Button>
  </div>
  {#if message}
    <p class="msg">{message}</p>
  {/if}
  {#if status?.lease}
    <p class="meta">
      {status.lease.ours ? "This device holds" : "Held by"} the write lease
      ({status.lease.name}) until {status.lease.until}.
    </p>
  {/if}
  {#if leaseHeld}
    <p class="meta">
      Steal lock overwrites the other device’s lease. Their unpushed work on the remote can be
      lost. One writer at a time.
    </p>
    <Button disabled={busy} onclick={() => void run(pendingMode, true)}>
      Steal lock
    </Button>
  {/if}
  {#if status?.lastSnapshot}
    <p class="meta">Snapshot {status.lastSnapshot}</p>
  {/if}
  {#if status?.identityNeeded}
    <p class="meta">Git identity is required before Sync. Set it in Tools → Sync…</p>
    {#if onNeedConfig}
      <Button onclick={() => onNeedConfig()}>Open Sync settings</Button>
    {/if}
  {/if}
  {/if}

  {#if surface !== "actions" && (status?.identityNeeded || surface === "config")}
    {#if heading}
      <h2>Sync</h2>
      <p class="aa-lede">Git on a remote you own is the live copy. One writer at a time.</p>
    {:else if surface === "config"}
      <p class="aa-lede">Git on a remote you own is the live copy. One writer at a time.</p>
    {/if}
    <form
      class="ident"
      onsubmit={(e) => {
        e.preventDefault();
        void saveIdentity();
      }}
    >
      <h3>Identity</h3>
      <p class="aa-lede">Name this computer’s git identity. It is saved only in this universe.</p>
      <Input placeholder="Name" bind:value={identName} />
      <Input type="email" placeholder="email@example.com" bind:value={identEmail} />
      <div class="aa-actions">
        <Button type="submit" class="primary" disabled={busy}>Save identity</Button>
      </div>
    </form>
  {/if}

  {#if surface !== "actions"}
  <form
    class="ident"
    onsubmit={(e) => {
      e.preventDefault();
      void saveRemote();
    }}
  >
    <h3>Remote</h3>
    <p class="aa-lede">
      Any git URL you own, over HTTPS or SSH. A private GitHub repo is the easy path. Your own
      server works too: <code>git@backup.example:novels/ember-sea.git</code>.
    </p>
    <label>
      Remote URL (HTTPS or SSH)
      <Input
        placeholder="https://github.com/you/ember-sea.git"
        bind:value={remoteUrl}
      />
    </label>
    <div class="aa-actions">
      <Button type="submit" class="primary" disabled={busy}>Set remote</Button>
    </div>
  </form>
  {/if}

  <SignIn
    bind:this={signIn}
    bind:busy
    show={{
      https: surface !== "actions",
      ssh: surface !== "actions",
      github: surface !== "actions",
      hostTrust: true,
    }}
    {onError}
    onMessage={(text) => (message = text)}
    onCreatePrivate={() => void createPrivate()}
  />

  {#if surface !== "config" && conflicts.length > 0}
    <div class="conflicts">
      <p class="warn">Conflicts — never last-write-wins. Resolve each path, then we snapshot.</p>
      <ul>
        {#each conflicts as c (c.path)}
          <li>
            <Button class={`${current?.path === c.path ? " active" : ""}`}
              onclick={() => (selected = c.path)}
            >
              {c.path}
              <span class="kind">{c.kind}</span>
            </Button>
          </li>
        {/each}
      </ul>
      {#if current?.kind === "universe"}
        <p class="warn">Book order conflict — pick which series order to keep.</p>
        <div class="row">
          <Button disabled={busy} onclick={() => void resolveCurrent(current.ours)}>
            Keep ours ({bookCount(current.ours)} books)
          </Button>
          <Button disabled={busy} onclick={() => void resolveCurrent(current.theirs)}>
            Keep theirs ({bookCount(current.theirs)} books)
          </Button>
        </div>
      {:else if current?.binary}
        <p class="warn">This file is not text. Keep one side.</p>
        <div class="row">
          <Button disabled={busy} onclick={() => void resolveCurrent("", "ours")}>
            Keep ours
          </Button>
          <Button disabled={busy} onclick={() => void resolveCurrent("", "theirs")}>
            Keep theirs
          </Button>
        </div>
      {:else if current}
        {#if current.kind === "nwx"}
          <p class="warn">
            Both sides changed this outline in a way that cannot be combined. Editing the XML by
            hand can drop scenes.
          </p>
        {/if}
        {#key current.path}
          <MergeHost
            path={current.path}
            original={current.ours}
            proposed={current.theirs}
            fileActions={false}
            onLive={(t) => (live = t)}
          />
        {/key}
        <div class="row">
          <Button disabled={busy} onclick={() => void resolveCurrent(live || current.theirs)}>
            Save resolution
          </Button>
        </div>
      {/if}
      <Button disabled={busy} onclick={() => void abort()}>Abort merge</Button>
    </div>
  {/if}
</div>

<style>
  .sync {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-4);
    width: min(36rem, 100%);
  }

  h2,
  h3 {
    margin: 0;
    font-weight: 600;
    color: var(--aa-ink);
  }

  h2 {
    font-size: var(--aa-text-lg);
  }

  h3 {
    font-size: var(--aa-text-md);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    align-items: center;
  }

  .chip {
    font-size: var(--aa-text-xs);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    padding: 0.2em 0.55em;
    border-radius: var(--aa-radius-md);
    border: 1px solid var(--aa-hairline);
  }

  .chip.off {
    color: var(--aa-faint);
  }
  .chip.ahead,
  .chip.behind {
    color: var(--aa-warning);
    border-color: var(--aa-warning);
  }
  .chip.conflict {
    color: var(--aa-danger);
    border-color: var(--aa-danger);
  }
  .chip.synced {
    color: var(--aa-ok);
    border-color: var(--aa-ok);
  }

  .msg {
    margin: 0;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .meta {
    margin: 0;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .warn {
    margin: 0;
    color: var(--aa-danger);
    font-size: var(--aa-text-sm);
  }

  .ident {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--aa-space-3);
  }

  .ident label {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
    flex: 1;
  }

  * :global(input) {
    width: 100%;
    min-width: 0;
  }

  .conflicts ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .conflicts :global(button) {
    padding: 0.3em 0.55em;
    font-size: var(--aa-text-sm);
  }

  .conflicts :global(button.active) {
    border-color: transparent;
  }

  .kind {
    color: var(--aa-faint);
    margin-left: 0.4em;
    font-size: var(--aa-text-xs);
    text-transform: uppercase;
  }

  * :global(button:not(.aa-disclosure)) {
    padding: 0.35em 0.7em;
    font-size: var(--aa-text-sm);
  }
</style>
