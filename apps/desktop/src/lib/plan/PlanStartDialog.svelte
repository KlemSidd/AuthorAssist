<script lang="ts">
  /**
   * Start a Snowflake plan (docs/snowflake-design.md § Start). The steps on
   * by default come from the work's form and target length; the writer can
   * turn any of them on or off here or later.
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
  import { Toggle } from "@ui-sdk/svelte/toggle";
  import AaCheck from "../shell/AaCheck.svelte";
  import AaRadio from "../shell/AaRadio.svelte";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import type { PlanPreview } from "../ipc";

  let {
    preview,
    busy = false,
    error = null,
    characters = [],
    leftOut = [],
    onFresh = null,
    onMethod = null,
    onCancel,
    onConfirm,
  }: {
    preview: PlanPreview;
    busy?: boolean;
    error?: string | null;
    /** Compendium characters that can start the step 3 cast. */
    characters?: { id: string; name: string }[];
    /** Characters left out because they aren't alive at this work's place. */
    leftOut?: string[];
    /** Start fresh from the draft instead (scenario C). */
    onFresh?: (() => void) | null;
    /** Preview another method (docs/writing-methods.md). */
    onMethod?: ((method: string) => void) | null;
    onCancel: () => void;
    /** `steps` is null when starting from your saved version, which sets them. */
    onConfirm: (
      steps: string[] | null,
      cast: string[],
      fromOutline: boolean,
      shipped: boolean,
      shape: string | null,
    ) => void;
  } = $props();

  let open = $state(true);
  let on = $state<Record<string, boolean>>({});
  let useCast = $state(true);
  let startFrom = $state<"outline" | "step1">("outline");
  /** Start from your saved version of this method (WM19), when you have one. */
  let useSaved = $state(true);
  /** A shape preset to mark on the scene list (SH1); the Shape method starts with one. */
  let shapeChoice = $state<string>("three-act");
  const saved = $derived(!!preview.userVersion && useSaved);

  function savedDate(at: string): string {
    const d = new Date(at);
    return Number.isNaN(d.getTime()) ? at : d.toLocaleDateString();
  }

  function isOn(id: string): boolean {
    return on[id] ?? preview.steps.find((s) => s.id === id)?.on ?? false;
  }

  const FORM_WORDS: Record<string, string> = {
    novel: "a novel",
    novella: "a novella",
    novelette: "a novelette",
    "short-story": "a short story",
    flash: "a flash piece",
    serial: "a serial",
    collection: "a collection",
    custom: "this work",
  };

  const chosen = $derived(preview.steps.filter((s) => isOn(s.id)).map((s) => s.id));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    onConfirm(
      saved ? null : chosen,
      useCast && isOn("characters") ? characters.map((c) => c.id) : [],
      !!preview.draft && startFrom === "outline" && isOn("scenes"),
      !saved,
      preview.method === "shape" && shapeChoice !== "" ? shapeChoice : null,
    );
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
  <DialogContent class="holdings-sheet plan-start" data-testid="plan-start-dialog">
    <form onsubmit={submit}>
      <DialogTitle class="holdings-title">
        {preview.method === "snowflake"
          ? "Plan this work with the Snowflake method"
          : preview.method === "revision"
            ? "Map this draft for revision"
            : preview.method === "misbelief"
              ? "Plan this work from a false belief"
              : preview.method === "discovery"
                ? "Keep a discovery log"
                : "Plan this work"}
      </DialogTitle>
      {#if preview.packs.length > 1 && onMethod}
        <RadioGroup
          class="methods"
          aria-label="Method"
          value={preview.method}
          onValueChange={(v) => {
            if (typeof v === "string" && v !== preview.method) {
              on = {};
              onMethod?.(v);
            }
          }}
        >
          {#each preview.packs as pack (pack.id)}
            <label><AaRadio value={pack.id} data-testid={`plan-start-method-${pack.id}`} /> {pack.label}</label>
          {/each}
        </RadioGroup>
      {/if}
      <DialogDescription class="aa-lede">
        {#if preview.method === "snowflake"}
          Start with one sentence and grow it, step by step, into characters, a synopsis, and a scene list. Each step is
          a short note you write. You can do the steps in any order, skip any of them, and go back at any time.
        {:else if preview.method === "shape"}
          Mark the turns of a shape on a scene list: pick a preset, or none. A missing turn is a suggestion, never a
          block, and nothing here sets percentages or page counts.
        {:else if preview.method === "discovery"}
          For drafting to find the story: a log of what the draft shows you, what surprised you, and what you are
          curious about. Nothing is required before you write. Tentpoles, the scenes you already know, are off until you
          want them.
          {#if preview.draft}
            <span class="recommend" data-testid="plan-start-recommend-revision"
              >You already have a draft; Revision maps it scene by scene. A discovery log still works beside it.</span
            >
          {/if}
        {:else if preview.method === "misbelief"}
          Start from character: what someone believes that the story will press, where it came from, and what each scene
          does to it. A story with no false belief, or a character who already knows the truth, is a complete answer.
        {:else if preview.method === "revision"}
          One row per scene the draft already has: what it does, what changes, and your mark (keep, cut, move, or
          unsure). Marks are notes to yourself; no scene moves or changes.
        {:else if preview.steps.length === 0}
          Your own ladder: the plan starts empty and you add the steps you want, each with its own note. Rename, reorder,
          or drop any of them at any time.
        {:else}
          Each step is a short note you write. You can do the steps in any order, skip any of them, and go back at any
          time.
        {/if}
      </DialogDescription>
      {#if preview.method === "shape"}
        <RadioGroup
          class="methods shapes"
          aria-label="Shape"
          value={shapeChoice}
          onValueChange={(v) => (shapeChoice = typeof v === "string" ? v : "")}
        >
          {#each preview.shapes as shape (shape.id)}
            <label title={shape.help}
              ><AaRadio value={shape.id} data-testid={`plan-start-shape-${shape.id}`} /> {shape.label}</label
            >
          {/each}
          <label><AaRadio value="" data-testid="plan-start-shape-none" /> None</label>
        </RadioGroup>
        {#if preview.shapes.find((s) => s.id === shapeChoice)}
          <p class="note" data-testid="plan-start-shape-help">
            {preview.shapes.find((s) => s.id === shapeChoice)?.help}
          </p>
        {/if}
      {/if}
      {#if preview.pickup.length > 0 || preview.leftAsNotes.length > 0}
        <p class="note" data-testid="plan-start-pickup">
          {#if preview.pickup.length > 0}
            Picks back up {preview.pickup.length === 1 ? "this note" : "these notes"}: {preview.pickup.join(", ")}.
          {/if}
          {#if preview.leftAsNotes.length > 0}
            {preview.leftAsNotes.join(", ")}
            {preview.leftAsNotes.length === 1 ? "stays" : "stay"} in the plan folder as an ordinary note.
          {/if}
        </p>
      {/if}
      {#if preview.draft}
        {const d = $derived(preview.draft)}
        <div class="draft" data-testid="plan-start-draft">
          <p>
            This work already has a draft: {d.chapters}
            {d.chapters === 1 ? "chapter" : "chapters"}, {d.scenes} {d.scenes === 1 ? "scene" : "scenes"},
            {d.words.toLocaleString()} words. {d.withSynopsis} {d.withSynopsis === 1 ? "scene has" : "scenes have"} a synopsis
            and {d.withPov} a POV tag. The plan goes beside it; your chapters and scenes are not changed.
          </p>
          {#if isOn("scenes")}
            <RadioGroup
              class="start-from"
              aria-label="Start from"
              value={startFrom}
              onValueChange={(v) => (startFrom = v === "step1" ? "step1" : "outline")}
            >
              <label><AaRadio value="outline" data-testid="plan-start-outline" /> Start from your outline: one row per scene,
                each linked to it</label>
              <label><AaRadio value="step1" data-testid="plan-start-step1" /> Start at step 1, as for a new work</label>
            </RadioGroup>
          {/if}
          {#if onFresh}
            <Button class="tool" data-testid="plan-start-fresh" onclick={() => onFresh?.()}
              >Or start fresh: a new version that only reads this draft…</Button
            >
          {/if}
        </div>
      {/if}
      {#if preview.userVersion}
        <label class="cast">
          <AaCheck checked={useSaved} data-testid="plan-start-saved" onToggle={(next) => (useSaved = next)} />
          Start from your saved version (saved {savedDate(preview.userVersion)})
        </label>
        {#if saved}
          <p class="note" data-testid="plan-start-saved-note">
            Steps, names, order, targets, aims, and checks come from your saved version. Untick to start from the
            method as shipped.
          </p>
        {/if}
      {/if}
      {#if preview.steps.length > 0 && !saved}
      <p class="sized" data-testid="plan-start-sizing">
        Sized for {FORM_WORDS[preview.sizing.form] ?? "this work"} of about {preview.sizing.basisWords.toLocaleString()}
        words. Choose the steps you want; you can change this later.
      </p>
      <div class="chips" role="group" aria-label="Steps in this plan">
        {#each preview.steps as step (step.id)}
          <Toggle
            class="chip"
            pressed={isOn(step.id)}
            data-testid={`plan-start-step-${step.id}`}
            onPressedChange={(next) => (on = { ...on, [step.id]: next })}
          >
            {step.number} · {step.label}{step.optional ? " (optional)" : ""}
          </Toggle>
        {/each}
      </div>
      {/if}
      {#if characters.length > 0 && isOn("characters")}
        <label class="cast">
          <AaCheck checked={useCast} data-testid="plan-start-cast" onToggle={(next) => (useCast = next)} />
          Start the character step with the Compendium's {characters.length}
          {characters.length === 1 ? "character" : "characters"}
        </label>
        {#if leftOut.length > 0}
          <p class="note" data-testid="plan-start-left-out">
            Left out, not alive at this point in the series: {leftOut.join(", ")}. You can add them in the character step.
          </p>
        {/if}
      {/if}
      <dl class="where">
        <dt>Story steps</dt>
        <dd>Plan notes in this work's Plot folder. Plain 1.5 notes; not exported and not counted as words.</dd>
        <dt>Character steps</dt>
        <dd>Character sheets in the Compendium, which the other tools already read.</dd>
        <dt>Progress</dt>
        <dd>This work's <code>work.json</code>. Marking a step done is optional.</dd>
      </dl>
      <p class="note">The steps, notes, and checks work without an AI model.</p>
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
      <div class="actions aa-actions">
        <DialogClose class="tool" disabled={busy}>Not now</DialogClose>
        <Button
          type="submit"
          class="primary"
          data-testid="plan-start-confirm"
          disabled={busy || (!saved && chosen.length === 0 && preview.steps.length > 0)}
        >
          Start the plan
        </Button>
      </div>
    </form>
  </DialogContent>
</Dialog>

<style>
  :global(.holdings-sheet.plan-start) {
    width: min(44rem, calc(100vw - 2rem));
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    margin: 0;
    padding: 1rem 1.1rem;
    max-width: 44rem;
  }

  .sized,
  .note {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  form :global(.methods) {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1rem;
    font-size: var(--aa-text-sm);
  }

  form :global(.methods label) {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  .recommend {
    display: block;
    margin-top: 0.4rem;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }

  .chips :global(.chip) {
    font-size: var(--aa-text-xs);
    padding: 2px 9px;
    border-radius: 999px;
    border: 1px solid var(--aa-hairline);
    color: var(--aa-faint);
    background: transparent;
    text-decoration: line-through;
  }

  .chips :global(.chip[data-pressed]) {
    border-color: var(--aa-accent);
    color: var(--aa-ink);
    text-decoration: none;
  }

  .draft {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    padding: 0.6rem 0.8rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    font-size: var(--aa-text-sm);
  }

  .draft p {
    margin: 0;
    color: var(--aa-muted);
  }

  .draft :global(.start-from) {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .draft label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .cast {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: var(--aa-text-sm);
  }

  .where {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.3rem 0.9rem;
    margin: 0;
    font-size: var(--aa-text-sm);
  }

  .where dt {
    font-weight: 600;
  }

  .where dd {
    margin: 0;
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
