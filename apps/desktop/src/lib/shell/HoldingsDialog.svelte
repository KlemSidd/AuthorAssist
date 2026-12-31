<script lang="ts">
  import ChoiceSelect from "./ChoiceSelect.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { syncOutside } from "./syncOutside.svelte";
  import {
    Dialog,
    DialogBackdrop,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogTitle,
  } from "@ui-sdk/svelte/dialog";
  import { untrack } from "svelte";
  import type { BookRef, FactRetarget, WorkPreset } from "../ipc";
  import { PRESETS, presetInfo } from "../forms/forms";
  import { holdingsReturnFocus } from "./holdingsOpener";

  export type HoldingsMode = "aside" | "into" | "collection" | "snippet" | "book";

  export type HoldingsChoice =
    | { mode: "aside"; collection: string | null; collectionName: string }
    | { mode: "into"; destBookId: string; parent: string }
    | { mode: "collection"; name: string }
    | { mode: "snippet"; name: string }
    | { mode: "book"; name: string; preset: WorkPreset };

  type ParentOption = { handle: string; label: string };

  let {
    mode,
    itemName,
    facts,
    collections,
    books,
    parentsFor,
    onDestBook,
    sourceBookId,
    busy = false,
    error = null,
    onCancel,
    onConfirm,
  }: {
    mode: HoldingsMode;
    itemName: string;
    facts: FactRetarget[];
    collections: { handle: string; name: string }[];
    books: BookRef[];
    parentsFor: (bookId: string) => ParentOption[];
    onDestBook?: (bookId: string) => void;
    sourceBookId: string;
    busy?: boolean;
    error?: string | null;
    onCancel: () => void;
    onConfirm: (choice: HoldingsChoice) => void;
  } = $props();

  let collectionName = $state("");
  let chosenCollection = $state<string | null>(null);
  let chosenBook = $state<string | null>(null);
  let parentHandle = $state("");
  let name = $state(untrack(() => (mode === "book" ? itemName : "")));
  let open = $state(true);
  let preset = $state<WorkPreset>("novel");
  /** A stack holds prose, so a compiled collection (no prose) is not offered. */
  const stackPresets = PRESETS.filter((row) => row.preset !== "compiled-collection");

  const collectionHandle = $derived(
    chosenCollection && collections.some((row) => row.handle === chosenCollection)
      ? chosenCollection
      : (collections[0]?.handle ?? ""),
  );
  const destBookId = $derived.by(() => {
    if (chosenBook && books.some((book) => book.id === chosenBook)) {
      return chosenBook;
    }
    if (sourceBookId !== "holdings" && books.some((book) => book.id === sourceBookId)) {
      return sourceBookId;
    }
    return books[0]?.id ?? "";
  });

  const parents = $derived(parentsFor(destBookId));
  syncOutside(() => {
    if (mode === "into" && destBookId) {
      onDestBook?.(destBookId);
    }
  });
  syncOutside(() => {
    if (!parents.some((row) => row.handle === parentHandle)) {
      parentHandle = parents[0]?.handle ?? "";
    }
  });
  const showFacts = $derived(
    mode === "aside" ||
      (mode === "into" && sourceBookId !== "holdings" && destBookId !== sourceBookId),
  );

  const confirmLabel = $derived(
    mode === "aside"
      ? "Set aside"
      : mode === "into"
        ? "Move"
        : mode === "book"
          ? "Create book"
          : "Create",
  );

  const lede = $derived(
    mode === "aside"
      ? "The scene leaves this book and waits in Holdings."
      : mode === "into"
        ? "The scene moves into the book you pick."
        : mode === "snippet"
          ? "A snippet stays in this stack."
          : mode === "book"
            ? "The stack becomes a book in this universe."
            : "A stack holds work that is not in a book yet.",
  );

  const title = $derived(
    mode === "aside"
      ? `Set aside “${itemName}”`
      : mode === "into"
        ? `Move “${itemName}” to a book`
        : mode === "snippet"
          ? `New snippet in “${itemName}”`
          : mode === "book"
            ? `New book from “${itemName}”`
            : "New stack",
  );

  const confirmDisabled = $derived.by(() => {
    if (busy) {
      return true;
    }
    if (mode === "aside") {
      return collections.length > 0 ? !collectionHandle : !collectionName.trim();
    }
    if (mode === "into") {
      return !destBookId || !parentHandle;
    }
    return !name.trim();
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (confirmDisabled) {
      return;
    }
    if (mode === "aside") {
      onConfirm({
        mode,
        collection: collections.length > 0 ? collectionHandle : null,
        collectionName: collectionName.trim(),
      });
      return;
    }
    if (mode === "into") {
      onConfirm({ mode, destBookId, parent: parentHandle });
      return;
    }
    if (mode === "book") {
      onConfirm({ mode, name: name.trim(), preset });
      return;
    }
    onConfirm({ mode, name: name.trim() });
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
  <DialogContent class="holdings-sheet" data-testid="holdings-dialog" finalFocus={holdingsReturnFocus}>
  <form onsubmit={submit}>
    <DialogTitle class="holdings-title">{title}</DialogTitle>
    <DialogDescription class="aa-lede">{lede}</DialogDescription>

    {#if mode === "aside"}
      {#if collections.length > 0}
        <label>
          Stack
          <ChoiceSelect
            value={collectionHandle}
            options={collections.map((collection) => ({ value: collection.handle, label: collection.name }))}
            onchange={(next) => {
              chosenCollection = next;
            }}
          />
        </label>
      {:else}
        <label>
          Stack name
          <Input bind:value={collectionName} />
        </label>
      {/if}
    {:else if mode === "into"}
      <label>
        Book
        <ChoiceSelect
          value={destBookId}
          options={books.map((book) => ({ value: book.id, label: book.title }))}
          onchange={(next) => {
            chosenBook = next;
          }}
        />
      </label>
      <label>
        Place under
        <ChoiceSelect
          value={parentHandle}
          options={parents.map((parent) => ({ value: parent.handle, label: parent.label }))}
          onchange={(next) => (parentHandle = next)}
        />
      </label>
    {:else if mode === "book"}
      <label>
        Book title
        <Input bind:value={name} />
      </label>
      <label>
        Form
        <ChoiceSelect
          value={preset}
          data-testid="stack-book-form"
          options={stackPresets.map((row) => ({ value: row.preset, label: row.label }))}
          onchange={(next) => (preset = next as WorkPreset)}
        />
      </label>
      <p class="facts">{presetInfo(preset).description} {presetInfo(preset).band}</p>
    {:else}
      <label>
        Name
        <Input bind:value={name} />
      </label>
    {/if}

    {#if showFacts}
      {#if facts.length === 0}
        <p class="facts">No story-time facts change.</p>
      {:else}
        <ul class="facts">
          {#each facts as fact, index (`${fact.entryName}:${fact.fact}:${index}`)}
            <li>
              {fact.entryName}: {fact.fact}
              {#if fact.sceneName}
                attaches to {fact.sceneName}
              {:else}
                has no scene left in this book
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}

    {#if error}
      <p class="alert" role="alert">{error}</p>
    {/if}

    <div class="actions aa-actions">
      <DialogClose class="tool" disabled={busy}>Cancel</DialogClose>
      <Button type="submit" class="primary" disabled={confirmDisabled}>{confirmLabel}</Button>
    </div>
  </form>
  </DialogContent>
</Dialog>

<style>
  :global(.holdings-sheet) {
    position: fixed;
    inset: 0;
    width: min(28rem, calc(100vw - 2rem));
    height: fit-content;
    max-height: calc(100dvh - 2rem);
    margin: auto;
    padding: 0;
    overflow: auto;
    background: var(--aa-canvas);
    color: var(--aa-ink);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    box-shadow: var(--aa-shadow);
    outline: none;
  }

  :global(.holdings-backdrop) {
    position: fixed;
    inset: 0;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--aa-scrim);
  }

  :global(.holdings-title) {
    margin: 0;
    font-size: var(--aa-text-lg);
  }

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

  .facts {
    margin: 0;
    padding-left: 1.1rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  p.facts {
    padding-left: 0;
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
