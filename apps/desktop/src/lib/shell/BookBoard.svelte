<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import type { BoardBand, BoardCard, BookBoard, ItemDto } from "../ipc";
  import { levelTitle, levelWord, roleName, wordsWithTarget } from "../forms/forms";
  import {
    bandKey,
    boardDropPlan,
    boardDropWhere,
    type BoardDragRole,
    type BoardDropRole,
    type BoardDropWhere,
  } from "./boardDrag";

  let {
    bookId,
    board,
    items,
    collapsed,
    busy = false,
    error = null,
    hasBooks = true,
    onToggle,
    onOpen,
    onMove,
    onCreateScene,
    onCreateChapter,
    onCreateFirst,
  }: {
    bookId: string | null;
    board: BookBoard | null;
    items: ItemDto[];
    collapsed: Record<string, boolean>;
    busy?: boolean;
    error?: string | null;
    hasBooks?: boolean;
    onToggle: (key: string) => void;
    onOpen: (card: BoardCard) => void;
    onMove: (handle: string, parent: string, order: number) => void;
    onCreateScene: (parent: string) => void;
    onCreateChapter: (parent: string) => void;
    onCreateFirst: () => void;
  } = $props();

  type Drag = {
    handle: string;
    role: BoardDragRole;
    x: number;
    y: number;
    moved: boolean;
  };

  const session = { drag: null as Drag | null };
  let hint = $state<{ key: string; where: BoardDropWhere } | null>(null);
  let suppressUntil = 0;

  const levels = $derived(board?.levelLabels ?? null);
  /** Extras (words, targets, hooks, release chips) only for a work with `work.json`. */
  const extras = $derived(board?.stored === true);
  const flat = $derived(board?.flat === true);

  function releaseChip(card: BoardCard): string | null {
    if (!card.releaseState || card.releaseState === "draft") {
      return null;
    }
    return card.releaseState === "published" ? "Published" : "Scheduled";
  }

  function cardTitle(card: BoardCard): string {
    if (extras && card.releaseNumber != null) {
      return `${levelTitle(levels, "unit")} ${card.releaseNumber}: ${card.name}`;
    }
    return card.name;
  }

  const emptyBook = $derived(
    hasBooks &&
      board != null &&
      !board.bands.some(
        (band) => (band.act != null && band.act.role !== "title") || band.chapters.length > 0,
      ),
  );

  function zoneKey(role: string, handle: string | null, chapters: string[]): string {
    if (role === "band") {
      return `band:${chapters.join(",")}`;
    }
    return `${role}:${handle ?? ""}`;
  }

  function zoneAt(x: number, y: number) {
    const el = document.elementFromPoint(x, y);
    const zone = el?.closest<HTMLElement>("[data-drop-role]");
    if (!zone) {
      return null;
    }
    const role = (zone.dataset.dropRole ?? "") as BoardDropRole;
    const handle = zone.dataset.dropHandle || null;
    const bandChapters = (zone.dataset.bandChapters ?? "").split(",").filter(Boolean);
    const rect = zone.getBoundingClientRect();
    const yRatio = rect.height > 0 ? (y - rect.top) / rect.height : 0.5;
    return { role, handle, bandChapters, yRatio, key: zoneKey(role, handle, bandChapters) };
  }

  function startDrag(e: PointerEvent, handle: string, role: BoardDragRole) {
    if (busy || e.button !== 0) {
      return;
    }
    session.drag = { handle, role, x: e.clientX, y: e.clientY, moved: false };
  }

  function moveDrag(e: PointerEvent) {
    const current = session.drag;
    if (!current) {
      return;
    }
    if (Math.hypot(e.clientX - current.x, e.clientY - current.y) >= 5) {
      current.moved = true;
    }
    if (!current.moved || !board) {
      return;
    }
    const zone = zoneAt(e.clientX, e.clientY);
    if (!zone) {
      hint = null;
      return;
    }
    const where = boardDropWhere(current.role, zone.role, zone.yRatio);
    hint = where ? { key: zone.key, where } : null;
  }

  function endDrag(e: PointerEvent) {
    const current = session.drag;
    if (!current) {
      return;
    }
    session.drag = null;
    hint = null;
    if (!current.moved || !board) {
      return;
    }
    suppressUntil = performance.now() + 400;
    const zone = zoneAt(e.clientX, e.clientY);
    if (!zone) {
      return;
    }
    const where = boardDropWhere(current.role, zone.role, zone.yRatio);
    if (!where) {
      return;
    }
    const plan = boardDropPlan(
      items,
      board.novelRoot,
      board.title?.handle ?? null,
      current.handle,
      current.role,
      { role: zone.role, handle: zone.handle, bandChapters: zone.bandChapters },
      where,
    );
    if (plan) {
      onMove(current.handle, plan.parent, plan.order);
    }
  }

  function swallowed(): boolean {
    return performance.now() < suppressUntil;
  }

  function toggle(key: string) {
    if (swallowed()) {
      return;
    }
    onToggle(key);
  }

  function openCard(card: BoardCard) {
    if (swallowed() || !card.rel) {
      return;
    }
    onOpen(card);
  }

  function keyFor(band: BoardBand): string {
    return bandKey(bookId ?? "", band);
  }

  function dropClass(key: string, where: BoardDropWhere): boolean {
    return hint?.key === key && hint.where === where;
  }

  function shown(text: string | null | undefined): string {
    return text?.trim() ?? "";
  }

  function createScene(parent: string) {
    if (busy) {
      return;
    }
    onCreateScene(parent);
  }

  function createChapter(parent: string) {
    if (busy) {
      return;
    }
    onCreateChapter(parent);
  }

  function createFirst() {
    if (busy) {
      return;
    }
    onCreateFirst();
  }
