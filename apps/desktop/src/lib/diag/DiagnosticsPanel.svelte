<script lang="ts">
  import { onMount } from "svelte";
  import { diagSnapshot, formatInvokeError, type DiagSnapshot, type InvokeError } from "../ipc";

  let {
    onError,
  }: {
    onError?: (err: InvokeError) => void;
  } = $props();

  let snap = $state<DiagSnapshot | null>(null);

  async function refresh() {
    try {
      snap = await diagSnapshot();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  onMount(() => {
    void refresh();
    const t = setInterval(() => void refresh(), 2500);
    return () => clearInterval(t);
  });
</script>

<section class="diag aa-sheet">
  <p class="aa-lede">Local only. Keys and tokens are redacted. Logs rotate at 5 MB × 3 in app data.</p>
  {#if snap}
    <ul class="metrics">
      <li>Jobs {snap.metrics.jobs} ({snap.metrics.jobMs} ms)</li>
      <li>Apply {snap.metrics.applyOk} ok / {snap.metrics.applyFail} fail</li>
      <li>Sync conflicts {snap.metrics.syncConflicts}</li>
      <li>nwx errors {snap.metrics.nwxErrors}</li>
      <li>MCP calls {snap.metrics.mcpCalls} / errors {snap.metrics.mcpErrors}</li>
    </ul>
    <pre class="log">{snap.lines.length ? snap.lines.join("\n") : "(no log lines yet)"}</pre>
  {/if}
</section>

<style>
  .diag {
    width: min(40rem, 100%);
  }

  .metrics {
    margin: 0;
    padding-left: 1.1rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-ink);
  }

  .log {
    margin: 0;
    max-height: 12rem;
    overflow: auto;
    padding: 0.5rem;
    background: var(--aa-sunken);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    font-size: var(--aa-text-xs);
    white-space: pre-wrap;
    color: var(--aa-muted);
  }
</style>
