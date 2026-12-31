<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import { Toolbar, ToolbarButton } from "@ui-sdk/svelte/toolbar";
  import { listen } from "@tauri-apps/api/event";
  import { listenerBag } from "../shell/listeners";
  import { onMount } from "svelte";
  import MergeHost from "../cm/MergeHost.svelte";
  import { findingSentence, proposalSentence, type DocNames } from "./decisions";
  import {
    formatInvokeError,
    patchApply,
    patchApplyRemaining,
    patchList,
    patchPreview,
    patchReject,
    type InvokeError,
    type JobEvent,
    type PatchOriginal,
    type PatchPreview,
    type PatchRecord,
    type ResolvedFile,
  } from "../ipc";

  let {
    onError,
    onApplied,
    onQueueChange,
    embedMerge = true,
    docNames = { byPath: {}, byEntry: {} },
    preview = $bindable<PatchPreview | null>(null),
    fileIdx = $bindable(0),
    live = $bindable<Record<string, string>>({}),
  }: {
    onError?: (err: InvokeError) => void;
    onApplied?: (info: { kind: string; ids: string[] }) => void;
    onQueueChange?: () => void;
    embedMerge?: boolean;
    docNames?: DocNames;
    preview?: PatchPreview | null;
    fileIdx?: number;
    live?: Record<string, string>;
  } = $props();

  let items = $state<PatchRecord[]>([]);
  let busy = $state(false);
  let queueMsg = $state("");

  const pendingCount = $derived(
    items.filter((p) => p.status === "pending" || p.status === "stale").length,
  );
  const actionable = $derived(items.some((p) => p.status === "pending"));
  const showAcceptAll = $derived(pendingCount > 1 && actionable);

  // Overlapping refreshes: only the last list lands.
  let listTicket = 0;
  async function refresh() {
    const mine = ++listTicket;
    try {
      const next = await patchList();
      if (mine === listTicket) items = next;
    } catch (e) {
      if (mine === listTicket) onError?.(formatInvokeError(e));
    }
  }

  // Quick clicks between patches: only the last openPatch() lands.
  let openTicket = 0;
  export async function openPatch(id: string) {
    const mine = ++openTicket;
    busy = true;
    try {
      await refresh();
      const next = await patchPreview(id);
      if (mine !== openTicket) return;
      preview = next;
      fileIdx = 0;
      live = Object.fromEntries(
        next.record.files.map((f) => [f.path, f.proposedText]),
      );
    } catch (e) {
      if (mine === openTicket) onError?.(formatInvokeError(e));
    } finally {
      if (mine === openTicket) busy = false;
    }
  }

  function originalFor(path: string): PatchOriginal | undefined {
    return preview?.originals.find((o) => o.path === path);
  }

  function resolvedFiles(rec: PatchRecord): ResolvedFile[] | null {
    if (rec.kind === "finding" || rec.kind === "structure") {
      return null;
    }
    const open = preview?.record.id === rec.id;
    return rec.files.map((f) => ({
      path: f.path,
      text: open ? (live[f.path] ?? f.proposedText) : f.proposedText,
    }));
  }

  function appliedInfo(rec: PatchRecord): { kind: string; ids: string[] } {
    if (rec.kind !== "compendium") {
      return { kind: rec.kind, ids: [] };
    }
    return { kind: rec.kind, ids: slugsFromPaths(rec.files.map((f) => f.path)) };
  }

  function canAccept(item: PatchRecord): boolean {
    return item.status === "pending";
  }

  function canReject(item: PatchRecord): boolean {
    return item.status === "pending" || item.status === "stale" || item.status === "conflict";
  }

  async function acceptRecord(rec: PatchRecord) {
    if (rec.status === "stale") {
      onError?.({
        code: "stale",
        message: "This patch is stale — the file changed on disk. Reject it or re-run the job.",
      });
      return;
    }
    busy = true;
    try {
      await patchApply(rec.id, resolvedFiles(rec));
      if (preview?.record.id === rec.id) {
        preview = null;
      }
      await refresh();
      onApplied?.(appliedInfo(rec));
    } catch (e) {
      onError?.(formatInvokeError(e));
      await refresh();
    } finally {
      busy = false;
    }
  }

  async function rejectRecord(rec: PatchRecord) {
    busy = true;
    try {
      await patchReject(rec.id);
      if (preview?.record.id === rec.id) {
        preview = null;
      }
      await refresh();
      onQueueChange?.();
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  export async function accept() {
    if (!preview) {
      return;
    }
    await acceptRecord(preview.record);
  }

  export async function reject() {
    if (!preview) {
      return;
    }
    await rejectRecord(preview.record);
  }

  function resolvedForOpen(): { id: string; files: { path: string; text: string }[] } | null {
    if (!preview || preview.record.status === "stale") {
      return null;
    }
    const rec = preview.record;
    if (rec.kind === "finding" || rec.kind === "structure") {
      return { id: rec.id, files: [] };
    }
    return {
      id: rec.id,
      files: rec.files.map((f) => ({
        path: f.path,
        text: live[f.path] ?? f.proposedText,
      })),
    };
  }

  function slugsFromPaths(paths: string[]): string[] {
    return [
      ...new Set(
        paths
          .filter((p) => p.replace(/\\/g, "/").startsWith("compendium/"))
          .map((p) => (p.split("/").pop() ?? "").replace(/\.(json|nwd)$/i, ""))
          .filter(Boolean),
      ),
    ];
  }

  async function acceptAllRemaining() {
    busy = true;
    queueMsg = "";
    try {
      const open = resolvedForOpen();
      const report = await patchApplyRemaining(open?.id ?? null, open?.files ?? null);
      preview = null;
      await refresh();
      const skipped = report.skippedStale;
      queueMsg =
        skipped > 0
          ? `Accepted ${report.accepted}. Skipped ${skipped} stale.`
          : `Accepted ${report.accepted}.`;
      const ids = slugsFromPaths(report.paths);
      onApplied?.({
        kind: ids.length > 0 ? "compendium" : "manuscript",
        ids,
      });
    } catch (e) {
      onError?.(formatInvokeError(e));
      await refresh();
    } finally {
      busy = false;
    }
  }

  syncOutside(() => {
    void refresh();
  });

  onMount(() => {
    const listeners = listenerBag();
    listeners.add(
      listen<JobEvent>("job:event", (ev) => {
        if (ev.payload.type === "patch_enqueued") {
          void refresh().then(() => onQueueChange?.());
        }
      }),
    );
    return () => listeners.dispose();
  });
</script>

<div class="inbox">
  {#if items.length === 0}
    <p class="empty">Nothing is waiting.</p>
  {:else}
    <ul class="list">
      <Toolbar orientation="vertical" aria-label="Proposals">
      {#each items as item (item.id)}
        <li class={["decision", { open: preview?.record.id === item.id }]}>
          <ToolbarButton
            class="sentence"
            data-testid="proposal-row"
            disabled={busy}
            onclick={() => {
              void openPatch(item.id);
            }}
          >
            {proposalSentence(item, docNames)}
          </ToolbarButton>
          {#if canAccept(item) || canReject(item)}
            <div class="actions">
              {#if canAccept(item)}
                <Button
                  class="primary"
                  disabled={busy}
                  onclick={() => void acceptRecord(item)}
                >
                  {item.kind === "finding" ? "Ack" : "Accept"}
                </Button>
              {/if}
              {#if canReject(item)}
                <Button class="tool" disabled={busy} onclick={() => void rejectRecord(item)}>
                  Reject
                </Button>
              {/if}
            </div>
          {/if}
        </li>
      {/each}
      </Toolbar>
    </ul>
    {#if showAcceptAll}
      <Button
        class="tool accept-all"
        disabled={busy}
        onclick={() => void acceptAllRemaining()}
      >
        Accept all remaining
      </Button>
    {/if}
    {#if queueMsg}
      <p class="meta">{queueMsg}</p>
    {/if}
  {/if}

  {#if preview}
    {const open = $derived(preview)}
    <div class="detail">
      {#if open.record.origin}
        <p class="meta" data-testid="patch-origin">
          From {open.record.origin.connectionLabel} (MCP)
          {#if open.record.origin.clientName}
            <span class="off">
              reported as {open.record.origin.clientName}{open.record.origin.clientVersion
                ? ` ${open.record.origin.clientVersion}`
                : ""}
            </span>
          {/if}
        </p>
      {/if}

      {#if open.record.findings && open.record.findings.length > 0}
        {#each open.record.findings as f (f.id)}
          <p class="note">
            {findingSentence(
              {
                severity: f.severity,
                message: f.message,
                compendiumId: f.compendiumId,
                line: f.span?.line,
                path: f.compendiumId ? null : open.record.files[0]?.path,
              },
              docNames,
            )}
          </p>
        {/each}
      {/if}

      {#if embedMerge && open.record.kind !== "finding" && open.record.kind !== "structure"}
        {#if open.record.files.length > 1}
          <div class="tabs">
            {#each open.record.files as f, i}
              <Button class={`${fileIdx === i ? " active" : ""}`} onclick={() => (fileIdx = i)}>
                {f.path.split("/").slice(-1)[0]}
                {#if f.deleteFile}(delete){/if}
                {#if f.newFile}(new){/if}
              </Button>
            {/each}
          </div>
        {/if}
        {const file = $derived(open.record.files[fileIdx])}
        {#if file}
          {#key file.path}
            <MergeHost
              path={file.path}
              original={originalFor(file.path)?.text ?? ""}
              proposed={file.proposedText}
              fileActions={false}
              onLive={(text) => {
                live[file.path] = text;
              }}
            />
          {/key}
        {/if}
        <div class="actions">
          <Button
            class="primary"
            disabled={busy || open.record.status === "stale"}
            onclick={() => void accept()}
          >
            Accept
          </Button>
          <Button class="tool" disabled={busy} onclick={() => void reject()}>Reject</Button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .inbox {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--aa-space-3);
    min-height: 0;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-4);
  }

  .list :global([role="toolbar"]) {
    display: contents;
  }

  .decision {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--aa-space-2);
    padding: var(--aa-space-2);
    border-radius: var(--aa-radius-md);
  }

  .decision.open {
    background: var(--aa-selected);
  }

  .list :global(button.sentence) {
    width: 100%;
    text-align: left;
    padding: 0;
    font-size: var(--aa-text-md);
    line-height: 1.45;
    color: var(--aa-ink);
    background: transparent;
  }

  .list :global(button.sentence:hover:not(:disabled)) {
    background: transparent;
    text-decoration: underline;
    text-underline-offset: 0.15em;
  }

  .actions {
    display: flex;
    gap: var(--aa-space-2);
    align-items: center;
  }

  * :global(.accept-all) {
    align-self: flex-start;
    color: var(--aa-muted);
  }

  .empty,
  .note {
    margin: 0;
    font-size: var(--aa-text-md);
    line-height: 1.45;
    color: var(--aa-ink);
  }

  .empty {
    color: var(--aa-muted);
  }

  .off,
  .meta {
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
    line-height: 1.45;
    margin: 0;
  }

  .detail {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    min-height: 0;
  }

  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-1);
  }

  .tabs :global(button.active) {
    background: var(--aa-selected);
  }
</style>
