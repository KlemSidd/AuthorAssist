<script lang="ts">
  import { Checkbox, CheckboxIndicator } from "@ui-sdk/svelte/checkbox";

  // Other attributes (id, aria-label, data-testid) reach the checkbox element.
  let {
    checked = $bindable(false),
    disabled = false,
    class: extra = "",
    onToggle,
    ...rest
  }: {
    checked?: boolean;
    disabled?: boolean;
    class?: string;
    onToggle?: (checked: boolean) => void;
    [attribute: string]: unknown;
  } = $props();
</script>

<Checkbox
  {...rest}
  class={extra ? `aa-check ${extra}` : "aa-check"}
  bind:checked={
    () => checked,
    (next) => {
      if (typeof next === "boolean") {
        checked = next;
        onToggle?.(next);
      }
    }
  }
  {disabled}
>
  <CheckboxIndicator aria-hidden="true">✓</CheckboxIndicator>
</Checkbox>
