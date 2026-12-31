<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { appearanceState, setAppearance } from "../appearance.svelte";
</script>

<div class="choice" role="group" aria-label="Appearance">
  <Button class={`${appearanceState.current === "dark" ? " on" : ""}`}
    aria-pressed={appearanceState.current === "dark"}
    onclick={() => setAppearance("dark")}>Dark</Button
  >
  <Button class={`${appearanceState.current === "light" ? " on" : ""}`}
    aria-pressed={appearanceState.current === "light"}
    onclick={() => setAppearance("light")}>Light</Button
  >
</div>

<style>
  .choice {
    display: inline-flex;
    gap: var(--aa-space-1);
  }

  * :global(button) {
    color: var(--aa-faint);
    background: transparent;
    padding: 0.2rem 0.55rem;
    font-size: var(--aa-text-xs);
  }

  * :global(button.on) {
    color: var(--aa-ink);
    background: var(--aa-selected);
  }
</style>
