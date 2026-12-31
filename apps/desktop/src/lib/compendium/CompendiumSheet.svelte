<script lang="ts">
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import AaCheck from "../shell/AaCheck.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { listen } from "@tauri-apps/api/event";
  import { onDestroy, onMount, untrack } from "svelte";
  import { DocSaver } from "../cm/docSaver";
  import { listenerBag } from "../shell/listeners";
  import { afterDelay, type Delay } from "../shell/windowClose";
  import {
    compendiumDelete,
    compendiumImageAbs,
    compendiumRead,
    compendiumResolve,
    compendiumRestore,
    compendiumSetImage,
    compendiumWrite,
    formatInvokeError,
    storyPoints,
    type StoryPoint,
    type BookRef,
    type CompendiumEntry,
    type CompendiumMeta,
    type CompendiumRead,
    type CompendiumRelation,
    type FsChanged,
    type InvokeError,
    type JsonValue,
    type PlanFieldInfo,
    type Progression,
  } from "../ipc";
  import { parseValue, showValue } from "./parseValue";

  let {
    sheet,
    books,
    entries,
    onSaved,
    onDeleted,
    onError,
    onRestored,
    nwdSource,
    pageUnsaved,
    unsaved = false,
    snowflake = null,
  }: {
    sheet: CompendiumRead;
    books: BookRef[];
    entries: CompendiumMeta[];
    onSaved?: (next: CompendiumRead) => void;
    onDeleted?: () => void;
    onError?: (err: InvokeError) => void;
    /** A deleted page is back on disk with this text. */
    onRestored?: (next: CompendiumRead) => void;
    /** The page text as the editor holds it; null when no editor has it. */
    nwdSource?: () => string | null;
    /** The editor holds page text that is not on disk. */
    pageUnsaved?: () => boolean;
    /** `sheet.entry` holds edits a closing window could not save. */
    unsaved?: boolean;
    /** The open work's Snowflake plan, when it has one (docs/snowflake-design.md SD3). */
    snowflake?: {
      bookId: string;
      title: string;
      inCast: boolean;
      editable: boolean;
      onCast: (inCast: boolean) => void;
      /** Add text at the end of the sheet in the editor. False when it could not. */
      onAppend: (text: string) => boolean;
      /** The method's name and its character fields (WM9). */
      method: string;
      fieldKey: string;
      fields: PlanFieldInfo[];
    } | null;
  } = $props();

  /** Fields of the plan's method, kept under `fields.<fieldKey>.<bookId>` (WM9). */
  const planFields = $derived(snowflake?.fields ?? []);
  const planKey = $derived(snowflake?.fieldKey ?? "snowflake");

  function snowflakeBlock(bookId: string): Record<string, JsonValue> {
    const all = entry.fields?.[planKey];
    if (!all || typeof all !== "object" || Array.isArray(all)) return {};
    const block = (all as Record<string, JsonValue>)[bookId];
    return block && typeof block === "object" && !Array.isArray(block) ? (block as Record<string, JsonValue>) : {};
  }

  function setSnowflake(bookId: string, key: string, value: JsonValue) {
    const all = entry.fields?.[planKey];
    const prev = all && typeof all === "object" && !Array.isArray(all) ? (all as Record<string, JsonValue>) : {};
    const block = { ...snowflakeBlock(bookId), [key]: value };
    entry = {
      ...entry,
      fields: { ...(entry.fields ?? {}), [planKey]: { ...prev, [bookId]: block } },
    };
    schedule();
  }

  function sectionHeading(title: string): string {
    return `## Snowflake · ${title}`;
  }

  function hasSection(title: string): boolean {
    const text = nwdSource?.() ?? sheet.nwd;
    return text.split("\n").some((line) => line.trim() === sectionHeading(title));
  }

  let sectionAdded = $state(false);

  function addSection(sf: NonNullable<typeof snowflake>) {
    const text = `${sectionHeading(sf.title)}\n\n### Storyline\n\n### Character synopsis\n\n### Chart\n\n`;
    if (sf.onAppend(text)) sectionAdded = true;
  }

  function cloneEntry(value: CompendiumEntry): CompendiumEntry {
    return JSON.parse(JSON.stringify(value)) as CompendiumEntry;
  }

  let entry = $state<CompendiumEntry>(untrack(() => cloneEntry(sheet.entry)));

  /**
   * This pane owns the entry `.json`; the text editor owns the `.nwd`. The
   * saver holds the entry hash of the version these fields came from, and
   * Rust refuses a save when the file is no longer that version.
   */
  const fieldsText = () => JSON.stringify(entry);
  const saver = untrack(
    () =>
      new DocSaver({
        text: unsaved ? "" : fieldsText(),
        hash: sheet.entryHash,
        current: fieldsText,
        write: (text, expected) => compendiumWrite(JSON.parse(text) as CompendiumEntry, expected),
      }),
  );

  /** The writer has a choice to make. Nothing saves until they make it. */
  type Notice =
    /** `told` is the version on disk this notice is about. */
    { kind: "changed"; told: string; again: boolean } | { kind: "deleted" };
  let notice = $state<Notice | null>(null);
  let choosing = $state(false);
  let closed = false;
  /** Only the newest look at the disk may change what is shown. */
  let looks = 0;
  /** A portrait, restore, or delete in flight: our own change to the file. */
  let work: Promise<void> | null = null;

  let dirty = $state(untrack(() => unsaved));
  let previewBook = $state(untrack(() => books[0]?.id ?? ""));
  let resolved = $state<Record<string, JsonValue>>({});
  let timer: Delay | undefined;
  let newFieldKey = $state("");
  let newFieldVal = $state("");
  let imageSrc = $state("");

  const types = ["character", "location", "object", "lore"];

  function stopTimer() {
    timer?.cancel();
    timer = undefined;
  }

  function schedule() {
    dirty = saver.dirty;
    stopTimer();
    if (!dirty || notice || closed) {
      return;
    }
    timer = afterDelay(1500, () => {
      timer = undefined;
      void saveOnce().then((ok) => {
        if (ok) {
          schedule();
        }
      });
    });
  }

  async function hold(run: () => Promise<void>) {
    const mine = run();
    const settled = mine.then(
      () => {},
      () => {},
    );
    work = settled;
    try {
      await mine;
    } finally {
      if (work === settled) {
        work = null;
      }
    }
  }

  function show() {
    onSaved?.({ ...sheet, entry, entryHash: saver.hash });
  }

  /** One save. False when the fields are still not on disk. */
  async function saveOnce(): Promise<boolean> {
    stopTimer();
    await work;
    if (notice || closed) {
      return !saver.dirty;
    }
    const result = await saver.save();
    if (closed) {
      return result.ok;
    }
    dirty = saver.dirty;
    if (result.ok) {
      if (result.wrote) {
        show();
        void refreshResolved();
      }
      return true;
    }
    await saveFailed(result.error);
    return !saver.dirty;
  }

  async function saveFailed(e: unknown, retell = false) {
    const err = formatInvokeError(e);
    if (err.code === "stale" || err.code === "unknown-compendium") {
      await lookAtDisk(retell);
      return;
    }
    onError?.(err);
  }

  /** Save until nothing is unsaved. False when the edits stay in this pane. */
  export async function saveNow(): Promise<boolean> {
    do {
      if (!(await saveOnce())) {
        return false;
      }
    } while (saver.dirty);
    return true;
  }

  /** True while the writer has to choose before these fields can be saved. */
  export function needsChoice(): boolean {
    return notice !== null;
  }

  /** The unsaved fields and the version they came from, or null when all is saved. */
  export function unsavedCopy(): CompendiumRead | null {
    if (closed || !saver.dirty) {
      return null;
    }
    return { ...sheet, entry, nwd: nwdSource?.() ?? sheet.nwd, entryHash: saver.hash };
  }

  function adopt(next: CompendiumRead) {
    looks += 1;
    stopTimer();
    entry = cloneEntry(next.entry);
    saver.reset(fieldsText(), next.entryHash);
    dirty = false;
    notice = null;
    onSaved?.(next);
    void refreshResolved();
    void refreshImage();
  }

  async function readDisk(): Promise<CompendiumRead | null> {
    try {
      return await compendiumRead(entry.id);
    } catch (e) {
      if (formatInvokeError(e).code === "unknown-compendium") {
        return null;
      }
      throw e;
    }
  }

  /**
   * Compare the file with the version these fields came from. Our own saves
   * finish first, so they always compare equal. `retell` replaces a notice
   * the writer already answered: the file changed again before the answer
   * could be written.
   */
  async function lookAtDisk(retell = false) {
    looks += 1;
    const look = looks;
    let next: CompendiumRead | null;
    let base: string;
    try {
      do {
        await work;
        await saver.idle();
        base = saver.hash;
        next = await readDisk();
        if (closed || look !== looks) {
          return;
        }
      } while (work || saver.busy || saver.hash !== base);
    } catch (e) {
      if (!closed && look === looks) {
        onError?.(formatInvokeError(e));
      }
      return;
    }
    if (!next) {
      stopTimer();
      if (saver.dirty || pageUnsaved?.()) {
        notice = { kind: "deleted" };
      } else {
        leave();
      }
      return;
    }
    if (next.entryHash === saver.hash) {
      if (notice) {
        notice = null;
        schedule();
      }
      return;
    }
    if (!saver.dirty) {
      adopt(next);
      return;
    }
    stopTimer();
    if (retell || notice?.kind !== "changed") {
      notice = { kind: "changed", told: next.entryHash, again: retell };
    }
  }

  /** Drop the fields and show what is on disk now. */
  async function useDiskVersion() {
    choosing = true;
    try {
      const next = await readDisk();
      if (closed) {
        return;
      }
      if (next) {
        adopt(next);
      } else {
        notice = { kind: "deleted" };
      }
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      choosing = false;
    }
  }

  /** Write the fields over the version the notice named, and only over that one. */
  async function keepMine() {
    if (notice?.kind !== "changed") {
      return;
    }
    choosing = true;
    try {
      saver.rebase(notice.told);
      const result = await saver.save({ force: true });
      if (closed) {
        return;
      }
      if (result.ok) {
        notice = null;
        show();
        void refreshResolved();
        schedule();
      } else {
        await saveFailed(result.error, true);
      }
    } finally {
      choosing = false;
    }
  }

  /** Put a deleted page back from these fields and the text still in the editor. */
  async function recreate() {
    choosing = true;
    try {
      await hold(async () => {
        const text = fieldsText();
        const next = await compendiumRestore(
          JSON.parse(text) as CompendiumEntry,
          nwdSource?.() ?? sheet.nwd,
        );
        saver.reset(text, next.entryHash);
        notice = null;
        onSaved?.({ ...next, entry });
        onRestored?.(next);
      });
      schedule();
      void refreshResolved();
    } catch (e) {
      const err = formatInvokeError(e);
      if (err.code === "already-exists") {
        // Someone put the page back first: now it is a choice between versions.
        await lookAtDisk();
      } else {
        onError?.(err);
      }
    } finally {
      choosing = false;
    }
  }

  /** The page is gone and nothing here is worth keeping. */
  function leave() {
    if (closed) {
      return;
    }
    closed = true;
    stopTimer();
    onDeleted?.();
  }

  async function refreshImage(id = entry.id, rel = entry.image?.rel) {
    imageSrc = "";
    if (!rel) {
      return;
    }
    try {
      const abs = await compendiumImageAbs(id);
      if (abs) {
        imageSrc = convertFileSrc(abs);
      }
    } catch {
      imageSrc = "";
    }
  }

  async function pickImage() {
    const picked = await open({
      multiple: false,
      filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif"] }],
    });
    if (!picked || Array.isArray(picked)) {
      return;
    }
    for (let attempt = 0; attempt < 2; attempt += 1) {
      if (!(await saveNow()) || notice || closed) {
        return;
      }
      try {
        await hold(async () => {
          const next = await compendiumSetImage(entry.id, picked, saver.hash);
          // Fields typed while the image was copied stay, as unsaved edits.
          const typed = saver.dirty;
          const mine = entry;
          entry = cloneEntry(next.entry);
          saver.reset(fieldsText(), next.entryHash);
          if (typed) {
            entry = { ...mine, image: { ...(mine.image ?? {}), rel: next.entry.image?.rel } };
          }
        });
        show();
        schedule();
        await refreshImage();
        return;
      } catch (e) {
        const err = formatInvokeError(e);
        if (err.code !== "stale" || attempt > 0) {
          onError?.(err);
          return;
        }
        // Take the newer entry, then set the portrait on that one.
        await lookAtDisk();
      }
    }
  }

  function setImageDescription(raw: string) {
    entry = {
      ...entry,
      image: { ...(entry.image ?? {}), description: raw },
    };
    schedule();
  }

  async function refreshResolved(id = entry.id, book = previewBook) {
    if (!book) {
      resolved = {};
      return;
    }
    try {
      const r = await compendiumResolve(id, book);
      resolved = r.fields;
    } catch {
      resolved = {};
    }
  }

  function addField() {
    const key = newFieldKey.trim();
    if (!key) {
      return;
    }
    entry = {
      ...entry,
      fields: { ...(entry.fields ?? {}), [key]: newFieldVal },
    };
    newFieldKey = "";
    newFieldVal = "";
    schedule();
  }

  function setField(key: string, raw: string) {
    entry = {
      ...entry,
      fields: { ...(entry.fields ?? {}), [key]: raw },
    };
    schedule();
  }

  function removeField(key: string) {
    const fields = { ...(entry.fields ?? {}) };
    delete fields[key];
    entry = { ...entry, fields };
    schedule();
  }

  function addRelation() {
    const rel: CompendiumRelation = {
      id: `rel_${Date.now().toString(36)}`,
      kind: "related",
      targetType: "character",
      targetId: "",
    };
    entry = { ...entry, relations: [...(entry.relations ?? []), rel] };
    schedule();
  }

  function patchRelation(i: number, patch: Partial<CompendiumRelation>) {
    const relations = [...(entry.relations ?? [])];
    const current = relations[i];
    if (!current) {
      return;
    }
    relations[i] = { ...current, ...patch };
    entry = { ...entry, relations };
    schedule();
  }

  function removeRelation(i: number) {
    const relations = [...(entry.relations ?? [])];
    relations.splice(i, 1);
    entry = { ...entry, relations };
    schedule();
  }

  function addProgression() {
    const prg: Progression = {
      id: `prg_${Date.now().toString(36)}`,
      field: "title",
      value: "",
      appliesFrom: { bookId: books[0]?.id ?? "", bookOrder: books[0]?.order },
    };
    entry = { ...entry, progressions: [...(entry.progressions ?? []), prg] };
    schedule();
  }

  function patchProgression(i: number, patch: Partial<Progression>) {
    const progressions = [...(entry.progressions ?? [])];
    const current = progressions[i];
    if (!current) {
      return;
    }
    progressions[i] = { ...current, ...patch };
    entry = { ...entry, progressions };
    schedule();
  }

  /** Group, unit, and scene starts per book, for the applies-from picker. */
  let points = $state<Record<string, StoryPoint[]>>({});
  const asked = new Set<string>();

  async function loadPoints(bookId: string) {
    if (!bookId || asked.has(bookId)) {
      return;
    }
    asked.add(bookId);
    try {
      points = { ...points, [bookId]: await storyPoints(bookId) };
    } catch {
      points = { ...points, [bookId]: [] };
    }
  }

  syncOutside(() => {
    for (const prg of entry.progressions ?? []) {
      void loadPoints(prg.appliesFrom.bookId);
    }
  });

  function setAppliesFrom(i: number, bookId: string) {
    const book = books.find((b) => b.id === bookId);
    patchProgression(i, {
      appliesFrom: { bookId, bookOrder: book?.order },
    });
    void loadPoints(bookId);
  }

  /** Writes `{bookId, sceneHandle}` and never a `sceneOrder` (design Story-time). */
  function setAppliesPoint(i: number, sceneHandle: string) {
    const prg = (entry.progressions ?? [])[i];
    if (!prg) {
      return;
    }
    const { bookId, bookOrder } = prg.appliesFrom;
    patchProgression(i, {
      appliesFrom: sceneHandle ? { bookId, bookOrder, sceneHandle } : { bookId, bookOrder },
    });
  }

  function setAppliesUntil(i: number, bookId: string) {
    if (!bookId) {
      patchProgression(i, { appliesUntil: null });
      return;
    }
    const book = books.find((b) => b.id === bookId);
    patchProgression(i, {
      appliesUntil: { bookId, bookOrder: book?.order },
    });
  }

  function removeProgression(i: number) {
    const progressions = [...(entry.progressions ?? [])];
    progressions.splice(i, 1);
    entry = { ...entry, progressions };
    schedule();
  }

  async function removeEntry() {
    if (!window.confirm(`Delete Compendium sheet “${entry.name}”?`)) {
      return;
    }
    stopTimer();
    try {
      await hold(async () => {
        await saver.idle();
        await compendiumDelete(entry.id);
      });
      leave();
    } catch (e) {
      onError?.(formatInvokeError(e));
      schedule();
    }
  }

  onMount(() => {
    const listeners = listenerBag();
    const onDiskChange = (ev: { payload: FsChanged }) => {
      if (ev.payload.paths.some((p) => p === "compendium" || p.startsWith("compendium/"))) {
        void lookAtDisk();
      }
    };
    listeners.add(listen<FsChanged>("fs:changed", onDiskChange));
    listeners.add(listen<FsChanged>("doc:replaced", onDiskChange));
    if (unsaved) {
      schedule();
      void lookAtDisk();
    }
    return () => listeners.dispose();
  });

  // The window saves before it swaps the sheet. A save from here could land in
  // the next universe, so an unmounted pane never writes.
  onDestroy(() => {
    closed = true;
    stopTimer();
  });

  syncOutside(() => {
    const id = entry.id;
    const book = previewBook;
    void refreshResolved(id, book);
  });

  syncOutside(() => {
    void refreshImage(entry.id, entry.image?.rel);
  });
