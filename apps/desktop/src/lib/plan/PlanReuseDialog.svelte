<script lang="ts">
  /**
   * Reuse a scene from the first draft in a scene-list row (scenario C,
   * salvage). Copy text copies the scene's prose when the outline is built;
   * Reference only links it. The first draft is never changed.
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
  import { Listbox, ListboxItem } from "@ui-sdk/svelte/listbox";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import AaRadio from "../shell/AaRadio.svelte";
  import type { PlanDraftScene } from "../ipc";

  let {
    rowTitle,
    scenes,
    usedRels = [],
    onCancel,
    onConfirm,
  }: {
    rowTitle: string;
    scenes: PlanDraftScene[];
    /** Scenes another row already reuses. */
    usedRels?: string[];
    onCancel: () => void;
    onConfirm: (scene: PlanDraftScene, carry: "text" | "reference") => void;
  } = $props();

  let open = $state(true);
  let picked = $state<string | null>(null);
  let carry = $state<"text" | "reference">("text");
  const chosen = $derived(scenes.find((s) => s.rel === picked) ?? null);
</script>

<Dialog
  bind:open
  presentation="dialog"
  onOpenChange={(next) => {
    if (!next) onCancel();
  }}
>
  <DialogBackdrop class="holdings-backdrop" />
  <DialogContent class="holdings-sheet plan-reuse" data-testid="plan-reuse-dialog">
    <div class="body">
      <DialogTitle class="holdings-title">Reuse a scene in “{rowTitle}”</DialogTitle>
      <DialogDescription class="aa-lede">Choose a scene from the first draft. The draft itself is never changed.</DialogDescription>
      <Listbox class="scenes" aria-label="First draft scenes" value={picked} onValueChange={(v) => (picked = v as string)}>
        {#each scenes as scene (scene.rel)}
          <ListboxItem class="scene" value={scene.rel} label={scene.title} data-testid={`plan-reuse-${scene.title}`}>
            <span class="title">{scene.title}</span>
            <span class="meta"
              >{scene.chapter ? `${scene.chapter} · ` : ""}{scene.words.toLocaleString()} w{usedRels.includes(scene.rel)
                ? " · used"
                : ""}</span
            >
          </ListboxItem>
        {/each}
      </Listbox>
      <RadioGroup class="carry" aria-label="How to reuse it" value={carry} onValueChange={(v) => (carry = v === "reference" ? "reference" : "text")}>
        <label><AaRadio value="text" data-testid="plan-reuse-text" /> Copy its text into the new scene when you build</label>
        <label><AaRadio value="reference" data-testid="plan-reuse-reference" /> Reference only, so the coach and Draft vs plan can compare</label>
      </RadioGroup>
      <div class="actions aa-actions">
        <DialogClose class="tool">Cancel</DialogClose>
        <Button class="primary" data-testid="plan-reuse-confirm" disabled={!chosen} onclick={() => chosen && onConfirm(chosen, carry)}
          >Reuse it</Button
        >
      </div>
    </div>
  </DialogContent>
</Dialog>

<style>
  :global(.holdings-sheet.plan-reuse) {
    width: min(36rem, calc(100vw - 2rem));
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    padding: 1rem 1.1rem;
  }

  .body :global(.scenes) {
    max-height: 40vh;
    overflow: auto;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.25rem;
  }

  .body :global(.scene) {
    display: flex;
    justify-content: space-between;
    gap: 0.6rem;
    padding: 0.3rem 0.5rem;
    border-radius: var(--aa-radius-sm);
    cursor: pointer;
    font-size: var(--aa-text-sm);
  }

  .body :global(.scene[data-highlighted]) {
    background: var(--aa-hover);
  }

  .body :global(.scene[data-selected]) {
    background: var(--aa-selected);
  }

  .meta {
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
  }

  .body :global(.carry) {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: var(--aa-text-sm);
  }

  .body :global(.carry label) {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .actions {
    background: var(--aa-canvas);
  }
</style>
