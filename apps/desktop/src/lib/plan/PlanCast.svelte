<script lang="ts">
  /**
   * The character step's page (docs/snowflake-design.md § Plan view).
   * Choosing the step stays in the plan. Opening a name opens that sheet
   * in the Compendium; the step stays selected when the writer comes back.
   */
  import { Button } from "@ui-sdk/svelte/button";
  import type { PlanCastMember } from "../ipc";

  let {
    cast,
    onOpen,
    onCompendium,
  }: {
    cast: PlanCastMember[];
    onOpen: (id: string) => void;
    onCompendium: () => void;
  } = $props();

  const words = {
    empty: "Not started",
    partial: "Some fields empty",
    complete: "Fields filled",
  } as const;
</script>

<section class="cast" data-testid="plan-cast" aria-label="Characters in this step">
  {#if cast.length === 0}
    <p>No characters in this step yet. Add a sheet in the Compendium, then include it in this step.</p>
    <Button class="tool" data-testid="plan-cast-compendium" onclick={onCompendium}>Open the Compendium</Button>
  {:else}
    <ul>
      {#each cast as member (member.id)}
        <li>
          <Button
            class="row"
            data-testid={`plan-cast-${member.id}`}
            disabled={member.missing}
            onclick={() => onOpen(member.id)}
          >
            <span class="name">{member.name}</span>
            <span class="fill">{member.missing ? "Missing" : words[member.fill]}</span>
          </Button>
        </li>
      {/each}
    </ul>
    <p class="hint">Opens this character's sheet. This step stays selected when you come back.</p>
  {/if}
</section>

<style>
  .cast {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: var(--aa-space-4);
    background: var(--aa-paper);
  }

  p {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cast :global(.row) {
    display: flex;
    width: 100%;
    align-items: center;
    gap: var(--aa-space-3);
    padding: 0.45rem 0.6rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-sm);
    background: transparent;
    color: var(--aa-ink);
    text-align: left;
  }

  .name {
    flex: 1;
    min-width: 0;
  }

  .fill {
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  .hint {
    margin-top: var(--aa-space-3);
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }
</style>
