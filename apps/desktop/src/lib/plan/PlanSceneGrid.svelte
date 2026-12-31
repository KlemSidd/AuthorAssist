<script lang="ts">
  /**
   * The scene list as a grid (docs/snowflake-design.md § Scene list grid,
   * § Components). A plain table of SDK controls: no hand-made grid role or
   * arrow-key model, so Tab moves between cells. Every edit is the writer's
   * and goes through Rust, which writes the note. Columns beyond POV and
   * What happens come from the note's `%Plan.<name>:` lines; any can be added.
   */
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ui-sdk/svelte/menu";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import type { PlanColumnInfo, PlanRowLink, PlanSceneRow } from "../ipc";

  let {
    rows,
    names = [],
    editable = true,
    busy = false,
    links = [],
    sources = {},
    onChange,
    onUnlink = null,
    onReuse = null,
    packColumns = [],
  }: {
    rows: PlanSceneRow[];
    /** Compendium character names, to flag a POV that isn't one. */
    names?: string[];
    editable?: boolean;
    busy?: boolean;
    /** Each row's link to the draft (scenario D). Empty hides the column. */
    links?: PlanRowLink[];
    onChange: (rows: PlanSceneRow[]) => void;
    onUnlink?: ((rowId: string) => void) | null;
    /** First-draft scene titles by `%Plan.source` value (scenario C). */
    sources?: Record<string, string>;
    /** Reuse a first-draft scene in this row (scenario C). */
    onReuse?: ((index: number) => void) | null;
    /** The method's own columns, always shown, with their labels and choices (WM8). */
    packColumns?: PlanColumnInfo[];
  } = $props();

  const packColumn = $derived(new Map(packColumns.map((c) => [c.key, c])));

  /** Source and carry are shown in their own column, not as raw values. */
  const HIDDEN = new Set(["source", "carry"]);
  const showSource = $derived(!!onReuse || rows.some((r) => r.plan.source));

  const linkOf = $derived(new Map(links.map((l) => [l.rowId, l])));
  const showLinks = $derived(links.some((l) => l.state !== "new"));
  const LINK_WORDS = {
    linked: "linked",
    new: "new · not built",
    "order-differs": "order differs",
    "in-trash": "scene in Trash",
  } as const;

  let newColumn = $state("");
  let extraColumns = $state<string[]>([]);

  const columns = $derived.by(() => {
    const seen: string[] = packColumns.map((c) => c.key);
    for (const row of rows) {
      for (const key of Object.keys(row.plan)) {
        if (!seen.includes(key) && !HIDDEN.has(key)) seen.push(key);
      }
    }
    for (const key of extraColumns) {
      if (!seen.includes(key)) seen.push(key);
    }
    return seen;
  });
  const known = $derived(new Set(names.map((n) => n.toLowerCase())));

  function clone(): PlanSceneRow[] {
    return rows.map((r) => ({ ...r, plan: { ...r.plan }, notes: [...r.notes] }));
  }

  function setCell(index: number, field: "chapter" | "title" | "pov" | "synopsis", value: string) {
    const current = rows[index];
    if (!current) return;
    const v = value.trim();
    const before = field === "title" ? current.title : (current[field] ?? "");
    if (v === before) return;
    const next = clone();
    const row = next[index];
    if (!row) return;
    if (field === "title") row.title = v || "Untitled scene";
    else row[field] = v || null;
    onChange(next);
  }

  function setColumn(index: number, key: string, value: string) {
    const current = rows[index];
    if (!current || (current.plan[key] ?? "") === value.trim()) return;
    const next = clone();
    const row = next[index];
    if (!row) return;
    if (value.trim()) row.plan[key] = value.trim();
    else delete row.plan[key];
    onChange(next);
  }

  function addRow(after: number | null) {
    const next = clone();
    const at = after === null ? next.length : after + 1;
    const chapter = (after === null ? next[next.length - 1] : next[after])?.chapter ?? null;
    next.splice(at, 0, { rowId: null, chapter, title: "New scene", pov: null, synopsis: null, plan: {}, notes: [] });
    onChange(next);
  }

  function move(index: number, by: number) {
    const to = index + by;
    if (to < 0 || to >= rows.length) return;
    const next = clone();
    const [row] = next.splice(index, 1);
    if (!row) return;
    next.splice(to, 0, row);
    onChange(next);
  }

  function remove(index: number) {
    const next = clone();
    next.splice(index, 1);
    onChange(next);
  }

  function addColumn(event: SubmitEvent) {
    event.preventDefault();
    const key = newColumn
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, "-")
      .replace(/^-+|-+$/g, "");
    if (!key || key === "row" || columns.includes(key)) return;
    extraColumns = [...extraColumns, key];
    newColumn = "";
  }

  function commitOnEnter(event: KeyboardEvent) {
    if (event.key === "Enter") {
      (event.currentTarget as HTMLInputElement).blur();
    }
  }
