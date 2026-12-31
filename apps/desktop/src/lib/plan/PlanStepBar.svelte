<script lang="ts">
  /**
   * The bar over an open plan note: the step's goal, moving between steps,
   * Mark step done, and the local step tests. Marking done is optional and
   * unlocks nothing (SD10); every test is a note or a warning.
   */
  import { Button } from "@ui-sdk/svelte/button";
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import type { PlanCheck, PlanStepStatus } from "../ipc";
  import { goalFor } from "./steps";

  let {
    step,
    shapeHelp = null,
    position,
    total,
    checks,
    ignored = [],
    busy = false,
    editable = true,
    prev = null,
    next = null,
    onOpen,
    onDone,
    onStillFine,
    onIgnore,
    onAsk = null,
    onWhatChanged = null,
    onSummarize = null,
  }: {
    step: PlanStepStatus;
    /** The shape preset's one line, on the scene list (SH1). */
    shapeHelp?: string | null;
    position: number;
    total: number;
    checks: PlanCheck[];
    /** Checks the writer chose to ignore for this work. */
    ignored?: PlanCheck[];
    busy?: boolean;
    editable?: boolean;
    prev?: PlanStepStatus | null;
    next?: PlanStepStatus | null;
    onOpen: (step: PlanStepStatus) => void;
    onDone: (done: boolean) => void;
    onStillFine: () => void;
    onIgnore: (check: PlanCheck, ignore: boolean) => void;
    /** Open a Snowflake coach session on this step. Absent when story chat is off. */
    onAsk?: (() => void) | null;
    /** Show what changed upstream of a step under Review. */
    onWhatChanged?: (() => void) | null;
    /** Ask the coach to draft this step from the writer's own draft. */
    onSummarize?: (() => void) | null;
  } = $props();

  const done = $derived(step.state === "done");
</script>

<section class="step-bar" data-testid="plan-step-bar" aria-label="Plan step">
  <div class="row">
    <span class="chip">Step {position} of {total}</span>
    <h2>{step.label}</h2>
    <span class="spacer"></span>
    {#if prev}
      <Button class="tool" data-testid="plan-prev" onclick={() => prev && onOpen(prev)}>‹ {prev.label}</Button>
    {/if}
    {#if next}
      <Button class="tool" data-testid="plan-next" onclick={() => next && onOpen(next)}>{next.label} ›</Button>
    {/if}
    {#if onSummarize}
      <Button class="tool" data-testid="plan-summarize" onclick={() => onSummarize?.()}>Summarize from the draft</Button>
    {/if}
    {#if onAsk}
      <Button class="tool" data-testid="plan-ask-coach" onclick={() => onAsk?.()}>Ask the coach</Button>
    {/if}
    {#if step.review && onWhatChanged}
      <Button class="tool" data-testid="plan-what-changed" onclick={() => onWhatChanged?.()}>What changed?</Button>
    {/if}
    {#if editable && step.review}
      <Button class="tool" data-testid="plan-still-fine" disabled={busy} onclick={onStillFine}>Still fine</Button>
    {/if}
    {#if editable}
      <Button
        class={done ? "tool" : "primary"}
        data-testid="plan-mark-done"
        disabled={busy}
        onclick={() => onDone(!done || step.review)}
      >
        {done && !step.review ? "Done · Mark not done" : step.review ? "Mark done again" : "Mark step done"}
      </Button>
    {/if}
  </div>
  <p class="goal">{step.custom && step.aim ? step.aim : (step.goal ?? goalFor(step.id))}</p>
  {#if shapeHelp}
    <p class="goal aim" data-testid="plan-step-shape">{shapeHelp}</p>
  {/if}
  {#if step.aim && !step.custom}
    <p class="goal aim" data-testid="plan-step-aim">Your aim: {step.aim}</p>
  {/if}
  {#if checks.length > 0}
    <ul class="checks" data-testid="plan-checks" aria-label="Step tests">
      {#each checks as check (check.id + check.text)}
        <li class={check.level}>
          <span class="mark" aria-hidden="true">{check.level === "ok" ? "✓" : check.level === "warn" ? "!" : "·"}</span>
          <span class="text">{check.text}</span>
          {#if editable && check.level !== "ok" && check.id !== "empty"}
            <Button
              class="ignore"
              data-testid={`plan-ignore-${check.id}`}
              aria-label={`Ignore this check for this work: ${check.text}`}
              disabled={busy}
              onclick={() => onIgnore(check, true)}>Ignore</Button
            >
          {/if}
        </li>
      {/each}
    </ul>
    <p class="note">These are suggestions from the method, checked on this device. None of them blocks anything.</p>
  {/if}
  {#if ignored.length > 0}
    <Collapsible>
      <CollapsibleTrigger class="aa-disclosure" data-testid="plan-ignored-toggle"
        >Ignored checks ({ignored.length})</CollapsibleTrigger
      >
      <CollapsiblePanel>
        <ul class="checks ignored" data-testid="plan-ignored">
          {#each ignored as check (check.id)}
            <li>
              <span class="text">{check.text}</span>
              {#if editable}
                <Button class="ignore" disabled={busy} onclick={() => onIgnore(check, false)}>Check again</Button>
              {/if}
            </li>
          {/each}
        </ul>
      </CollapsiblePanel>
    </Collapsible>
  {/if}
</section>

<style>
  .step-bar {
    flex: 0 0 auto;
    padding: var(--aa-space-2) var(--aa-space-4) var(--aa-space-3);
    background: var(--aa-panel);
    border-bottom: 1px solid var(--aa-hairline);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--aa-space-2);
  }

  .chip {
    padding: 1px 9px;
    border: 1px solid var(--aa-accent);
    border-radius: 999px;
    color: var(--aa-accent);
    font-size: var(--aa-text-xs);
  }

  h2 {
    margin: 0;
    font-size: var(--aa-text-md);
    font-weight: 600;
  }

  .spacer {
    flex: 1;
  }

  .goal {
    margin: var(--aa-space-1) 0 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .checks {
    list-style: none;
    margin: var(--aa-space-2) 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--aa-text-sm);
  }

  .checks li {
    display: flex;
    gap: var(--aa-space-2);
    color: var(--aa-muted);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .checks :global(.ignore) {
    flex: none;
    padding: 0 0.4rem;
    border: 0;
    background: transparent;
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
    text-decoration: underline;
  }

  .ignored {
    color: var(--aa-faint);
  }

  .mark {
    width: 1em;
    flex: none;
    text-align: center;
  }

  .ok .mark {
    color: var(--aa-ok);
  }

  .warn .mark,
  .warn {
    color: var(--aa-warning);
  }

  .note {
    margin: var(--aa-space-1) 0 0;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }
</style>
