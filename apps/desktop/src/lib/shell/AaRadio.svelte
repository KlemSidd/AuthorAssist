<script lang="ts">
  import { Radio, RadioIndicator } from "@ui-sdk/svelte/radio";

  // One choice in an SDK RadioGroup. Other attributes (data-testid) reach the radio element.
  let {
    value,
    disabled = false,
    class: extra = "",
    ...rest
  }: {
    value: string;
    disabled?: boolean;
    class?: string;
    [attribute: string]: unknown;
  } = $props();
</script>

<Radio {...rest} class={extra ? `aa-radio ${extra}` : "aa-radio"} {value} {disabled}>
  <RadioIndicator class="aa-radio-dot" aria-hidden="true" />
</Radio>
