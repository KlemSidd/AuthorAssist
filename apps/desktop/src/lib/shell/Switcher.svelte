<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ui-sdk/svelte/menu";
  import type { InvokeError, LibraryCaseDto, LibraryShelfDto } from "../ipc";
  import type { SeriesAction } from "./seriesAction";
  import { formatOpened } from "./opened";
  import { afterDelay } from "./windowClose";
  import AppearanceChoice from "./AppearanceChoice.svelte";
  import { canPickFolder } from "./folderPicker";
  import OpenExisting from "../sync/OpenExisting.svelte";

  let {
    recents = [],
    ready = true,
    busy = false,
    error = null,
    pendingId = null,
    newName = $bindable(""),
    onOpenBook,
    onCreate,
    onClearLock,
    onRenameBook,
    onRemoveBook,
    onSeries,
    onRenameUniverse,
    onDeleteUniverse,
    onExportUniverse,
    onBack = undefined,
    backTo = "",
  }: {
    recents?: LibraryCaseDto[];
    ready?: boolean;
    busy?: boolean;
    error?: InvokeError | null;
    pendingId?: string | null;
    newName?: string;
    onOpenBook: (id: string, bookId: string | null) => void;
    onCreate: () => void;
    onClearLock: () => void;
    /** Resolves true when the new title is saved. */
    onRenameBook: (id: string, bookId: string, title: string) => Promise<boolean>;
    onRemoveBook: (id: string, bookId: string, title: string) => void;
    /** Add, rename, or remove a series, or move a book on the shelves. True when saved. */
    onSeries: (id: string, action: SeriesAction) => Promise<boolean>;
    /** Rename a universe. True when saved. */
    onRenameUniverse: (id: string, name: string) => Promise<boolean>;
    /** Delete a universe's local copy; `typed` is the name the writer typed. True when done. */
    onDeleteUniverse: (id: string, typed: string) => Promise<boolean>;
    /** Copy a universe to a folder the writer picks. The folder, or null if none was written. */
    onExportUniverse: (id: string, name: string) => Promise<string | null>;
    onBack?: () => void;
    backTo?: string;
  } = $props();

  let creating = $state(false);
  /** The "Open existing universe" form is showing. */
  let openingRemote = $state(false);
  let downloading = $state(false);
  let pressedId = $state<string | null>(null);
  /** The universe being exported, and the last one that finished. */
  let exportingId = $state<string | null>(null);
  let exported = $state<{ id: string; path: string } | null>(null);
  /**
   * The one name being edited in a case: a book title, a series name, or the
   * name of a new series. `targetId` is the book or series id.
   */
  type Editing = {
    id: string;
    kind: "book" | "series" | "new-series" | "universe" | "delete-universe";
    targetId: string;
    was: string;
  };
  let editing = $state<Editing | null>(null);
  let editDraft = $state("");
  let editForm = $state<HTMLFormElement | null>(null);

  function startEdit(next: Editing) {
    if (busy) {
      return;
    }
    editing = next;
    // Delete asks the writer to type the name; it never starts filled in.
    editDraft = next.kind === "delete-universe" ? "" : next.was;
    // The menu hands focus back to its trigger on close; take it after that.
    afterDelay(0, () => editForm?.querySelector("input")?.select());
  }

  async function saveEdit() {
    const target = editing;
    const name = editDraft.trim();
    if (!target || busy || !name) {
      return;
    }
    if (target.kind === "delete-universe") {
      if (name !== target.was.trim()) {
        return;
      }
    } else if (target.kind !== "new-series" && name === target.was.trim()) {
      editing = null;
      return;
    }
    pressedId = null;
    const saved =
      target.kind === "book"
        ? await onRenameBook(target.id, target.targetId, name)
        : target.kind === "series"
          ? await onSeries(target.id, { kind: "rename", seriesId: target.targetId, name })
          : target.kind === "universe"
            ? await onRenameUniverse(target.id, name)
            : target.kind === "delete-universe"
              ? await onDeleteUniverse(target.id, name)
              : await onSeries(target.id, { kind: "create", name });
    if (saved) {
      editing = null;
    }
  }

  async function exportUniverse(id: string, name: string) {
    if (busy) {
      return;
    }
    editing = null;
    exported = null;
    pressedId = id;
    exportingId = id;
    const path = await onExportUniverse(id, name);
    exportingId = null;
    exported = path ? { id, path } : null;
  }

  function seriesAct(id: string, action: SeriesAction) {
    if (busy) {
      return;
    }
    editing = null;
    pressedId = null;
    void onSeries(id, action);
  }

  const editCopy = {
    book: { label: (was: string) => `Title of “${was}”`, submit: "Rename", hint: "The book's folder and documents stay as they are." },
    series: { label: (was: string) => `Name of the series “${was}”`, submit: "Rename", hint: "Its books and their order stay." },
    "new-series": { label: () => "New series name", submit: "Add series", hint: "Put books on it from each book's ⋯ menu. Story order stays as it is." },
    universe: { label: (was: string) => `Name of “${was}”`, submit: "Rename", hint: "Its books, series, and remotes stay as they are." },
    "delete-universe": {
      label: (was: string) => `Type “${was}” to delete it`,
      submit: "Delete universe",
      hint: "This removes the copy on this computer. Your Git remote, S3 snapshots, and Drive folder are not touched.",
    },
  } as const;

  function editReady(target: Editing, draft: string): boolean {
    const name = draft.trim();
    return target.kind === "delete-universe" ? name === target.was.trim() : !!name;
  }

  function remove(id: string, bookId: string, title: string) {
    if (busy) {
      return;
    }
    editing = null;
    pressedId = null;
    onRemoveBook(id, bookId, title);
  }

  // Absent series metadata is one unnamed shelf. Each named series is its own shelf.
  function shelvesOf(recent: LibraryCaseDto): LibraryShelfDto[] {
    if (recent.shelves.length > 0) {
      return recent.shelves;
    }
    return [{ id: "", name: "", books: [] }];
  }

  const rowOwnsError = $derived(
    (!!pressedId && recents.some((recent) => recent.id === pressedId) && !creating) ||
      !!editing,
  );

  function namedShelves(recent: LibraryCaseDto): LibraryShelfDto[] {
    return recent.shelves.filter((shelf) => !!shelf.id);
  }

  function bookCount(recent: LibraryCaseDto): number {
    return shelvesOf(recent).reduce((count, shelf) => count + shelf.books.length, 0);
  }

  function startRemote() {
    editing = null;
    pressedId = null;
    openingRemote = true;
  }

  /** It is in the Library now; open it the way a click on it would. */
  function openAdded(id: string) {
    openingRemote = false;
    open(id, null);
  }

  function open(id: string, bookId: string | null) {
    if (busy) {
      return;
    }
    pressedId = id;
    onOpenBook(id, bookId);
  }

  function rowState(id: string): "opening" | "exporting" | "locked" | "error" | null {
    if (busy && exportingId === id) {
      return "exporting";
    }
    if (busy && pressedId === id) {
      return "opening";
    }
    if (error?.code === "locked" && pendingId === id) {
      return "locked";
    }
    if (error && pressedId === id && !busy && !creating) {
      return "error";
    }
    return null;
  }
