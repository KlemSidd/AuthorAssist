<script lang="ts">
  import AaCheck from "../shell/AaCheck.svelte";
  import AaRadio from "../shell/AaRadio.svelte";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { Button } from "@ui-sdk/svelte/button";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { canPickFolder } from "../shell/folderPicker";
  import {
    bookTree,
    compendiumList,
    formatInvokeError,
    interchangeExport,
    type InterchangeExportFormat,
    type PageSize,
    contactProfileGet,
    contactProfileSet,
    manuscriptExport,
    installmentExport,
    installmentLast,
    workGet,
    type InstallmentFormat,
    type WorkInfo,
    type ContactProfile,
    type ManuscriptFormat,
    type ManuscriptVariant,
    epubExport,
    universeCurrent,
    type BookRef,
    type CompendiumMeta,
    type InvokeError,
    type ItemDto,
  } from "../ipc";

  type Format = InterchangeExportFormat | "epub" | "manuscript" | "installments";

  let {
    onClose,
    bookId = null,
  }: {
    onClose?: () => void;
    /** The open work. A short form opens on Standard manuscript. */
    bookId?: string | null;
  } = $props();

  /** Forms whose default export is standard manuscript format. */
  const SHORT_FORMS = new Set(["short-story", "flash", "novelette", "novella"]);

  let format = $state<Format>("md");
  /** Word for typesetting, IDML, and Pandoc Markdown hold manuscript only. */
  const typeset = $derived(
    format === "word-styled" || format === "idml" || format === "pandoc",
  );
  /** Pandoc Markdown's `lang` and subtitle. Asked here, never stored on the book. */
  let pandocLanguage = $state("en");
  let pandocSubtitle = $state("");
  /** A tag such as en or en-GB, as the export checks it. */
  const LANGUAGE_TAG = /^[A-Za-z]{2,3}(-[A-Za-z0-9]{1,8})*$/;
  const pandocLanguageOk = $derived(
    !pandocLanguage.trim() || LANGUAGE_TAG.test(pandocLanguage.trim()),
  );
  /** The works the picked books, chapters, and scenes come from. */
  function pickedWorks(): Set<string> {
    const works = new Set<string>();
    for (const key of keys()) {
      if (key.startsWith("book:")) works.add(key.slice(5));
      else if (key.startsWith("item:")) works.add(key.slice(5).split(":")[0] ?? "");
    }
    return works;
  }
  /** The IDML page size in inches. Asked here, never stored on the book. */
  let pageWidth = $state("6");
  let pageHeight = $state("9");
  const PAGE_MIN = 2;
  const PAGE_MAX = 24;
  function pageSize(): PageSize | null {
    const widthIn = Number(pageWidth);
    const heightIn = Number(pageHeight);
    const ok = (v: number) => Number.isFinite(v) && v >= PAGE_MIN && v <= PAGE_MAX;
    return pageWidth.trim() && pageHeight.trim() && ok(widthIn) && ok(heightIn)
      ? { widthIn, heightIn }
      : null;
  }
  let manuscriptBook = $state("");
  /** The reading-copy EPUB's language. Asked here, never stored on the book. */
  let epubLanguage = $state("en");
  let manuscriptFile = $state<ManuscriptFormat>("docx");
  let manuscriptVariant = $state<ManuscriptVariant>("modern");
  let endMark = $state(true);
  let profile = $state<ContactProfile>({
    legalName: "",
    address: "",
    phone: "",
    email: "",
    byline: "",
    surname: "",
    keyword: "",
  });
  let profileSaved = $state(false);
  async function pickSerial(id: string) {
    serialBook = id;
    try {
      lastExported = id ? await installmentLast(id) : 0;
    } catch {
      lastExported = 0;
    }
  }
  let dest = $state("");
  let picked = $state<Record<string, boolean>>({});
  let books = $state<BookRef[]>([]);
  let trees = $state<{ bookId: string; items: ItemDto[] }[]>([]);
  let entries = $state<CompendiumMeta[]>([]);
  let busy = $state(false);
  let error = $state<InvokeError | null>(null);
  let done = $state<string | null>(null);
  let workInfos = $state<WorkInfo[]>([]);
  const serials = $derived(
    books.filter((b) => workInfos.some((w) => w.bookId === b.id && w.stored && w.work.form === "serial")),
  );
  let serialBook = $state("");
  let installmentFile = $state<InstallmentFormat>("html");
  let selectMode = $state<"range" | "scheduled" | "since">("since");
  let rangeFrom = $state("1");
  let rangeTo = $state("1");
  let numberedTitles = $state(true);
  let recapFirst = $state(true);
  let authorNotes = $state(false);
  let lastExported = $state(0);


  const types = ["character", "location", "object", "lore"];

  onMount(() => {
    void load();
  });

  async function load() {
    error = null;
    try {
      const dto = await universeCurrent();
      books = dto.universe.books;
      trees = await Promise.all(
        books.map(async (book) => ({ bookId: book.id, items: await bookTree(book.id) })),
      );
      entries = await compendiumList();
      profile = await contactProfileGet();
      const infos = await Promise.all(books.map((b) => workGet(b.id)));
      workInfos = infos;
      const firstSerial = infos.find((i) => i.stored && i.work.form === "serial");
      if (firstSerial) {
        await pickSerial(bookId && infos.some((i) => i.bookId === bookId && i.work.form === "serial") ? bookId : firstSerial.bookId);
      }
      const short = infos.filter((info) => info.stored && SHORT_FORMS.has(info.work.form));
      const open = bookId ? infos.find((info) => info.bookId === bookId) : undefined;
      manuscriptBook =
        (open ? open.bookId : undefined) ?? short[0]?.bookId ?? books[0]?.id ?? "";
      // Short forms default to standard manuscript format: the open work when
      // this pane knows it, otherwise when every work is a short form.
      const openShort = !!open && open.stored && SHORT_FORMS.has(open.work.form);
      if (openShort || (books.length > 0 && short.length === books.length)) {
        format = "manuscript";
      }
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function itemsOf(bookId: string): ItemDto[] {
    return (trees.find((t) => t.bookId === bookId)?.items ?? []).filter(
      (i) => i.class !== "TRASH" && i.itemType !== "ROOT" && i.layout !== "NOTE",
    );
  }

  /** The book has notes its own choice exports: not plan notes, not trash. */
  function hasNotes(bookId: string): boolean {
    const items = trees.find((t) => t.bookId === bookId)?.items ?? [];
    const byHandle = new Map(items.map((i) => [i.handle, i]));
    const nodes = workInfos.find((w) => w.bookId === bookId)?.work.nodes ?? {};
    const trashed = (item: ItemDto) => {
      let at: ItemDto | undefined = item;
      // Bounded, so a damaged tree with a loop still ends.
      for (let i = 0; at && i <= items.length; i += 1) {
        if (at.class === "TRASH") return true;
        at = at.parent ? byHandle.get(at.parent) : undefined;
      }
      return false;
    };
    return items.some(
      (i) =>
        i.itemType === "FILE" &&
        i.layout === "NOTE" &&
        nodes[i.handle]?.role !== "plan" &&
        !trashed(i),
    );
  }

  function ofType(type: string): CompendiumMeta[] {
    return entries.filter((e) => e.type === type);
  }

  function keys(): string[] {
    return Object.entries(picked)
      .filter(([, on]) => on)
      .map(([k]) => k);
  }

  function toggle(key: string) {
    picked = { ...picked, [key]: !picked[key] };
  }

  function canExport(): boolean {
    if (format === "installments") {
      return !busy && dest.trim().length > 0 && serialBook.length > 0;
    }
    if (format === "manuscript" || format === "epub") {
      return !busy && dest.trim().length > 0 && manuscriptBook.length > 0;
    }
    if (typeset) {
      const manuscript = keys().some((k) => k.startsWith("book:") || k.startsWith("item:"));
      const sized = format !== "idml" || pageSize() !== null;
      const oneWork = format !== "pandoc" || (pickedWorks().size === 1 && pandocLanguageOk);
      return !busy && dest.trim().length > 0 && manuscript && sized && oneWork;
    }
    return !busy && dest.trim().length > 0 && keys().length > 0;
  }

  async function saveProfile() {
    error = null;
    profileSaved = false;
    try {
      await contactProfileSet($state.snapshot(profile));
      profileSaved = true;
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  async function chooseFolder() {
    const pickedFolder = await open({
      directory: true,
      multiple: false,
      title: "Export folder",
    });
    if (typeof pickedFolder === "string" && pickedFolder) {
      dest = pickedFolder;
    }
  }

  async function run() {
    if (!canExport()) {
      return;
    }
    const folder = dest.trim();
    busy = true;
    error = null;
    done = null;
    try {
      if (format === "installments") {
        const from = Math.max(1, Math.round(Number(rangeFrom) || 1));
        const to = Math.max(from, Math.round(Number(rangeTo) || from));
        const written = await installmentExport(
          {
            bookId: serialBook,
            format: installmentFile,
            select:
              selectMode === "range"
                ? { kind: "range", from, to }
                : selectMode === "scheduled"
                  ? { kind: "scheduled" }
                  : { kind: "since", after: lastExported },
            numberedTitles,
            recapFirst,
            authorNotes,
          },
          folder,
        );
        done = written.files.join("\n");
        lastExported = Math.max(lastExported, written.lastNumber ?? 0);
      } else if (format === "manuscript") {
        await contactProfileSet($state.snapshot(profile));
        done = await manuscriptExport(
          {
            bookId: manuscriptBook,
            format: manuscriptFile,
            variant: manuscriptVariant,
            endMark,
          },
          folder,
        );
      } else if (format === "epub") {
        const written = await epubExport(manuscriptBook, folder, epubLanguage.trim() || null);
        done = [written.epub, ...written.warnings].join("\n");
      } else {
        let selected = keys();
        if (picked.universe) {
          selected = [
            ...books.map((b) => `book:${b.id}`),
            ...types.map((t) => `comp-type:${t}`),
            // Notes, plans, and proposals are extra: only the ticked ones.
            ...selected.filter((k) => /^(notes|plan|proposal):/.test(k)),
          ];
        }
        if (typeset) {
          // A typeset book holds manuscript only: no Compendium, no plan.
          selected = selected.filter((k) => k.startsWith("book:") || k.startsWith("item:"));
        }
        done = await interchangeExport(
          format,
          folder,
          selected,
          format === "idml"
            ? { page: pageSize() }
            : format === "pandoc"
              ? {
                  language: pandocLanguage.trim() || null,
                  subtitle: pandocSubtitle.trim() || null,
                }
              : {},
        );
      }
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="pane aa-pane" data-testid="export">
  <header>
    <h1>Export</h1>
    <p class="aa-lede">
      Take data out of the app. Markdown, plain text, HTML, OpenDocument, Word, Word for
      typesetting, IDML, Pandoc Markdown, a standard manuscript, or a reading-copy EPUB. The live
      book is not changed.
      {#if canPickFolder()}
        To copy a whole universe, open the Library and choose Export universe… from its ⋯ menu.
      {/if}
    </p>
    {#if onClose}
      <Button class="tool" onclick={() => onClose()}>Close</Button>
    {/if}
  </header>

  {#if error}
    <p class="error" role="alert">{error.message}</p>
  {/if}
  {#if done}
    <p class="ok" role="status">Exported to {done}</p>
  {/if}

  <fieldset>
    <legend>Format</legend>
    <RadioGroup class="aa-radio-group" bind:value={format}>
    <label><AaRadio value="md" /> Markdown</label>
    <label><AaRadio value="txt" /> Plain text</label>
    <label><AaRadio value="html" /> HTML</label>
    <label><AaRadio value="odt" /> OpenDocument (ODT)</label>
    <label><AaRadio value="docx" /> Word (DOCX)</label>
    <label>
      <AaRadio value="word-styled" data-testid="export-word-styled" />
      Word for typesetting (DOCX with named styles)
    </label>
    <label>
      <AaRadio value="idml" data-testid="export-idml" />
      IDML (InDesign, Affinity Publisher, DesignCraft)
    </label>
    <label>
      <AaRadio value="pandoc" data-testid="export-pandoc" />
      Pandoc Markdown (for Pandoc, LaTeX, or Typst)
    </label>
    <label>
      <AaRadio value="manuscript" data-testid="export-manuscript" />
      Standard manuscript
    </label>
    {#if serials.length > 0}
      <label>
        <AaRadio value="installments" data-testid="export-installments" />
        Installments (one file per episode)
      </label>
    {/if}
    <label>
      <AaRadio value="epub" data-testid="export-epub" />
      EPUB (reading copy)
    </label>
    </RadioGroup>
  </fieldset>

  <div class="folder">
    <label for="export-folder">Folder</label>
    <div class="folder-row">
      <Input
        id="export-folder"
        bind:value={dest}
        placeholder="Choose a folder…"
        autocomplete="off"
      />
      <Button class="tool" onclick={() => void chooseFolder()}>Choose folder…</Button>
    </div>
  </div>

  {#if format === "installments"}
    <fieldset data-testid="installment-options">
      <legend>Serial</legend>
      <RadioGroup
        class="aa-radio-group"
        value={serialBook}
        onValueChange={(id) => {
          if (id !== null) void pickSerial(id);
        }}
      >
      {#each serials as book (book.id)}
        <label>
          <AaRadio value={book.id} />
          {book.title}
        </label>
      {/each}
      </RadioGroup>
    </fieldset>
    <fieldset>
      <legend>Episodes</legend>
      <RadioGroup class="aa-radio-group" bind:value={selectMode}>
      <label><AaRadio value="since" /> Everything since the last export (after {lastExported})</label>
      <label><AaRadio value="scheduled" /> All scheduled episodes</label>
      <label>
        <AaRadio value="range" /> Release numbers
        <Input class="num" inputmode="numeric" aria-label="From" bind:value={rangeFrom} disabled={selectMode !== "range"} />
        to
        <Input class="num" inputmode="numeric" aria-label="To" bind:value={rangeTo} disabled={selectMode !== "range"} />
      </label>
      </RadioGroup>
    </fieldset>
    <fieldset>
      <legend>Files</legend>
      <RadioGroup class="aa-radio-group" bind:value={installmentFile}>
      <label><AaRadio value="html" /> HTML</label>
      <label><AaRadio value="md" /> Markdown</label>
      <label><AaRadio value="txt" /> Plain text</label>
      <label><AaRadio value="docx" /> Word (DOCX)</label>
      </RadioGroup>
      <label><AaCheck bind:checked={numberedTitles} /> Numbered titles</label>
      <label><AaCheck bind:checked={recapFirst} /> Recap first</label>
      <label><AaCheck bind:checked={authorNotes} /> Author notes</label>
      <p class="hint">Files are named by release number (001-title). Comments and tags are left out. Nothing is posted.</p>
    </fieldset>
  {:else if format === "epub"}
    <fieldset data-testid="epub-options">
      <legend>Work</legend>
      <RadioGroup class="aa-radio-group" bind:value={manuscriptBook}>
      {#each books as book (book.id)}
        <label><AaRadio value={book.id} /> {book.title}</label>
      {/each}
      </RadioGroup>
      <label class="stack">
        Language
        <Input
          bind:value={epubLanguage}
          placeholder="en"
          autocomplete="off"
          spellcheck={false}
          data-testid="export-epub-language"
        />
      </label>
      <p class="hint">
        A tag such as en, en-GB, or fr. Used for this file only. The EPUB has a title page and
        contents, no ISBN, and no cover. To typeset a print or retail edition, export Word for
        typesetting, IDML, or Pandoc Markdown and lay it out in a typesetting app.
      </p>
    </fieldset>
  {:else if format === "manuscript"}
    <fieldset data-testid="manuscript-options">
      <legend>Work</legend>
      <RadioGroup class="aa-radio-group" bind:value={manuscriptBook}>
      {#each books as book (book.id)}
        <label><AaRadio value={book.id} /> {book.title}</label>
      {/each}
      </RadioGroup>
    </fieldset>
    <fieldset>
      <legend>Manuscript</legend>
      <RadioGroup class="aa-radio-group" aria-label="File type" bind:value={manuscriptFile}>
      <label><AaRadio value="docx" /> Word (DOCX)</label>
      <label><AaRadio value="odt" /> OpenDocument (ODT)</label>
      </RadioGroup>
      <RadioGroup class="aa-radio-group" aria-label="Typeface" bind:value={manuscriptVariant}>
      <label><AaRadio value="modern" /> Modern (Times New Roman)</label>
      <label><AaRadio value="classic" /> Classic (Courier)</label>
      </RadioGroup>
      <label><AaCheck bind:checked={endMark} /> END after the last line</label>
    </fieldset>
    <fieldset class="profile">
      <legend>Contact details</legend>
      <p class="hint">Kept on this computer only. Never written into the universe or a remote.</p>
      <label class="stack">Legal name <Input bind:value={profile.legalName} autocomplete="name" /></label>
      <label class="stack">Address <Textarea rows={3} bind:value={profile.address}></Textarea></label>
      <label class="stack">Phone <Input bind:value={profile.phone} autocomplete="tel" /></label>
      <label class="stack">Email <Input bind:value={profile.email} autocomplete="email" /></label>
      <label class="stack">Byline <Input bind:value={profile.byline} placeholder="Legal name" /></label>
      <label class="stack">Header surname <Input bind:value={profile.surname} /></label>
      <label class="stack">Header keyword <Input bind:value={profile.keyword} /></label>
      <div><Button class="tool" onclick={() => void saveProfile()}>Save contact details</Button></div>
      {#if profileSaved}
        <p class="ok" role="status">Contact details saved.</p>
      {/if}
    </fieldset>
  {:else}
  {#if format === "word-styled"}
    <p class="hint" data-testid="word-styled-hint">
      For Vellum, Atticus, Affinity Publisher, DesignCraft, or Word. Each part, chapter, scene
      break, and paragraph carries a named style, such as Chapter Title, Scene Break, First
      Paragraph, and Body Text, so the typesetting app can restyle them. Recaps and author notes
      are left out. Pick whole works or chapters and scenes.
    </p>
  {:else if format === "idml"}
    <p class="hint" data-testid="idml-hint">
      For InDesign, Affinity Publisher, or DesignCraft. The book is one story in one text frame on
      the first page; flow it into your own pages. Paragraphs carry the same named styles as Word
      for typesetting, such as Chapter Title, Scene Break, First Paragraph, and Body Text. Recaps
      and author notes are left out. Pick whole works or chapters and scenes.
    </p>
    <fieldset class="page-size" data-testid="idml-page-size">
      <legend>Page size</legend>
      <label class="stack">
        Page width (inches)
        <Input
          bind:value={pageWidth}
          inputmode="decimal"
          autocomplete="off"
          data-testid="idml-page-width"
        />
      </label>
      <label class="stack">
        Page height (inches)
        <Input
          bind:value={pageHeight}
          inputmode="decimal"
          autocomplete="off"
          data-testid="idml-page-height"
        />
      </label>
      {#if pageSize() === null}
        <p class="error" role="alert" data-testid="idml-page-error">
          Each side must be a number from {PAGE_MIN} to {PAGE_MAX} inches.
        </p>
      {/if}
      <p class="hint">
        6 × 9 is a common paperback size. Used for this file only; it is not saved with the book.
      </p>
    </fieldset>
  {:else if format === "pandoc"}
    <p class="hint" data-testid="pandoc-hint">
      For writers who typeset with Pandoc, LaTeX, or Typst. One work per file, with a YAML header
      (title, subtitle, author, lang). Parts and chapters are headings, and scene breaks, chapter
      subtitles, and epigraphs are fenced divs (::: scene-break) for your own template or filter.
      Recaps and author notes are left out. Pick one work, or chapters and scenes from it.
    </p>
    <fieldset class="pandoc-options" data-testid="pandoc-options">
      <legend>Header</legend>
      <label class="stack">
        Language
        <Input
          bind:value={pandocLanguage}
          autocomplete="off"
          spellcheck={false}
          data-testid="pandoc-language"
        />
      </label>
      {#if !pandocLanguageOk}
        <p class="error" role="alert" data-testid="pandoc-language-error">
          Use a tag such as en, en-GB, or fr.
        </p>
      {/if}
      <label class="stack">
        Subtitle (optional)
        <Input bind:value={pandocSubtitle} autocomplete="off" data-testid="pandoc-subtitle" />
      </label>
      <p class="hint">
        The title and authors come from the book. Language and subtitle are used for this file
        only; they are not saved with the book.
      </p>
      {#if pickedWorks().size > 1}
        <p class="error" role="alert" data-testid="pandoc-one-work">
          Pick one work: Pandoc Markdown writes one file per work.
        </p>
      {/if}
    </fieldset>
  {:else}
  <div class="group">
    <label>
      <AaCheck
        checked={!!picked.universe}
        onToggle={() => toggle("universe")}
      />
      Entire universe
    </label>
    <p class="hint">
      Every book's manuscript and the whole Compendium. Notes and plans are added only where you
      tick them.
    </p>
  </div>
  {/if}

  {#each books as book (book.id)}
    <div class="group">
      <label>
        <AaCheck
          checked={!!picked[`book:${book.id}`]}
          onToggle={() => toggle(`book:${book.id}`)}
        />
        {book.title}
      </label>
      <ul>
        {#each itemsOf(book.id) as item (item.handle)}
          {#if item.itemType === "FILE" || item.itemType === "FOLDER"}
            <li>
              <label>
                <AaCheck
                  checked={!!picked[`item:${book.id}:${item.handle}`]}
                  onToggle={() => toggle(`item:${book.id}:${item.handle}`)}
                />
                {item.name}
                {#if item.heading}
                  <span class="meta">{item.heading}</span>
                {/if}
              </label>
            </li>
          {/if}
        {/each}
        {#if !typeset && hasNotes(book.id)}
          <li>
            <label>
              <AaCheck
                checked={!!picked[`notes:${book.id}`]}
                data-testid={`export-notes-${book.id}`}
                onToggle={() => toggle(`notes:${book.id}`)}
              />
              Notes, after the manuscript (characters, places, and other notes)
            </label>
          </li>
        {/if}
      </ul>
    </div>
  {/each}

  {#if !typeset}
  {#each books.filter((b) => workInfos.some((w) => w.bookId === b.id && w.work.plan)) as book (book.id)}
    <div class="group" data-testid={`export-plan-${book.id}`}>
      <p class="plan-title">Plan · {book.title}</p>
      <ul>
        <li>
          <label>
            <AaCheck
              checked={!!picked[`plan:${book.id}`]}
              data-testid={`export-plan-notes-${book.id}`}
              onToggle={() => toggle(`plan:${book.id}`)}
            />
            Plan notes, in step order (the scene list as a table)
          </label>
        </li>
        <li>
          <label>
            <AaCheck
              checked={!!picked[`proposal:${book.id}`]}
              data-testid={`export-proposal-${book.id}`}
              onToggle={() => toggle(`proposal:${book.id}`)}
            />
            Proposal: the one-sentence summary, the one-page synopsis, and the character synopses
          </label>
        </li>
      </ul>
    </div>
  {/each}

  {#each types as type (type)}
    {const kids = $derived(ofType(type))}
    <div class="group">
      <label>
        <AaCheck
          checked={!!picked[`comp-type:${type}`]}
          onToggle={() => toggle(`comp-type:${type}`)}
        />
        {type.charAt(0).toUpperCase() + type.slice(1)}s
      </label>
      <ul>
        {#each kids as item (item.id)}
          <li>
            <label>
              <AaCheck
                checked={!!picked[`comp:${item.id}`]}
                onToggle={() => toggle(`comp:${item.id}`)}
              />
              {item.name}
            </label>
          </li>
        {/each}
      </ul>
    </div>
  {/each}
  {/if}

  {/if}

  <div class="aa-actions">
    <Button class="primary" disabled={!canExport()} pendingAnnouncement="Exporting" onclick={() => run()}>
      Export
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

  .group {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-1);
  }

  ul {
    list-style: none;
    margin: 0.2rem 0 0;
    padding: 0 0 0 1.2rem;
  }

  label {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: var(--aa-text-sm);
  }

  * :global(input.num) {
    width: 4rem;
  }

  label.stack {
    flex-direction: column;
    align-items: stretch;
  }

  .profile :global(textarea),
  .profile :global(input) {
    font: inherit;
  }

  .meta {
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
  }

  .error {
    color: var(--aa-danger);
    margin: 0;
  }

  .ok {
    color: var(--aa-ok);
    margin: 0;
    white-space: pre-line;
  }

  .hint {
    color: var(--aa-faint);
    margin: 0;
    font-size: var(--aa-text-sm);
  }
  .plan-title {
    margin: 0;
    font-weight: 600;
  }
</style>