</script>

<section class="scene-grid" data-testid="plan-scene-grid" aria-label="Scene list">
  {#if rows.length === 0}
    <p class="empty">No scenes yet. Add the first row, or write <code>### Scene</code> headings in Source.</p>
  {:else}
    <div class="wrap">
      <table>
        <thead>
          <tr>
            <th class="n">#</th>
            <th>Chapter</th>
            <th>Scene</th>
            <th>POV</th>
            <th class="wide">What happens</th>
            {#each columns as key (key)}
              <th>{packColumn.get(key)?.label ?? key}</th>
            {/each}
            {#if showLinks}
              <th>In the draft</th>
            {/if}
            {#if showSource}
              <th>From the first draft</th>
            {/if}
            <th><span class="sr">Row actions</span></th>
          </tr>
        </thead>
        <tbody>
          {#each rows as row, index (row.rowId ?? `new-${index}`)}
            <tr data-testid={`plan-row-${index}`}>
              <td class="n">{index + 1}</td>
              <td>
                <Input
                  aria-label={`Chapter of row ${index + 1}`}
                  value={row.chapter ?? ""}
                  disabled={!editable || busy}
                  onblur={(e: FocusEvent) => setCell(index, "chapter", (e.currentTarget as HTMLInputElement).value)}
                  onkeydown={commitOnEnter}
                />
              </td>
              <td>
                <Input
                  aria-label={`Scene ${index + 1}`}
                  value={row.title}
                  disabled={!editable || busy}
                  onblur={(e: FocusEvent) => setCell(index, "title", (e.currentTarget as HTMLInputElement).value)}
                  onkeydown={commitOnEnter}
                />
              </td>
              <td>
                <Input
                  aria-label={`POV of row ${index + 1}`}
                  class={row.pov && known.size > 0 && !known.has(row.pov.toLowerCase()) ? "unknown" : ""}
                  value={row.pov ?? ""}
                  disabled={!editable || busy}
                  onblur={(e: FocusEvent) => setCell(index, "pov", (e.currentTarget as HTMLInputElement).value)}
                  onkeydown={commitOnEnter}
                />
              </td>
              <td class="wide">
                <Input
                  aria-label={`What happens in row ${index + 1}`}
                  value={row.synopsis ?? ""}
                  disabled={!editable || busy}
                  onblur={(e: FocusEvent) => setCell(index, "synopsis", (e.currentTarget as HTMLInputElement).value)}
                  onkeydown={commitOnEnter}
                />
              </td>
              {#each columns as key (key)}
                {const def = $derived(packColumn.get(key))}
                <td>
                  {#if def && def.choices.length > 0}
                    <ChoiceSelect
                      value={row.plan[key] ?? ""}
                      ariaLabel={`${def.label} of row ${index + 1}`}
                      disabled={!editable || busy}
                      options={[
                        { value: "", label: "—" },
                        ...def.choices.map((c) => ({ value: c, label: c })),
                        // A value typed in the note that the list doesn't have is kept.
                        ...(row.plan[key] && !def.choices.includes(row.plan[key]!)
                          ? [{ value: row.plan[key]!, label: row.plan[key]! }]
                          : []),
                      ]}
                      data-testid={`plan-cell-${key}-${index}`}
                      onchange={(next) => setColumn(index, key, next)}
                    />
                  {:else}
                    <Input
                      aria-label={`${def?.label ?? key} of row ${index + 1}`}
                      value={row.plan[key] ?? ""}
                      disabled={!editable || busy}
                      onblur={(e: FocusEvent) => setColumn(index, key, (e.currentTarget as HTMLInputElement).value)}
                      onkeydown={commitOnEnter}
                    />
                  {/if}
                </td>
              {/each}
              {#if showLinks}
                {const link = $derived(row.rowId ? linkOf.get(row.rowId) : undefined)}
                <td>
                  <span class="link {link?.state ?? 'new'}" data-testid={`plan-link-${index}`}>
                    {LINK_WORDS[link?.state ?? "new"]}{link?.state === "linked" && link.name ? ` · ${link.name}` : ""}{link?.words
                      ? ` · ${link.words.toLocaleString()} w`
                      : ""}
                  </span>
                </td>
              {/if}
              {#if showSource}
                <td>
                  {#if row.plan.source}
                    <span class="link reuse" data-testid={`plan-source-${index}`}
                      >{sources[row.plan.source] ?? "a first-draft scene"} · {row.plan.carry === "text" ? "copy text" : "reference"}</span
                    >
                  {:else}
                    <span class="faint">new scene</span>
                  {/if}
                </td>
              {/if}
              <td>
                {#if editable}
                  <Menu presentation="popover">
                    <MenuTrigger class="tool" aria-label={`Actions for row ${index + 1}`} disabled={busy}>⋯</MenuTrigger>
                    <MenuContent class="aa-menu">
                      <MenuItem disabled={index === 0} onSelect={() => move(index, -1)}>Move up</MenuItem>
                      <MenuItem disabled={index === rows.length - 1} onSelect={() => move(index, 1)}>Move down</MenuItem>
                      <MenuItem onSelect={() => addRow(index)}>Add a row below</MenuItem>
                      {#if onReuse}
                        <MenuItem onSelect={() => onReuse?.(index)}>Reuse a scene from the first draft…</MenuItem>
                        {#if row.plan.source}
                          <MenuItem onSelect={() => setColumn(index, "source", "") }>Stop reusing it</MenuItem>
                        {/if}
                      {/if}
                      <MenuSeparator />
                      {#if onUnlink && row.rowId && linkOf.get(row.rowId)?.handle}
                        <MenuItem onSelect={() => row.rowId && onUnlink?.(row.rowId)}>Unlink from its scene</MenuItem>
                      {/if}
                      <MenuItem onSelect={() => remove(index)}>Delete row</MenuItem>
                    </MenuContent>
                  </Menu>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  {#if editable}
    <div class="tools">
      <Button class="tool" data-testid="plan-add-row" disabled={busy} onclick={() => addRow(null)}>＋ Row</Button>
      <form class="col" onsubmit={addColumn}>
        <Input placeholder="New column, for example location" aria-label="New column name" bind:value={newColumn} />
        <Button type="submit" class="tool" disabled={!newColumn.trim()}>Add column</Button>
      </form>
    </div>
  {/if}
</section>

<style>
  .scene-grid {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: var(--aa-space-3) var(--aa-space-4);
    background: var(--aa-paper);
  }

  .wrap {
    overflow-x: auto;
  }

  table {
    border-collapse: collapse;
    width: 100%;
    font-size: var(--aa-text-sm);
  }

  th {
    text-align: left;
    font-size: var(--aa-text-xs);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--aa-faint);
    padding: 0 var(--aa-space-1) var(--aa-space-2);
    white-space: nowrap;
  }

  td {
    padding: 2px var(--aa-space-1);
    border-top: 1px solid var(--aa-hairline);
    vertical-align: middle;
  }

  .n {
    width: 2rem;
    color: var(--aa-faint);
    text-align: right;
  }

  .wide {
    min-width: 18rem;
  }

  .scene-grid :global(input) {
    width: 100%;
    min-width: 6rem;
    font: inherit;
    color: var(--aa-ink);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--aa-radius-sm);
    padding: 0.25em 0.4em;
  }

  .scene-grid :global(input:hover),
  .scene-grid :global(input:focus) {
    border-color: var(--aa-hairline);
    background: var(--aa-panel);
  }

  .scene-grid :global(input.unknown) {
    color: var(--aa-warning);
  }

  .link {
    font-size: var(--aa-text-xs);
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--aa-hairline);
    color: var(--aa-muted);
    white-space: nowrap;
  }

  .link.new {
    border-color: var(--aa-ok);
    color: var(--aa-ok);
  }

  .link.order-differs {
    border-color: var(--aa-warning);
    color: var(--aa-warning);
  }

  .link.reuse {
    border-color: var(--aa-src-llm, var(--aa-accent));
    color: var(--aa-ink);
  }

  .faint {
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
  }

  .link.in-trash {
    border-color: var(--aa-danger);
    color: var(--aa-danger);
  }

  .tools {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-3);
    align-items: center;
    margin-top: var(--aa-space-3);
  }

  .col {
    display: flex;
    gap: var(--aa-space-2);
  }

  .col :global(input) {
    border-color: var(--aa-hairline);
    min-width: 16rem;
  }

  .empty {
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
