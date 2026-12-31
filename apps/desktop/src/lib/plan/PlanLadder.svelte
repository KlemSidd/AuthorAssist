<script lang="ts">
  /**
   * The Snowflake step ladder (docs/snowflake-design.md § Plan view). It
   * sits in the outline column. Every step opens at any time; states are
   * labels, never permissions (SD10).
   */
  import type { Snippet } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Listbox, ListboxItem } from "@ui-sdk/svelte/listbox";
  import { Meter, MeterIndicator, MeterTrack } from "@ui-sdk/svelte/meter";
  import AaCheck from "../shell/AaCheck.svelte";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import type { PlanScope, PlanStatus, PlanStepStatus } from "../ipc";
  import { hoursText } from "./steps";

  let {
    status,
    bookTitle,
    selected = null,
    hideHours = false,
    busy = false,
    error = null,
    compiled = false,
    header,
    scopes = [],
    scope = "",
    onScope = () => {},
    onSelect,
    onStart,
    onHideHours,
    onEdit,
    onCheck = null,
  }: {
    status: PlanStatus | null;
    bookTitle: string;
    selected?: string | null;
    hideHours?: boolean;
    busy?: boolean;
    error?: string | null;
    /** A compiled collection has no plan of its own. */
    compiled?: boolean;
    header?: Snippet;
    /** The work's own plan, then one per season or story folder. */
    scopes?: PlanScope[];
    scope?: string;
    onScope?: (scope: string) => void;
    onSelect: (step: PlanStepStatus) => void;
    onStart: () => void;
    onHideHours: (hide: boolean) => void;
    onEdit: () => void;
    /** Start a Plan Check (findings only). Absent when jobs are off. */
    onCheck?: (() => void) | null;
  } = $props();

  const live = $derived((status?.steps ?? []).filter((s) => s.state !== "off"));
  const off = $derived((status?.steps ?? []).filter((s) => s.state === "off"));

  function marker(step: PlanStepStatus): string {
    if (step.state === "done" && !step.review) return "✓";
    if (step.review) return "!";
    return step.number === null || step.number === undefined ? "•" : String(step.number);
  }

  function stateWord(step: PlanStepStatus): string {
    if (step.review) return "Review";
    if (step.state === "done") return "Done";
    if (step.state === "skipped") return "Skipped";
    if (step.state === "active") return "In progress";
    return "";
  }
</script>

