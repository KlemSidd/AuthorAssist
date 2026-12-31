<script lang="ts">
  import type { Snippet } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import {
    createMenuController,
    Menu,
    MenuContent,
    MenuItem,
    MenuSeparator,
    type MenuContentState,
  } from "@ui-sdk/svelte/menu";
  import { Tree, TreeGroup, TreeItem, TreeItemLabel } from "@ui-sdk/svelte/tree";
  import type {
    AttributionSource,
    HoldingsItem,
    HoldingsTree,
    ItemDto,
    OrphanNwd,
    UniverseDto,
    WorkLevelKind,
    WorkMeta,
  } from "../ipc";
  import { levelOffered, levelWord } from "../forms/forms";
  import { rememberHoldingsOpener } from "./holdingsOpener";
  import { canDrag, dropEdge, dropPlan, type DropWhere } from "./treeDrag";
  import { formatWords, type WordTotals } from "./wordTotals";
  import SourceBar from "../cm/SourceBar.svelte";

  type OutlinePayload = { bookId: string; item: ItemDto | null };

  const HOLDINGS_ID = "holdings";

  const DRAG_MIME = "application/x-authorassist-tree";

  let {
    header,
    current,
    trees,
    totals = null,
    sources = null,
    work = null,
    levelsInUse = [],
    onWorkSettings,
    onRelease,
    openBookId = null,
    selected,
    orphans = [],
    busy = false,
    onSelect,
    onSwitchBook,
    onNewBook,
    onNewDocument,
    onNewAct,
    onRename,
    onMove,
    onDrop,
    onTrash,
    onEmptyTrash,
    onRemoveBook,
    onImport,
    onRestoreOrphan,
    onDeleteOrphan,
    holdings,
    onSetAside,
    onMoveToBook,
    onNewCollection,
    onNewSnippet,
    onBookFromCollection,
    onHoldingsTrash,
    jobsEnabled = false,
    workshopEnabled = false,
    jobBusy = false,
    onExtract,
    onCheck,
    onWorkshop,
    onNewRecap,
    onDraftRecap,
  }: {
    /** Shown at the top of the column (the Outline / Plan switch). */
    header?: Snippet;
    current: UniverseDto;
    trees: { bookId: string; items: ItemDto[] }[];
    /** Word totals for the open book (scene, chapter, act, book). */
    totals?: WordTotals | null;
    /** Words by source per item while Show sources is on. */
    sources?: Map<string, { source: AttributionSource; words: number }[]> | null;
    /** The open book's `work.json`. `null` (no file) keeps today's menus. */
    work?: WorkMeta | null;
    levelsInUse?: WorkLevelKind[];
    onWorkSettings?: (bookId: string) => void;
    /** Release panel for a work that numbers its units (a serial). */
    onRelease?: (bookId: string) => void;
    openBookId?: string | null;
    selected: { bookId: string; handle: string } | null;
    orphans?: OrphanNwd[];
    busy?: boolean;
    onSelect: (bookId: string, item: ItemDto) => void;
    onSwitchBook: (bookId: string) => void;
    onNewBook: () => void;
    onNewDocument: (bookId: string, heading: "H1" | "H2" | "H3", parent?: string) => void;
    onNewAct: (bookId: string) => void;
    onRename: () => void;
    onMove: (dir: -1 | 1) => void;
    onDrop: (bookId: string, handle: string, newParent: string, newOrder: number) => void;
    onTrash: () => void;
    onEmptyTrash: (bookId: string) => void;
    onRemoveBook: (bookId: string) => void;
    onImport: (event?: Event, fallback?: HTMLElement | null) => void;
    onRestoreOrphan: (o: OrphanNwd) => void;
    onDeleteOrphan: (o: OrphanNwd) => void;
    holdings: HoldingsTree;
    onSetAside: (bookId: string, item: ItemDto) => void;
    onMoveToBook: (bookId: string, item: ItemDto) => void;
    onNewCollection: () => void;
    onNewSnippet: (parent: HoldingsItem) => void;
    onBookFromCollection: (parent: HoldingsItem) => void;
    onHoldingsTrash: (handle: string) => void;
    jobsEnabled?: boolean;
    workshopEnabled?: boolean;
    jobBusy?: boolean;
    onExtract?: (rel: string) => void;
    onCheck?: (rel: string, scope?: "scene" | "recap" | "installment") => void;
    /** New recap document under an episode (serials). */
    onNewRecap?: (bookId: string, episode: string) => void;
    /** Start the Recap job on a recap document. */
    onDraftRecap?: (bookId: string, rel: string, episode: string) => void;
    onWorkshop?: () => void;
  } = $props();

  const outlineMenu = createMenuController<OutlinePayload>();
  let outlineReturn = $state<HTMLElement | null>(null);
  let dragging = $state<{ bookId: string; handle: string } | null>(null);
  let hover = $state<{ handle: string; where: DropWhere } | null>(null);

  function childrenOf(bookId: string, parent: string | null): ItemDto[] {
    const items = trees.find((t) => t.bookId === bookId)?.items ?? [];
    return items
      .filter((i) => (i.parent ?? null) === parent)
      .sort((a, b) => a.order - b.order);
  }

  function trashHandle(bookId: string): string | null {
    return (
      trees
        .find((t) => t.bookId === bookId)
        ?.items.find((i) => i.class === "TRASH" && i.itemType === "ROOT")?.handle ?? null
    );
  }

  function outlineFinalFocus(): HTMLElement {
    if (outlineReturn?.isConnected) {
      return outlineReturn;
    }
    return document.body;
  }

  function openMenu(e: MouseEvent, bookId: string, item: ItemDto | null) {
    e.preventDefault();
    e.stopPropagation();
    rememberHoldingsOpener(e.currentTarget);
    if (item) {
      onSelect(bookId, item);
    }
    outlineReturn = e.currentTarget instanceof HTMLElement ? e.currentTarget : null;
    void outlineMenu.open({
      payload: { bookId, item },
      anchor: { x: e.clientX, y: e.clientY },
    });
  }

  function indent(depth: number): string {
    return `calc(var(--aa-space-3) + ${depth} * var(--aa-space-4))`;
  }

  function branchHandles(items: { handle: string; parent?: string | null }[]): string[] {
    const parents = new Set(
      items.map((item) => item.parent).filter((parent): parent is string => Boolean(parent)),
    );
    return items.filter((item) => parents.has(item.handle)).map((item) => item.handle);
  }

  function keepBranchesOpen(_next: string[], details: { cancel: () => void }) {
    details.cancel();
  }

  function itemClass(bookId: string, item: ItemDto, open: boolean): string {
    const classes = ["nav-row"];
    if (open) {
      classes.push("selected");
    }
    if (dragging?.bookId === bookId && dragging.handle === item.handle) {
      classes.push("dragging");
    }
    if (hover?.handle === item.handle) {
      classes.push(hover.where === "before" ? "drop-before" : hover.where === "after" ? "drop-after" : "drop-inside");
    }
    return classes.join(" ");
  }

  const levels = $derived(work?.levels ?? null);

  function offered(kind: WorkLevelKind): boolean {
    return levelOffered(levels, levelsInUse, kind);
  }

  function childAction(bookId: string, item: ItemDto): "chapter" | "scene" | null {
    if (bookId === HOLDINGS_ID || inTrash(bookId, item)) {
      return null;
    }
    if (item.itemType === "ROOT" && item.class === "NOVEL") {
      // A work without the unit level adds scenes at the root.
      return offered("unit") ? "chapter" : "scene";
    }
    if (item.itemType === "FILE" && item.heading === "H2") {
      return "scene";
    }
    return null;
  }

  function addChild(bookId: string, item: ItemDto, action: "chapter" | "scene") {
    if (busy) {
      return;
    }
    if (action === "chapter") {
      onNewDocument(bookId, "H2");
      return;
    }
    if (item.itemType === "ROOT") {
      onNewDocument(bookId, "H3");
      return;
    }
    onNewDocument(bookId, "H3", item.handle);
  }

  function bookItems(bookId: string): ItemDto[] {
    return trees.find((t) => t.bookId === bookId)?.items ?? [];
  }

  function parseDrag(e: DragEvent): { bookId: string; handle: string } | null {
    const raw = e.dataTransfer?.getData(DRAG_MIME);
    if (!raw) {
      return dragging;
    }
    try {
      const v = JSON.parse(raw) as { bookId?: string; handle?: string };
      if (v.bookId && v.handle) {
        return { bookId: v.bookId, handle: v.handle };
      }
    } catch {
      /* ignore */
    }
    return dragging;
  }

  function planFor(bookId: string, over: ItemDto, e: DragEvent): ReturnType<typeof dropPlan> {
    const src = parseDrag(e);
    if (!src || src.bookId !== bookId || bookId === HOLDINGS_ID || busy) {
      return null;
    }
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const y = rect.height > 0 ? (e.clientY - rect.top) / rect.height : 0.5;
    return dropPlan(bookItems(bookId), src.handle, over.handle, dropEdge(y));
  }

  function onDragStart(e: DragEvent, bookId: string, item: ItemDto) {
    if (bookId === HOLDINGS_ID || !canDrag(item) || busy) {
      e.preventDefault();
      return;
    }
    dragging = { bookId, handle: item.handle };
    e.dataTransfer?.setData(DRAG_MIME, JSON.stringify(dragging));
    e.dataTransfer?.setData("text/plain", item.name);
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
    }
  }

  function onDragOverRow(e: DragEvent, bookId: string, item: ItemDto) {
    const plan = planFor(bookId, item, e);
    if (!plan) {
      hover = null;
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = "move";
    }
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const y = rect.height > 0 ? (e.clientY - rect.top) / rect.height : 0.5;
    hover = { handle: item.handle, where: dropEdge(y) };
  }

  function onDropRow(e: DragEvent, bookId: string, item: ItemDto) {
    e.preventDefault();
    e.stopPropagation();
    const src = parseDrag(e);
    const plan = planFor(bookId, item, e);
    hover = null;
    dragging = null;
    if (!src || !plan) {
      return;
    }
    onDrop(bookId, src.handle, plan.parent, plan.order);
  }

  function onDragEnd() {
    dragging = null;
    hover = null;
  }

  function itemsFor(bookId: string): ItemDto[] {
    if (bookId === HOLDINGS_ID) {
      return holdings.items;
    }
    return bookItems(bookId);
  }

  function inTrash(bookId: string, item: ItemDto): boolean {
    const items = itemsFor(bookId);
    let current: ItemDto | undefined = item;
    const seen = new Set<string>();
    while (current && !seen.has(current.handle)) {
      if (current.class === "TRASH") {
        return true;
      }
      seen.add(current.handle);
      const parent: string | null = current.parent ?? null;
      if (!parent) {
        return false;
      }
      current = items.find((row) => row.handle === parent);
    }
    return false;
  }

  function holdingChildren(parent: string | null): HoldingsItem[] {
    return holdings.items
      .filter((item) => (item.parent ?? null) === parent)
      .sort((a, b) => a.order - b.order);
  }

  function holdingsRoot(): string | null {
    return (
      holdings.items.find((item) => item.itemType === "ROOT" && item.class === "NOVEL")?.handle ??
      null
    );
  }

  function isCollection(item: ItemDto): boolean {
    const root = holdingsRoot();
    return item.itemType === "FOLDER" && item.class === "NOVEL" && (item.parent ?? null) === root;
  }

  function holdingsTrash(): string | null {
    return (
      holdings.items.find((item) => item.class === "TRASH" && item.itemType === "ROOT")?.handle ??
      null
    );
  }

  const openBook = $derived(current.universe.books.find((book) => book.id === openBookId) ?? null);
  const otherBooks = $derived(current.universe.books.filter((book) => book.id !== openBook?.id));
  const bookBranches = $derived(openBook ? branchHandles(bookItems(openBook.id)) : []);
  const holdingBranches = $derived(branchHandles(holdings.items));

  function hasTitle(bookId: string): boolean {
    const items = trees.find((t) => t.bookId === bookId)?.items ?? [];
    const root = items.find((i) => i.itemType === "ROOT" && i.class === "NOVEL")?.handle;
    return items.some(
      (i) => i.itemType === "FILE" && i.heading === "H1" && (i.parent ?? null) === (root ?? null),
    );
  }
