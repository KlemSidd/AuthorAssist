<script lang="ts">
  import { Toolbar, ToolbarButton } from "@ui-sdk/svelte/toolbar";
  import { formatShortcut } from "@ui-sdk/core";
  import { isApple } from "@ui-sdk/core/renderer";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import { levelTitle } from "../forms/forms";
  import type { WorkLevelKind } from "../ipc";
  import { BOLD, COMMENT, heading, ITALIC, SYNOPSIS, type FormatCommand } from "./format";
  import { shortcutById, shortcutLabelKeys } from "../shell/shortcuts";

  type LevelSource = { [K in WorkLevelKind]: { label: string; use: boolean } } | null | undefined;

  let {
    disabled = false,
    cursorHeading = 0,
    levels = null,
    onFormat,
    onUndo,
    onRedo,
    onFind,
    children,
  }: {
    disabled?: boolean;
    /** Heading level (0–4) of the cursor's line. */
    cursorHeading?: number;
    /** The work's level names ("Chapter", "Episode", ...). */
    levels?: LevelSource;
    onFormat: (cmd: FormatCommand) => void;
    onUndo: () => void;
    onRedo: () => void;
    onFind: () => void;
    /** Extra controls at the end of the bar (for example "Show sources"). */
    children?: import("svelte").Snippet;
  } = $props();

  const apple = isApple();

  function chord(id: string): string {
    return formatShortcut(shortcutLabelKeys(shortcutById(id), apple), apple);
  }

  function tip(label: string, id: string): string {
    return `${label} (${chord(id)})`;
  }

  /** H1–H4 are the title page, chapter, scene, and section in FileFormatSpec 1.5. */
  const headingOptions = $derived([
    { value: "0", label: "Body text" },
    { value: "1", label: levelTitle(levels, "title") },
    { value: "2", label: levelTitle(levels, "unit") },
    { value: "3", label: levelTitle(levels, "scene") },
    { value: "4", label: levelTitle(levels, "section") },
  ]);
</script>

<Toolbar class="format-bar" aria-label="Formatting" data-testid="format-toolbar">
  <ToolbarButton class="tool" {disabled} title={tip("Undo", "undo")} aria-label="Undo" onclick={onUndo}>
    <span aria-hidden="true">↶</span>
  </ToolbarButton>
  <ToolbarButton class="tool" {disabled} title={tip("Redo", "redo")} aria-label="Redo" onclick={onRedo}>
    <span aria-hidden="true">↷</span>
  </ToolbarButton>
  <span class="sep" aria-hidden="true"></span>
  <div class="heading-pick" title="Heading level of this line">
    <ChoiceSelect
      value={String(cursorHeading)}
      options={headingOptions}
      {disabled}
      ariaLabel="Heading level"
      onchange={(next) => onFormat(heading(Number(next)))}
    />
  </div>
  <span class="sep" aria-hidden="true"></span>
  <ToolbarButton
    class="tool mark bold"
    {disabled}
    title={tip("Bold", "bold")}
    aria-label="Bold"
    onclick={() => onFormat(BOLD)}>B</ToolbarButton
  >
  <ToolbarButton
    class="tool mark italic"
    {disabled}
    title={tip("Italic", "italic")}
    aria-label="Italic"
    onclick={() => onFormat(ITALIC)}>I</ToolbarButton
  >
  <span class="sep" aria-hidden="true"></span>
  <ToolbarButton
    class="tool"
    {disabled}
    title={tip("Comment: not part of the book", "comment")}
    onclick={() => onFormat(COMMENT)}>Comment</ToolbarButton
  >
  <ToolbarButton
    class="tool"
    {disabled}
    title="Synopsis line for the outline and board"
    onclick={() => onFormat(SYNOPSIS)}>Synopsis</ToolbarButton
  >
  <span class="sep" aria-hidden="true"></span>
  <ToolbarButton class="tool" {disabled} title={tip("Find", "find")} onclick={onFind}>Find</ToolbarButton>
  {#if children}
    <span class="grow"></span>
    {@render children()}
  {/if}
</Toolbar>

<style>
  :global(.format-bar) {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.15rem;
    padding: 0.2rem var(--aa-space-2);
    border-bottom: 1px solid var(--aa-hairline);
    background: var(--aa-panel);
    font-size: var(--aa-text-sm);
  }

  :global(.format-bar) :global(button.tool) {
    min-width: 1.9rem;
    padding: 0.15rem 0.45rem;
  }

  :global(.format-bar) :global(.mark) {
    font-family: Georgia, "Times New Roman", serif;
    font-size: 1rem;
    line-height: 1.2;
  }

  :global(.format-bar) :global(.bold) {
    font-weight: 700;
  }

  :global(.format-bar) :global(.italic) {
    font-style: italic;
  }

  .sep {
    width: 1px;
    align-self: stretch;
    margin: 0.2rem 0.3rem;
    background: var(--aa-hairline);
  }

  .heading-pick {
    min-width: 8rem;
  }

  .grow {
    flex: 1 1 auto;
  }
</style>
