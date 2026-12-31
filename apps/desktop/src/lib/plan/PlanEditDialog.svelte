<script lang="ts">
  /**
   * Edit the plan's steps (docs/snowflake-design.md § The writer is in
   * charge, SD10): state, name, order, steps of your own, and removing the
   * plan. Nothing here deletes a note.
   */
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
  import {
    AlertDialog,
    AlertDialogBackdrop,
    AlertDialogClose,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogTitle,
  } from "@ui-sdk/svelte/alert-dialog";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import AaCheck from "../shell/AaCheck.svelte";
  import type { PlanStatus, PlanStepState, PlanStepStatus, PlanTest } from "../ipc";

  let {
    status,
    busy = false,
    error = null,
    onClose,
    onState,
    onRename,
    onMove,
    onAdd,
    onRemove,
    onEdit = null,
    onSaveDefault = null,
    notice = null,
    onShape = null,
  }: {
    status: PlanStatus;
    busy?: boolean;
    error?: string | null;
    onClose: () => void;
    onState: (step: PlanStepStatus, state: PlanStepState) => void;
    onRename: (step: PlanStepStatus, label: string | null) => void;
    onMove: (order: string[]) => void;
    onAdd: (label: string) => void;
    onRemove: () => void;
    /** Set a step's aim, or the checks you picked for it (WM7, WM10). */
    onEdit?: ((step: PlanStepStatus, aim: string | null, tests: PlanTest[] | null) => void) | null;
    /** Save this ladder as your default for new plans with this method (WM19). */
    onSaveDefault?: (() => void) | null;
    notice?: string | null;
    /** Mark a shape preset on the scene list, or clear it (SH1). */
    onShape?: ((preset: string | null) => void) | null;
  } = $props();

  let aims = $state<Record<string, string>>({});

  function aimOf(step: PlanStepStatus): string {
    return aims[step.id] ?? step.aim ?? "";
  }

  function commitAim(step: PlanStepStatus) {
    const next = aimOf(step).trim();
    if (next === (step.aim ?? "")) return;
    onEdit?.(step, next, null);
  }

  /** The checks you can pick for a step of your own, from the closed list. */
  function testOf(step: PlanStepStatus, kind: string): PlanTest | undefined {
    return step.tests.find((t) => t.kind === kind);
  }

  function setTest(step: PlanStepStatus, kind: string, next: PlanTest | null) {
    const others = step.tests.filter((t) => t.kind !== kind);
    onEdit?.(step, null, next ? [...others, next] : others);
  }

  function setWords(step: PlanStepStatus, which: "min" | "max", raw: string) {
    const cur = testOf(step, "words") ?? { kind: "words" };
    const n = raw.trim() === "" ? undefined : Math.max(0, Math.floor(Number(raw)));
    if (n !== undefined && Number.isNaN(n)) return;
    const next: PlanTest = { ...cur, [which]: n };
    if (next[which] === cur[which]) return;
    setTest(step, "words", next.min === undefined && next.max === undefined ? null : next);
  }

  let open = $state(true);
  let confirmRemove = $state(false);
  let newLabel = $state("");
  let names = $state<Record<string, string>>({});

  const STATES: { value: PlanStepState; label: string }[] = [
    { value: "todo", label: "Not started" },
    { value: "active", label: "In progress" },
    { value: "done", label: "Done" },
    { value: "skipped", label: "Skipped" },
    { value: "off", label: "Not in this plan" },
  ];

  function nameOf(step: PlanStepStatus): string {
    return names[step.id] ?? step.label;
  }

  function commitName(step: PlanStepStatus) {
    const next = nameOf(step).trim();
    if (next === step.label) return;
    if (!next) {
      names = { ...names, [step.id]: step.label };
      return;
    }
    onRename(step, next);
  }

  function move(index: number, by: number) {
    const order = status.steps.map((s) => s.id);
    const to = index + by;
    if (to < 0 || to >= order.length) return;
    const [id] = order.splice(index, 1);
    if (id === undefined) return;
    order.splice(to, 0, id);
    onMove(order);
  }

  function add(event: SubmitEvent) {
    event.preventDefault();
    const label = newLabel.trim();
    if (!label) return;
    onAdd(label);
    newLabel = "";
  }
