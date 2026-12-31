<script lang="ts">
  import { untrack } from "svelte";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import AaCheck from "../shell/AaCheck.svelte";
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
  import type { WorkPlace, WorkPreset } from "../ipc";
  import { PRESETS, presetInfo } from "./forms";

  let {
    busy = false,
    error = null,
    shelves = [],
    works = [],
    prefill = null,
    onCancel,
    onConfirm,
  }: {
    busy?: boolean;
    error?: string | null;
    /** The universe's series shelves, for placing the new work. */
    shelves?: { id: string; name: string; bookIds: string[] }[];
    /** Existing works in story order. */
    works?: { id: string; title: string }[];
    /** "Plan the next work in the series": shelf, place, and plan preset. */
    prefill?: { seriesId: string | null; after: string | null; plan: boolean } | null;
    onCancel: () => void;
    onConfirm: (choice: { title: string; preset: WorkPreset; plan: boolean; place: WorkPlace | null }) => void;
  } = $props();

  let open = $state(true);
  let title = $state("Untitled");
  let preset = $state<WorkPreset>("novel");
  let plan = $state(untrack(() => prefill?.plan ?? false));
  let seriesId = $state<string>(untrack(() => prefill?.seriesId ?? ""));
  let placeAt = $state<string>(untrack(() => (prefill?.after ? `after:${prefill.after}` : "end")));
  /** Works on the chosen shelf, or every work when no shelf is chosen. */
  const placeWorks = $derived.by(() => {
    const shelf = shelves.find((s) => s.id === seriesId);
    return shelf ? shelf.bookIds.map((id) => works.find((w) => w.id === id)).filter((w) => !!w) : works;
  });
  const placeOptions = $derived([
    ...(placeWorks.length ? [{ value: "start", label: "At the start" }] : []),
    ...placeWorks.map((w) => ({ value: `after:${w.id}`, label: `After ${w.title}` })),
    { value: "end", label: "At the end" },
  ]);
  function placeOf(): WorkPlace | null {
    if (!seriesId && placeAt === "end") return null;
    const first = placeWorks[0];
    return {
      seriesId: seriesId || null,
      after: placeAt.startsWith("after:") ? placeAt.slice(6) : null,
      before: placeAt === "start" && first ? first.id : null,
    };
  }
  const info = $derived(presetInfo(preset));
  const confirmDisabled = $derived(busy || !title.trim());

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (confirmDisabled) {
      return;
    }
    onConfirm({ title: title.trim(), preset, plan: plan && preset !== "compiled-collection", place: placeOf() });
  }
</script>

<Dialog
  bind:open
  presentation="dialog"
  onOpenChange={(next) => {
    if (!next) {
      onCancel();
    }
  }}
>
  <DialogBackdrop class="holdings-backdrop" />
  <DialogContent class="holdings-sheet" data-testid="new-work-dialog">
    <form onsubmit={submit}>
      <DialogTitle class="holdings-title">New work</DialogTitle>
      <DialogDescription class="aa-lede">
        The form sets the starting outline and the level names. You can change both later.
      </DialogDescription>
      <label>
        Title
        <Input bind:value={title} data-testid="new-work-title" />
      </label>
      <label>
        Form
        <ChoiceSelect
          value={preset}
          data-testid="new-work-form"
          options={PRESETS.map((row) => ({ value: row.preset, label: row.label }))}
          onchange={(next) => (preset = next as WorkPreset)}
        />
      </label>
      <p class="form-note" data-testid="new-work-note">
        {info.description} <span class="band">{info.band}</span>
      </p>
      {#if works.length > 0}
        {#if shelves.length > 0}
          <label>
            Series
            <ChoiceSelect
              value={seriesId}
              data-testid="new-work-series"
              options={[{ value: "", label: "No series" }, ...shelves.map((s) => ({ value: s.id, label: s.name || "Unnamed shelf" }))]}
              onchange={(next) => {
                seriesId = next;
                placeAt = "end";
              }}
            />
          </label>
        {/if}
        <label>
          Place in story order
          <ChoiceSelect value={placeAt} data-testid="new-work-place" options={placeOptions} onchange={(next) => (placeAt = next)} />
        </label>
        <p class="form-note">Story order is in-world time. The new work's plan sees canon as it stands at this point.</p>
      {/if}
      {#if preset !== "compiled-collection"}
        <label class="plan-row">
          <AaCheck checked={plan} data-testid="new-work-plan" onToggle={(next) => (plan = next)} />
          Plan with the Snowflake method
        </label>
      {/if}
      {#if error}
        <p class="alert" role="alert">{error}</p>
      {/if}
      <div class="actions aa-actions">
        <DialogClose class="tool" disabled={busy}>Cancel</DialogClose>
        <Button type="submit" class="primary" disabled={confirmDisabled}>Create</Button>
      </div>
    </form>
  </DialogContent>
</Dialog>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    margin: 0;
    padding: 1rem 1.1rem;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  * :global(input),
  * :global(.aa-select) {
    font: inherit;
    color: var(--aa-ink);
    background: var(--aa-panel);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.4em 0.55em;
  }

  .plan-row {
    flex-direction: row;
    align-items: center;
    gap: 0.5rem;
    color: var(--aa-ink);
  }

  .form-note {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .band {
    display: block;
    color: var(--aa-ink);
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