</script>

<aside class="nav" id="outline-column" data-testid="books-outline">
  {@render header?.()}
  {#if orphans.length > 0}
    <section class="orphan">
      <p class="nav-label">Not in the outline</p>
      {#each orphans as o (o.rel)}
        <div class="orphan-row">
          <span>{o.name ?? o.handle}</span>
          <Button class="nav-add" onclick={() => onRestoreOrphan(o)}>Restore</Button>
          <Button class="nav-add" onclick={() => onDeleteOrphan(o)}>Delete</Button>
        </div>
      {/each}
    </section>
  {/if}

  {#if otherBooks.length > 0}
    <div class="others" data-testid="other-books">
      {#each otherBooks as book (book.id)}
        <Button class="book-switch" disabled={busy} onclick={() => onSwitchBook(book.id)}>
          {book.title}
        </Button>
      {/each}
    </div>
  {/if}

  {#if current.universe.books.length === 0}
    <div class="start">
      <p>This universe starts with a book.</p>
      <Button class="primary" disabled={busy} onclick={onNewBook}>New work…</Button>
    </div>
  {:else if openBook}
    <div
      class="book"
      data-testid={"book-" + openBook.id}
      oncontextmenu={(e) => openMenu(e, openBook.id, null)}
      role="presentation"
    >
      <p class="nav-label book-label">
        <span>{openBook.title}</span>
        {#if totals}
          <span class="wc total" data-testid="outline-book-words" title="Words in the manuscript">
            {formatWords(totals.book)} words
          </span>
        {/if}
      </p>
      {#key openBook.id}
        <Tree
          aria-label={openBook.title}
          mode="none"
          expandOnPress={false}
          current={selected?.bookId === openBook.id ? selected.handle : null}
          expanded={bookBranches}
          onExpandedChange={keepBranchesOpen}
          onAction={(handle) => {
            const item = bookItems(openBook.id).find((row) => row.handle === handle);
            if (item) {
              onSelect(openBook.id, item);
            }
          }}
        >
          {#each childrenOf(openBook.id, null) as item (item.handle)}
            {@render node(openBook.id, item, 0)}
          {/each}
        </Tree>
      {/key}
    </div>
  {/if}

  <section
    class="book"
    data-testid="holdings"
    oncontextmenu={(e) => openMenu(e, HOLDINGS_ID, null)}
    role="presentation"
  >
    <p class="nav-label">Holdings</p>
    {#if holdings.present}
      <Tree
        aria-label="Holdings"
        mode="none"
        expandOnPress={false}
        current={selected?.bookId === HOLDINGS_ID ? selected.handle : null}
        expanded={holdingBranches}
        onExpandedChange={keepBranchesOpen}
        onAction={(handle) => {
          const item = holdings.items.find((row) => row.handle === handle);
          if (item) {
            onSelect(HOLDINGS_ID, item);
          }
        }}
      >
        {#each holdingChildren(null) as item (item.handle)}
          {@render holding(item)}
        {/each}
      </Tree>
    {:else}
      <p class="empty">Right-click to add a stack.</p>
    {/if}
  </section>
</aside>

<Menu controller={outlineMenu} presentation="popover">
  <MenuContent class="aa-menu" finalFocus={outlineFinalFocus}>
    {#snippet children(state: MenuContentState<OutlinePayload>)}
      {#if state.payload}
        {const payload = $derived(state.payload)}
        {#if payload.bookId === HOLDINGS_ID}
          {const item = $derived(payload.item)}
          {const holding = $derived(item ? (holdings.items.find((row) => row.handle === item.handle) ?? null) : null)}
          {const trash = $derived(holdingsTrash())}
          <MenuItem disabled={busy} onSelect={() => onNewCollection()}>New stack</MenuItem>
          {#if holding && isCollection(holding)}
            <MenuItem disabled={busy} onSelect={() => onNewSnippet(holding)}>New snippet</MenuItem>
            <MenuItem disabled={busy} onSelect={() => onBookFromCollection(holding)}>New book from stack</MenuItem>
          {/if}
          {#if item && item.itemType === "FILE" && !inTrash(HOLDINGS_ID, item)}
            <MenuItem disabled={busy} onSelect={() => onMoveToBook(HOLDINGS_ID, item)}>Move to book</MenuItem>
            <MenuItem disabled={busy} onSelect={() => onHoldingsTrash(item.handle)}>Move to trash</MenuItem>
          {/if}
          {#if trash && holdingChildren(trash).length > 0}
            <MenuItem disabled={busy} onSelect={() => onEmptyTrash(HOLDINGS_ID)}>Empty trash</MenuItem>
          {/if}
          {@render jobItems(HOLDINGS_ID, item)}
        {:else}
          {const bookId = $derived(payload.bookId)}
          {const item = $derived(payload.item)}
          {const trash = $derived(trashHandle(bookId))}
          <MenuItem disabled={busy} onSelect={() => onNewBook()}>New work…</MenuItem>
          <MenuItem
            disabled={busy || hasTitle(bookId)}
            title="One per work"
            onSelect={() => onNewDocument(bookId, "H1")}>New {levelWord(levels, "title")}</MenuItem>
          {#if offered("group")}
            <MenuItem disabled={busy} onSelect={() => onNewAct(bookId)}>New {levelWord(levels, "group")}</MenuItem>
          {/if}
          {#if offered("unit")}
            <MenuItem disabled={busy} onSelect={() => onNewDocument(bookId, "H2")}>New {levelWord(levels, "unit")}</MenuItem>
          {/if}
          {#if offered("scene")}
            <MenuItem disabled={busy} onSelect={() => onNewDocument(bookId, "H3")}>New {levelWord(levels, "scene")}</MenuItem>
          {/if}
          <MenuItem disabled={busy} onSelect={(event) => onImport(event, outlineReturn)}>Import…</MenuItem>
          {#if !item}
            <MenuSeparator />
            {#if onWorkSettings}
              <MenuItem disabled={busy} onSelect={() => onWorkSettings?.(bookId)}>Work settings…</MenuItem>
            {/if}
            {#if onRelease && work?.form === "serial"}
              <MenuItem disabled={busy} onSelect={() => onRelease?.(bookId)}>Release…</MenuItem>
            {/if}
            <MenuItem disabled={busy} onSelect={() => onRemoveBook(bookId)}>Remove book</MenuItem>
          {/if}
          {#if item}
            <MenuSeparator />
            <MenuItem disabled={busy} onSelect={() => onRename()}>Rename</MenuItem>
            <MenuItem disabled={busy} onSelect={() => onMove(-1)}>Move up</MenuItem>
            <MenuItem disabled={busy} onSelect={() => onMove(1)}>Move down</MenuItem>
            <MenuItem disabled={busy} onSelect={() => onTrash()}>Move to trash</MenuItem>
            {#if work?.form === "serial" && item.heading === "H2" && onNewRecap && !childrenOf(bookId, item.handle).some((kid) => work?.nodes[kid.handle]?.role === "recap")}
              <MenuItem disabled={busy} onSelect={() => onNewRecap?.(bookId, item.handle)}>New recap</MenuItem>
            {/if}
            {#if work?.form === "serial" && work.nodes[item.handle]?.role === "recap" && item.rel && item.parent && onDraftRecap}
              {const rel = $derived(item.rel)}
              {const episode = $derived(item.parent)}
              <MenuItem disabled={busy || jobBusy} onSelect={() => onDraftRecap?.(bookId, rel, episode)}>Draft recap…</MenuItem>
            {/if}
            {#if item.itemType === "FILE" && !inTrash(bookId, item)}
              <MenuItem disabled={busy} onSelect={() => onSetAside(bookId, item)}>Set aside</MenuItem>
              <MenuItem disabled={busy} onSelect={() => onMoveToBook(bookId, item)}>Move to book</MenuItem>
            {/if}
          {/if}
          {#if trash && childrenOf(bookId, trash).length > 0}
            <MenuItem disabled={busy} onSelect={() => onEmptyTrash(bookId)}>Empty trash</MenuItem>
          {/if}
          {@render jobItems(bookId, item)}
        {/if}
      {/if}
    {/snippet}
  </MenuContent>
</Menu>

{#snippet jobItems(bookId: string, item: ItemDto | null)}
  {#if jobsEnabled && item?.itemType === "FILE" && item.rel && !inTrash(bookId, item)}
    {const rel = $derived(item.rel)}
    <MenuSeparator />
    <MenuItem disabled={busy || jobBusy} onSelect={() => onExtract?.(rel)}>Extract</MenuItem>
    <MenuItem disabled={busy || jobBusy} onSelect={() => onCheck?.(rel)}>Check</MenuItem>
    {#if work?.nodes[item.handle]?.role === "recap"}
      <MenuItem disabled={busy || jobBusy} onSelect={() => onCheck?.(rel, "recap")}>Check recap</MenuItem>
    {:else if item.heading === "H2" && work}
      <MenuItem disabled={busy || jobBusy} onSelect={() => onCheck?.(rel, "installment")}>
        Check whole {levelWord(levels, "unit")}
      </MenuItem>
    {/if}
    {#if workshopEnabled}
      <MenuItem disabled={busy} onSelect={() => onWorkshop?.()}>Workshop</MenuItem>
    {/if}
  {/if}
{/snippet}

{#snippet holding(item: HoldingsItem)}
  {const kids = $derived(holdingChildren(item.handle))}
  {const open = $derived(selected?.bookId === HOLDINGS_ID && selected.handle === item.handle)}
  <TreeItem
    class={open ? "nav-row holding selected" : "nav-row holding"}
    value={item.handle}
    label={item.name}
    draggable="false"
    oncontextmenu={(e) => openMenu(e, HOLDINGS_ID, item)}
  >
    <TreeItemLabel class="row-label">
      <span class="label">
        <span class="name">{item.name}</span>
        {#if item.description}
          <span class="blurb">{item.description}</span>
        {/if}
      </span>
    </TreeItemLabel>
    {#if kids.length > 0}
      <TreeGroup>
        {#each kids as child (child.handle)}
          {@render holding(child)}
        {/each}
      </TreeGroup>
    {/if}
  </TreeItem>
{/snippet}

{#snippet node(bookId: string, item: ItemDto, depth: number)}
  {const kids = $derived(childrenOf(bookId, item.handle))}
  {const open = $derived(selected?.bookId === bookId && selected.handle === item.handle)}
  {const add = $derived(childAction(bookId, item))}
  <TreeItem
    class={itemClass(bookId, item, open)}
    value={item.handle}
    label={item.name}
    draggable={canDrag(item) && !busy}
    oncontextmenu={(e) => openMenu(e, bookId, item)}
    ondragstart={(e) => onDragStart(e, bookId, item)}
    ondragover={(e) => onDragOverRow(e, bookId, item)}
    ondragleave={() => {
      if (hover?.handle === item.handle) {
        hover = null;
      }
    }}
    ondrop={(e) => onDropRow(e, bookId, item)}
    ondragend={onDragEnd}
  >
    <TreeItemLabel class="row-label">
      <span class="name">{item.name}</span>
      {const sum = $derived(totals?.byHandle.get(item.handle))}
      {const shares = $derived(sources?.get(item.handle))}
      {#if shares && shares.length > 0 && item.class !== "TRASH"}
        <span class="row-sources"><SourceBar {shares} width="2.2rem" label={false} /></span>
      {/if}
      {#if kids.length > 0 && item.class !== "TRASH" && sum != null && (sum > 0 || item.itemType === "FILE")}
        <span class="wc total" aria-hidden="true" title={`${formatWords(sum)} words, including everything under it`}>{formatWords(sum)}</span>
      {:else if item.itemType === "FILE" && (sum ?? item.wordCount) != null}
        <span class="wc" aria-hidden="true">{formatWords(sum ?? item.wordCount ?? 0)}</span>
      {/if}
    </TreeItemLabel>
    {#if kids.length > 0}
      <TreeGroup>
        {#each kids as child (child.handle)}
          {@render node(bookId, child, depth + 1)}
        {/each}
      </TreeGroup>
    {/if}
  </TreeItem>
  {#if add}
    <Button
      class="nav-add"
      style="padding-left: {indent(depth + 1)}"
      disabled={busy}
      onclick={() => addChild(bookId, item, add)}
    >
      {add === "chapter" ? `New ${levelWord(levels, "unit")}` : `New ${levelWord(levels, "scene")}`}
    </Button>
  {/if}
{/snippet}

<style>
  .nav {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
    background: var(--aa-panel);
    border-right: 1px solid var(--aa-hairline);
  }

  .book {
    padding: 0 0 var(--aa-space-3);
  }

  .others {
    display: flex;
    flex-direction: column;
    padding: var(--aa-space-2) 0 0;
  }

  * :global(button.book-switch) {
    width: 100%;
    text-align: left;
    padding: var(--aa-space-1) var(--aa-space-3);
    border: none;
    border-radius: 0;
    background: transparent;
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
    font-weight: 400;
  }

  * :global(button.book-switch:hover:not(:disabled)) {
    background: var(--aa-hover);
    color: var(--aa-ink);
  }

  :global([role="treeitem"].nav-row.dragging) {
    opacity: 0.45;
  }

  :global([role="treeitem"].nav-row.drop-before > .row-label) {
    box-shadow: inset 0 2px 0 var(--aa-ink);
  }

  :global([role="treeitem"].nav-row.drop-after > .row-label) {
    box-shadow: inset 0 -2px 0 var(--aa-ink);
  }

  :global([role="treeitem"].nav-row.drop-inside > .row-label) {
    outline: 1px solid var(--aa-ink);
    outline-offset: -1px;
  }

  :global([role="treeitem"].holding > .row-label) {
    align-items: flex-start;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .label {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .blurb {
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wc {
    flex: 0 0 auto;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
    font-variant-numeric: tabular-nums;
  }

  .wc.total {
    color: var(--aa-muted);
    font-weight: 600;
  }

  .row-sources {
    flex: 0 0 auto;
    display: inline-flex;
    align-items: center;
  }

  .book-label {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: var(--aa-space-2);
  }

  .start {
    margin: var(--aa-space-4) var(--aa-space-3);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-3);
    color: var(--aa-muted);
  }

  .start p,
  .empty {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .empty {
    margin: var(--aa-space-2) var(--aa-space-3) var(--aa-space-3);
  }

  .orphan {
    padding: 0 0 var(--aa-space-3);
  }

  .orphan-row {
    display: flex;
    gap: var(--aa-space-1);
    align-items: center;
    padding-left: var(--aa-space-3);
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .orphan-row span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

</style>