<aside class="nav plan" id="outline-column" data-testid="plan-ladder">
  {@render header?.()}
  {#if scopes.length > 1}
    <label class="scope-pick">
      Plan for
      <ChoiceSelect
        value={scope}
        ariaLabel="Plan for"
        disabled={busy}
        options={scopes.map((s, i) => ({
          value: s.scope,
          label: `${i === 0 ? "The whole work" : s.label}${s.planned ? "" : " (no plan yet)"}`,
        }))}
        data-testid="plan-scope"
        onchange={(next) => onScope(next)}
      />
    </label>
  {/if}
  {#if !status?.plan}
    <div class="empty" data-testid="plan-empty">
      {#if compiled}
        <p>A compiled collection has no plan of its own. Plan each member work from its own outline.</p>
      {:else}
        <p class="lede">Plan this work.</p>
        <p>
          Pick a method: grow a story from one sentence (Snowflake), map a draft you already have (Revision), or build a
          ladder of your own. You can do the steps in any order, skip any of them, and change your mind at any time.
          Planning works without an AI model.
        </p>
        <Button class="primary" data-testid="plan-start" disabled={busy || !status?.editable} onclick={onStart}>
          Start a plan…
        </Button>
        {#if status && !status.editable}
          <p class="faint">The plan is read-only on this device.</p>
        {/if}
      {/if}
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
    </div>
  {:else}
    <div class="head">
      <p class="nav-label">{status.pack?.label ?? "Snowflake"} · {bookTitle}</p>
      {#if status.versionOf}
        <p class="version" data-testid="plan-version-of">New version of “{status.versionOf.title}”</p>
      {/if}
      <Meter class="meter" value={status.done} min={0} max={Math.max(status.total, 1)} aria-label="Steps done">
        <MeterTrack class="track"><MeterIndicator class="fill" /></MeterTrack>
      </Meter>
      <p class="count" data-testid="plan-progress">{status.done} of {status.total} steps done</p>
    </div>
    <Listbox
      class="ladder"
      aria-label="Plan steps"
      value={selected}
      onValueChange={(next) => {
        const step = live.find((s) => s.id === next);
        if (step) onSelect(step);
      }}
    >
      {#each live as step (step.id)}
        <ListboxItem
          class="step"
          value={step.id}
          label={step.label}
          data-testid={`plan-step-${step.id}`}
          onclick={() => {
            if (selected === step.id) onSelect(step);
          }}
        >
          <span
            class={["n", { done: step.state === "done" && !step.review, review: step.review, active: step.state === "active" }]}
            aria-hidden="true">{marker(step)}</span
          >
          <span class="label">{step.label}</span>
          {#if stateWord(step)}
            <span class={["state", { warn: step.review }]}>{stateWord(step)}</span>
          {:else if !hideHours && step.hours}
            <span class="hours" title="The method's time estimate">{hoursText(step.hours)}</span>
          {/if}
        </ListboxItem>
      {/each}
    </Listbox>
    {#if off.length > 0}
      <p class="nav-label off-label">Not in this plan</p>
      <ul class="off" data-testid="plan-off">
        {#each off as step (step.id)}
          <li>{step.number ? `${step.number} · ` : ""}{step.label}</li>
        {/each}
      </ul>
    {/if}
    {#if status.editable}
      <div class="edit-row">
        <Button class="tool" data-testid="plan-edit" disabled={busy} onclick={onEdit}>Edit steps…</Button>
        {#if onCheck}
          <Button class="tool" data-testid="plan-check" disabled={busy} onclick={() => onCheck?.()}>Check plan</Button>
        {/if}
      </div>
    {:else}
      <p class="faint" data-testid="plan-read-only">
        The plan is read-only on this device. Open a step to read it; you can still edit its note in the editor.
      </p>
    {/if}
    <label class="hide-hours">
      <AaCheck checked={hideHours} data-testid="plan-hide-hours" onToggle={onHideHours} />
      Hide time estimates
    </label>
    <p class="foot">Going back is expected. Change any step; later steps get a Review mark, never a lock.</p>
    {#if error}
      <p class="alert" role="alert">{error}</p>
    {/if}
  {/if}
</aside>

<style>
  .scope-pick {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    padding: 0.4rem 0.6rem;
    font-size: var(--aa-text-xs);
    color: var(--aa-muted);
  }

  .nav {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
    background: var(--aa-panel);
    border-right: 1px solid var(--aa-hairline);
    padding-bottom: var(--aa-space-4);
  }

  .empty {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    padding: var(--aa-space-4);
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .empty p {
    margin: 0;
  }

  .lede {
    color: var(--aa-ink);
    font-weight: 600;
  }

  .head {
    padding: var(--aa-space-3) var(--aa-space-3) var(--aa-space-2);
  }

  .nav-label {
    margin: 0 0 var(--aa-space-2);
    font-size: var(--aa-text-xs);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--aa-faint);
  }

  .head :global(.track) {
    display: block;
    height: 6px;
    border-radius: 3px;
    background: var(--aa-sunken);
    overflow: hidden;
  }

  .head :global(.fill) {
    display: block;
    height: 100%;
    background: var(--aa-ok);
  }

  .version {
    margin: 0 0 var(--aa-space-2);
    font-size: var(--aa-text-xs);
    color: var(--aa-muted);
  }

  .count {
    margin: var(--aa-space-1) 0 0;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  .plan :global(.ladder) {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 var(--aa-space-2);
    outline: none;
  }

  .plan :global(.step) {
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
    padding: 5px var(--aa-space-2);
    border-radius: var(--aa-radius-sm);
    color: var(--aa-muted);
    cursor: pointer;
    font-size: var(--aa-text-sm);
  }

  .plan :global(.step[data-highlighted]) {
    background: var(--aa-hover);
  }

  .plan :global(.step[data-selected]) {
    background: var(--aa-selected);
    color: var(--aa-ink);
  }

  .plan :global(.step:focus-visible) {
    outline: 2px solid var(--aa-focus);
    outline-offset: -2px;
  }

  .n {
    flex: none;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: var(--aa-text-xs);
    border: 1px solid var(--aa-hairline);
  }

  .n.done {
    background: var(--aa-ok);
    border-color: var(--aa-ok);
    color: var(--aa-canvas);
  }

  .n.active {
    border-color: var(--aa-accent);
    color: var(--aa-accent);
  }

  .n.review {
    border-color: var(--aa-warning);
    color: var(--aa-warning);
  }

  .label {
    flex: 1;
    min-width: 0;
  }

  .state,
  .hours {
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  .state.warn {
    color: var(--aa-warning);
  }

  .off-label {
    margin: var(--aa-space-4) var(--aa-space-3) var(--aa-space-1);
  }

  .off {
    list-style: none;
    margin: 0;
    padding: 0 var(--aa-space-4);
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .edit-row {
    margin: var(--aa-space-3) var(--aa-space-3) 0;
  }

  .hide-hours {
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
    margin: var(--aa-space-4) var(--aa-space-3) 0;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  .foot,
  .faint {
    margin: var(--aa-space-3) var(--aa-space-3) 0;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  .alert {
    margin: var(--aa-space-2) var(--aa-space-3) 0;
    color: var(--aa-danger);
    font-size: var(--aa-text-sm);
  }
</style>
