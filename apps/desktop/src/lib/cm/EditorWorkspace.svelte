<script lang="ts">
  import { syncOutside } from "../shell/syncOutside.svelte";
  import EditorHost from "./EditorHost.svelte";
  import { forgetOpen, rememberOpen } from "./keepMounted";
  import type { DirtyFile, IndexTag } from "../ipc";
  import type { FormatCommand } from "./format";
  import type { SourceShare } from "./sources";

  let {
    activeRel,
    tags = [],
    tagIndex = [],
    frozenRels = [],
    disablePaste = false,
    workspaceVisible = true,
    dirty = $bindable(false),
    wordCount = $bindable(0),
    cursorHeading = $bindable(0),
    showSources = false,
    formatted = true,
    sourceShares = $bindable([]),
    onSaved,
  }: {
    activeRel: string | null;
    tags?: string[];
    tagIndex?: IndexTag[];
    frozenRels?: string[];
    disablePaste?: boolean;
    workspaceVisible?: boolean;
    dirty?: boolean;
    wordCount?: number;
    /** Heading level (0–4) of the active editor's cursor line. */
    cursorHeading?: number;
    /** Tint book text that is not the writer's own. */
    showSources?: boolean;
    /** Formatted view (markup always hidden) or Source view. */
    formatted?: boolean;
    /** Words by source in the active book scene. */
    sourceShares?: SourceShare[];
    onSaved?: () => void;
  } = $props();

  type Host = {
    saveNow?: (opts?: { evenIfFrozen?: boolean }) => Promise<boolean>;
    prepareSwitch?: () => Promise<boolean>;
    dirtyBuffer?: () => DirtyFile | null;
    undoEdit?: () => void;
    redoEdit?: () => void;
    findInDoc?: () => void;
    revealLine?: (line: number) => void;
    format?: (cmd: FormatCommand) => void;
    copyEdit?: () => void;
    cutEdit?: () => void;
    pasteEdit?: () => void;
    selectAllEdit?: () => void;
    peekText?: () => string | null;
    appendText?: (path: string, text: string) => boolean;
    splitSource?: () => { text: string; expectedHash: string; above: string; below: string } | null;
    pauseAutosave?: () => boolean;
    whenIdle?: () => Promise<void>;
    replaceClean?: (
      path: string,
      text: string,
      hash: string,
      opts?: { evenIfDirty?: boolean },
    ) => boolean;
    rewriteSelectionInfo?: () => {
      path: string;
      from: number;
      to: number;
      text: string;
      before: string;
      after: string;
    } | null;
    applyRewrite?: (path: string, from: number, to: number, expected: string, next: string) => boolean;
  };

  let kept = $state<string[]>([]);
  let hosts = $state<Record<string, Host>>({});
  const openRels = $derived(rememberOpen(kept, activeRel));

  syncOutside(() => {
    const next = rememberOpen(kept, activeRel);
    if (next !== kept) {
      kept = next;
    }
  });

  syncOutside(() => {
    if (!activeRel) {
      dirty = false;
      wordCount = 0;
      sourceShares = [];
    }
  });

  function activeHost(): Host | undefined {
    return activeRel ? hosts[activeRel] : undefined;
  }

  export async function saveNow(opts?: { evenIfFrozen?: boolean }): Promise<boolean> {
    let ok = true;
    for (const path of openRels) {
      const host = hosts[path];
      if (host?.saveNow && !(await host.saveNow(opts))) {
        ok = false;
      }
    }
    return ok;
  }

  export async function prepareSwitch(): Promise<boolean> {
    return (await activeHost()?.prepareSwitch?.()) ?? true;
  }

  export function dirtyBuffer(): DirtyFile | null {
    return activeHost()?.dirtyBuffer?.() ?? null;
  }

  export function dirtyBuffers(): DirtyFile[] {
    const out: DirtyFile[] = [];
    for (const path of openRels) {
      const buf = hosts[path]?.dirtyBuffer?.();
      if (buf) {
        out.push(buf);
      }
    }
    return out;
  }

  export function dropSession(rel: string | null) {
    kept = forgetOpen(kept, rel);
  }

  /**
   * Another universe is open now. Stop every pending autosave and unmount
   * every editor, so no buffer from the old universe can save into it.
   */
  export async function dropAll(): Promise<void> {
    const saving: Promise<void>[] = [];
    for (const path of openRels) {
      hosts[path]?.pauseAutosave?.();
      saving.push(hosts[path]?.whenIdle?.() ?? Promise.resolve());
    }
    kept = [];
    // A write already in flight finishes (Rust refuses it while the switch
    // fence is up) before the caller lets window writes through again.
    await Promise.allSettled(saving);
  }

  /**
   * Forget the kept editors that are clean and not saving. An editor with
   * unsaved text or a write in flight stays mounted, so nothing typed after
   * the last save is lost.
   */
  export function dropClean() {
    kept = kept.filter((path) => {
      const host = hosts[path];
      if (!host) return false;
      if (host.dirtyBuffer?.()) return true;
      return !(host.pauseAutosave?.() ?? true);
    });
  }

  export function undoEdit() {
    activeHost()?.undoEdit?.();
  }

  export function redoEdit() {
    activeHost()?.redoEdit?.();
  }

  export function findInDoc() {
    activeHost()?.findInDoc?.();
  }

  export function revealLine(line: number) {
    activeHost()?.revealLine?.(line);
  }

  export function format(cmd: FormatCommand) {
    activeHost()?.format?.(cmd);
  }

  export function copyEdit() {
    activeHost()?.copyEdit?.();
  }

  export function cutEdit() {
    activeHost()?.cutEdit?.();
  }

  export function pasteEdit() {
    activeHost()?.pasteEdit?.();
  }

  export function selectAllEdit() {
    activeHost()?.selectAllEdit?.();
  }

  export function peekText(): string | null {
    return activeHost()?.peekText?.() ?? null;
  }

  export function appendText(path: string, text: string): boolean {
    return activeHost()?.appendText?.(path, text) ?? false;
  }

  export function splitSource() {
    return activeHost()?.splitSource?.() ?? null;
  }

  /** Stop a pending autosave for `path`. False when a write is in flight or none holds it. */
  export function pauseAutosave(path: string): boolean {
    return hosts[path]?.pauseAutosave?.() ?? false;
  }

  /** Give the editor that holds `path` the text Rust wrote. False when it has unsaved edits or none holds it. */
  export function replaceClean(
    path: string,
    text: string,
    hash: string,
    opts?: { evenIfDirty?: boolean },
  ): boolean {
    return hosts[path]?.replaceClean?.(path, text, hash, opts) ?? false;
  }

  /** The text of the editor that holds `path`, even if another is active. */
  export function peekTextAt(path: string): string | null {
    return hosts[path]?.peekText?.() ?? null;
  }

  /** The active editor's selection for Selection rewrite, or null. */
  export function rewriteSelectionInfo() {
    return activeHost()?.rewriteSelectionInfo?.() ?? null;
  }

  /** Apply a rewrite in the editor that holds `path`, even if another is active. */
  export function applyRewrite(path: string, from: number, to: number, expected: string, next: string): boolean {
    return hosts[path]?.applyRewrite?.(path, from, to, expected, next) ?? false;
  }
</script>

<div class="pool">
  {#each openRels as path (path)}
    <EditorHost
      rel={path}
      visible={path === activeRel && workspaceVisible}
      {tags}
      {tagIndex}
      {frozenRels}
      {disablePaste}
      {showSources}
      {formatted}
      bind:this={hosts[path]}
      onSaved={onSaved}
      onStatus={(info) => {
        if (path === activeRel) {
          dirty = info.dirty;
          wordCount = info.wordCount;
        }
      }}
      onSources={(shares) => {
        if (path === activeRel) {
          sourceShares = shares;
        }
      }}
      onCursor={(level) => {
        if (path === activeRel) {
          cursorHeading = level;
        }
      }}
    />
  {/each}
</div>

<style>
  .pool {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
</style>
