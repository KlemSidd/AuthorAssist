<script lang="ts">
  import AaRadio from "../shell/AaRadio.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import { Input } from "@ui-sdk/svelte/input";
  import { untrack } from "svelte";
  import type { WorkLevelKind, WorkLevels } from "../ipc";
  import { levelOffered, levelTitle, levelWord } from "../forms/forms";

  type Kind = "scene" | "chapter" | "act";

  let {
    above = "",
    below = "",
    busy = false,
    levels = null,
    levelsInUse = [],
    onConfirm,
    onClose,
  }: {
    above?: string;
    below?: string;
    busy?: boolean;
    /** The work's labels. `null` (no work.json) keeps Scene / Chapter / Act. */
    levels?: WorkLevels | null;
    levelsInUse?: WorkLevelKind[];
    onConfirm?: (kind: Kind, name: string) => void;
    onClose?: () => void;
  } = $props();

  /** Backend kinds keep their names; only the words and the offer change. */
  const slot: Record<Kind, WorkLevelKind> = { scene: "scene", chapter: "unit", act: "group" };
  const kinds = $derived(
    (["scene", "chapter", "act"] as const).filter((k) => levelOffered(levels, levelsInUse, slot[k])),
  );
  const labels = $derived({
    scene: levelTitle(levels, "scene"),
    chapter: levelTitle(levels, "unit"),
    act: levelTitle(levels, "group"),
  } as Record<Kind, string>);

  let kind = $state<Kind>("scene");
  let name = $state(untrack(() => levelTitle(levels, "scene")));

  function preview(text: string): string {
    const t = text.trim();
    if (t.length <= 280) {
      return t || "(empty)";
    }
    return `${t.slice(0, 280)}…`;
  }

  function setKind(next: Kind) {
    kind = next;
    if (!name.trim() || Object.values(labels).includes(name)) {
      name = labels[next];
    }
  }
</script>

<section class="split aa-pane" data-testid="split-here">
  <header>
    <h1>Split here</h1>
    <p class="aa-lede">Text above stays in this document. Text below becomes the new item.</p>
    <Button class="tool" onclick={() => onClose?.()}>Close</Button>
  </header>

  <fieldset>
    <legend>New item</legend>
    <RadioGroup
      class="aa-radio-group"
      value={kind}
      onValueChange={(next) => {
        if (next !== null) setKind(next);
      }}
    >
      {#each kinds as k (k)}
        <label><AaRadio value={k} /> {labels[k]}</label>
      {/each}
    </RadioGroup>
  </fieldset>

  <label class="stack">
    Name
    <Input bind:value={name} />
  </label>

  <div class="cols aa-cols">
    <div>
      <h2>Stays here</h2>
      <pre>{preview(above)}</pre>
    </div>
    <div>
      <h2>New {levelWord(levels, slot[kind])}</h2>
      <pre>{preview(below)}</pre>
    </div>
  </div>

  <div class="aa-actions">
    <Button
      class="primary"
      disabled={busy || !below.trim() || !name.trim()}
      onclick={() => onConfirm?.(kind, name.trim())}
    >
      Split
    </Button>
  </div>
</section>

<style>
  .split {
    max-width: 42rem;
  }

  header {
    position: relative;
    padding-right: 5rem;
  }

  header :global(.tool) {
    position: absolute;
    top: 0;
    right: 0;
  }

  fieldset {
    flex-direction: row;
    flex-wrap: wrap;
    gap: var(--aa-space-4);
  }

  .stack {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: var(--aa-text-sm);
  }

  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.8rem;
  }

  h2 {
    margin: 0 0 0.3rem;
    font-size: var(--aa-text-sm);
  }

  pre {
    margin: 0;
    padding: var(--aa-space-3);
    border: none;
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
    white-space: pre-wrap;
    font-size: var(--aa-text-sm);
    max-height: 12rem;
    overflow: auto;
    color: var(--aa-muted);
  }

  label {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: var(--aa-text-sm);
  }

  @media (max-width: 720px) {
    fieldset {
      flex-direction: column;
      align-items: flex-start;
      gap: var(--aa-space-2);
    }

    .cols {
      grid-template-columns: 1fr;
    }
  }
</style>
