<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { EditorView } from "@codemirror/view";
  import { onMount } from "svelte";
  import {
    acceptRemaining,
    chunksOf,
    isMergeUserEvent,
    mergeExtensions,
    resolvedText,
  } from "./merge";
  import { noBrowserSpellcheck } from "./spell";

  let {
    original,
    proposed,
    path = "",
    onAccept,
    onReject,
    onLive,
    fileActions = true,
  }: {
    original: string;
    proposed: string;
    path?: string;
    onAccept?: (text: string) => void;
    onReject?: () => void;
    onLive?: (text: string) => void;
    fileActions?: boolean;
  } = $props();

  let host = $state<HTMLDivElement | undefined>(undefined);
  let view: EditorView | null = null;
  let remaining = $state(0);
  let lastEvent = $state("");

  function refreshCount() {
    if (!view) {
      remaining = 0;
      return;
    }
    remaining = chunksOf(view.state).length;
  }

  function mountView() {
    if (!host) {
      return;
    }
    view?.destroy();
    view = new EditorView({
      parent: host,
      doc: proposed,
      extensions: [
        ...mergeExtensions(original),
        noBrowserSpellcheck,
        EditorView.updateListener.of((update) => {
          for (const tr of update.transactions) {
            if (isMergeUserEvent(tr)) {
              lastEvent = tr.isUserEvent("accept") ? "accept" : "revert";
            }
          }
          if (update.docChanged || update.transactions.length > 0) {
            refreshCount();
            onLive?.(resolvedText(view!));
          }
        }),
      ],
    });
    refreshCount();
    onLive?.(resolvedText(view));
  }

  function acceptRest() {
    if (!view) {
      return;
    }
    acceptRemaining(view);
    refreshCount();
    onLive?.(resolvedText(view));
  }

  function acceptFile() {
    if (!view) {
      return;
    }
    acceptRemaining(view);
    refreshCount();
    onAccept?.(resolvedText(view));
  }

  onMount(() => {
    mountView();
    return () => {
      view?.destroy();
      view = null;
    };
  });
</script>

<div class="merge">
  {#if path && fileActions}
    <p class="path">{path}</p>
  {/if}
  <div class="row">
    {#if fileActions}
      <Button class="primary" onclick={acceptFile}>Accept</Button>
      <Button onclick={() => onReject?.()}>Reject</Button>
    {/if}
    <Button onclick={acceptRest}>Accept remaining</Button>
    <span class="count">{remaining} hunk{remaining === 1 ? "" : "s"} remaining</span>
    {#if lastEvent}
      <span class="event">last: {lastEvent}</span>
    {/if}
  </div>
  <div class="cm-host" bind:this={host}></div>
</div>

<style>
  .merge {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    min-height: 0;
    height: 100%;
  }

  .path {
    margin: 0;
    font-size: var(--aa-text-sm);
    word-break: break-all;
    color: var(--aa-faint);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    align-items: center;
  }

  .count,
  .event {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .cm-host {
    flex: 1;
    min-height: 16rem;
    overflow: hidden;
    text-align: left;
  }

  .cm-host :global(.cm-editor) {
    height: 100%;
  }

  .row :global(button) {
    padding: 0.4em 0.75em;
    font-size: var(--aa-text-sm);
  }
</style>
