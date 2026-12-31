<script lang="ts">
  /**
   * Selection rewrite (design § Selection rewrite). The writer picks a
   * preset or types an instruction, previews the result as a word diff, and
   * chooses Apply, Try again, or Discard. Apply edits the open buffer in one
   * transaction; nothing reaches the replica until the editor saves.
   */
  import { onDestroy } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import AaRadio from "../shell/AaRadio.svelte";
  import { formatInvokeError } from "../ipc";
  import type { RewritePreset, RewriteResult } from "../ipc.gen";
  import { rewriteAbort, rewriteSelection } from "../story/ipc";
  import { wordDiff } from "./diff";
  import type { RewriteTarget } from "./types";

  let {
    target,
    onApply,
    onClose,
    onOpenSettings,
  }: {
    target: RewriteTarget;
    /** Replace the span; false when the text changed since the request. */
    onApply: (target: RewriteTarget, text: string) => boolean;
    onClose: () => void;
    onOpenSettings?: () => void;
  } = $props();

  const presets: { value: RewritePreset; label: string }[] = [
    { value: "first-person", label: "First person" },
    { value: "third-person", label: "Third person" },
    { value: "present-tense", label: "Present tense" },
    { value: "past-tense", label: "Past tense" },
    { value: "dialog-tags", label: "Correct dialog tags" },
    { value: "punctuation", label: "Fix punctuation" },
    { value: "free", label: "My instruction" },
  ];

  let preset = $state<RewritePreset>("punctuation");
  let instruction = $state("");
  let running = $state(false);
  let result = $state<RewriteResult | null>(null);
  /** The target `result` was made for. Apply refuses any other. */
  let resultFor = $state<RewriteTarget | null>(null);
  let error = $state<string | null>(null);
  let errorCode = $state<string | null>(null);

  const words = $derived(target.text.split(/\s+/).filter(Boolean).length);
  const diff = $derived(result && resultFor ? wordDiff(resultFor.text, result.text) : []);
  const canRun = $derived(!running && (preset !== "free" || instruction.trim().length > 0));

  async function run() {
    if (!canRun) return;
    running = true;
    error = null;
    errorCode = null;
    result = null;
    resultFor = null;
    const asked = target;
    try {
      const answer = await rewriteSelection({
        path: asked.path,
        selection: asked.text,
        before: asked.before,
        after: asked.after,
        preset,
        instruction: instruction.trim() || null,
      });
      // A result made for another selection never shows here.
      if (target !== asked) return;
      result = answer;
      resultFor = asked;
    } catch (e) {
      const err = formatInvokeError(e);
      errorCode = err.code;
      error = err.code === "cancelled" ? null : err.message;
    } finally {
      running = false;
    }
  }

  async function stop() {
    try {
      await rewriteAbort();
    } catch {
      // The call already ended.
    }
  }

  // A new selection remounts this panel; stop the old run with it.
  onDestroy(() => {
    if (running) void stop();
  });

  function close() {
    if (running) {
      void stop();
    }
    onClose();
  }

  function apply() {
    if (!result) return;
    if (resultFor !== target || !onApply(target, result.text)) {
      error = "The text changed while the rewrite ran. Select it again, or Try again.";
      errorCode = "stale";
      return;
    }
    onClose();
  }
</script>

<section class="rewrite" data-testid="rewrite-panel" aria-label="Rewrite selection">
  <header class="head">
    <h2>Rewrite selection</h2>
    <span class="meta">{words} {words === 1 ? "word" : "words"} selected</span>
    <Button class="tool" aria-label="Close rewrite" onclick={close}>Close</Button>
  </header>

  {#if !result}
    <RadioGroup
      class="presets"
      aria-label="Rewrite instruction"
      value={preset}
      onValueChange={(v) => {
        if (v) preset = v as RewritePreset;
      }}
    >
      {#each presets as p (p.value)}
        <label><AaRadio value={p.value} data-testid={`rewrite-preset-${p.value}`} /> {p.label}</label>
      {/each}
    </RadioGroup>
    <Input
      aria-label={preset === "free" ? "Instruction" : "Anything else (optional)"}
      data-testid="rewrite-instruction"
      bind:value={instruction}
      placeholder={preset === "free" ? "e.g. Make it terser, keep the last line" : "Anything else (optional)"}
      disabled={running}
      onkeydown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          void run();
        }
      }}
    />
    <div class="actions">
      {#if running}
        <span class="meta" aria-live="polite">Rewriting…</span>
        <Button class="tool" data-testid="rewrite-stop" onclick={() => void stop()}>Stop</Button>
      {:else}
        <Button class="primary" data-testid="rewrite-run" disabled={!canRun} onclick={() => void run()}>Rewrite</Button>
      {/if}
    </div>
    <p class="meta">
      Only the selected text changes. You preview the result before anything is applied, and Undo restores it.
    </p>
  {:else}
    <p class="diff" data-testid="rewrite-diff">
      {#each diff as part, i (i)}
        {#if part.kind === "del"}<del>{part.text}</del>{:else if part.kind === "ins"}<ins>{part.text}</ins>{:else}<span>{part.text}</span>{/if}
      {/each}
    </p>
    {#if result.lengthWarning}
      <p class="warn" data-testid="rewrite-warning" role="alert">{result.lengthWarning}</p>
    {/if}
    <p class="meta">{result.provider} · {result.model}. Applied text is marked as AI in the attribution log.</p>
    <div class="actions">
      <Button class="primary" data-testid="rewrite-apply" onclick={apply}>Apply</Button>
      <Button class="tool" data-testid="rewrite-again" onclick={() => void run()}>Try again</Button>
      <Button class="tool" data-testid="rewrite-discard" onclick={close}>Discard</Button>
    </div>
  {/if}

  {#if error}
    <p class="error" role="alert" data-testid="rewrite-error">
      {error}
      {#if errorCode === "no-api-key" || errorCode === "settings"}
        <Button class="link" onclick={() => onOpenSettings?.()}>Settings → LLM</Button>
      {/if}
    </p>
  {/if}
</section>

<style>
  .rewrite {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding: var(--aa-space-3);
    background: var(--aa-panel, var(--aa-surface));
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    box-shadow: 0 6px 24px rgba(0, 0, 0, 0.18);
    max-width: 40rem;
    width: 100%;
    max-height: 60vh;
    overflow: auto;
  }

  .head {
    display: flex;
    align-items: baseline;
    gap: var(--aa-space-2);
  }

  .head h2 {
    margin: 0;
    font-size: var(--aa-text-md);
    font-weight: 600;
    flex: 1;
  }

  .rewrite :global(.presets) {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1rem;
    font-size: var(--aa-text-sm);
  }

  .rewrite :global(.presets label) {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  .meta {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .diff {
    margin: 0;
    padding: var(--aa-space-2);
    background: var(--aa-canvas);
    border-radius: var(--aa-radius-md);
    white-space: pre-wrap;
    line-height: 1.55;
    font-family: var(--aa-page-font, inherit);
  }

  .diff del {
    color: var(--aa-muted);
    text-decoration: line-through;
  }

  .diff ins {
    text-decoration: none;
    background: var(--aa-selected);
    border-radius: 2px;
  }

  .warn,
  .error {
    margin: 0;
    font-size: var(--aa-text-sm);
  }

  .error {
    color: var(--aa-danger, var(--aa-ink));
  }

  * :global(.link) {
    background: none;
    border: none;
    padding: 0;
    text-decoration: underline;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
</style>
