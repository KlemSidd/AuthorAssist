<script lang="ts">
  import MergeHost from "./lib/cm/MergeHost.svelte";
  import { SCENE_PATCH_FIXTURE } from "./lib/cm/merge";

  let log = $state("Open a hunk, or use Accept remaining.");
  let resolved = $state<string | null>(null);
  let rejected = $state(false);

  function onAccept(text: string) {
    rejected = false;
    resolved = text;
    log = `Accepted ${text.length} characters. Later PRs write this via patch_apply.`;
  }

  function onReject() {
    resolved = null;
    rejected = true;
    log = "Rejected. Later PRs call patch_reject without writing.";
  }
</script>

<main>
  <p class="eyebrow">PR 8 fixture</p>
  <h1>Merge harness</h1>
  <p>
    Unified merge view only — no git, no Pi, no patch queue. Original is the live file; proposed is
    the incoming hunks. Per-hunk Accept/Reject come from CodeMirror; the buttons below match the
    patch UI.
  </p>
  <p class={["status", { rejected }]}>{log}</p>

  <MergeHost
    path={SCENE_PATCH_FIXTURE.path}
    original={SCENE_PATCH_FIXTURE.original}
    proposed={SCENE_PATCH_FIXTURE.proposed}
    {onAccept}
    {onReject}
  />

  {#if resolved}
    <h2>Resolved text</h2>
    <pre>{resolved}</pre>
  {/if}
</main>

<style>
  main {
    height: 100%;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 1.5rem 2rem;
    text-align: left;
  }

  h1 {
    margin: 0;
    font-weight: 600;
  }

  h2 {
    margin: 0.5rem 0 0;
    font-size: var(--aa-text-md);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--aa-muted);
  }

  p {
    margin: 0;
    max-width: 46rem;
    color: var(--aa-muted);
  }

  .eyebrow {
    margin: 0;
    font-size: var(--aa-text-xs);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--aa-faint);
  }

  .status {
    color: var(--aa-faint);
  }

  .rejected {
    color: var(--aa-danger);
  }

  pre {
    margin: 0;
    padding: 0.75rem;
    background: var(--aa-paper);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    white-space: pre-wrap;
    font-size: var(--aa-text-sm);
  }
</style>
