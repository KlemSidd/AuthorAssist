<script lang="ts">
  /**
   * Agent actions applied at Act (docs/snowflake-design.md § Agent
   * permissions): who asked, what changed, and Undo. Undo puts back only
   * what that action changed. When it refuses, the row says why.
   */
  import { listen } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";
  import { listenerBag } from "../shell/listeners";
  import { Button } from "@ui-sdk/svelte/button";
  import { agentActivityList, agentActivityUndo, formatInvokeError } from "../ipc";
  import type { AgentActivity } from "../ipc.gen";

  let {
    bookTitle = (id: string) => id,
    pageIds = [],
    onOpenPage,
  }: {
    bookTitle?: (bookId: string) => string;
    /** The Compendium pages that exist now. Only these are links. */
    pageIds?: string[];
    onOpenPage?: (id: string) => void;
  } = $props();

  let rows = $state<AgentActivity[]>([]);
  let busy = $state<string | null>(null);
  /** Why the last Undo of a row was refused, by row id. */
  let refused = $state<Record<string, string>>({});
  const listeners = listenerBag();

  async function refresh() {
    try {
      rows = await agentActivityList();
    } catch {
      rows = [];
    }
  }

  async function undo(row: AgentActivity) {
    busy = row.id;
    delete refused[row.id];
    try {
      await agentActivityUndo(row.id);
    } catch (err) {
      refused[row.id] = formatInvokeError(err).message;
    } finally {
      busy = null;
      void refresh();
    }
  }

  function when(at: string): string {
    const d = new Date(at);
    return Number.isNaN(d.getTime()) ? at : d.toLocaleString();
  }

  onMount(() => {
    void refresh();
    listeners.add(listen("agent:activity", () => void refresh()));
    listeners.add(listen("universe:changed", () => void refresh()));
  });

  onDestroy(() => {
    listeners.dispose();
  });
</script>

{#if rows.length > 0}
  <section class="agent-activity" aria-label="Agent actions" data-testid="agent-activity">
    <h3>Agent actions</h3>
    <ul>
      {#each rows as row (row.id)}
        <li class={{ undone: row.undone }} data-testid="agent-activity-row">
          <div class="what">
            <span class="summary">{row.summary}</span>
            {#each row.pages as page (page.id)}
              <span class="page">
                {page.created ? "Created" : "Changed"}
                {#if onOpenPage && pageIds.includes(page.id)}
                  <Button class="link" onclick={() => onOpenPage(page.id)}>{page.name}</Button>
                {:else}
                  {page.name}
                {/if}
              </span>
            {/each}
            <span class="meta">
              {row.surface === "mcp" ? "MCP" : "Panel"} · {row.who} · {row.bookId
                ? bookTitle(row.bookId)
                : row.area} · {when(row.at)}
            </span>
            {#each row.keptNotes as note (note.bookId + note.name)}
              <span class="note" data-testid="agent-activity-kept">
                Kept the note “{note.name}” in {bookTitle(note.bookId)} because you edited it.
              </span>
            {/each}
            {#if refused[row.id] && !row.undone}
              <span class="refused" role="alert" data-testid="agent-activity-refused">{refused[row.id]}</span>
            {/if}
          </div>
          {#if row.undone}
            <span class="state">Undone</span>
          {:else}
            <Button
              class="tool"
              disabled={busy !== null}
              data-testid="agent-activity-undo"
              onclick={() => void undo(row)}>Undo</Button
            >
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .agent-activity {
    margin-top: var(--aa-space-3);
  }

  h3 {
    margin: 0 0 0.4rem;
    font-size: var(--aa-text-sm);
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
    padding: 0.4rem 0.5rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
  }

  li.undone .summary,
  li.undone .page {
    color: var(--aa-muted);
  }

  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .summary {
    font-size: var(--aa-text-sm);
    overflow-wrap: anywhere;
  }

  .page,
  .note,
  .refused {
    font-size: var(--aa-text-xs);
    overflow-wrap: anywhere;
  }

  .refused {
    color: var(--aa-danger);
  }

  .page :global(.link) {
    padding: 0;
    background: none;
    color: var(--aa-ink);
    font-size: inherit;
    text-decoration: underline;
    text-decoration-color: var(--aa-muted);
  }

  .state,
  .meta {
    font-size: var(--aa-text-xs);
    color: var(--aa-muted);
  }
</style>
