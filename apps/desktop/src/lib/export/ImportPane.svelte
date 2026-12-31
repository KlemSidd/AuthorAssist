<script lang="ts">
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import AaCheck from "../shell/AaCheck.svelte";
  import AaRadio from "../shell/AaRadio.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import {
    bookTree,
    formatInvokeError,
    interchangeImport,
    interchangePreview,
    type InterchangeDocFormat,
    universeCurrent,
    workGet,
    type BookRef,
    type WorkLevels,
    type InterchangeChapterPreview,
    type InterchangePreview,
    type InvokeError,
    type ItemDto,
  } from "../ipc";
  import { levelTitle, levelWord } from "../forms/forms";

  let {
    onClose,
  }: {
    onClose?: () => void;
  } = $props();

  type Place = "book" | "chapters" | "chapter" | "scene" | "compendium";

  let format = $state<InterchangeDocFormat>("md");
  let src = $state("");
  let place = $state<Place>("book");
  let bookId = $state("");
  let parent = $state("");
  let title = $state("");
  /** The preview filled the title and the writer has not edited it since. */
  let titleSuggested = false;
  let previewRequest = 0;
  let splitChoice = $state<boolean | null>(null);
  let compType = $state("character");
  let books = $state<BookRef[]>([]);
  let trees = $state<{ bookId: string; items: ItemDto[] }[]>([]);
  /** Level labels of each book with a `work.json`. Others keep today's words. */
  let workLevels = $state<Record<string, WorkLevels>>({});
  let preview = $state<InterchangePreview | null>(null);
  let busy = $state(false);
  let error = $state<InvokeError | null>(null);
  let done = $state<string | null>(null);

  const splitScenes = $derived(splitChoice ?? Boolean(preview?.hasScenes));
  const types = ["character", "location", "object", "lore"];

  type PreviewGroup = { act: string | null; chapters: InterchangeChapterPreview[] };
  const groups = $derived.by(() => {
    const rows = preview?.chapters ?? [];
    const out: PreviewGroup[] = [];
    for (const ch of rows) {
      const act = ch.act ?? null;
      const last = out.length > 0 ? out[out.length - 1] : undefined;
      if (last && last.act === act) {
        last.chapters.push(ch);
      } else {
        out.push({ act, chapters: [ch] });
      }
    }
    return out;
  });

  /** What the source holds that the import will not copy, as one phrase. */
  const leftOut = $derived.by(() => {
    const counts = preview?.leftOut;
    if (!counts) {
      return "";
    }
    return (
      [
        [counts.comments, "comment"],
        [counts.pictures, "picture"],
        [counts.deletions, "tracked deletion"],
      ] as const
    )
      .filter(([n]) => n > 0)
      .map(([n, word]) => `${n} ${word}${n === 1 ? "" : "s"}`)
      .join(", ");
  });

  onMount(() => {
    void load();
  });

  async function load() {
    error = null;
    try {
      const dto = await universeCurrent();
      books = dto.universe.books;
      bookId = books[0]?.id ?? "";
      trees = await Promise.all(
        books.map(async (book) => ({ bookId: book.id, items: await bookTree(book.id) })),
      );
      parent = chaptersOf(bookId)[0]?.handle ?? "";
      const pairs = await Promise.all(
        books.map(async (book) => [book.id, await workGet(book.id)] as const),
      );
      workLevels = Object.fromEntries(
        pairs.filter(([, info]) => info.stored).map(([id, info]) => [id, info.work.levels]),
      );
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function chaptersOf(id: string): ItemDto[] {
    return (trees.find((t) => t.bookId === id)?.items ?? []).filter(
      (i) => i.itemType === "FILE" && i.heading === "H2",
    );
  }

  const levels = $derived(workLevels[bookId] ?? null);

  /** "Chapters" today; a work's own unit word otherwise. */
  function unitPlural(): string {
    const label = levelTitle(levels, "unit");
    if (!levels || label === "Chapter") {
      return "Chapters";
    }
    return label.endsWith("s") ? label : `${label}s`;
  }

  function canImport(): boolean {
    if (busy || !src.trim()) {
      return false;
    }
    if (place === "book") {
      return true;
    }
    if (place === "compendium") {
      return true;
    }
    return bookId.length > 0;
  }

  async function chooseSource() {
    const picked = await open({
      multiple: false,
      title: "Import document",
      filters: [sourceFilter(format)],
    });
    if (typeof picked !== "string" || !picked) {
      return;
    }
    src = picked;
    preview = null;
    done = null;
    dropSuggestedTitle();
    await refreshPreview();
  }

  function dropSuggestedTitle() {
    if (titleSuggested) {
      title = "";
      titleSuggested = false;
    }
  }

  async function refreshPreview() {
    const request = ++previewRequest;
    const path = src.trim();
    if (!path) {
      preview = null;
      return;
    }
    error = null;
    // A later choice, or an edited source, makes this answer stale.
    const stale = () => request !== previewRequest || src.trim() !== path;
    try {
      const next = await interchangePreview(format, path);
      if (stale()) return;
      preview = next;
      if (!title && next.title) {
        title = next.title;
        titleSuggested = true;
      }
    } catch (e) {
      if (stale()) return;
      preview = null;
      error = formatInvokeError(e);
    }
  }

  function sourceFilter(format: InterchangeDocFormat): { name: string; extensions: string[] } {
    if (format === "md") {
      return { name: "Markdown", extensions: ["md", "markdown"] };
    }
    if (format === "odt") {
      return { name: "OpenDocument", extensions: ["odt"] };
    }
    if (format === "docx") {
      return { name: "Word", extensions: ["docx"] };
    }
    return { name: "Text", extensions: ["txt", "text"] };
  }

  async function onFormatChange() {
    preview = null;
    src = "";
    error = null;
    done = null;
    dropSuggestedTitle();
  }

  async function run() {
    if (!canImport()) {
      return;
    }
    const path = src.trim();
    busy = true;
    error = null;
    done = null;
    try {
      const out = await interchangeImport(format, path, {
        place,
        bookId: place === "book" || place === "compendium" ? null : bookId,
        parent: place === "scene" ? parent || null : null,
        title: title.trim() || null,
        splitScenes,
        compType: place === "compendium" ? compType : null,
      });
      done = `Imported ${out.created} document${out.created === 1 ? "" : "s"}`;
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="pane aa-pane" data-testid="import">
  <header>
    <h1>Import</h1>
    <p class="aa-lede">Choose a source in this window. Writes FileFormatSpec 1.5 `.nwd` — never live Markdown.</p>
    {#if onClose}
      <Button class="tool" onclick={() => onClose()}>Close</Button>
    {/if}
  </header>

  {#if error}
    <p class="error" role="alert">{error.message}</p>
  {/if}
  {#if done}
    <p class="ok" role="status">{done}</p>
  {/if}

  <fieldset>
    <legend>Format</legend>
    <RadioGroup
      class="aa-radio-group"
      bind:value={
        () => format,
        (next) => {
          if (next === null || next === format) return;
          format = next;
          void onFormatChange();
        }
      }
    >
      <label><AaRadio value="md" /> Markdown</label>
      <label><AaRadio value="txt" /> Plain text</label>
      <label><AaRadio value="odt" /> OpenDocument (ODT)</label>
      <label><AaRadio value="docx" /> Word (DOCX)</label>
    </RadioGroup>
  </fieldset>

  <div class="folder">
    <label for="import-source">Source</label>
    <div class="folder-row">
      <Input id="import-source" bind:value={src} placeholder="Choose a file…" autocomplete="off" />
      <Button class="tool" onclick={() => void chooseSource()}>Choose source…</Button>
    </div>
  </div>

  <fieldset>
    <legend>Place as</legend>
    <RadioGroup class="aa-radio-group" bind:value={place}>
    <label><AaRadio value="book" /> New book (split chapters)</label>
    <label><AaRadio value="chapters" /> {unitPlural()} in an existing book</label>
    <label><AaRadio value="chapter" /> One {levelWord(levels, "unit")}</label>
    <label><AaRadio value="scene" /> One {levelWord(levels, "scene")}</label>
    <label><AaRadio value="compendium" /> Compendium sheets</label>
    </RadioGroup>
  </fieldset>

  {#if place === "chapters" || place === "chapter" || place === "scene"}
    <label class="stack">
      Book
      <ChoiceSelect
        value={bookId}
        options={books.map((book) => ({ value: book.id, label: book.title }))}
        onchange={(next) => (bookId = next)}
      />
    </label>
  {/if}

  {#if place === "scene"}
    <label class="stack">
      {levelTitle(levels, "unit")}
      <ChoiceSelect
        value={parent}
        options={(chaptersOf(bookId)).map((ch) => ({ value: ch.handle, label: ch.name }))}
        onchange={(next) => (parent = next)}
      />
    </label>
  {/if}

  {#if place === "compendium"}
    <label class="stack">
      Type
      <ChoiceSelect
        value={compType}
        options={types.map((type) => ({ value: type, label: type }))}
        onchange={(next) => (compType = next)}
      />
    </label>
  {/if}

  <label class="stack">
    Title
    <Input
      bind:value={
        () => title,
        (next) => {
          title = next;
          titleSuggested = false;
        }
      }
      placeholder="Optional"
    />
  </label>

  {#if preview?.hasScenes && (place === "book" || place === "chapters")}
    <label>
      <AaCheck
        checked={splitScenes}
        onToggle={(next) => {
          splitChoice = next;
        }}
      />
      Also split scenes
    </label>
  {/if}

  {#if preview}
    <div class="preview" data-testid="import-preview">
      <h2>Preview</h2>
      {#if preview.title}
        <p>Title: {preview.title}</p>
      {/if}
      {#if leftOut}
        <p class="left-out" role="status" data-testid="import-left-out">
          Not imported: {leftOut}. The original file is not changed.
        </p>
      {/if}
      <ul>
        {#each groups as group, gi (gi)}
          {#if group.act}
            <li>
              {group.act}
              <ul>
                {#each group.chapters as ch, ci (`${gi}-${ci}`)}
                  <li>
                    {ch.name} ({ch.words} words)
                    {#if ch.scenes.length}
                      <ul>
                        {#each ch.scenes as sc, si (`${gi}-${ci}-${si}`)}
                          <li>{sc.name} ({sc.words} words)</li>
                        {/each}
                      </ul>
                    {/if}
                  </li>
                {/each}
              </ul>
            </li>
          {:else}
            {#each group.chapters as ch, ci (`${gi}-${ci}`)}
              <li>
                {ch.name} ({ch.words} words)
                {#if ch.scenes.length}
                  <ul>
                    {#each ch.scenes as sc, si (`${gi}-${ci}-${si}`)}
                      <li>{sc.name} ({sc.words} words)</li>
                    {/each}
                  </ul>
                {/if}
              </li>
            {/each}
          {/if}
        {/each}
      </ul>
    </div>
  {/if}

  <div class="aa-actions">
    <Button class="primary" disabled={!canImport()} onclick={() => void run()}>
      Import
    </Button>
  </div>
</section>

<style>
  header {
    position: relative;
    padding-right: 5rem;
  }

  header :global(.tool) {
    position: absolute;
    top: 0;
    right: 0;
  }

  .folder-row :global(input),
  .stack :global(input),
  .stack :global(.aa-select) {
    flex: 1;
    min-width: 0;
  }

  .stack {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: var(--aa-text-sm);
  }

  label {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: var(--aa-text-sm);
  }

  .preview {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .preview h2 {
    margin: 0 0 0.3rem;
    font-size: var(--aa-text-md);
  }

  .preview ul {
    margin: 0;
    padding-left: 1.2rem;
  }

  .left-out {
    color: var(--aa-warning);
    margin: 0;
  }

  .error {
    color: var(--aa-danger);
    margin: 0;
  }

  .ok {
    color: var(--aa-ok);
    margin: 0;
  }
</style>
