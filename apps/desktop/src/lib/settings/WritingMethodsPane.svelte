<script lang="ts">
  /**
   * Settings → Writing methods (docs/writing-methods.md § A shipped pack and
   * the writer's version, WM19). Each shipped method, and your saved
   * version of it. Reset forgets your version, after a warning; plans you
   * already started keep their own steps and notes.
   */
  import { onMount } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import {
    AlertDialog,
    AlertDialogBackdrop,
    AlertDialogClose,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogTitle,
  } from "@ui-sdk/svelte/alert-dialog";
  import { formatInvokeError, planPackReset, planPackVersions, type InvokeError } from "../ipc";
  import type { PackVersionInfo } from "../ipc.gen";

  let { onError }: { onError?: (err: InvokeError) => void } = $props();

  let rows = $state<PackVersionInfo[]>([]);
  let busy = $state(false);
  /** The pack Reset would act on, kept while the dialog closes. */
  let confirm = $state<PackVersionInfo | null>(null);
  let confirmOpen = $state(false);

  async function load() {
    try {
      rows = await planPackVersions();
    } catch (err) {
      onError?.(formatInvokeError(err));
    }
  }

  onMount(() => {
    void load();
  });

  function when(at: string): string {
    const d = new Date(at);
    return Number.isNaN(d.getTime()) ? at : d.toLocaleString();
  }

  /** What Reset would discard, in words. */
  function changes(row: PackVersionInfo): string[] {
    const o = row.user?.overlay;
    if (!o) return [];
    const out: string[] = [];
    const n = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;
    if (Object.keys(o.labels).length) out.push(n(Object.keys(o.labels).length, "renamed step", "renamed steps"));
    if (o.added.length) out.push(n(o.added.length, "step you added", "steps you added"));
    if (o.on.length || o.off.length) out.push("which steps start on");
    if (o.order.length) out.push("your step order");
    if (Object.keys(o.targets).length) out.push("your targets");
    if (o.ignoredChecks.length) out.push(n(o.ignoredChecks.length, "ignored check", "ignored checks"));
    if (Object.keys(o.aims).length) out.push("your aims");
    if (Object.keys(o.tests).length) out.push("checks you picked");
    return out;
  }

  async function reset(row: PackVersionInfo) {
    busy = true;
    try {
      await planPackReset(row.pack.id);
      confirmOpen = false;
      await load();
    } catch (err) {
      onError?.(formatInvokeError(err));
    } finally {
      busy = false;
    }
  }
</script>

<h2>Writing methods</h2>
<p class="aa-lede">
  Planning methods that ship with AuthorAssist. To make your own version of one, shape a plan the way you like and
  choose <strong>Save as my default</strong> in its Edit steps dialog. New plans with that method start from your
  version; plans you already started keep their own steps. Your versions stay on this computer and do not sync with
  your universe. To carry them to another computer, use Settings file.
</p>

<ul class="packs" data-testid="writing-methods">
  {#each rows as row (row.pack.id)}
    <li data-testid={`writing-method-${row.pack.id}`}>
      <div class="what">
        <span class="name">{row.pack.label}</span>
        {#if row.user}
          <span class="meta">
            Your version, saved {when(row.user.savedAt)}{changes(row).length ? ` · ${changes(row).join(", ")}` : ""}
          </span>
          {#each row.user.notices as notice}
            <span class="meta notice">{notice}</span>
          {/each}
        {:else}
          <span class="meta">As shipped (version {row.pack.version})</span>
        {/if}
      </div>
      {#if row.user}
        <Button class="tool" data-testid={`writing-method-reset-${row.pack.id}`} disabled={busy} onclick={() => {
            confirm = row;
            confirmOpen = true;
          }}
          >Reset to shipped…</Button
        >
      {/if}
    </li>
  {/each}
</ul>

<AlertDialog
  open={confirmOpen}
  onOpenChange={(next) => {
    confirmOpen = next;
  }}
>
  <AlertDialogBackdrop class="holdings-backdrop" />
  <AlertDialogContent class="holdings-sheet" data-testid="writing-method-reset-confirm">
    {#if confirm}
      {const row = $derived(confirm)}
      <div class="body">
        <AlertDialogTitle class="holdings-title">Reset {row.pack.label} to shipped?</AlertDialogTitle>
        <AlertDialogDescription class="aa-lede">
          This forgets your saved version{changes(row).length ? ` (${changes(row).join(", ")})` : ""}. New plans will
          start from {row.pack.label} as this version of AuthorAssist ships it. Plans you already started, and all of
          their notes, stay exactly as they are. This cannot be undone.
        </AlertDialogDescription>
        <div class="actions aa-actions">
          <AlertDialogClose class="primary">Cancel</AlertDialogClose>
          <Button class="tool danger" data-testid="writing-method-reset-yes" disabled={busy} onclick={() => void reset(row)}
            >Reset to shipped</Button
          >
        </div>
      </div>
    {/if}
  </AlertDialogContent>
</AlertDialog>

<style>
  .packs {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    max-width: 44rem;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.8rem;
    padding: 0.6rem 0.8rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
  }

  .what {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .name {
    font-weight: 600;
  }

  .meta {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 1rem 1.1rem;
    max-width: 34rem;
  }
</style>
