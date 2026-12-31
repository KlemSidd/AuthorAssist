<script lang="ts">
  /**
   * The Assistant panel (design § Assistant panel). One instance holds the
   * story chat and the job activity for the whole writing window, so a
   * session, its draft, and its context survive moving between the docked
   * panel (Editor, Compendium) and the full-width Chat view.
   */
  import { onDestroy, type Snippet } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Tabs, TabsList, TabsTab } from "@ui-sdk/svelte/tabs";
  import EdgeChevron from "../shell/EdgeChevron.svelte";
  import StoryChatPane from "../story/StoryChatPane.svelte";
  import ModelSetupGuide from "./ModelSetupGuide.svelte";
  import { readiness } from "./modelAccess";
  import { modelAccess, watchModelAccess } from "./modelAccess.svelte";
  import type {
    CompendiumMeta,
    DirtyFile,
    ItemDto,
    StoryAttachment,
    StoryPlan,
    StorySessionKind,
    WorkLevels,
  } from "../ipc.gen";
  import { assistantLayout, updateLayout } from "./state.svelte";
  import { clampWidth, MIN_WIDTH, maxWidth, type AssistantTab } from "./layout";

  let {
    placement,
    hidden = false,
    chatEnabled = true,
    jobBusy = false,
    inboxCount = 0,
    books = [],
    trees = [],
    compEntries = [],
    levels = null,
    openBookId = null,
    seed = null,
    planStep = null,
    planMethod = null,
    follow = null,
    dirtyFiles,
    onOpenSettings,
    onPatch,
    onReviewPatch,
    onBack,
    activity,
    inbox,
  }: {
    placement: "dock" | "full";
    hidden?: boolean;
    chatEnabled?: boolean;
    /** An Extract, Check, or Recap run is going. */
    jobBusy?: boolean;
    /** Pending patches in the Inbox, for the collapsed rail. */
    inboxCount?: number;
    books?: { id: string; title: string }[];
    trees?: { bookId: string; items: ItemDto[] }[];
    compEntries?: CompendiumMeta[];
    levels?: WorkLevels | null;
    openBookId?: string | null;
    seed?: {
      attachment: StoryAttachment | null;
      title: string;
      nonce: number;
      kind?: StorySessionKind;
      plan?: StoryPlan | null;
      message?: string;
      autoSend?: boolean;
      intent?: "summarize" | "summarize-rows" | null;
    } | null;
    /** The plan step open in the Plan view (a Snowflake session follows it). */
    planStep?: StoryPlan | null;
    /** The open work's planning method, for the chat chip. */
    planMethod?: string | null;
    follow?: { attachment: StoryAttachment; title: string } | null;
    dirtyFiles?: () => Promise<DirtyFile[]>;
    onOpenSettings?: (pane: string) => void;
    onPatch?: () => void;
    /** Open a queued plan note in the Inbox. */
    onReviewPatch?: (id: string) => void;
    /** Leave the full-width Chat view for the Editor. The dock has no use for it. */
    onBack?: () => void;
    /** The job activity (JobsPanel). Always mounted so job state survives. */
    activity: Snippet;
    /** The patch inbox. A tab here, so it never opens as a column beside the chat. */
    inbox: Snippet;
  } = $props();

  let chatBusy = $state(false);
  let viewport = $state(typeof window === "undefined" ? 1280 : window.innerWidth);

  const open = $derived(placement === "full" || assistantLayout.open);
  const tab = $derived<AssistantTab>(
    chatEnabled || assistantLayout.tab !== "chat" ? assistantLayout.tab : "activity",
  );
  const width = $derived(clampWidth(assistantLayout.width, viewport));
  const busy = $derived(chatBusy || jobBusy);
  // Jobs use the default provider, so the Activity tab asks about that one.
  const access = $derived(readiness(modelAccess.providers));
  const stopWatching = watchModelAccess();
  onDestroy(stopWatching);

  /** Open the docked panel on a tab (menus, seeds, a job start). */
  export function show(next: AssistantTab = "chat") {
    updateLayout({ open: true, tab: next });
  }

  function toggleOpen() {
    updateLayout({ open: !assistantLayout.open });
  }

  // Drag the left edge to resize; the width is remembered per device.
  let dragging = false;
  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  function onPointerMove(e: PointerEvent) {
    if (!dragging) return;
    updateLayout({ width: clampWidth(window.innerWidth - e.clientX, window.innerWidth) });
  }
  function onPointerUp(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
  }
  function onResizeKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 64 : 16;
    if (e.key === "ArrowLeft") {
      updateLayout({ width: clampWidth(width + step, viewport) });
    } else if (e.key === "ArrowRight") {
      updateLayout({ width: clampWidth(width - step, viewport) });
    } else {
      return;
    }
    e.preventDefault();
  }
