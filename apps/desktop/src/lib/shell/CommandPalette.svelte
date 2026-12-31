<script lang="ts">
  import {
    Command,
    CommandEmpty,
    CommandGroup,
    CommandGroupLabel,
    CommandInput,
    CommandItem,
    CommandList,
    CommandShortcut,
  } from "@ui-sdk/svelte/command";
  import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from "@ui-sdk/svelte/dialog";

  export type PaletteCommand = {
    id: string;
    label: string;
    group: string;
    disabled?: boolean;
    /** Chord from the shortcut map, in the SDK `mod+k` form. */
    shortcut?: string;
  };

  let {
    open = $bindable(false),
    commands,
    finalFocus,
    onRun,
  }: {
    open?: boolean;
    commands: PaletteCommand[];
    finalFocus: () => HTMLElement;
    onRun: (id: string) => void;
  } = $props();

  const groups = $derived.by(() => {
    const seen: string[] = [];
    for (const command of commands) {
      if (!seen.includes(command.group)) {
        seen.push(command.group);
      }
    }
    return seen;
  });
</script>

<Dialog bind:open presentation="dialog">
  <DialogBackdrop class="aa-palette-backdrop" />
  <DialogContent class="aa-palette" data-testid="command-palette" {finalFocus}>
    <DialogTitle class="aa-palette-title">Command palette</DialogTitle>
    <Command onAction={(value) => onRun(value)}>
      <CommandInput aria-label="Search commands" placeholder="Type a command or search…" />
      <CommandEmpty class="aa-palette-empty">No commands found.</CommandEmpty>
      <CommandList>
        {#each groups as group (group)}
          <CommandGroup>
            <CommandGroupLabel class="aa-palette-label">{group}</CommandGroupLabel>
            {#each commands.filter((command) => command.group === group) as command (command.id)}
              <CommandItem
                value={command.id}
                label={command.label}
                disabled={command.disabled}
                shortcut={command.shortcut}
              >
                <span>{command.label}</span>
                {#if command.shortcut}
                  <CommandShortcut />
                {/if}
              </CommandItem>
            {/each}
          </CommandGroup>
        {/each}
      </CommandList>
    </Command>
  </DialogContent>
</Dialog>
