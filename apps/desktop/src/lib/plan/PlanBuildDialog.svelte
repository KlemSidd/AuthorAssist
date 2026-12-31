<script lang="ts">
  /**
   * Build outline preview (docs/snowflake-design.md § Scene list grid and
   * Build outline, SD4). Shows what will be created, the text each new scene
   * gets, and suggestions. Nothing is built until the writer confirms.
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
  import type { PlanBuildPreview } from "../ipc";

  let {
    preview,
    busy = false,
    error = null,
    onCancel,
    onConfirm,
  }: {
    preview: PlanBuildPreview;
    busy?: boolean;
    error?: string | null;
    onCancel: () => void;
    onConfirm: () => void;
  } = $props();

  let open = $state(true);
  const sample = $derived(preview.items.find((i) => i.kind === "scene" && i.body));
</script>

<Dialog
  bind:open
  presentation="dialog"
  onOpenChange={(next) => {
    if (!next) onCancel();
  }}
>
  <DialogBackdrop class="holdings-backdrop" />
  <DialogContent class="holdings-sheet plan-build" data-testid="plan-build-dialog">
    <div class="body">
      <DialogTitle class="holdings-title">Build outline from the scene list</DialogTitle>
      <DialogDescription class="aa-lede">
        Creates chapters and scenes in the outline. Each scene gets its heading, <code>@pov:</code>, and
        <code>%Synopsis:</code> from its row. No prose is written, and nothing already in the outline moves. You can undo
        it right after.
      </DialogDescription>
      <div class="cols">
        <ol class="items" data-testid="plan-build-items">
          {#each preview.items as item, i (`${item.kind}-${item.title}-${i}`)}
            <li class={item.kind}>
              {item.kind === "chapter" ? "▸" : "+"}
              {item.title}
              {#if item.reuse}<span class="faint">(existing)</span>{/if}
            </li>
          {/each}
          {#if preview.items.length === 0}
            <li class="faint">Nothing new to build.</li>
          {/if}
        </ol>
        <div>
          {#if sample?.body}
            <pre class="sample">{sample.body}</pre>
          {/if}
          <ul class="notes">
            <li class="ok">{preview.chapters} new {preview.chapters === 1 ? "chapter" : "chapters"}, {preview.scenes}
              {preview.scenes === 1 ? "scene" : "scenes"}</li>
            {#each preview.warnings as w (w)}
              <li class="warn">{w}</li>
            {/each}
            {#if preview.skipped.length > 0}
              <li class="faint">{preview.skipped.length} already in the outline, left as they are</li>
            {/if}
          </ul>
        </div>
      </div>
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
      <div class="actions aa-actions">
        <DialogClose class="tool" disabled={busy}>Cancel</DialogClose>
        <Button class="primary" data-testid="plan-build-confirm" disabled={busy || preview.scenes === 0} onclick={onConfirm}>
          Build {preview.scenes} {preview.scenes === 1 ? "scene" : "scenes"}
        </Button>
      </div>
    </div>
  </DialogContent>
</Dialog>

<style>
  :global(.holdings-sheet.plan-build) {
    width: min(46rem, calc(100vw - 2rem));
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 1rem 1.1rem;
  }

  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1rem;
  }

  .items {
    list-style: none;
    margin: 0;
    padding: 0.6rem 0.8rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    max-height: 40vh;
    overflow: auto;
    font-size: var(--aa-text-sm);
    line-height: 1.8;
  }

  .items .scene {
    padding-left: 1.2rem;
    color: var(--aa-ok);
  }

  .sample {
    margin: 0 0 0.6rem;
    padding: 0.6rem 0.8rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    font-size: var(--aa-text-xs);
    white-space: pre-wrap;
  }

  .notes {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: var(--aa-text-sm);
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .warn {
    color: var(--aa-warning);
  }

  .faint {
    color: var(--aa-faint);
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