</script>

<svelte:window bind:innerWidth={viewport} />

<aside
  class={[`assistant ${placement}`, { shut: !open }]}
  id="assistant-panel"
  data-testid="assistant-panel"
  data-open={open ? "true" : "false"}
  aria-label="Assistant"
  hidden={hidden}
  style={placement === "dock" && open ? `width: ${width}px` : undefined}
>
  {#if placement === "dock" && open}
    <!-- A focusable separator is the ARIA window-splitter pattern: arrow keys resize. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="resize"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize the assistant"
      aria-valuemin={MIN_WIDTH}
      aria-valuemax={maxWidth(viewport)}
      aria-valuenow={width}
      tabindex="0"
      data-testid="assistant-resize"
      onpointerdown={onPointerDown}
      onpointermove={onPointerMove}
      onpointerup={onPointerUp}
      onpointercancel={onPointerUp}
      onkeydown={onResizeKey}
    ></div>
  {/if}
  <header class="head">
    {#if placement === "full" && onBack}
      <Button class="tool" data-testid="story-back" onclick={onBack}>Back to editor</Button>
    {/if}
    {#if placement === "dock"}
      <EdgeChevron
        edge="right"
        expanded={open}
        label={open ? "Hide assistant" : "Show assistant"}
        controls="assistant-panel"
        onToggle={toggleOpen}
      />
    {/if}
    {#if open}
      <Tabs
        value={tab}
        onValueChange={(next) => {
          if (next === "chat" || next === "activity" || next === "inbox") updateLayout({ tab: next });
        }}
      >
        <TabsList aria-label="Assistant" class="assistant-tabs">
          {#if chatEnabled}
            <TabsTab value="chat" data-testid="assistant-tab-chat">Chat</TabsTab>
          {/if}
          <TabsTab value="activity" data-testid="assistant-tab-activity">
            Activity{#if jobBusy}<span class="dot" aria-label="running"></span>{/if}
          </TabsTab>
          <TabsTab value="inbox" data-testid="assistant-tab-inbox">
            Inbox{#if inboxCount > 0}<span class="count" aria-label={`${inboxCount} waiting`}>{inboxCount}</span>{/if}
          </TabsTab>
        </TabsList>
      </Tabs>
    {/if}
  </header>

  {#if !open}
    <div class="rail" data-testid="assistant-rail">
      <Button class="rail-label" aria-label="Show assistant" onclick={() => show(chatEnabled ? "chat" : "activity")}>
        Assistant
      </Button>
      {#if busy}
        <span class="dot" title={jobBusy ? "A job is running" : "The editor is answering"} data-testid="assistant-rail-busy"></span>
      {/if}
      {#if inboxCount > 0}
        <Button
          class="count"
          title="Pending changes in the Inbox"
          aria-label={`${inboxCount} waiting in the Inbox`}
          data-testid="assistant-rail-inbox"
          onclick={() => show("inbox")}>{inboxCount}</Button
        >
      {/if}
    </div>
  {/if}

  <div class="panes" hidden={!open}>
    <div class="pane" hidden={tab !== "chat"}>
      {#if chatEnabled}
        <StoryChatPane
          {placement}
          {books}
          {trees}
          {compEntries}
          {levels}
          {openBookId}
          {seed}
          {planStep}
          {planMethod}
          follow={placement === "dock" ? follow : null}
          {dirtyFiles}
          {onOpenSettings}
          {onPatch}
          {onReviewPatch}
          onShowActivity={() => show("activity")}
          onBusy={(b) => (chatBusy = b)}
        />
      {/if}
    </div>
    <div class="pane inbox" hidden={tab !== "inbox"} id="inbox-dock" data-testid="inbox-dock">
      {@render inbox()}
    </div>
    <div class="pane activity" hidden={tab !== "activity"} data-testid="assistant-activity">
      {#if access.state === "none"}
        <ModelSetupGuide compact subscriptionRoute={access.subscriptionRoute} {onOpenSettings} />
      {/if}
      {@render activity()}
    </div>
  </div>
</aside>

<style>
  .assistant {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    background: var(--aa-panel, var(--aa-surface));
  }

  .assistant[hidden] {
    display: none !important;
  }

  .assistant.dock {
    flex: 0 0 auto;
    border-left: 1px solid var(--aa-hairline);
  }

  .assistant.dock.shut {
    width: 2.25rem;
  }

  .assistant.full {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .resize {
    position: absolute;
    left: -3px;
    top: 0;
    bottom: 0;
    width: 6px;
    cursor: col-resize;
    z-index: 3;
  }

  .resize:hover,
  .resize:focus-visible {
    background: var(--aa-focus);
    outline: none;
    opacity: 0.6;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
    padding: var(--aa-space-1) var(--aa-space-2);
    border-bottom: 1px solid var(--aa-hairline);
    min-height: 2.25rem;
  }

  .shut .head {
    justify-content: center;
    padding: var(--aa-space-1) 0;
    border-bottom: none;
  }

  .head :global(.assistant-tabs) {
    display: flex;
    gap: 0.25rem;
  }

  .head :global(.assistant-tabs [role="tab"]) {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.2rem 0.6rem;
    border-radius: var(--aa-radius-md);
    font-size: var(--aa-text-sm);
  }

  .head :global(.assistant-tabs [role="tab"][aria-selected="true"]) {
    background: var(--aa-sunken);
    color: var(--aa-ink);
  }

  .rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--aa-space-2);
    padding-top: var(--aa-space-2);
  }

  .rail :global(.rail-label) {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
    padding: 0.5rem 0.2rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
    background: transparent;
  }

  .dot {
    display: inline-block;
    width: 0.5rem;
    height: 0.5rem;
    border-radius: 999px;
    background: var(--aa-accent, var(--aa-ink));
  }

  .count,
  .rail :global(.count) {
    min-width: 1.25rem;
    border: none;
    color: inherit;
    cursor: default;
    padding: 0 0.3rem;
    border-radius: 999px;
    background: var(--aa-selected);
    font-size: var(--aa-text-xs);
    text-align: center;
  }

  .panes {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .panes[hidden],
  .pane[hidden] {
    display: none !important;
  }

  .pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .pane > :global(*) {
    flex: 1;
    min-height: 0;
  }

  .rail :global(.count) {
    cursor: pointer;
  }

  .pane.activity,
  .pane.inbox {
    overflow: auto;
    padding: var(--aa-space-3);
  }

  .pane.activity > :global(*),
  .pane.inbox > :global(*) {
    flex: 0 0 auto;
  }

  @media (max-width: 720px) {
    .assistant.dock:not(.shut) {
      position: absolute;
      inset: 0;
      width: 100% !important;
      z-index: 8;
      border: none;
      background: var(--aa-canvas);
    }

    .assistant.dock.shut {
      display: none;
    }
  }
</style>
