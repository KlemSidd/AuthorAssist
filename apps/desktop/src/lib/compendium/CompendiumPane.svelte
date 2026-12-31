<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import {
    createMenuController,
    Menu,
    MenuContent,
    MenuItem,
    type MenuContentState,
  } from "@ui-sdk/svelte/menu";
  import { Tree, TreeGroup, TreeItem, TreeItemLabel } from "@ui-sdk/svelte/tree";
  import {
    compendiumCreate,
    compendiumDelete,
    compendiumList,
    formatInvokeError,
    type BookRef,
    type CompendiumMeta,
    type CompendiumRead,
    type InvokeError,
  } from "../ipc";

  let {
    books = [],
    listRev = 0,
    onError,
    selectedId = null,
    selectedName = null,
    onOpen,
    onCreated,
    onDeleted,
    workshopEnabled = false,
    onWorkshop,
    castFill = {},
    castStep = 3,
  }: {
    books?: BookRef[];
    /** Bumps after a Compendium patch is accepted so an open outline reloads. */
    listRev?: number;
    onError?: (err: InvokeError) => void;
    selectedId?: string | null;
    selectedName?: string | null;
    onOpen?: (id: string) => void;
    onCreated?: (sheet: CompendiumRead) => void;
    onDeleted?: (id: string) => void;
    workshopEnabled?: boolean;
    onWorkshop?: (id: string) => void;
    /** Step 3 cast of the open work's plan: how far each sheet is filled in. */
    castFill?: Record<string, "empty" | "partial" | "complete">;
    /** The plan's character step number, for the fill labels. */
    castStep?: number;
  } = $props();

  const FILL_WORDS = $derived({
    empty: "Plan: not started",
    partial: "Plan: some fields empty",
    complete: `Plan: step ${castStep} fields filled`,
  } as const);

  const GROUPS: { type: string; label: string }[] = [
    { type: "character", label: "Characters" },
    { type: "location", label: "Locations" },
    { type: "object", label: "Objects" },
    { type: "lore", label: "Lore" },
  ];

  let entries = $state<CompendiumMeta[]>([]);
  let busy = $state(false);
  const sheetMenu = createMenuController<{ id: string }>();
  let sheetReturn = $state<HTMLElement | null>(null);
  let openTypes = $state<Record<string, boolean>>({
    character: true,
    location: true,
    object: true,
    lore: true,
  });

  const extraTypes = $derived.by(() => {
    const known = new Set(GROUPS.map((g) => g.type));
    const extra = [...new Set(entries.map((e) => e.type).filter((t) => !known.has(t)))];
    extra.sort();
    return extra;
  });

  const groups = $derived([
    ...GROUPS,
    ...extraTypes.map((type) => ({
      type,
      label: type.charAt(0).toUpperCase() + type.slice(1),
    })),
  ]);

  function ofType(type: string): CompendiumMeta[] {
    return entries.filter((e) => e.type === type);
  }

  function indent(depth: number): string {
    return `calc(var(--aa-space-3) + ${depth} * var(--aa-space-4))`;
  }

  function addName(label: string): string {
    return `New ${label.replace(/s$/, "").toLowerCase()}`;
  }

  function knownGroup(type: string): boolean {
    return GROUPS.some((g) => g.type === type);
  }

  function isOpen(type: string): boolean {
    return openTypes[type] !== false;
  }

  function groupValue(type: string): string {
    return `type:${type}`;
  }

  const expandedTypes = $derived(
    groups.filter((group) => isOpen(group.type)).map((group) => groupValue(group.type)),
  );

  /** Clicks on New and Delete sit inside the branch. They must not toggle it. */
  function keepGroup(e: Event) {
    e.preventDefault();
    e.stopPropagation();
  }

  function onGroupsExpanded(next: string[]) {
    const open = new Set(next);
    let changed = false;
    const updated = { ...openTypes };
    for (const group of groups) {
      const want = open.has(groupValue(group.type));
      if ((updated[group.type] !== false) !== want) {
        updated[group.type] = want;
        changed = true;
      }
    }
    if (changed) {
      openTypes = updated;
    }
  }

  function sheetFinalFocus(): HTMLElement {
    if (sheetReturn?.isConnected) {
      return sheetReturn;
    }
    return document.body;
  }

  function openSheetMenu(e: MouseEvent, item: CompendiumMeta) {
    e.preventDefault();
    e.stopPropagation();
    onOpen?.(item.id);
    if (!workshopEnabled) {
      sheetMenu.close();
      return;
    }
    sheetReturn = e.currentTarget instanceof HTMLElement ? e.currentTarget : null;
    void sheetMenu.open({
      payload: { id: item.id },
      anchor: { x: e.clientX, y: e.clientY },
    });
  }

  async function refresh() {
    try {
      entries = await compendiumList();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  export async function createSheet(type: string) {
    await make(type);
  }

  async function make(type: string) {
    const label = GROUPS.find((g) => g.type === type)?.label ?? type;
    const name = window.prompt(`New ${label.replace(/s$/, "").toLowerCase()} name`)?.trim();
    if (!name) {
      return;
    }
    busy = true;
    try {
      const sheet = await compendiumCreate(type, name);
      openTypes = { ...openTypes, [type]: true };
      await refresh();
      if (onCreated) {
        onCreated(sheet);
      } else {
        onOpen?.(sheet.entry.id);
      }
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function remove(item: CompendiumMeta) {
    if (!window.confirm(`Delete Compendium sheet “${item.name}”?`)) {
      return;
    }
    busy = true;
    try {
      await compendiumDelete(item.id);
      await refresh();
      onDeleted?.(item.id);
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  syncOutside(() => {
    void books;
    void listRev;
    void refresh();
  });
</script>

<aside class="nav" id="outline-column" data-testid="compendium-outline">
  {#if entries.length === 0}
    <p class="empty">No sheets yet.</p>
  {/if}

  <Tree
    aria-label="Compendium"
    mode="none"
    current={selectedId}
    expanded={expandedTypes}
    onExpandedChange={onGroupsExpanded}
    onAction={(id) => {
      if (!id.startsWith("type:")) {
        onOpen?.(id);
      }
    }}
  >
    {#each groups as group (group.type)}
      {const kids = $derived(ofType(group.type))}
      {#if kids.length > 0 || knownGroup(group.type)}
        <TreeItem class="nav-label" value={groupValue(group.type)} label={group.label}>
          <TreeItemLabel class="row-label">
            <span class="name">{group.label}</span>
            <span class="count">{kids.length}</span>
          </TreeItemLabel>
          <TreeGroup>
            {#each kids as item (item.id)}
              {const shown = $derived(item.id === selectedId && selectedName ? selectedName : item.name)}
              <div class="sheet">
                <TreeItem
                  class={selectedId === item.id ? "nav-row selected" : "nav-row"}
                  value={item.id}
                  label={shown}
                  oncontextmenu={(e) => openSheetMenu(e, item)}
                >
                  <TreeItemLabel class="row-label">
                    <span class="name">{shown}</span>
                    {#if item.includeInAi === false}
                      <span class="off" aria-hidden="true">AI off</span>
                    {/if}
                    {#if castFill[item.id]}
                      {const fill = $derived(castFill[item.id] ?? "empty")}
                      <span
                        class="fill {fill}"
                        data-testid={`cast-fill-${item.id}`}
                        title={FILL_WORDS[fill]}
                        aria-label={FILL_WORDS[fill]}>{fill === "complete" ? "●" : fill === "partial" ? "◐" : "○"}</span
                      >
                    {/if}
                  </TreeItemLabel>
                </TreeItem>
                <Button
                  class="nav-add del"
                  aria-label="Delete {item.name}"
                  disabled={busy}
                  onclickcapture={(e) => {
                    keepGroup(e);
                    void remove(item);
                  }}>×</Button
                >
              </div>
            {/each}
            {#if knownGroup(group.type)}
              <Button
                class="nav-add"
                style="padding-left: {indent(1)}"
                disabled={busy}
                onclickcapture={(e) => {
                  keepGroup(e);
                  void make(group.type);
                }}
              >
                {addName(group.label)}
              </Button>
            {/if}
          </TreeGroup>
        </TreeItem>
      {/if}
    {/each}
  </Tree>
</aside>

<Menu controller={sheetMenu} presentation="popover">
  <MenuContent class="aa-menu" finalFocus={sheetFinalFocus}>
    {#snippet children(state: MenuContentState<{ id: string }>)}
      {#if state.payload}
        <MenuItem onSelect={() => onWorkshop?.(state.payload?.id ?? "")}>Workshop</MenuItem>
      {/if}
    {/snippet}
  </MenuContent>
</Menu>

<style>
  .nav {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
    background: var(--aa-panel);
    border-right: 1px solid var(--aa-hairline);
    width: min(17rem, 32vw);
    flex: 0 0 auto;
  }

  :global([role="treeitem"].nav-label) {
    width: 100%;
    display: block;
    cursor: pointer;
  }

  .count {
    margin-left: auto;
    font-weight: 400;
  }

  .sheet {
    display: flex;
    align-items: stretch;
  }

  .sheet :global([role="treeitem"].nav-row) {
    flex: 1;
    width: auto;
    min-width: 0;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  * :global(button.del) {
    flex: 0 0 auto;
    width: auto;
    padding: 0 var(--aa-space-2);
  }

  .off {
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
  }

  .empty {
    margin: 0;
    padding: var(--aa-space-3);
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .fill {
    margin-left: auto;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  .fill.complete {
    color: var(--aa-ok);
  }

  .fill.partial {
    color: var(--aa-warning);
  }
</style>