</script>

<Dialog
  bind:open
  presentation="dialog"
  onOpenChange={(next) => {
    if (!next) onClose();
  }}
>
  <DialogBackdrop class="holdings-backdrop" />
  <DialogContent class="holdings-sheet plan-edit" data-testid="plan-edit-dialog">
    <div class="body">
      <DialogTitle class="holdings-title">Plan steps</DialogTitle>
      <DialogDescription class="aa-lede">
        Change any step's state, name, or place. Add steps of your own. Turning a step off keeps its note.
      </DialogDescription>
      <ol class="rows">
        {#each status.steps as step, index (step.id)}
          <li class="row" data-testid={`plan-edit-${step.id}`}>
            <span class="num">{step.number ?? "·"}</span>
            <Input
              class="name"
              aria-label={`Name of ${step.label}`}
              value={nameOf(step)}
              disabled={busy}
              oninput={(event: Event) => {
                names = { ...names, [step.id]: (event.currentTarget as HTMLInputElement).value };
              }}
              onblur={() => commitName(step)}
              onkeydown={(event: KeyboardEvent) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  commitName(step);
                }
              }}
            />
            <ChoiceSelect
              value={step.state}
              ariaLabel={`State of ${step.label}`}
              data-testid={`plan-edit-state-${step.id}`}
              options={STATES}
              disabled={busy}
              onchange={(next) => onState(step, next as PlanStepState)}
            />
            <Button class="tool" aria-label={`Move ${step.label} up`} disabled={busy || index === 0} onclick={() => move(index, -1)}
              >↑</Button
            >
            <Button
              class="tool"
              aria-label={`Move ${step.label} down`}
              disabled={busy || index === status.steps.length - 1}
              onclick={() => move(index, 1)}>↓</Button
            >
            {#if onEdit}
              <div class="more">
                <Input
                  class="aim"
                  aria-label={`Aim of ${step.label}`}
                  data-testid={`plan-aim-${step.id}`}
                  placeholder="Your aim for this step, in your words (optional)"
                  maxlength={300}
                  value={aimOf(step)}
                  disabled={busy}
                  oninput={(event: Event) => {
                    aims = { ...aims, [step.id]: (event.currentTarget as HTMLInputElement).value };
                  }}
                  onblur={() => commitAim(step)}
                  onkeydown={(event: KeyboardEvent) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      commitAim(step);
                    }
                  }}
                />
                {#if step.id === "scenes"}
                  <label class="check swain">
                    <AaCheck
                      checked={!!testOf(step, "swain")}
                      disabled={busy}
                      data-testid="plan-test-swain"
                      onToggle={(next) => setTest(step, "swain", next ? { kind: "swain" } : null)}
                    />
                    Check each row is a scene (goal, conflict, disaster) or a sequel (reaction, dilemma, decision)
                  </label>
                {/if}
                {#if step.custom}
                  <div class="checks" data-testid={`plan-checks-${step.id}`}>
                    <span>Words</span>
                    <Input
                      class="n"
                      inputmode="numeric"
                      aria-label={`Fewest words for ${step.label}`}
                      data-testid={`plan-test-words-min-${step.id}`}
                      placeholder="min"
                      value={testOf(step, "words")?.min?.toString() ?? ""}
                      disabled={busy}
                      onchange={(e: Event) => setWords(step, "min", (e.currentTarget as HTMLInputElement).value)}
                    />
                    <Input
                      class="n"
                      inputmode="numeric"
                      aria-label={`Most words for ${step.label}`}
                      data-testid={`plan-test-words-max-${step.id}`}
                      placeholder="max"
                      value={testOf(step, "words")?.max?.toString() ?? ""}
                      disabled={busy}
                      onchange={(e: Event) => setWords(step, "max", (e.currentTarget as HTMLInputElement).value)}
                    />
                    <label class="check">
                      <AaCheck
                        checked={!!testOf(step, "nonEmpty")}
                        disabled={busy}
                        data-testid={`plan-test-nonempty-${step.id}`}
                        onToggle={(next) => setTest(step, "nonEmpty", next ? { kind: "nonEmpty" } : null)}
                      />
                      Warn while it's empty
                    </label>
                  </div>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ol>
      {#if onShape && status.steps.some((s) => s.id === "scenes")}
        <label class="shape-pick">
          Shape on the scene list
          <ChoiceSelect
            value={status.plan?.shape ?? ""}
            ariaLabel="Shape on the scene list"
            data-testid="plan-shape"
            disabled={busy}
            options={[
              { value: "", label: "None" },
              ...status.shapes.map((s) => ({ value: s.id, label: s.label })),
            ]}
            onchange={(next) => onShape?.(next === "" ? null : next)}
          />
        </label>
      {/if}
      <form class="add" onsubmit={add}>
        <Input
          placeholder="A step of your own, for example Theme"
          aria-label="New step name"
          data-testid="plan-add-name"
          bind:value={newLabel}
          disabled={busy}
        />
        <Button type="submit" class="tool" data-testid="plan-add" disabled={busy || !newLabel.trim()}>Add step</Button>
      </form>
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
      {#if notice}
        <p class="notice" role="status" data-testid="plan-edit-notice">{notice}</p>
      {/if}
      <div class="actions aa-actions">
        <Button class="tool danger" data-testid="plan-remove" disabled={busy} onclick={() => (confirmRemove = true)}
          >Remove plan…</Button
        >
        {#if onSaveDefault}
          <Button
            class="tool"
            data-testid="plan-save-default"
            disabled={busy}
            title="New plans with this method start with these steps, names, order, targets, aims, and checks. This work and your notes are unchanged."
            onclick={() => onSaveDefault?.()}>Save as my default</Button
          >
        {/if}
        <span class="spacer"></span>
        <DialogClose class="primary">Done</DialogClose>
      </div>
    </div>
  </DialogContent>
</Dialog>

<AlertDialog
  open={confirmRemove}
  onOpenChange={(next) => {
    if (!next) confirmRemove = false;
  }}
>
  <AlertDialogBackdrop class="holdings-backdrop" />
  <AlertDialogContent class="holdings-sheet" data-testid="plan-remove-confirm">
    <div class="body">
      <AlertDialogTitle class="holdings-title">Remove the plan?</AlertDialogTitle>
      <AlertDialogDescription class="aa-lede">
        This clears the plan's steps and progress. Every plan note stays in the Plot folder, character sheets stay in the
        Compendium, and no scene changes. Starting a plan again picks the notes back up.
      </AlertDialogDescription>
      <div class="actions aa-actions">
        <AlertDialogClose class="tool">Keep the plan</AlertDialogClose>
        <Button
          class="primary"
          data-testid="plan-remove-yes"
          disabled={busy}
          onclick={() => {
            confirmRemove = false;
            onRemove();
          }}>Remove plan</Button
        >
      </div>
    </div>
  </AlertDialogContent>
</AlertDialog>

<style>
  :global(.holdings-sheet.plan-edit) {
    width: min(44rem, calc(100vw - 2rem));
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 1rem 1.1rem;
    max-width: 44rem;
  }

  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    max-height: 55vh;
    overflow: auto;
  }

  .row {
    display: grid;
    grid-template-columns: 1.6rem 1fr 11rem auto auto;
    align-items: center;
    gap: 0.4rem;
  }

  .more {
    grid-column: 2 / -1;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.35rem;
  }

  .checks {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.4rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .checks :global(input.n) {
    width: 5rem;
  }

  .check.swain {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .checks .check {
    display: flex;
    align-items: center;
    gap: 0.35rem;
  }

  .num {
    text-align: center;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .add {
    display: flex;
    gap: 0.4rem;
  }

  .body :global(input),
  .body :global(.aa-select) {
    font: inherit;
    color: var(--aa-ink);
    background: var(--aa-panel);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.3em 0.5em;
    min-width: 0;
  }

  .add :global(input) {
    flex: 1;
  }

  .shape-pick {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    font-size: var(--aa-text-sm);
  }

  .notice {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .spacer {
    flex: 1;
  }

  .alert {
    margin: 0;
    color: var(--aa-danger);
    font-size: var(--aa-text-sm);
  }

  .actions {
    display: flex;
    align-items: center;
    background: var(--aa-canvas);
  }
</style>