</script>

<svelte:window onpointermove={moveDrag} onpointerup={endDrag} onpointercancel={endDrag} />

<div class="board" data-testid="book-board">
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
  {#if !hasBooks}
    <p class="empty">
      Select an item in the outline, or create a work from File → New work….
    </p>
  {:else if !board}
    <p class="empty">Loading the board…</p>
  {:else if emptyBook}
    <div class="start">
      <p>This book starts with a {levelWord(levels, "scene")}.</p>
      <Button class="primary" disabled={busy} onclick={createFirst}>New {levelWord(levels, "scene")}</Button>
    </div>
  {:else}
    {#each board.bands as band (keyFor(band))}
      {const key = $derived(keyFor(band))}
      {const kind = $derived(band.act?.role === "title" ? "title" : band.act ? "act" : "root")}
      {const shut = $derived(kind !== "root" && !!collapsed[key])}
      <section
        class={["band", { loose: kind === "root" }]}
        data-testid="board-band"
        data-band-kind={kind}
        data-band-name={band.act?.name ?? ""}
      >
        {#if band.act && kind === "title"}
          {const act = $derived(band.act)}
          <div
            class={["title-row draggable", { "drop-before": dropClass(`title:${act.handle}`, "before"), "drop-after": dropClass(`title:${act.handle}`, "after") }]}
            role="group"
            data-drop-role="title"
            data-drop-handle={act.handle}
            data-testid={"board-card-" + act.handle}
            onpointerdown={(e) => startDrag(e, act.handle, "title")}
          >
            <Button
              class="icon"
              aria-expanded={!shut}
              aria-label={shut ? "Expand" : "Collapse"}
              onclick={() => toggle(key)}
            >
              <span class="twist" aria-hidden="true">{shut ? "▸" : "▾"}</span>
            </Button>
            <Button class="name" onclick={() => openCard(act)}>{act.name}</Button>
            <Button
              class="fill"
              aria-expanded={!shut}
              aria-label={shown(act.description) ? undefined : shut ? "Expand" : "Collapse"}
              onclick={() => toggle(key)}
            >
              {#if shown(act.description)}
                <span class="desc">{act.description}</span>
              {/if}
            </Button>
          </div>
        {:else if band.act}
          {const act = $derived(band.act)}
          <div class="act-head">
            <span class="kind">{levelTitle(levels, "group")}</span>
            <Button
              class={`band-toggle draggable${dropClass(`act:${act.handle}`, "before") ? " drop-before" : ""}${dropClass(`act:${act.handle}`, "after") ? " drop-after" : ""}${dropClass(`act:${act.handle}`, "append") ? " drop-append" : ""}`}
              aria-expanded={!shut}
              data-drop-role="act"
              data-drop-handle={act.handle}
              data-testid={"board-card-" + act.handle}
              onpointerdown={(e) => startDrag(e, act.handle, "act")}
              onclick={() => toggle(key)}
            >
              <span class="twist" aria-hidden="true">{shut ? "▸" : "▾"}</span>
              <span class="name">{act.name}</span>
            </Button>
          </div>
        {/if}
        {#if !shut && band.chapters.length > 0}
          <div
            class={["chapters", { flat }]}
            data-testid="board-chapters"
            data-drop-role={kind === "root" ? "band" : undefined}
            data-band-chapters={kind === "root" ? band.chapters.map((c) => c.card.handle).join(",") : undefined}
          >
            {#each band.chapters as chapter (chapter.card.handle)}
              <article
                class={["chapter", { "drop-before": dropClass(`chapter:${chapter.card.handle}`, "before"), "drop-after": dropClass(`chapter:${chapter.card.handle}`, "after"), "drop-append": dropClass(`chapter:${chapter.card.handle}`, "append") }]}
                data-drop-role="chapter"
                data-drop-handle={chapter.card.handle}
                data-testid={"board-chapter-" + chapter.card.handle}
              >
                <Button
                  class="card draggable"
                  data-testid={"board-card-" + chapter.card.handle}
                  onpointerdown={(e) => startDrag(e, chapter.card.handle, "chapter")}
                  onclick={() => openCard(chapter.card)}
                >
                  <span class="name">{cardTitle(chapter.card)}</span>
                  {#if shown(chapter.card.description)}
                    <span class="desc">{chapter.card.description}</span>
                  {/if}
                  {@render chips(chapter.card)}
                </Button>
                {#if chapter.scenes.length > 0}
                  <div class="scenes">
                    {#each chapter.scenes as scene (scene.handle)}
                      <Button
                        class={`card scene draggable${dropClass(`scene:${scene.handle}`, "before") ? " drop-before" : ""}${dropClass(`scene:${scene.handle}`, "after") ? " drop-after" : ""}`}
                        data-drop-role="scene"
                        data-drop-handle={scene.handle}
                        data-testid={"board-card-" + scene.handle}
                        onpointerdown={(e) => startDrag(e, scene.handle, "scene")}
                        onclick={() => openCard(scene)}
                      >
                        <span class="name">{scene.name}</span>
                        {#if shown(scene.description)}
                          <span class="desc">{scene.description}</span>
                        {/if}
                        {@render chips(scene)}
                      </Button>
                    {/each}
                  </div>
                {/if}
                {#if !flat}
                  <Button
                    class="add"
                    disabled={busy}
                    onclick={() => createScene(chapter.card.handle)}
                  >
                    New {levelWord(levels, "scene")}
                  </Button>
                {/if}
              </article>
            {/each}
            {#if flat}
              <Button class="add strip-add" disabled={busy} onclick={createFirst}>
                New {levelWord(levels, "scene")}
              </Button>
            {/if}
          </div>
        {:else if !shut && kind === "act"}
          {const act = $derived(band.act)}
          {#if act}
            <div class="prompt">
              <p>This {levelWord(levels, "group")} starts with a {levelWord(levels, "unit")}.</p>
              <Button class="add" disabled={busy} onclick={() => createChapter(act.handle)}>
                New {levelWord(levels, "unit")}
              </Button>
            </div>
          {/if}
        {/if}
      </section>
    {/each}
  {/if}
</div>

{#snippet chips(card: BoardCard)}
  {#if extras}
    <span class="chips">
      {#if card.workRole}
        <span class="chip">{roleName(card.workRole)}</span>
      {/if}
      {#if releaseChip(card)}
        <span class="chip" data-testid="release-chip">{releaseChip(card)}</span>
      {/if}
      {#if card.publishedEdit}
        <span class="chip warn" title="This episode changed after you marked it published.">Edited since published</span>
      {/if}
      {#if card.words != null && card.role !== "title"}
        <span class="chip faint">{wordsWithTarget(card.words, card.targetWords)}</span>
      {/if}
    </span>
    {#if card.hook}
      <span class="hook" data-testid="board-hook">Hook: {card.hook}</span>
    {/if}
  {/if}
{/snippet}

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-1);
    margin-top: var(--aa-space-1);
  }

  .chip {
    font-size: var(--aa-text-xs);
    color: var(--aa-ink);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0 0.35em;
  }

  .chip.faint {
    color: var(--aa-faint);
  }

  .chip.warn {
    color: var(--aa-warning);
    border-color: var(--aa-warning);
  }

  .hook {
    display: block;
    margin-top: var(--aa-space-1);
    font-size: var(--aa-text-xs);
    color: var(--aa-muted);
    font-style: italic;
  }

  /* Unit level unused: scene cards in one strip, narrower than chapter columns. */
  .chapters.flat {
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 12rem), 1fr));
  }

  * :global(.strip-add) {
    align-self: center;
  }

  .board {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
    padding: var(--aa-space-4) var(--aa-space-4) var(--aa-space-5);
    background: var(--aa-canvas);
  }

  .empty,
  .start {
    margin: var(--aa-space-6) auto;
    max-width: 28rem;
    text-align: center;
    color: var(--aa-muted);
  }

  .start {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--aa-space-3);
  }

  .start p,
  .prompt p {
    margin: 0;
  }

  .error {
    margin: 0 0 var(--aa-space-3);
    color: var(--aa-warning);
  }

  .band {
    width: 100%;
    margin: 0 0 var(--aa-space-6);
  }

  .band:last-child {
    margin-bottom: 0;
  }

  .act-head {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-1);
    margin-bottom: var(--aa-space-3);
  }

  .kind {
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
  }

  .title-row,
  * :global(.band-toggle) {
    display: flex;
    align-items: baseline;
    gap: var(--aa-space-2);
    text-align: left;
    background: transparent;
    border: none;
    padding: 0;
    color: inherit;
  }

  .title-row {
    flex-wrap: wrap;
    width: 100%;
    margin-bottom: var(--aa-space-2);
  }

  * :global(.band-toggle) {
    width: 100%;
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-lg);
  }

  * :global(.band-toggle:hover:not(:disabled)),
  * :global(.icon:hover:not(:disabled)),
  * :global(.fill:hover:not(:disabled)),
  .title-row :global(.name:hover:not(:disabled)),
  * :global(.add:hover:not(:disabled)) {
    background: transparent;
  }

  * :global(.icon),
  * :global(.fill),
  .title-row :global(.name),
  * :global(.band-toggle) :global(.name) {
    background: transparent;
    border: none;
    padding: 0;
    color: inherit;
    border-radius: 0;
  }

  .title-row :global(.name),
  * :global(.band-toggle) :global(.name) {
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-lg);
    font-weight: 600;
  }

  * :global(.fill) {
    flex: 1 1 100%;
    min-width: 0;
    text-align: left;
  }

  .twist {
    color: var(--aa-faint);
    font-family: var(--aa-font-ui);
    font-size: var(--aa-text-sm);
  }

  .chapters {
    /* auto-fill keeps the empty tracks, so a short last row stays one column wide. */
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 16rem), 1fr));
    align-items: start;
    gap: var(--aa-space-3);
    min-width: 0;
  }

  .chapter {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding: var(--aa-space-3);
    border: none;
    border-radius: var(--aa-radius-md);
    background: var(--aa-paper);
  }

  .chapter > :global(.card) {
    width: 100%;
    background: transparent;
    border: none;
    border-radius: 0;
    padding: 0;
  }

  .chapter > :global(.card:hover:not(:disabled)) {
    background: transparent;
  }

  * :global(.card) {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-1);
    text-align: left;
  }

  * :global(.draggable) {
    cursor: grab;
  }

  .scenes {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    min-width: 0;
  }

  * :global(.scene) {
    width: 100%;
    background: var(--aa-raised);
    border: none;
    border-radius: var(--aa-radius-sm);
    padding: var(--aa-space-2) var(--aa-space-3);
  }

  * :global(.scene:hover:not(:disabled)) {
    background: var(--aa-hover);
  }

  .chapter > :global(.card) :global(.name),
  * :global(.scene) :global(.name) {
    font-weight: 600;
  }

  .chapter > :global(.card) :global(.name) {
    font-family: var(--aa-font-prose);
    font-size: var(--aa-text-md);
  }

  .desc {
    color: var(--aa-faint);
    font-family: var(--aa-font-ui);
    font-size: var(--aa-text-sm);
    font-weight: 400;
  }

  * :global(.add) {
    align-self: flex-start;
    margin: 0;
    padding: 0;
    color: var(--aa-faint);
    background: transparent;
    font-size: var(--aa-text-xs);
    font-weight: 400;
  }

  * :global(.add:hover:not(:disabled)) {
    color: var(--aa-muted);
  }

  .prompt {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-2);
    color: var(--aa-muted);
  }

  * :global(.drop-before) {
    box-shadow: inset 0 3px 0 var(--aa-ink);
  }

  * :global(.drop-after) {
    box-shadow: inset 0 -3px 0 var(--aa-ink);
  }

  * :global(.drop-append) {
    outline: 2px solid var(--aa-ink);
    outline-offset: 2px;
  }
</style>
