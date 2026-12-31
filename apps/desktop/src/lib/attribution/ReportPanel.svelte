<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import type { AttributionReport, ItemDto, WorkLevelKind } from "../ipc";
  import SourceBar from "../cm/SourceBar.svelte";
  import { SOURCE_LABELS } from "../cm/sources";
  import { formatWords } from "../shell/wordTotals";
  import { levelTitle } from "../forms/forms";
  import { bookAgg, rollupReport, totalWords, unchangedPct, wordRows, type Agg } from "./report";

  type LevelSource = { [K in WorkLevelKind]: { label: string; use: boolean } } | null | undefined;

  let {
    bookTitle,
    items,
    report,
    levels = null,
    loading = false,
    onOpenScene,
    onExport,
    onClose,
  }: {
    bookTitle: string;
    items: ItemDto[];
    report: AttributionReport | null;
    levels?: LevelSource;
    loading?: boolean;
    onOpenScene?: (item: ItemDto) => void;
    onExport?: () => void;
    onClose: () => void;
  } = $props();

  const rolled = $derived(rollupReport(items, report));
  const book = $derived(bookAgg(items, rolled));

  type Row = { item: ItemDto; depth: number; kind: string };

  const rows = $derived.by(() => {
    const kids = new Map<string | null, ItemDto[]>();
    for (const it of items) {
      const p = it.parent ?? null;
      kids.set(p, [...(kids.get(p) ?? []), it]);
    }
    for (const list of kids.values()) list.sort((a, b) => a.order - b.order);
    const out: Row[] = [];
    const walk = (parent: string, depth: number) => {
      for (const it of kids.get(parent) ?? []) {
        const kind =
          it.itemType === "FOLDER"
            ? levelTitle(levels, "group")
            : it.heading === "H1"
              ? levelTitle(levels, "title")
              : it.heading === "H2"
                ? levelTitle(levels, "unit")
                : it.heading === "H4"
                  ? levelTitle(levels, "section")
                  : levelTitle(levels, "scene");
        out.push({ item: it, depth, kind });
        walk(it.handle, depth + 1);
      }
    };
    for (const root of items.filter((i) => i.itemType === "ROOT" && i.class === "NOVEL")) {
      walk(root.handle, 0);
    }
    return out;
  });

  function changedLine(agg: Agg): string {
    const parts: string[] = [];
    for (const row of wordRows(agg)) {
      const pct = unchangedPct(agg, row.source);
      if (pct !== null && row.source !== "boilerplate") {
        parts.push(`${SOURCE_LABELS[row.source]}: ${pct}% unchanged`);
      }
    }
    return parts.join(" · ");
  }

  function pct(agg: Agg, n: number): string {
    const total = totalWords(agg);
    return total > 0 ? `${Math.round((n / total) * 100)}%` : "0%";
  }
</script>

