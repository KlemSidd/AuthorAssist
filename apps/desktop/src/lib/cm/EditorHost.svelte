<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import { undo, redo } from "@codemirror/commands";
  import { forceLinting } from "@codemirror/lint";
  import { openSearchPanel } from "@codemirror/search";
  import { Compartment, EditorState, Prec, type Text, type Transaction } from "@codemirror/state";
  import { EditorView, keymap } from "@codemirror/view";
  import {
    manuscript,
    manuscriptAutocompletion,
    manuscriptLinter,
  } from "@authorassist/nw-language";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";
  import {
    attributionApply,
    attributionBlockedPaste,
    attributionObserve,
    bookClearLock,
    formatInvokeError,
    type FsChanged,
    type IndexTag,
    type InvokeError,
    type AttributionSpan,
  } from "../ipc";
  import {
    classifyUserEvent,
    copyStash,
    scalarLen,
    sliceSpans,
    pasteOver,
    hasSurrogate,
    offsetConverter,
    utf16ToScalar,
    type AttributionChange,
    fromStoryChat,
  } from "./attribution";
  import {
    setSources,
    sharesOf,
    sourcesField,
    sourcesOverlay,
    toRanges,
    type SourceShare,
  } from "./sources";
  import { formattedView } from "./formatted";
  import { countWords } from "./wordCount";
  import { applyFormat, FORMAT_KEYS, headingAtCursor, type FormatCommand } from "./format";
  import { isCompendiumRel, readDoc, writeDoc } from "./docIo";
  import { DocSaver } from "./docSaver";
  import { leavePlan } from "./keepMounted";
  import { noBrowserSpellcheck, spellLinter } from "./spell";
  import { pageMeasure, pageSetup } from "./pageSetup";
  import { writingTheme } from "./theme";
  import { afterDelay, type Delay } from "../shell/windowClose";

  let {
    rel,
    tags = [],
    tagIndex = [],
    frozenRels = [],
    disablePaste = false,
    visible = true,
    dirty = $bindable(false),
    wordCount = $bindable(0),
    onSaved,
    onStatus,
    onCursor,
    showSources = false,
    onSources,
    formatted = true,
  }: {
    rel: string | null;
    tags?: string[];
    tagIndex?: IndexTag[];
    frozenRels?: string[];
    disablePaste?: boolean;
    visible?: boolean;
    dirty?: boolean;
    wordCount?: number;
    onSaved?: () => void;
    onStatus?: (info: { dirty: boolean; wordCount: number }) => void;
    /** Heading level (0–4) of the cursor's line, for the toolbar. */
    onCursor?: (heading: number) => void;
    /** Tint book text that is not the writer's own (Show sources). */
    showSources?: boolean;
    /** Words by source in the open book scene, after edits settle. Empty for Compendium sheets. */
    onSources?: (shares: SourceShare[]) => void;
    /** Formatted view hides FileFormatSpec markup on every line; false is Source view. */
    formatted?: boolean;
  } = $props();

  let host = $state<HTMLDivElement | undefined>(undefined);
  let view: EditorView | null = null;
  let ready = $state(false);
  let saver: DocSaver | null = null;
  let loadedRel = $state<string | null>(null);
  let status = $state("");
  let conflict = $state(false);
  let error = $state<InvokeError | null>(null);
  let loading = false;
  let timer: Delay | undefined;
  let attrTimer: Delay | undefined;
  let unlistens: UnlistenFn[] = [];
  let disposed = false;
  let pendingBookId = $state<string | null>(null);
  let pasteHint = $state("");
  let pendingBatches: { changes: AttributionChange[]; body: string }[] = [];
  let localSpans: AttributionSpan[] = [];
  /** A late apply must not paint spans after a conflict or a newer load took the map. */
  let attrEpoch = 0;
  let attrFlight: Promise<void> = Promise.resolve();
  /** An in-flight autosave must not reopen the choice after the writer picks one. */
  let diskChoice = 0;
  let loadGen = 0;
  /**
   * The open scene as text, or null once an edit made it stale. Save, spell,
   * word count, and attribution read it through `readBody()`, which copies the
   * document once per edit burst; the keystroke path never does (#597).
   */
  let sceneCache: string | null = "";
  /** True once the document held, or was given, a UTF-16 surrogate. Only a load resets it. */
  let sceneSurrogates = false;

  function readBody(): string {
    if (sceneCache === null) {
      sceneCache = view ? view.state.doc.toString() : "";
    }
    return sceneCache;
  }

  /** Take text as the document body (a load or a whole-document replace). */
  function setBody(text: string) {
    sceneCache = text;
    sceneSurrogates = hasSurrogate(text);
  }

  const editableCompartment = new Compartment();
  const autoCompartment = new Compartment();
  const lintCompartment = new Compartment();
  const spellCompartment = new Compartment();
  const pasteCompartment = new Compartment();
  const sourcesCompartment = new Compartment();
  const lookCompartment = new Compartment();
  let sharesTimer: Delay | undefined;

  function spellExtra(tagList: string[], index: IndexTag[]): string[] {
    const names: string[] = [];
    for (const name of tagList) {
      if (name) {
        names.push(name);
      }
    }
    for (const tag of index) {
      if (tag.name) {
        names.push(tag.name);
      }
      if (tag.display) {
        names.push(tag.display);
      }
    }
    return names;
  }

  export function undoEdit() {
    if (view) {
      undo(view);
    }
  }

  export function redoEdit() {
    if (view) {
      redo(view);
    }
  }

  export function findInDoc() {
    if (view) {
      openSearchPanel(view);
    }
  }

  let pendingLine: number | null = null;

  export function revealLine(line: number) {
    pendingLine = line;
    applyPendingLine();
  }

  function applyPendingLine() {
    if (!view || pendingLine == null) {
      return;
    }
    const n = Math.max(1, Math.min(pendingLine, view.state.doc.lines));
    const info = view.state.doc.line(n);
    view.dispatch({
      selection: { anchor: info.from },
      scrollIntoView: true,
    });
    view.focus();
    pendingLine = null;
  }

  /** Null until a document has loaded. */
  export function peekText(): string | null {
    return view && saver ? readBody() : null;
  }

  /** Add text at the end of the open document as one undoable edit. */
  export function appendText(path: string, text: string): boolean {
    if (!view || loadedRel !== path || frozenRels.includes(path)) {
      return false;
    }
    const end = view.state.doc.length;
    const before = view.state.doc.sliceString(Math.max(0, end - 2), end);
    const lead = end === 0 || before.endsWith("\n\n") ? "" : before.endsWith("\n") ? "\n" : "\n\n";
    view.dispatch({
      changes: { from: end, insert: lead + text },
      userEvent: "input.plan",
      scrollIntoView: true,
    });
    return true;
  }

  /** User event on the one transaction an applied Selection rewrite makes. */
  const REWRITE_EVENT = "input.rewrite";

  /**
   * The selection for Selection rewrite (design § Selection rewrite): a
   * non-empty span in an open manuscript document that no job or merge has
   * frozen, with up to 2,000 characters of neighbouring text on each side.
   */
  export function rewriteSelectionInfo(): {
    path: string;
    from: number;
    to: number;
    text: string;
    before: string;
    after: string;
  } | null {
    if (!view || !loadedRel || isCompendiumRel(loadedRel) || frozenRels.includes(loadedRel)) {
      return null;
    }
    const sel = view.state.selection.main;
    if (sel.empty) {
      return null;
    }
    const doc = view.state.doc;
    const text = doc.sliceString(sel.from, sel.to);
    if (!text.trim()) {
      return null;
    }
    return {
      path: loadedRel,
      from: sel.from,
      to: sel.to,
      text,
      before: doc.sliceString(Math.max(0, sel.from - 2000), sel.from),
      after: doc.sliceString(sel.to, Math.min(doc.length, sel.to + 2000)),
    };
  }

  /**
   * Replace a previewed span in one transaction, so one Undo restores it.
   * Refused (false) when the document, the span, or the freeze changed
   * since the rewrite was asked for.
   */
  export function applyRewrite(path: string, from: number, to: number, expected: string, next: string): boolean {
    if (!view || loadedRel !== path || frozenRels.includes(path)) {
      return false;
    }
    const doc = view.state.doc;
    if (to > doc.length || doc.sliceString(from, to) !== expected) {
      return false;
    }
    view.dispatch({
      changes: { from, to, insert: next },
      selection: { anchor: from, head: from + next.length },
      userEvent: REWRITE_EVENT,
      scrollIntoView: true,
    });
    view.focus();
    return true;
  }

  export function splitSource(): { text: string; expectedHash: string; above: string; below: string } | null {
    if (!view || !loadedRel) {
      return null;
    }
    const text = readBody();
    const sel = view.state.selection.main;
    let from = sel.from;
    const line = view.state.doc.lineAt(from);
    if (line.text.trimStart().startsWith("#")) {
      from = line.from;
    }
    return {
      text,
      expectedHash: saver?.hash ?? "",
      above: text.slice(0, from),
      below: text.slice(from),
    };
  }

  /**
   * Take text Rust just wrote. Refused for another document or a write in
   * flight. Unsaved edits are refused too, unless `evenIfDirty`: Split just
   * wrote this text over a buffer that had not been saved.
   */
  export function replaceClean(
    path: string,
    text: string,
    hash: string,
    opts?: { evenIfDirty?: boolean },
  ): boolean {
    if (!view || loadedRel !== path) {
      return false;
    }
    if (saver?.busy) {
      return false;
    }
    if (!opts?.evenIfDirty && (dirty || saver?.dirty)) {
      return false;
    }
    loading = true;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: text },
    });
    setBody(text);
    if (saver) {
      saver.reset(text, hash);
    } else if (loadedRel) {
      saver = makeSaver(loadedRel, text, hash);
    }
    dirty = false;
    wordCount = countWords(text);
    onStatus?.({ dirty: false, wordCount });
    timer?.cancel();
    timer = undefined;
    loading = false;
    conflict = false;
    error = null;
    return true;
  }

  export function copyEdit() {
    view?.focus();
    document.execCommand("copy");
  }

  export function cutEdit() {
    view?.focus();
    document.execCommand("cut");
  }

  export function pasteEdit() {
    if (!view) {
      return;
    }
    view.focus();
    if (document.execCommand("paste")) {
      return;
    }
    const target = view;
    void navigator.clipboard
      .readText()
      .then((text) => {
        const sel = target.state.selection.main;
        target.dispatch({
          changes: { from: sel.from, to: sel.to, insert: text },
          selection: { anchor: sel.from + text.length },
          userEvent: "input.paste",
        });
        target.focus();
      })
      .catch(() => {
        /* clipboard read is refused without a gesture or permission */
      });
  }

  export function selectAllEdit() {
    if (!view) {
      return;
    }
    view.dispatch({
      selection: { anchor: 0, head: view.state.doc.length },
    });
    view.focus();
  }

  /** Bold, italic, heading level, comment, and the rest (see `format.ts`). */
  export function format(cmd: FormatCommand) {
    if (!view) {
      return;
    }
    view.dispatch(applyFormat(view.state, cmd));
    view.focus();
  }

  function handleFromRel(path: string | null): string | null {
    const m = path?.match(/\/content\/([0-9a-f]{13})\.nwd$/);
    return m?.[1] ?? null;
  }

  function stashSelection(view: EditorView, path: string) {
    const sel = view.state.selection.main;
    if (sel.empty) {
      return;
    }
    const text = view.state.sliceDoc(sel.from, sel.to);
    const full = readBody();
    const from = utf16ToScalar(full, sel.from);
    const to = utf16ToScalar(full, sel.to);
    copyStash.current = {
      path,
      text,
      slices: sliceSpans(localSpans, from, to),
    };
  }

  function pasteFilter(disabled: boolean) {
    return EditorState.transactionFilter.of((tr: Transaction) => {
      if (!disabled) {
        return tr;
      }
      if (!tr.isUserEvent("input.paste") && !tr.isUserEvent("input.drop")) {
        return tr;
      }
      let len = 0;
      tr.changes.iterChanges((_a, _b, _c, _d, inserted) => {
        len += scalarLen(inserted.toString());
      });
      const path = loadedRel;
      if (path) {
        void attributionBlockedPaste(path, len);
      }
      pasteHint = "Paste is off for this universe. Settings → Attribution.";
      return [];
    });
  }

  function queueDocChanges(
    isUserEvent: (name: string) => boolean,
    changeset: Transaction["changes"],
    docBefore: Text,
    docAfter: Text,
    surrogatesBefore: boolean,
  ) {
    if (loading || conflict || !loadedRel || isCompendiumRel(loadedRel)) {
      return;
    }
    const kind = classifyUserEvent(isUserEvent);
    const changes: AttributionChange[] = [];
    // One converter per change set; constant time unless the text has surrogates.
    const toScalar = offsetConverter(surrogatesBefore, docBefore.length, (to) => docBefore.sliceString(0, to));
    changeset.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
      const from = toScalar(fromA);
      const to = toScalar(toA);
      const insert = inserted.toString();
      const insertLen = scalarLen(insert);
      if (kind === "user" && isUserEvent(REWRITE_EVENT)) {
        changes.push({ from, to, insertLen, source: "tooling-llm", job: "rewrite" });
        return;
      }
      const chat = kind === "paste" ? fromStoryChat(insert) : null;
      if (chat) {
        changes.push({
          from,
          to,
          insertLen,
          source: "tooling-llm",
          job: "story-chat",
          sessionId: chat.sessionId,
        });
        return;
      }
      if (kind === "paste" && copyStash.current && copyStash.current.text === insert) {
        changes.push(...pasteOver(from, to, copyStash.current.slices));
        return;
      }
      const source = kind === "undo" || kind === "redo" ? "user" : kind;
      const op = kind === "undo" || kind === "redo" ? kind : undefined;
      changes.push({ from, to, insertLen, source, op });
    });
    if (changes.length === 0) {
      return;
    }
    pendingBatches.push({ changes, body: docAfter.toString() });
    attrTimer?.cancel();
    attrTimer = afterDelay(400, () => {
      attrTimer = undefined;
      if (conflict) {
        return;
      }
      void flushAttribution();
    });
  }

  function holdAttribution() {
    attrEpoch += 1;
    attrTimer?.cancel();
    attrTimer = undefined;
    pendingBatches = [];
  }

  /**
   * Hand Rust's span map to the overlay, but only while the editor still
   * holds the body that map describes. Otherwise the local mapping carries
   * on and the next flush brings a fresh map.
   */
  function adoptSpans(body: string) {
    if (!view || readBody() !== body) {
      return;
    }
    view.dispatch({ effects: setSources.of(toRanges(body, localSpans)) });
    scheduleShares(0);
  }

  function scheduleShares(delay = 300) {
    sharesTimer?.cancel();
    sharesTimer = afterDelay(delay, () => {
      sharesTimer = undefined;
      // The word count follows a short pause, not every keystroke.
      const next = countWords(readBody());
      if (next !== wordCount) {
        wordCount = next;
        onStatus?.({ dirty, wordCount });
      }
      if (!view || !onSources) {
        return;
      }
      onSources(
        loadedRel && !isCompendiumRel(loadedRel) ? sharesOf(readBody(), view.state.field(sourcesField, false) ?? []) : [],
      );
    });
  }

  async function flushAttribution() {
    attrTimer?.cancel();
    attrTimer = undefined;
    if (conflict || !view || !loadedRel || pendingBatches.length === 0) {
      return;
    }
    const epoch = attrEpoch;
    const rel = loadedRel;
    const batches = pendingBatches;
    pendingBatches = [];
    const run = (async () => {
      try {
        let map: { spans: AttributionSpan[] } | undefined;
        for (const batch of batches) {
          map = await attributionApply(rel, batch.body, batch.changes);
        }
        if (!map || epoch !== attrEpoch || conflict || loadedRel !== rel) {
          return;
        }
        localSpans = map.spans;
        adoptSpans(readBody());
      } catch {
        if (epoch !== attrEpoch || conflict || loadedRel !== rel) {
          return;
        }
        pendingBatches = batches.concat(pendingBatches);
      }
    })();
    attrFlight = attrFlight.then(() =>
      run.then(
        () => {},
        () => {},
      ),
    );
    await run;
  }

  function extensionsFor(tagList: string[], index: IndexTag[], path: string | null, blockPaste: boolean) {
    return [
      pageSetup,
      pageMeasure,
      editableCompartment.of(EditorView.editable.of(true)),
      manuscript(),
      noBrowserSpellcheck,
      autoCompartment.of(manuscriptAutocompletion(tagList)),
      lintCompartment.of(manuscriptLinter(index, handleFromRel(path))),
      spellCompartment.of(spellLinter(spellExtra(tagList, index), () => readBody())),
      pasteCompartment.of(pasteFilter(blockPaste)),
      sourcesField,
      lookCompartment.of(formatted ? formattedView() : []),
      sourcesCompartment.of(showSources && path && !isCompendiumRel(path) ? sourcesOverlay() : []),
      writingTheme,
      EditorView.lineWrapping,
      Prec.high(
        keymap.of(
          FORMAT_KEYS.map(({ key, cmd }) => ({
            key,
            run: (v: EditorView) => {
              v.dispatch(applyFormat(v.state, cmd));
              return true;
            },
          })),
        ),
      ),
      EditorView.domEventHandlers({
        copy(_e, v) {
          if (loadedRel) {
            stashSelection(v, loadedRel);
          }
          return false;
        },
        cut(_e, v) {
          if (loadedRel) {
            stashSelection(v, loadedRel);
          }
          return false;
        },
      }),
      EditorView.updateListener.of((update) => {
        if (update.docChanged || update.selectionSet) {
          onCursor?.(headingAtCursor(update.state));
        }
        if (update.docChanged) {
          scheduleShares();
        }
        if (update.docChanged && !loading) {
          const surrogatesBefore = sceneSurrogates;
          // No document copy and no surrogate scan here (#597): drop the cache,
          // and widen the flag from the inserted text only.
          sceneCache = null;
          if (!sceneSurrogates) {
            update.changes.iterChanges((_a, _b, _c, _d, inserted) => {
              if (!sceneSurrogates && hasSurrogate(inserted.toString())) {
                sceneSurrogates = true;
              }
            });
          }
          queueDocChanges(
            (n) => update.transactions.some((tr) => tr.isUserEvent(n)),
            update.changes,
            update.startState.doc,
            update.state.doc,
            surrogatesBefore,
          );
          dirty = true;
          onStatus?.({ dirty: true, wordCount });
          scheduleSave();
        }
      }),
    ];
  }

  function scheduleSave() {
    if (conflict || (loadedRel && frozenRels.includes(loadedRel))) {
      return;
    }
    timer?.cancel();
    timer = afterDelay(1500, () => {
      timer = undefined;
      void flush();
    });
  }

  export function dirtyBuffer(): { rel: string; text: string; expectedHash: string } | null {
    if (!view || !loadedRel || !saver?.dirty) {
      return null;
    }
    return {
      rel: loadedRel,
      text: readBody(),
      expectedHash: saver.hash,
    };
  }

  /** Resolves once no write of this editor is in flight. */
  export function whenIdle(): Promise<void> {
    return saver?.idle() ?? Promise.resolve();
  }

  /** Stop a pending autosave. False when a write is already in flight. */
  export function pauseAutosave(): boolean {
    if (saver?.busy) {
      return false;
    }
    timer?.cancel();
    timer = undefined;
    return true;
  }

  export async function saveNow(opts?: { evenIfFrozen?: boolean }): Promise<boolean> {
    timer?.cancel();
    timer = undefined;
    if (
      opts?.evenIfFrozen &&
      loadedRel &&
      frozenRels.includes(loadedRel)
    ) {
      return true;
    }
    return flush();
  }

  /** Flush non-frozen dirty before another scene becomes editable. Frozen stays here. */
  export async function prepareSwitch(): Promise<boolean> {
    timer?.cancel();
    timer = undefined;
    const frozen = !!(loadedRel && frozenRels.includes(loadedRel));
    const plan = leavePlan(dirty, frozen);
    if (plan === "flush") {
      return flush();
    }
    return true;
  }

  function makeSaver(rel: string, text: string, hash: string): DocSaver {
    return new DocSaver({
      text,
      hash,
      current: () => readBody(),
      write: async (body, expected, clearLock) => {
        await flushAttribution();
        return writeDoc(rel, body, expected, clearLock);
      },
    });
  }

  function reEnable() {
    if (view) {
      view.dispatch({
        effects: editableCompartment.reconfigure(EditorView.editable.of(true)),
      });
    }
  }

  async function flush(clearLock = false, force = false): Promise<boolean> {
    if (!view || !loadedRel || !saver) {
      return true;
    }
    if (!clearLock && !force && frozenRels.includes(loadedRel)) {
      return !saver.dirty;
    }
    const rel = loadedRel;
    const choice = diskChoice;
    const result = await saver.save({ clearLock, force });
    if (loadedRel !== rel || choice !== diskChoice) {
      return result.ok;
    }
    dirty = saver.dirty;
    if (result.ok) {
      if (result.wrote) {
        error = null;
        pendingBookId = null;
        status = "Saved";
        onSaved?.();
      }
      onStatus?.({ dirty, wordCount });
      if (dirty && !conflict) {
        scheduleSave();
      }
      return true;
    }
    const err = formatInvokeError(result.error);
    if (err.code === "stale") {
      conflict = true;
      error = null;
      timer?.cancel();
      timer = undefined;
      holdAttribution();
      return false;
    }
    error = err;
    if (err.code === "book-locked") {
      const path = rel.replace(/\\/g, "/");
      pendingBookId = path.startsWith("holdings/") ? "holdings" : (path.split("/")[1] ?? null);
    }
    return false;
  }

  async function load(next: string | null) {
    const gen = ++loadGen;
    timer?.cancel();
    timer = undefined;
    if (view) {
      view.dispatch({
        effects: editableCompartment.reconfigure(EditorView.editable.of(false)),
      });
    }
    if (saver && loadedRel && view && loadedRel !== next && saver.dirty) {
      const frozen = frozenRels.includes(loadedRel);
      if (leavePlan(true, frozen) === "flush") {
        const ok = await flush();
        if (gen !== loadGen) {
          return;
        }
        if (!ok) {
          reEnable();
          return;
        }
      }
    }
    await saver?.idle();
    if (gen !== loadGen) {
      return;
    }
    loadedRel = next;
    if (!next || !view) {
      if (!next) {
        saver = null;
      }
      setBody("");
      dirty = false;
      conflict = false;
      wordCount = 0;
      onStatus?.({ dirty: false, wordCount: 0 });
      reEnable();
      return;
    }
    try {
      const doc = await readDoc(next);
      if (gen !== loadGen || loadedRel !== next) {
        return;
      }
      setBody(doc.text);
      saver = makeSaver(next, doc.text, doc.hash);
      attrEpoch += 1;
      attrTimer?.cancel();
      attrTimer = undefined;
      pendingBatches = [];
      dirty = false;
      wordCount = countWords(doc.text);
      loading = true;
      const blockPaste = disablePaste && !isCompendiumRel(next);
      view.setState(
        EditorState.create({
          doc: doc.text,
          extensions: extensionsFor(tags, tagIndex, next, blockPaste),
        }),
      );
      loading = false;
      onCursor?.(headingAtCursor(view.state));
      applyPendingLine();
      error = null;
      status = "";
      conflict = false;
      onStatus?.({ dirty: false, wordCount });
      try {
        if (!isCompendiumRel(next)) {
          const map = await attributionObserve(next, doc.text);
          if (gen !== loadGen || loadedRel !== next) {
            return;
          }
          localSpans = map.spans;
        } else {
          localSpans = [];
        }
      } catch {
        if (gen !== loadGen || loadedRel !== next) {
          return;
        }
        localSpans = [];
      }
      adoptSpans(doc.text);
    } catch (e) {
      if (gen !== loadGen || loadedRel !== next) {
        return;
      }
      const err = formatInvokeError(e);
      // A Compendium page deleted while open: the text stays, and the sheet
      // beside it says so and offers to recreate the page.
      if (!(saver && isCompendiumRel(next) && err.code === "not-found")) {
        error = err;
      }
      reEnable();
    } finally {
      if (gen === loadGen) {
        loading = false;
      }
    }
  }

  function onDiskChange(paths: string[]) {
    const rel = loadedRel;
    if (!rel || !paths.includes(rel)) {
      return;
    }
    if (saver && (saver.dirty || saver.busy)) {
      conflict = true;
      timer?.cancel();
      timer = undefined;
      holdAttribution();
      return;
    }
    void load(rel);
  }

  function dropListeners() {
    disposed = true;
    for (const fn of unlistens) {
      fn();
    }
    unlistens = [];
  }

  /** Drop the buffer and show what is on disk now. */
  function useDiskVersion() {
    diskChoice += 1;
    timer?.cancel();
    timer = undefined;
    holdAttribution();
    conflict = false;
    error = null;
    if (loadedRel) {
      void load(loadedRel);
    }
  }

  /** Write the buffer over the disk version, then mark that text as the writer's. */
  async function keepMine() {
    const rel = loadedRel;
    if (!rel || !saver) {
      return;
    }
    diskChoice += 1;
    const choice = diskChoice;
    timer?.cancel();
    timer = undefined;
    holdAttribution();
    await attrFlight;
    if (loadedRel !== rel || choice !== diskChoice) {
      return;
    }
    try {
      const disk = await readDoc(rel);
      if (loadedRel !== rel || choice !== diskChoice) {
        return;
      }
      saver.rebase(disk.hash);
      const ok = await flush(false, true);
      if (!ok || loadedRel !== rel || choice !== diskChoice) {
        return;
      }
      conflict = false;
      error = null;
      if (saver.dirty) {
        scheduleSave();
      }
      if (!isCompendiumRel(rel)) {
        const body = readBody();
        const map = await attributionObserve(rel, body, true);
        if (loadedRel !== rel || choice !== diskChoice || readBody() !== body) {
          return;
        }
        localSpans = map.spans;
        adoptSpans(body);
      }
    } catch (e) {
      if (loadedRel === rel && choice === diskChoice) {
        error = formatInvokeError(e);
      }
    }
  }

  async function clearLockAndSave() {
    if (!pendingBookId) {
      return;
    }
    try {
      await bookClearLock(pendingBookId);
      await flush(true);
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  onMount(() => {
    if (!host) {
      return;
    }
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: "",
        extensions: extensionsFor(tags, tagIndex, rel, disablePaste),
      }),
    });
    ready = true;
    if (visible) {
      view.requestMeasure();
    }
    const onHide = () => {
      if (document.hidden) {
        void flush();
      } else if (view && visible) {
        forceLinting(view);
      }
    };
    // Hidden editors re-lint when they become visible, not on every focus.
    const onFocus = () => {
      if (view && visible) {
        forceLinting(view);
      }
    };
    const onBlur = () => {
      void flush();
    };
    document.addEventListener("visibilitychange", onHide);
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    const remember = (fn: UnlistenFn) => {
      if (disposed) {
        fn();
        return;
      }
      unlistens.push(fn);
    };
    void listen<FsChanged>("fs:changed", (ev) => {
      onDiskChange(ev.payload.paths);
    }).then(remember);
    void listen<FsChanged>("doc:replaced", (ev) => {
      onDiskChange(ev.payload.paths);
    }).then(remember);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
      dropListeners();
      timer?.cancel();
      attrTimer?.cancel();
      attrTimer = undefined;
      if (pendingBatches.length > 0) {
        void flushAttribution();
      }
      view?.destroy();
      view = null;
      ready = false;
    };
  });

  syncOutside(() => {
    if (!ready) {
      return;
    }
    const next = rel;
    if (next !== loadedRel) {
      void load(next);
    }
  });

  onDestroy(() => {
    dropListeners();
    sharesTimer?.cancel();
  });

  syncOutside(() => {
    const list = tags;
    const index = tagIndex;
    const path = loadedRel;
    if (!ready || !view) {
      return;
    }
    view.dispatch({
      effects: [
        autoCompartment.reconfigure(manuscriptAutocompletion(list)),
        lintCompartment.reconfigure(manuscriptLinter(index, handleFromRel(path))),
        spellCompartment.reconfigure(spellLinter(spellExtra(list, index), () => readBody())),
      ],
    });
  });

  syncOutside(() => {
    const block = disablePaste;
    if (!ready || !view) {
      return;
    }
    view.dispatch({
      effects: pasteCompartment.reconfigure(pasteFilter(block)),
    });
  });

  syncOutside(() => {
    const look = formatted;
    if (!ready || !view) {
      return;
    }
    view.dispatch({ effects: lookCompartment.reconfigure(look ? formattedView() : []) });
  });

  syncOutside(() => {
    const on = showSources;
    if (!ready || !view) {
      return;
    }
    const rel = loadedRel;
    view.dispatch({
      effects: sourcesCompartment.reconfigure(on && rel && !isCompendiumRel(rel) ? sourcesOverlay() : []),
    });
  });

  syncOutside(() => {
    if (visible && view) {
      view.requestMeasure();
      forceLinting(view);
    }
  });

  syncOutside(() => {
    if (visible) {
      scheduleShares(0);
    }
  });

  syncOutside(() => {
    if (visible) {
      onStatus?.({ dirty, wordCount });
    }
  });
