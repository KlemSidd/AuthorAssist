<script lang="ts">
  /**
   * What the assistant shows instead of a composer when no model is set up
   * (design § Model access). Keys are entered only in Settings → LLM; this
   * card never shows or takes a secret. A subscription reaches a universe
   * only from the vendor's own app through the MCP server, so the card points
   * there and never offers a vendor sign-in.
   */
  import { Button } from "@ui-sdk/svelte/button";

  let {
    subscriptionRoute = true,
    compact = false,
    onOpenSettings,
  }: {
    /** False on Android, which has no MCP server. */
    subscriptionRoute?: boolean;
    /** The Activity tab: one paragraph and the button. */
    compact?: boolean;
    onOpenSettings?: (pane: string) => void;
  } = $props();
</script>

<section class={["guide", { compact }]} data-testid="model-setup-guide" aria-labelledby="model-setup-title">
  <h2 id="model-setup-title">Set up a model first</h2>
  {#if compact}
    <p>Extract, Check, and Recap run on a model you choose. None is set up on this computer yet.</p>
  {:else}
    <p>The assistant, Extract, and Check run on a model you choose. None is set up on this computer yet.</p>
    <ul>
      <li>
        <strong>An API key</strong> from xAI, Anthropic, OpenAI, Google Gemini, OpenRouter, or Amazon Bedrock.
        The provider bills you for what you use.
      </li>
      <li>
        <strong>A local model</strong> such as Ollama, LM Studio, or llama.cpp, by its address.
        Your text stays on your own network.
      </li>
    </ul>
  {/if}
  <div class="actions">
    <Button class="primary" data-testid="model-setup-open" onclick={() => onOpenSettings?.("llm")}>
      Open Settings → LLM
    </Button>
  </div>
  {#if !compact}
    <p class="meta">Keys stay in this computer's keychain. They never go into your universe or your remotes.</p>
    {#if subscriptionRoute}
      <p class="meta">
        Paying for Claude, ChatGPT, or another plan? A subscription works only from that company's own app,
        which reaches this universe through the MCP server.
        <Button class="link" data-testid="model-setup-connections" onclick={() => onOpenSettings?.("connections")}
          >Settings → MCP server</Button
        >
      </p>
    {/if}
  {/if}
  <p class="meta">This panel updates when you come back from Settings.</p>
</section>

<style>
  .guide {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    max-width: 30rem;
    margin: auto;
    padding: var(--aa-space-4, 1.5rem) var(--aa-space-3);
    line-height: 1.5;
  }

  .guide.compact {
    margin: 0 0 var(--aa-space-3);
    padding: var(--aa-space-3);
    max-width: none;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
  }

  h2 {
    margin: 0;
    font-size: var(--aa-text-lg, 1.1rem);
    font-weight: 600;
  }

  .compact h2 {
    font-size: var(--aa-text-md);
  }

  p,
  ul {
    margin: 0;
  }

  ul {
    padding-left: 1.1rem;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .actions {
    display: flex;
    gap: var(--aa-space-2);
    margin: var(--aa-space-1) 0;
  }

  .meta {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .guide :global(.link) {
    background: none;
    border: none;
    padding: 0;
    text-decoration: underline;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
</style>