<div class="report" data-testid="attribution-report">
  <header>
    <h2>Where the words came from</h2>
    <Button class="tool" onclick={onClose} aria-label="Close">Close</Button>
  </header>
  <p class="aa-note">
    A local record of how book text entered AuthorAssist on this computer. It is not a certificate,
    watermark, or third-party audit. Anyone who can type in the editor, including another agent driving
    this app, is recorded as you. Text an outside app queued through an MCP connection and you accepted
    is recorded as AI under the name you gave that connection. Get latest marks text from your other
    devices as Imported on this device.
  </p>

  {#if loading && !report}
    <p class="note">Counting…</p>
  {:else}
    <section class="book-total" data-testid="report-book">
      <div class="title-line">
        <strong>{bookTitle}</strong>
        <span>{formatWords(totalWords(book))} words</span>
      </div>
      <SourceBar shares={wordRows(book)} width="100%" label={false} />
      <ul class="legend">
        {#each wordRows(book) as row (row.source)}
          {const left = $derived(unchangedPct(book, row.source))}
          <li data-source={row.source}>
            <span class="swatch" data-source={row.source} aria-hidden="true"></span>
            <span class="name">{SOURCE_LABELS[row.source]}</span>
            <span class="n">{formatWords(row.words)} · {pct(book, row.words)}</span>
            {#if left !== null && row.source !== "user" && row.source !== "boilerplate"}
              <span class="left">{left}% unchanged</span>
            {/if}
          </li>
        {/each}
      </ul>
      {#if book.untrackedWords > 0 || book.stale > 0}
        <p class="note">
          {#if book.untrackedWords > 0}
            {formatWords(book.untrackedWords)} words are in scenes this computer has not opened yet; they count as Imported.
          {/if}
          {#if book.stale > 0}
            {book.stale} {book.stale === 1 ? "scene changed" : "scenes changed"} outside this computer's log and
            {book.stale === 1 ? "counts" : "count"} as Imported until opened.
          {/if}
        </p>
      {/if}
    </section>

    <table class="rows">
      <thead>
        <tr>
          <th scope="col">Part</th>
          <th scope="col" class="num">Words</th>
          <th scope="col">Sources</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.item.handle)}
          {const agg = $derived(rolled.get(row.item.handle))}
          {#if agg}
            <tr data-testid={"report-row-" + row.item.handle} class={{ group: row.item.itemType === "FOLDER" }}>
              <td style:padding-left={`${0.4 + row.depth * 1.1}rem`}>
                {#if row.item.itemType === "FILE" && onOpenScene}
                  <Button class="link" onclick={() => onOpenScene?.(row.item)}>{row.item.name}</Button>
                {:else}
                  {row.item.name}
                {/if}
                <span class="kind">{row.kind}</span>
              </td>
              <td class="num">{formatWords(totalWords(agg))}</td>
              <td title={changedLine(agg)}>
                <SourceBar shares={wordRows(agg)} width="9rem" />
              </td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}

  {#if onExport}
    <div class="aa-actions">
      <Button class="tool" onclick={onExport}>Export log…</Button>
    </div>
  {/if}
</div>

<style>
  .report {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    max-height: min(80vh, 46rem);
    overflow: auto;
    padding: var(--aa-space-4);
    min-width: min(42rem, 90vw);
  }

  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  h2 {
    margin: 0;
    font-size: var(--aa-text-lg);
  }

  .book-total {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .book-total :global(.source-bar),
  .book-total :global(.bar) {
    display: flex;
    width: 100%;
  }

  .book-total :global(.bar) {
    height: 0.7rem;
  }

  .title-line {
    display: flex;
    justify-content: space-between;
  }

  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr));
    gap: 0.25rem var(--aa-space-3);
    font-size: var(--aa-text-sm);
  }

  .legend li {
    display: flex;
    flex-wrap: wrap;
    gap: 0 0.4rem;
    align-items: baseline;
  }

  .legend .name,
  .legend .n,
  .legend .left {
    white-space: nowrap;
  }

  .swatch {
    width: 0.7rem;
    height: 0.7rem;
    border-radius: 2px;
    align-self: center;
    background: var(--aa-src-user);
  }

  .swatch[data-source="tooling-llm"] {
    background: var(--aa-src-llm);
  }

  .swatch[data-source="paste"] {
    background: var(--aa-src-paste);
  }

  .swatch[data-source="imported"] {
    background: var(--aa-src-imported);
  }

  .swatch[data-source="compendium"] {
    background: var(--aa-src-compendium);
  }

  .swatch[data-source="boilerplate"] {
    background: var(--aa-src-boilerplate);
  }

  .swatch[data-source="tooling-software"],
  .swatch[data-source="tooling-ai-ml"] {
    background: var(--aa-src-software);
  }

  .n,
  .left,
  .kind {
    color: var(--aa-faint);
  }

  .left {
    font-style: italic;
  }

  .kind {
    margin-left: 0.4rem;
    font-size: var(--aa-text-xs);
  }

  .rows {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--aa-text-sm);
  }

  .rows th {
    text-align: left;
    font-weight: 600;
    color: var(--aa-muted);
    border-bottom: 1px solid var(--aa-hairline);
    padding: 0.25rem 0.4rem;
  }

  .rows td {
    padding: 0.2rem 0.4rem;
    border-bottom: 1px solid var(--aa-hairline);
  }

  .rows tr.group td {
    font-weight: 600;
  }

  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  * :global(.link) {
    background: none;
    padding: 0;
    color: var(--aa-ink);
    text-decoration: underline;
    text-decoration-color: var(--aa-hairline);
  }

  .note {
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
    margin: 0;
  }
</style>