</script>

<div class={["host-wrap", { idle: !visible }]} inert={!visible}>
  <div class="status">
    {#if conflict}
      <span class="dirty" data-testid="editor-conflict">This document changed on disk while you had unsaved edits.</span>
      <Button class="tool" data-testid="editor-use-disk" onclick={useDiskVersion}>Use the disk version</Button>
      <Button class="tool" data-testid="editor-keep-mine" onclick={() => void keepMine()}>Keep my edits</Button>
    {:else if loadedRel && frozenRels.includes(loadedRel)}
      <span class="dirty">Frozen while a job runs.</span>
    {:else if dirty}
      <span class="dirty">Unsaved</span>
    {:else if pasteHint}
      <span class="dirty">{pasteHint}</span>
    {:else if status}
      <span>{status}</span>
    {/if}
  </div>
  <div class="cm-host" bind:this={host}></div>
  {#if error}
    <p class="error" role="alert">{error.message}</p>
    {#if error.code === "book-locked" && pendingBookId}
      <Button onclick={clearLockAndSave}>Clear lock and save</Button>
    {/if}
  {/if}
</div>

<style>
  .host-wrap {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    gap: 0.4rem;
  }

  .host-wrap.idle {
    position: absolute;
    visibility: hidden;
    pointer-events: none;
    inset: 0;
    z-index: 0;
  }

  .cm-host {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    text-align: left;
    border: none;
    border-radius: 0;
  }

  .cm-host :global(.cm-editor) {
    height: 100%;
  }

  .status {
    min-height: 1.2em;
    display: flex;
    gap: var(--aa-space-2);
    align-items: center;
    flex-wrap: wrap;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .dirty {
    color: var(--aa-faint);
  }

  .error {
    color: var(--aa-danger);
    margin: 0;
    font-size: var(--aa-text-sm);
  }
</style>