</script>

<main class="library">
  <header class="bar">
    <div class="bar-start">
      {#if onBack}
        <Button disabled={busy || downloading} onclick={onBack}>Back to {backTo}</Button>
      {/if}
      <h1>Library</h1>
    </div>
    <div class="bar-end">
      <AppearanceChoice />
      {#if ready && recents.length > 0 && !creating && !openingRemote}
        <Button onclick={() => (creating = true)}>New universe</Button>
        <Button disabled={busy} onclick={startRemote}>Open existing universe…</Button>
      {/if}
    </div>
  </header>

  {#if ready && openingRemote}
    <OpenExisting
      known={recents.map((row) => row.id)}
      bind:busy={downloading}
      onCancel={() => (openingRemote = false)}
      onAdded={openAdded}
    />
  {:else if ready && creating}
    <form
      class="create"
      onsubmit={(e) => {
        e.preventDefault();
        onCreate();
      }}
    >
      <label>
        Name
        <Input bind:value={newName} disabled={busy} />
      </label>
      <div class="create-actions">
        <Button onclick={() => (creating = false)} disabled={busy}>Cancel</Button>
        <Button type="submit" class="primary" disabled={busy || !newName.trim()}>Create</Button>
      </div>
      {#if busy}
        <p class="status">Creating…</p>
      {:else if error && error.code !== "locked"}
        <p class="status" role="alert">{error.message}</p>
      {/if}
    </form>
  {:else if ready && recents.length === 0}
    <section class="empty">
      <p>A new universe stays on this computer.</p>
      <Button class="primary" onclick={() => (creating = true)}>New universe</Button>
      <p>Already writing on another computer? Bring that universe here from its Git remote, a backup, or an exported folder.</p>
      <Button onclick={startRemote}>Open existing universe…</Button>
    </section>
  {/if}

  {#if ready && recents.length > 0}
    <!-- Nothing else starts while a universe downloads. -->
    <ul class={["cases", { waiting: downloading }]} inert={downloading}>
      {#each recents as recent (recent.id)}
        {const state = $derived(rowState(recent.id))}
        {const opened = $derived(formatOpened(recent.openedAt))}
        {const count = $derived(bookCount(recent))}
        <li>
          <div class="case" data-testid="library-case-{recent.id}">
            <Menu presentation="popover">
              <MenuTrigger
                class="case-menu"
                aria-label="Universe actions"
                aria-describedby="case-name-{recent.id}"
                title="Rename, export, or delete this universe"
                disabled={busy}>⋯</MenuTrigger
              >
              <MenuContent class="aa-menu">
                <MenuItem onSelect={() => startEdit({ id: recent.id, kind: "universe", targetId: recent.id, was: recent.name })}
                  >Rename universe…</MenuItem
                >
                {#if canPickFolder()}
                  <MenuItem onSelect={() => void exportUniverse(recent.id, recent.name)}
                    >Export universe…</MenuItem
                  >
                {/if}
                <MenuSeparator />
                <MenuItem
                  onSelect={() => startEdit({ id: recent.id, kind: "delete-universe", targetId: recent.id, was: recent.name })}
                  >Delete universe…</MenuItem
                >
              </MenuContent>
            </Menu>
            {@render caseFace(recent, opened, count === 0)}
          </div>
          {#if editing && editing.id === recent.id}
            {const copy = $derived(editCopy[editing.kind])}
            <form
              class="rename"
              data-testid="library-rename"
              bind:this={editForm}
              onsubmit={(e) => {
                e.preventDefault();
                void saveEdit();
              }}
            >
              <label>
                {copy.label(editing.was)}
                <Input
                  bind:value={editDraft}
                  disabled={busy}
                  onkeydown={(e: KeyboardEvent) => {
                    // Escape cancels the edit; it does not also close the Library.
                    if (e.key === "Escape") {
                      e.stopPropagation();
                      editing = null;
                    }
                  }}
                />
              </label>
              <div class="create-actions">
                <Button onclick={() => (editing = null)} disabled={busy}>Cancel</Button>
                <Button
                  type="submit"
                  class={editing.kind === "delete-universe" ? "danger" : "primary"}
                  disabled={busy || !editReady(editing, editDraft)}>{copy.submit}</Button
                >
              </div>
              <p class="hint">{copy.hint}</p>
              {#if error && !busy}
                <p class="status" role="alert">{error.message}</p>
              {/if}
            </form>
          {/if}
          {#if state === "opening"}
            <p class="status">Opening…</p>
          {:else if state === "exporting"}
            <p class="status" role="status">Exporting…</p>
          {:else if state === "locked"}
            <p class="status">Open on another computer.</p>
            <Button onclick={() => { if (!busy) onClearLock(); }}>Clear lock and open</Button>
          {:else if state === "error" && error}
            <p class="status" role="alert">{error.message}</p>
          {:else if exported?.id === recent.id}
            <p class="status exported" role="status">Exported to {exported.path}</p>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#snippet plaque(recent: LibraryCaseDto, opened: string)}
    <span class="plaque">
      <span class="name" id="case-name-{recent.id}">{recent.name}</span>
      {#if opened}
        <span class="when">{opened}</span>
      {/if}
    </span>
  {/snippet}

  <!-- A case with no books opens from its plaque; its shelves still take series actions. -->
  {#snippet caseFace(recent: LibraryCaseDto, opened: string, plaqueOpens: boolean)}
    {#if plaqueOpens}
      <Button class="case-open" onclick={() => open(recent.id, null)}>
        {@render plaque(recent, opened)}
      </Button>
    {:else}
      {@render plaque(recent, opened)}
    {/if}
    <span class="shelves">
      {#each shelvesOf(recent) as shelf, shelfIndex (shelfIndex)}
        <span class="shelf" data-testid={shelf.id ? `library-series-${shelf.id}` : undefined}>
          {#if shelf.id}
            <span class="shelf-head">
              <span class="shelf-name" id="series-name-{recent.id}-{shelf.id}">{shelf.name}</span>
              <Menu presentation="popover">
                <MenuTrigger
                  class="shelf-menu"
                  aria-label="Series actions"
                  aria-describedby="series-name-{recent.id}-{shelf.id}"
                  title="Rename or remove this series"
                  disabled={busy}>⋯</MenuTrigger
                >
                <MenuContent class="aa-menu">
                  <MenuItem
                    onSelect={() =>
                      startEdit({ id: recent.id, kind: "series", targetId: shelf.id, was: shelf.name })}
                    >Rename series…</MenuItem
                  >
                  <MenuItem
                    onSelect={() =>
                      seriesAct(recent.id, { kind: "remove", seriesId: shelf.id, name: shelf.name })}
                    >Remove series…</MenuItem
                  >
                </MenuContent>
              </Menu>
            </span>
          {:else if shelf.name.trim()}
            <span class="shelf-name">{shelf.name}</span>
          {:else if namedShelves(recent).length > 0}
            <span class="shelf-name faint">No series</span>
          {/if}
          <span class="carcass">
            <span class="bay">
              <span class="covers">
                {#each shelf.books as book, index (book.id)}
                  <span class="cover-slot" data-testid="library-book-{book.id}">
                    <Button
                      class="cover tone-{index % 4}"
                      onclick={() => open(recent.id, book.id)}
                    >
                      <span id="cover-title-{recent.id}-{book.id}">{book.title}</span>
                    </Button>
                    <Menu presentation="popover">
                      <MenuTrigger
                        class="cover-menu"
                        aria-label="Book actions"
                        aria-describedby="cover-title-{recent.id}-{book.id}"
                        title="Rename, remove, or put on a series"
                        disabled={busy}>⋯</MenuTrigger
                      >
                      <MenuContent class="aa-menu">
                        <MenuItem onSelect={() => open(recent.id, book.id)}>Open</MenuItem>
                        <MenuItem
                          onSelect={() =>
                            startEdit({ id: recent.id, kind: "book", targetId: book.id, was: book.title })}
                          >Rename…</MenuItem
                        >
                        {#if shelf.id}
                          <MenuSeparator />
                          <MenuItem
                            disabled={index === 0}
                            onSelect={() =>
                              seriesAct(recent.id, { kind: "place", bookId: book.id, seriesId: shelf.id, index: index - 1 })}
                            >Move earlier on shelf</MenuItem
                          >
                          <MenuItem
                            disabled={index === shelf.books.length - 1}
                            onSelect={() =>
                              seriesAct(recent.id, { kind: "place", bookId: book.id, seriesId: shelf.id, index: index + 1 })}
                            >Move later on shelf</MenuItem
                          >
                        {/if}
                        {#if namedShelves(recent).some((other) => other.id !== shelf.id) || shelf.id}
                          <MenuSeparator />
                        {/if}
                        {#each namedShelves(recent).filter((other) => other.id !== shelf.id) as other (other.id)}
                          <MenuItem
                            onSelect={() =>
                              seriesAct(recent.id, { kind: "place", bookId: book.id, seriesId: other.id, index: null })}
                            >Put on “{other.name}”</MenuItem
                          >
                        {/each}
                        {#if shelf.id}
                          <MenuItem
                            onSelect={() =>
                              seriesAct(recent.id, { kind: "place", bookId: book.id, seriesId: null, index: null })}
                            >Take off “{shelf.name}”</MenuItem
                          >
                        {/if}
                        <MenuSeparator />
                        <MenuItem onSelect={() => remove(recent.id, book.id, book.title)}
                          >Remove…</MenuItem
                        >
                      </MenuContent>
                    </Menu>
                  </span>
                {/each}
              </span>
            </span>
            <span class="board"></span>
          </span>
          {#if shelf.id && shelf.books.length === 0}
            <span class="shelf-hint">Put a book here from its ⋯ menu.</span>
          {/if}
        </span>
      {/each}
    </span>
    <span class="case-actions">
      <Button
        class="add-series"
        disabled={busy}
        onclick={() => startEdit({ id: recent.id, kind: "new-series", targetId: "", was: "" })}
        >New series…</Button
      >
    </span>
  {/snippet}

  {#if ready && error && error.code !== "locked" && !creating && !openingRemote && !rowOwnsError}
    <p class="status page-status" role="alert">{error.message}</p>
  {/if}
</main>

<style>
  .library {
    height: 100%;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    background: var(--aa-canvas);
    color: var(--aa-ink);
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--aa-space-4);
    padding: var(--aa-space-4) var(--aa-space-6);
    border-bottom: 1px solid var(--aa-hairline);
  }

  h1 {
    margin: 0;
    font-size: var(--aa-text-lg);
    font-weight: 600;
  }

  .bar-start,
  .bar-end {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--aa-space-3);
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-4);
    max-width: 36rem;
    padding: var(--aa-space-6);
  }

  .empty p {
    margin: 0;
    font-size: var(--aa-text-lg);
    line-height: 1.45;
    color: var(--aa-muted);
  }

  .create {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--aa-space-3);
    padding: var(--aa-space-6) var(--aa-space-6) 0;
  }

  .create label {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-1);
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .create :global(input) {
    min-width: min(18rem, 70vw);
  }

  .create-actions {
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
  }

  .rename {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--aa-space-2) var(--aa-space-3);
    margin-top: var(--aa-space-3);
  }

  .rename label {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-1);
    flex: 1 1 12rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .rename :global(input) {
    width: 100%;
  }

  .rename .hint {
    flex-basis: 100%;
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .shelf-head {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--aa-space-1);
  }

  .shelf-name.faint,
  .shelf-hint {
    color: var(--aa-faint);
  }

  .shelf-hint {
    font-size: var(--aa-text-sm);
  }

  * :global(button.shelf-menu) {
    min-width: 0;
    min-height: 0;
    width: 2rem;
    height: 2rem;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--aa-muted);
  }

  * :global(button.shelf-menu:hover:not(:disabled)),
  * :global(button.shelf-menu[aria-expanded="true"]) {
    background: var(--aa-hover);
    color: var(--aa-ink);
  }

  .case-actions {
    display: flex;
    justify-content: flex-end;
  }

  .cover-slot {
    position: relative;
    flex: 0 0 auto;
    display: flex;
  }

  * :global(button.cover-menu) {
    position: absolute;
    top: 0;
    right: 0;
    min-width: 0;
    min-height: 0;
    width: 2rem;
    height: 2rem;
    padding: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: var(--aa-radius-sm);
    background: transparent;
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
    line-height: 1;
  }

  * :global(button.cover-menu:hover:not(:disabled)),
  * :global(button.cover-menu:focus-visible),
  * :global(button.cover-menu[aria-expanded="true"]) {
    background: var(--aa-hover);
    color: var(--aa-ink);
  }

  .cases {
    list-style: none;
    margin: 0;
    padding: var(--aa-space-5) var(--aa-space-6) var(--aa-space-6);
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(18rem, 1fr));
    gap: var(--aa-space-5) var(--aa-space-6);
    align-content: start;
  }

  * :global(.case) {
    position: relative;
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--aa-space-3);
    padding: var(--aa-space-4) var(--aa-space-4) var(--aa-space-3);
    text-align: center;
    color: var(--aa-ink);
    background: var(--aa-panel);
    border-radius: var(--aa-radius-md);
    box-shadow: var(--aa-shadow);
    font-size: var(--aa-text-md);
  }

  * :global(.case:hover) {
    background: var(--aa-panel);
  }

  * :global(button.case-menu) {
    position: absolute;
    top: var(--aa-space-2);
    right: var(--aa-space-2);
    min-width: 0;
    min-height: 0;
    width: 2rem;
    height: 2rem;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--aa-muted);
  }

  * :global(button.case-menu:hover:not(:disabled)),
  * :global(button.case-menu[aria-expanded="true"]) {
    background: var(--aa-hover);
    color: var(--aa-ink);
  }

  * :global(button.case-open) {
    display: flex;
    justify-content: center;
    width: 100%;
    padding: var(--aa-space-2);
    color: var(--aa-ink);
    background: transparent;
  }

  .plaque {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--aa-space-1);
    padding: 0 var(--aa-space-2);
  }

  .name {
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-xl);
    font-weight: 600;
    line-height: 1.15;
  }

  .when {
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .shelves {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
  }

  .shelf {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .shelf-name {
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .carcass {
    display: flex;
    flex-direction: column;
  }

  .bay {
    background: var(--aa-sunken);
    border-radius: var(--aa-radius-sm) var(--aa-radius-sm) 0 0;
    box-shadow: inset 0 1px 0 var(--aa-hairline);
    overflow: hidden;
  }

  .covers {
    display: flex;
    align-items: flex-end;
    justify-content: center;
    justify-content: safe center;
    gap: var(--aa-space-2);
    min-height: 7.15rem;
    padding: var(--aa-space-3) var(--aa-space-3) 0;
    overflow-x: auto;
  }

  * :global(.cover),
  * :global(button.cover) {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 4.75rem;
    height: 6.7rem;
    padding: var(--aa-space-2);
    border: none;
    border-radius: var(--aa-radius-sm);
    box-shadow: inset 0 0 0 1px var(--aa-hairline);
    color: var(--aa-ink);
    font-size: var(--aa-text-xs);
    line-height: 1.25;
  }

  * :global(button.cover:hover:not(:disabled)) {
    color: var(--aa-ink);
  }

  :global(.cover) span {
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-xs);
    line-height: 1.25;
    text-align: center;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    overflow: hidden;
  }

  .covers :global(.tone-0) {
    background: var(--aa-paper);
  }

  .covers :global(.tone-1) {
    background: var(--aa-selected);
  }

  .covers :global(.tone-2) {
    background: var(--aa-hover);
  }

  .covers :global(.tone-3) {
    background: var(--aa-raised);
  }

  .board {
    height: 0.85rem;
    background: var(--aa-raised);
    border-radius: 0 0 var(--aa-radius-sm) var(--aa-radius-sm);
    box-shadow: 0 1px 0 var(--aa-hairline);
  }

  .cases.waiting {
    opacity: 0.5;
  }

  .status {
    margin: var(--aa-space-2) 0 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .exported {
    overflow-wrap: anywhere;
  }

  .page-status {
    padding: 0 var(--aa-space-6) var(--aa-space-4);
  }
</style>