</script>

<div class="sheet">
  {#if notice?.kind === "changed"}
    <div class="notice" role="status">
      <span data-testid="sheet-conflict">This document changed on disk {notice.again ? "again " : ""}while you had unsaved edits.</span>
      <Button class="tool" data-testid="sheet-use-disk" disabled={choosing} onclick={() => void useDiskVersion()}>Use the disk version</Button>
      <Button class="tool" data-testid="sheet-keep-mine" disabled={choosing} onclick={() => void keepMine()}>Keep my edits</Button>
    </div>
  {:else if notice}
    <div class="notice" role="status">
      <span data-testid="sheet-deleted">This page was deleted while you had unsaved edits.</span>
      <Button class="tool" data-testid="sheet-recreate" disabled={choosing} onclick={() => void recreate()}>Recreate the page</Button>
      <Button class="tool" data-testid="sheet-discard" disabled={choosing} onclick={leave}>Discard my edits</Button>
    </div>
  {/if}
  <div class="row head">
    <label class="aa-field">
      Name
      <Input
        value={entry.name}
        oninput={(e) => {
          entry = { ...entry, name: e.currentTarget.value };
          show();
          schedule();
        }}
      />
    </label>
    <label class="check aa-choice">
      <AaCheck
        checked={entry.includeInAi !== false}
        onToggle={(next) => {
          entry = { ...entry, includeInAi: next };
          schedule();
        }}
      />
      Include in AI
    </label>
    <Button class="danger" onclick={() => void removeEntry()}>Delete</Button>
  </div>
  <p class="meta">{entry.type} · {entry.slug}</p>

  <label class="aa-field">
    Aliases (comma)
    <Input
      value={(entry.aliases ?? []).join(", ")}
      oninput={(e) => {
        entry = {
          ...entry,
          aliases: e.currentTarget.value
            .split(",")
            .map((s) => s.trim())
            .filter(Boolean),
        };
        schedule();
      }}
    />
  </label>
  <label class="aa-field">
    Tags (comma)
    <Input
      value={(entry.tags ?? []).join(", ")}
      oninput={(e) => {
        entry = {
          ...entry,
          tags: e.currentTarget.value
            .split(",")
            .map((s) => s.trim())
            .filter(Boolean),
        };
        schedule();
      }}
    />
  </label>

  <h3>Image</h3>
  <p class="hint">
    Optional portrait. The description is the brief for a later AI image job — nothing is generated
    in v1.
  </p>
  {#if imageSrc}
    <img class="portrait" src={imageSrc} alt="" />
  {/if}
  {#if entry.image?.rel}
    <p class="meta">{entry.image.rel}</p>
  {/if}
  <Button class="nav-add" onclick={() => void pickImage()}>
    {entry.image?.rel ? "Replace image…" : "Add image…"}
  </Button>
  <label class="aa-field">
    Image description
    <Textarea
      rows={3}
      placeholder="Face, clothing, age, lighting — enough to generate a still later."
      value={entry.image?.description ?? ""}
      oninput={(e) => setImageDescription(e.currentTarget.value)}
    ></Textarea>
  </label>

  {#if snowflake && entry.type === "character"}
    {const sf = $derived(snowflake)}
    {const block = $derived(snowflakeBlock(sf.bookId))}
    <section class="snowflake" data-testid="snowflake-fields">
      <h3>{sf.method} · {sf.title}</h3>
      <label class="cast">
        <AaCheck checked={sf.inCast} data-testid="snowflake-in-cast" disabled={!sf.editable} onToggle={sf.onCast} />
        In this work's character step
      </label>
      {#each planFields as f (f.key)}
        <label class="aa-field">
          {f.label}
          {#if f.choices.length > 0}
            <ChoiceSelect
              value={typeof block[f.key] === "string" ? (block[f.key] as string) : ""}
              ariaLabel={f.label}
              disabled={!sf.editable}
              options={[{ value: "", label: "—" }, ...f.choices.map((c) => ({ value: c, label: c }))]}
              data-testid={`${planKey}-${f.key}`}
              onchange={(next) => setSnowflake(sf.bookId, f.key, next)}
            />
          {:else if f.long}
            <Textarea
              rows={2}
              value={typeof block[f.key] === "string" ? (block[f.key] as string) : ""}
              placeholder={f.hint}
              data-testid={`${planKey}-${f.key}`}
              disabled={!sf.editable}
              oninput={(e) => setSnowflake(sf.bookId, f.key, e.currentTarget.value)}
            ></Textarea>
          {:else}
            <Input
              value={typeof block[f.key] === "string" ? (block[f.key] as string) : ""}
              placeholder={f.hint}
              data-testid={`${planKey}-${f.key}`}
              disabled={!sf.editable}
              oninput={(e) => setSnowflake(sf.bookId, f.key, e.currentTarget.value)}
            />
          {/if}
        </label>
      {/each}
      {#if planKey === "snowflake"}
      <label class="cast">
        <AaCheck
          checked={block.major !== false}
          disabled={!sf.editable}
          onToggle={(next) => setSnowflake(sf.bookId, "major", next)}
        />
        Major character (a full page in step 5)
      </label>
      {#if sf.editable && !sectionAdded && !hasSection(sf.title)}
        <Button class="tool" data-testid="snowflake-add-section" onclick={() => addSection(sf)}>
          Add this work's section to the sheet
        </Button>
        <p class="hint">Adds Storyline, Character synopsis, and Chart headings for the longer steps.</p>
      {/if}
      {/if}
      <p class="hint">Saved on this sheet, for this work only. Other works keep their own.</p>
    </section>
  {/if}

  <h3>Short fields</h3>
  <p class="aa-lede">A few facts, such as description, appearance, or role.</p>
  {#each Object.entries(entry.fields ?? {}).filter(([key]) => key !== "snowflake" && key !== planKey) as [key, val] (key)}
    <div class="row known">
      <label class="aa-field">
        {key}
        <Input
          value={showValue(val)}
          oninput={(e) => setField(key, e.currentTarget.value)}
        />
      </label>
      <Button class="nav-add" aria-label="Remove {key}" onclick={() => removeField(key)}>Remove</Button>
    </div>
  {/each}
  <div class="row">
    <Input placeholder="key" bind:value={newFieldKey} />
    <Input placeholder="value" bind:value={newFieldVal} />
    <Button class="nav-add" onclick={addField}>Add field</Button>
  </div>

  <h3>Relations</h3>
  <p class="aa-lede">How this sheet connects to another.</p>
  {#each entry.relations ?? [] as rel, i (rel.id)}
    <div class="fact">
      <label class="aa-field">
        Kind
        <Input
          placeholder="kind"
          value={rel.kind}
          oninput={(e) => patchRelation(i, { kind: e.currentTarget.value })}
        />
      </label>
      <label class="aa-field">
        Type
        <ChoiceSelect
          value={rel.targetType}
          options={types.map((t) => ({ value: t, label: t }))}
          onchange={(next) => patchRelation(i, { targetType: next })}
        />
      </label>
      <label class="aa-field">
        Target
        <ChoiceSelect
          value={rel.targetId}
          options={[
            { value: "", label: "target" },
            ...(entries.filter((e) => e.id !== entry.id)).map((t) => ({ value: t.id, label: t.name })),
          ]}
          onchange={(next) => patchRelation(i, { targetId: next })}
        />
      </label>
      <label class="aa-field">
        Note
        <Input
          placeholder="note"
          value={rel.note ?? ""}
          oninput={(e) => patchRelation(i, { note: e.currentTarget.value })}
        />
      </label>
      <Button class="nav-add" onclick={() => removeRelation(i)}>Remove</Button>
    </div>
  {/each}
  <Button class="nav-add" onclick={addRelation}>Add relation</Button>

  <h3>Progressions</h3>
  <p class="aa-lede">A fact that changes from a point in a book onward: the start of a book, a group, a unit, or a scene. Earlier points keep the earlier value.</p>
  {#each entry.progressions ?? [] as prg, i (prg.id)}
    <div class="fact">
      <label class="aa-field">
        Field
        <Input
          placeholder="field"
          value={prg.field}
          oninput={(e) => patchProgression(i, { field: e.currentTarget.value })}
        />
      </label>
      <label class="aa-field">
        Value
        <Input
          placeholder="value"
          value={showValue(prg.value)}
          oninput={(e) => patchProgression(i, { value: parseValue(e.currentTarget.value) })}
        />
      </label>
      <label class="aa-field">
        Applies from
        <ChoiceSelect
          value={prg.appliesFrom.bookId}
          options={books.map((b) => ({ value: b.id, label: b.title }))}
          onchange={(next) => setAppliesFrom(i, next)}
        />
      </label>
      <label class="aa-field">
        From
        <ChoiceSelect
          value={prg.appliesFrom.sceneHandle ?? ""}
          data-testid="applies-from-point"
          options={[
            { value: "", label: "Start of book" },
            ...(points[prg.appliesFrom.bookId] ?? []).map((point) => ({ value: point.sceneHandle, label: `${"  ".repeat(point.depth)}${point.label}` })),
          ]}
          onchange={(next) => setAppliesPoint(i, next)}
        />
      </label>
      <label class="aa-field">
        Until
        <ChoiceSelect
          value={prg.appliesUntil?.bookId ?? ""}
          options={[
            { value: "", label: "open" },
            ...books.map((b) => ({ value: b.id, label: b.title })),
          ]}
          onchange={(next) => setAppliesUntil(i, next)}
        />
      </label>
      <label class="aa-field">
        Note
        <Input
          placeholder="note"
          value={prg.note ?? ""}
          oninput={(e) => patchProgression(i, { note: e.currentTarget.value })}
        />
      </label>
      <Button class="nav-add" onclick={() => removeProgression(i)}>Remove</Button>
    </div>
  {/each}
  <Button class="nav-add" onclick={addProgression} disabled={books.length === 0}>
    Add progression
  </Button>

  <h3>Resolved at book</h3>
  <p class="aa-lede">The facts as they stand in the book you pick.</p>
  <ChoiceSelect
    value={previewBook}
    options={books.map((b) => ({ value: b.id, label: b.title }))}
    onchange={(next) => (previewBook = next)}
  />
  {#if Object.keys(resolved).length === 0}
    <p class="hint">No fields yet.</p>
  {:else}
    <ul class="resolved">
      {#each Object.entries(resolved).filter(([k]) => k !== "snowflake" && k !== planKey) as [k, v]}
        <li><span class="key">{k}</span> {showValue(v)}</li>
      {/each}
    </ul>
  {/if}

  {#if dirty}
    <p class="dirty">Unsaved</p>
  {/if}
</div>

<style>
  .sheet {
    /* The phone drawer is a flex row: fill it, never outgrow it. */
    flex: 1;
    min-width: 0;
    background: inherit;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    font-size: var(--aa-text-sm);
  }

  /* Stays in view however far down the fields the writer is. */
  .notice {
    position: sticky;
    top: -0.55rem;
    z-index: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--aa-space-2);
    padding: var(--aa-space-2) 0;
    border-bottom: 1px solid var(--aa-hairline);
    background: inherit;
    color: var(--aa-faint);
  }

  h3 {
    margin: var(--aa-space-3) 0 0;
    font-size: var(--aa-text-md);
    font-weight: 600;
    color: var(--aa-ink);
  }

  .fact {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding: var(--aa-space-2) 0 var(--aa-space-3);
  }

  .row {
    display: flex;
    gap: var(--aa-space-2);
    align-items: center;
  }

  .row :global(input) {
    flex: 1;
    min-width: 0;
    width: auto;
  }

  .row.known {
    align-items: end;
  }

  .row.known .aa-field {
    flex: 1;
    min-width: 0;
  }

  .row.known .aa-field :global(input) {
    width: 100%;
  }

  .head {
    align-items: end;
  }

  .head .aa-field {
    flex: 1;
    min-width: 0;
  }

  .check {
    flex: 0 0 auto;
  }

  .sheet > :global(.nav-add),
  .fact > :global(.nav-add) {
    align-self: flex-start;
  }

  * :global(textarea) {
    resize: vertical;
  }

  .portrait {
    max-width: 100%;
    max-height: 12rem;
    object-fit: contain;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
  }

  .key {
    color: var(--aa-faint);
    min-width: 4.5rem;
  }

  .meta,
  .hint,
  .dirty {
    margin: 0;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .dirty {
    color: var(--aa-faint);
  }

  .resolved {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  * :global(.danger) {
    color: var(--aa-danger);
  }
  .snowflake {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    padding-bottom: 0.75rem;
    border-bottom: 1px solid var(--aa-hairline);
  }

  .cast {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: var(--aa-text-sm);
  }
</style>
