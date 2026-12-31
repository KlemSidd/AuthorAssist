<script lang="ts">
  import type { AttributionSource } from "../ipc";
  import { SOURCE_LABELS } from "./sources";

  let {
    shares,
    width = "4rem",
    label = true,
  }: {
    shares: readonly { source: AttributionSource; words: number }[];
    /** CSS width of the bar. */
    width?: string;
    /** Show "72% written here" beside the bar. */
    label?: boolean;
  } = $props();

  const total = $derived(shares.reduce((n, s) => n + s.words, 0));
  const own = $derived(shares.find((s) => s.source === "user")?.words ?? 0);
  const ownPct = $derived(total > 0 ? Math.round((own / total) * 100) : 0);
  const detail = $derived(
    shares
      .map((s) => `${SOURCE_LABELS[s.source]}: ${s.words.toLocaleString("en-US")} (${Math.round((s.words / Math.max(total, 1)) * 100)}%)`)
      .join("\n"),
  );

  const VAR: Record<AttributionSource, string> = {
    user: "--aa-src-user",
    "tooling-llm": "--aa-src-llm",
    paste: "--aa-src-paste",
    imported: "--aa-src-imported",
    compendium: "--aa-src-compendium",
    boilerplate: "--aa-src-boilerplate",
    "tooling-software": "--aa-src-software",
    "tooling-ai-ml": "--aa-src-software",
  };
</script>

{#if total > 0}
  <span class="source-bar" title={detail} data-testid="source-bar">
    <span class="bar" style:width aria-hidden="true">
      {#each shares as s (s.source)}
        <span class="seg" style:flex-grow={s.words} style:background={`var(${VAR[s.source]})`}></span>
      {/each}
    </span>
    {#if label}
      <span class="pct">{ownPct}% written here</span>
    {/if}
  </span>
{/if}

<style>
  .source-bar {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }

  .bar {
    display: inline-flex;
    height: 0.45rem;
    border-radius: 999px;
    overflow: hidden;
    background: var(--aa-hairline);
  }

  .seg {
    flex-basis: 0;
    min-width: 1px;
  }
</style>
