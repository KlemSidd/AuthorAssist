<script lang="ts">
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import AaRadio from "../shell/AaRadio.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { onMount } from "svelte";
  import {
    formatInvokeError,
    publicationSet,
    readingOrder,
    releaseReorder,
    releaseRows,
    releaseSet,
    workGet,
    type InvokeError,
    type ReadingOrderRow,
    type ReleaseChange,
    type ReleaseLink,
    type ReleaseRow,
    type WorkInfo,
  } from "../ipc";
  import { formName, levelTitle } from "./forms";

  let {
    bookId,
    onClose,
    onChanged,
  }: {
    bookId: string;
    onClose?: () => void;
    onChanged?: () => void;
  } = $props();

  let info = $state<WorkInfo | null>(null);
  let rows = $state<ReleaseRow[]>([]);
  let works = $state<ReadingOrderRow[]>([]);
  let worksBy = $state<"story" | "release">("story");
  let busy = $state(false);
  let error = $state<InvokeError | null>(null);
  let dragging = $state<string | null>(null);
  let when = $state<Record<string, string>>({});
  let linkDraft = $state<Record<string, string>>({});
  let releaseIndex = $state("");

  const readOnly = $derived(info ? !info.editable : true);
  const unit = $derived(levelTitle(info?.work.levels ?? null, "unit"));
  const sortedWorks = $derived(
    [...works].sort((a, b) =>
      worksBy === "story" ? a.storyOrder - b.storyOrder : a.releasePosition - b.releasePosition,
    ),
  );

  onMount(() => {
    void load();
  });

  async function load() {
    error = null;
    try {
      info = await workGet(bookId);
      rows = await releaseRows(bookId);
      works = await readingOrder();
      releaseIndex = info.work.publication?.releaseIndex?.toString() ?? "";
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function localTime(iso: string | null | undefined): string {
    if (!iso) {
      return "";
    }
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? iso : d.toLocaleString();
  }

  /** `datetime-local` value to RFC 3339 UTC; empty means now. */
  function utc(local: string | undefined): string {
    const d = local ? new Date(local) : new Date();
    return d.toISOString();
  }

  function parseLinks(text: string): ReleaseLink[] {
    return text
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line.length > 0)
      .map((line) => {
        const at = line.lastIndexOf(" http");
        return at > 0
          ? { label: line.slice(0, at).trim(), url: line.slice(at + 1).trim() }
          : { label: line, url: line };
      });
  }

  async function change(handle: string, next: ReleaseChange) {
    busy = true;
    error = null;
    try {
      await releaseSet(bookId, handle, next);
      await load();
      onChanged?.();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function reorderTo(order: string[]) {
    busy = true;
    error = null;
    try {
      await releaseReorder(bookId, order);
      await load();
      onChanged?.();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  function move(handle: string, delta: -1 | 1) {
    const order = rows.map((r) => r.handle);
    const at = order.indexOf(handle);
    const to = at + delta;
    if (at < 0 || to < 0 || to >= order.length) {
      return;
    }
    order.splice(at, 1);
    order.splice(to, 0, handle);
    void reorderTo(order);
  }

  function dropOn(target: string) {
    const from = dragging;
    dragging = null;
    if (!from || from === target) {
      return;
    }
    const order = rows.map((r) => r.handle).filter((h) => h !== from);
    order.splice(order.indexOf(target), 0, from);
    void reorderTo(order);
  }

  async function savePublication() {
    busy = true;
    error = null;
    try {
      const n = Number(releaseIndex);
      await publicationSet(
        bookId,
        releaseIndex.trim() && Number.isFinite(n) ? { releaseIndex: Math.max(0, Math.round(n)) } : null,
      );
      await load();
      onChanged?.();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="release aa-pane" data-testid="release-panel">
  <header>
    <h1>Release</h1>
    <p class="aa-lede">
      {unit} order for readers. AuthorAssist records release state. It does not post anywhere. Moving a
      row changes only the release number; the outline keeps story order.
    </p>
    {#if onClose}
      <Button class="tool" onclick={() => onClose?.()}>Close</Button>
    {/if}
  </header>

  {#if error}
    <p class="alert" role="alert">{error.message}</p>
  {/if}
  {#if readOnly && info}
    <p class="note">Read-only on this device.</p>
  {/if}

  {#if rows.length === 0 && info}
    <p class="note">This work has no {unit.toLowerCase()} documents yet.</p>
  {/if}

  <ol class="rows" data-testid="release-rows">
    {#each rows as row (row.handle)}
      <li
        class={["row", { dragging: dragging === row.handle }]}
        draggable={!readOnly && !busy}
        ondragstart={(e) => {
          dragging = row.handle;
          e.dataTransfer?.setData("text/plain", row.name);
        }}
        ondragover={(e) => {
          if (dragging) e.preventDefault();
        }}
        ondrop={(e) => {
          e.preventDefault();
          dropOn(row.handle);
        }}
        ondragend={() => (dragging = null)}
        data-testid={"release-row-" + row.handle}
      >
        <div class="head">
          <span class="num">{unit} {row.number}</span>
          <span class="name">{row.name}</span>
          <span class="state" data-state={row.release.state}>
            {row.release.state === "published"
              ? `Published ${localTime(row.release.publishedAt)}`
              : row.release.state === "scheduled"
                ? `Scheduled ${localTime(row.release.scheduledAt)}`
                : "Draft"}
          </span>
          {#if row.storyPosition + 1 !== row.number}
            <span class="faint">story position {row.storyPosition + 1}</span>
          {/if}
          {#if row.editedSincePublish}
            <span class="warn" role="note">Edited since published</span>
          {/if}
        </div>
        {#if row.release.links?.length}
          <ul class="links">
            {#each row.release.links as link (link.url)}
              <li>{link.label}: {link.url}</li>
            {/each}
          </ul>
        {/if}
        {#if !readOnly}
          <div class="actions">
            <Button class="tool" disabled={busy} aria-label={`Move ${row.name} earlier`} onclick={() => move(row.handle, -1)}>↑</Button>
            <Button class="tool" disabled={busy} aria-label={`Move ${row.name} later`} onclick={() => move(row.handle, 1)}>↓</Button>
            {#if row.release.state !== "published"}
              <Input
                type="datetime-local"
                aria-label={`Date for ${row.name}`}
                value={when[row.handle] ?? ""}
                oninput={(e) => (when = { ...when, [row.handle]: e.currentTarget.value })}
              />
              <Button class="tool" disabled={busy || !when[row.handle]} onclick={() => void change(row.handle, { action: "schedule", at: utc(when[row.handle]) })}>Schedule</Button>
              <Button class="tool" disabled={busy} onclick={() => void change(row.handle, { action: "publish", at: utc(when[row.handle]), links: parseLinks(linkDraft[row.handle] ?? "") })}>Mark published</Button>
              {#if row.release.state === "scheduled"}
                <Button class="tool" disabled={busy} onclick={() => void change(row.handle, { action: "draft" })}>Back to draft</Button>
              {/if}
            {:else}
              <Button class="tool" disabled={busy} onclick={() => void change(row.handle, { action: "unpublish" })}>Unpublish</Button>
              <Button class="tool" disabled={busy} onclick={() => void change(row.handle, { action: "links", links: parseLinks(linkDraft[row.handle] ?? "") })}>Save links</Button>
            {/if}
            <Textarea
              rows={1}
              placeholder="Label https://link (one per line)"
              aria-label={`Links for ${row.name}`}
              value={linkDraft[row.handle] ?? ""}
              oninput={(e) => (linkDraft = { ...linkDraft, [row.handle]: e.currentTarget.value })}
            ></Textarea>
          </div>
        {/if}
      </li>
    {/each}
  </ol>

  <section class="works" data-testid="reading-order">
    <h2>Reading order</h2>
    <RadioGroup class="toggle" aria-label="Reading order" bind:value={worksBy}>
      <label><AaRadio value="story" /> Story order</label>
      <label><AaRadio value="release" /> Publication order</label>
    </RadioGroup>
    <ol>
      {#each sortedWorks as work (work.bookId)}
        <li>
          {work.title} <span class="faint">{formName(work.form)}</span>
          {#if work.publishedThrough}
            <span class="faint">· published through {work.publishedThrough.name}</span>
          {/if}
        </li>
      {/each}
    </ol>
    {#if !readOnly}
      <label class="inline">
        Release position of this work
        <Input inputmode="numeric" bind:value={releaseIndex} />
        <Button class="tool" disabled={busy} onclick={() => void savePublication()}>Save</Button>
      </label>
    {/if}
  </section>
</section>

<style>
  .rows,
  .works ol {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .row {
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: var(--aa-space-2);
    background: var(--aa-panel);
  }

  .row.dragging {
    opacity: 0.5;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-2);
    align-items: baseline;
  }

  .num {
    font-weight: 600;
  }

  .faint,
  .state {
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .warn {
    color: var(--aa-warning);
    font-size: var(--aa-text-sm);
  }

  .links {
    margin: var(--aa-space-1) 0 0;
    padding-left: 1.1rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-1);
    margin-top: var(--aa-space-2);
    align-items: center;
  }

  .actions :global(textarea) {
    flex: 1 1 14rem;
    font: inherit;
    font-size: var(--aa-text-sm);
  }

  .works {
    margin-top: var(--aa-space-4);
  }

  .works h2 {
    font-size: var(--aa-text-md);
    margin: 0 0 var(--aa-space-2);
  }

  * :global(.toggle) {
    display: flex;
    gap: var(--aa-space-3);
    margin-bottom: var(--aa-space-2);
  }

  label.inline {
    display: flex;
    gap: var(--aa-space-2);
    align-items: center;
    margin-top: var(--aa-space-2);
    font-size: var(--aa-text-sm);
  }

  .note {
    margin: 0;
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .alert {
    margin: 0;
    color: var(--aa-danger);
  }
</style>
