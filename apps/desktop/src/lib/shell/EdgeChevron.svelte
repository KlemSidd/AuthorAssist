<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  let {
    edge,
    expanded,
    label,
    controls,
    onToggle,
  }: {
    /** Side of the page the panel occupies. The glyph points the way the panel will move. */
    edge: "left" | "right" | "bottom";
    expanded: boolean;
    label: string;
    controls?: string;
    onToggle: () => void;
  } = $props();

  const pointing = $derived(
    edge === "left" ? (expanded ? "left" : "right") : edge === "right" ? (expanded ? "right" : "left") : expanded ? "down" : "up",
  );
</script>

<Button
  class="edge-chevron"
  data-point={pointing}
  aria-expanded={expanded}
  aria-controls={controls}
  aria-label={label}
  onclick={onToggle}
>
  <svg aria-hidden="true" viewBox="0 0 16 16" width="16" height="16">
    <path
      d="M10.2 3.2 5.4 8l4.8 4.8"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  </svg>
</Button>

<style>
  :global(.edge-chevron) {
    width: 1.75rem;
    height: 1.75rem;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--aa-faint);
    flex: 0 0 auto;
  }

  :global(.edge-chevron:hover:not(:disabled)) {
    color: var(--aa-ink);
  }

  :global(.edge-chevron[data-point="right"]) svg {
    transform: rotate(180deg);
  }

  /* A positive turn lifts this left-pointing stroke, so down uses the other way. */
  :global(.edge-chevron[data-point="down"]) svg {
    transform: rotate(-90deg);
  }

  :global(.edge-chevron[data-point="up"]) svg {
    transform: rotate(90deg);
  }

  @media (max-width: 720px) {
    * :global(.edge-chevron) {
      width: 2.4rem;
      height: 2.4rem;
    }
  }
</style>
