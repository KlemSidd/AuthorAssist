<script lang="ts">
  /**
   * Start fresh from a work in progress (docs/snowflake-design.md § Scenario
   * C). Creates a new version with a copy of the manuscript and its own
   * plan; the draft is only read.
   */
  import { untrack } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import {
    Dialog,
    DialogBackdrop,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogTitle,
  } from "@ui-sdk/svelte/dialog";
  import AaCheck from "../shell/AaCheck.svelte";

  let {
    sourceTitle,
    sourceHasPlan = false,
    busy = false,
    error = null,
    onCancel,
    onConfirm,
  }: {
    sourceTitle: string;
    sourceHasPlan?: boolean;
    busy?: boolean;
    error?: string | null;
    onCancel: () => void;
    onConfirm: (choice: { title: string; cast: boolean; plan: boolean; sceneList: boolean }) => void;
  } = $props();

  let open = $state(true);
  let title = $state(untrack(() => `${sourceTitle} (second draft)`));
  let cast = $state(true);
  let plan = $state(false);
  let sceneList = $state(false);

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !title.trim()) return;
    onConfirm({ title: title.trim(), cast, plan: plan && sourceHasPlan, sceneList });
  }
</script>

<Dialog
  bind:open
  presentation="dialog"
  onOpenChange={(next) => {
    if (!next) onCancel();
  }}
>
  <DialogBackdrop class="holdings-backdrop" />
  <DialogContent class="holdings-sheet plan-fresh" data-testid="plan-fresh-dialog">
    <form onsubmit={submit}>
      <DialogTitle class="holdings-title">Start fresh from this draft</DialogTitle>
      <DialogDescription class="aa-lede">
        Creates a new version of “{sourceTitle}” with a copy of its manuscript: the same chapters and scenes, in the same
        order, with the same text, for you to rework. Its plan starts at step 1. The draft stays as it is: it is only read,
        never changed.
      </DialogDescription>
      <label class="field">
        Title
        <Input bind:value={title} data-testid="plan-fresh-title" />
      </label>
      <p class="group">Bring over</p>
      <label class="row">
        <AaCheck checked={cast} data-testid="plan-fresh-cast" onToggle={(v) => (cast = v)} />
        The character step's cast and its fields
      </label>
      {#if sourceHasPlan}
        <label class="row">
          <AaCheck checked={plan} data-testid="plan-fresh-plan" onToggle={(v) => (plan = v)} />
          This draft's plan notes, as a starting point
        </label>
      {/if}
      <label class="row">
        <AaCheck checked={sceneList} data-testid="plan-fresh-scenes" onToggle={(v) => (sceneList = v)} />
        The draft's scenes as the starting scene list, each row linked to its copy
      </label>
      <p class="note">
        The new version shares the draft's place in your series: facts that become true in the draft don't apply to it, and
        the other way round.
      </p>
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
      <div class="actions aa-actions">
        <DialogClose class="tool" disabled={busy}>Cancel</DialogClose>
        <Button type="submit" class="primary" data-testid="plan-fresh-confirm" disabled={busy || !title.trim()}>
          Create the new version
        </Button>
      </div>
    </form>
  </DialogContent>
</Dialog>

<style>
  :global(.holdings-sheet.plan-fresh) {
    width: min(38rem, calc(100vw - 2rem));
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    margin: 0;
    padding: 1rem 1.1rem;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .field :global(input) {
    font: inherit;
    color: var(--aa-ink);
    background: var(--aa-panel);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.4em 0.55em;
  }

  .group {
    margin: 0.3rem 0 0;
    font-size: var(--aa-text-xs);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--aa-faint);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: var(--aa-text-sm);
  }

  .note {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .alert {
    margin: 0;
    color: var(--aa-danger);
    font-size: var(--aa-text-sm);
  }

  .actions {
    background: var(--aa-canvas);
  }
</style>
