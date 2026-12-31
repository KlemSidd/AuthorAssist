<script lang="ts">
  import { syncOutside } from "./syncOutside.svelte";
  import { untrack } from "svelte";
  import { afterDelay } from "./windowClose";
  import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/svelte/select";

  let {
    value,
    options,
    disabled = false,
    ariaLabel,
    onchange,
    ...rest
  }: {
    value: string;
    options: readonly { value: string; label: string }[];
    disabled?: boolean;
    ariaLabel?: string;
    onchange: (value: string) => void;
    /** Other attributes (id, data-testid) reach the trigger. */
    [attribute: string]: unknown;
  } = $props();

  // The list can report the same choice twice before the parent prop updates.
  let sent = untrack(() => value);
  // Open is controlled so the list's own close reaches the store. Choosing an
  // item closes the list under the pointer, and that same click then lands on
  // the trigger and opens the list again.
  let open = $state(false);
  let settling = false;
  syncOutside(() => {
    sent = value;
  });

  const items = $derived(options.map((opt) => ({ value: opt.value, label: opt.label })));
</script>

<Select
  {items}
  {value}
  {disabled}
  bind:open
  presentation="popover"
  onOpenChange={(next, details) => {
    if (next && settling) {
      details.cancel();
      return;
    }
    if (!next && details.reason === "item-press") {
      settling = true;
      afterDelay(0, () => {
        settling = false;
      });
    }
  }}
  onValueChange={(next) => {
    if (typeof next !== "string" || next === sent) {
      return;
    }
    sent = next;
    onchange(next);
  }}
>
  <SelectTrigger {...rest} class="aa-select" aria-label={ariaLabel} data-value={value}>
    <SelectValue />
  </SelectTrigger>
  <SelectContent class="aa-select-pop">
    {#each options as opt (opt.value)}
      <SelectItem value={opt.value} label={opt.label} data-value={opt.value}>{opt.label}</SelectItem>
    {/each}
  </SelectContent>
</Select>
