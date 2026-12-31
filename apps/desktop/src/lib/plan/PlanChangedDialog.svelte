<script lang="ts">
  /**
   * What changed? (docs/snowflake-design.md § Going back: Review marks).
   * The upstream text when this step was marked done, from git history, and
   * now. Data only: it changes nothing, and the writer decides what to do.
   */
  import { Button } from "@ui-sdk/svelte/button";
  import {
    Dialog,
    DialogBackdrop,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogTitle,
  } from "@ui-sdk/svelte/dialog";
  import type { PlanWhatChanged } from "../ipc";

  let {
    changed,
    onClose,
    onStillFine,
    onAsk = null,
  }: {
    changed: PlanWhatChanged;
    onClose: () => void;
    onStillFine: () => void;
    /** Open the coach on this step. Absent when story chat is off. */
    onAsk?: (() => void) | null;
  } = $props();

  let open = $state(true);
</script>

<Dialog
  bind:open
  presentation="dialog"
  onOpenChange={(next) => {
    if (!next) onClose();
  }}
>
  <DialogBackdrop class="holdings-backdrop" />
  <DialogContent class="holdings-sheet plan-changed" data-testid="plan-changed-dialog">
    <div class="body">
      <DialogTitle class="holdings-title">What changed before {changed.label}</DialogTitle>
      <DialogDescription class="aa-lede">
        These steps changed after you marked {changed.label} done. Nothing here changes your plan.
      </DialogDescription>
      {#each changed.upstream as up (up.step)}
        <section class="change" data-testid={`plan-changed-${up.step}`}>
          <h3>{up.label}</h3>
          <div class="cols">
            <div>
              <p class="tag">When you marked it done</p>
              {#if up.before !== null && up.before !== undefined}
                <pre>{up.before}</pre>
              {:else}
                <p class="faint">Not in this universe's history. Sync saves history; the text from then isn't available.</p>
              {/if}
            </div>
            <div>
              <p class="tag">Now</p>
              <pre>{up.now}</pre>
            </div>
          </div>
        </section>
      {/each}
      <div class="actions aa-actions">
        {#if onAsk}
          <Button class="tool" data-testid="plan-changed-ask" onclick={() => onAsk?.()}>Ask the coach</Button>
        {/if}
        <Button class="tool" data-testid="plan-changed-fine" onclick={onStillFine}>Still fine</Button>
        <DialogClose class="primary">Close</DialogClose>
      </div>
    </div>
  </DialogContent>
</Dialog>

<style>
  :global(.holdings-sheet.plan-changed) {
    width: min(52rem, calc(100vw - 2rem));
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 1rem 1.1rem;
  }

  h3 {
    margin: 0 0 0.4rem;
    font-size: var(--aa-text-md);
  }

  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.8rem;
  }

  .tag {
    margin: 0 0 0.25rem;
    font-size: var(--aa-text-xs);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--aa-faint);
  }

  pre {
    margin: 0;
    padding: 0.6rem 0.8rem;
    max-height: 30vh;
    overflow: auto;
    white-space: pre-wrap;
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-sm);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    background: var(--aa-panel);
  }

  .faint {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .actions {
    background: var(--aa-canvas);
  }
</style>
