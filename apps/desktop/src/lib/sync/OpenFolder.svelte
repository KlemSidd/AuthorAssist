<script lang="ts">
  /** "Open existing universe" from a folder that Export universe made. */
  import { Button } from "@ui-sdk/svelte/button";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onDestroy } from "svelte";
  import { formatInvokeError, universeOpenFolder } from "../ipc";

  let {
    busy = $bindable(false),
    onCancel,
    onAdded,
  }: {
    /** The copy is running. */
    busy?: boolean;
    onCancel: () => void;
    onAdded: (id: string) => void;
  } = $props();

  let failed = $state<string | null>(null);
  let gone = false;
  onDestroy(() => {
    gone = true;
    busy = false;
  });

  async function choose() {
    if (busy) return;
    failed = null;
    try {
      const src = await open({ directory: true, multiple: false, title: "Exported universe" });
      if (typeof src !== "string" || gone) return;
      busy = true;
      const added = await universeOpenFolder(src);
      // The writer left the Library meanwhile: leave them where they are.
      if (gone) return;
      busy = false;
      onAdded(added.universe.id);
    } catch (e) {
      const err = formatInvokeError(e);
      failed =
        err.code === "sync-running" ? "Sync is running. Try again when it finishes." : err.message;
      busy = false;
    }
  }
</script>

<p class="aa-lede">
  On the other computer, open the Library and choose Export universe… from the universe's ⋯ menu.
  Then choose that folder here.
</p>
<p class="hint">
  AuthorAssist makes its own copy and leaves the folder as it is. An export leaves out your Git
  address, your sign-ins, and the records of who wrote what. If you use Sync, set it up again.
</p>
<div class="actions">
  <Button disabled={busy} onclick={onCancel}>Cancel</Button>
  <Button class="primary" disabled={busy} onclick={() => void choose()}>Choose folder…</Button>
</div>
{#if busy}
  <p class="hint" role="status">Copying your universe…</p>
{:else if failed}
  <p class="problem" role="alert">{failed}</p>
{/if}

<style>
  p {
    margin: 0;
  }

  .hint {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .problem {
    font-size: var(--aa-text-sm);
    color: var(--aa-danger);
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-2);
  }
</style>
