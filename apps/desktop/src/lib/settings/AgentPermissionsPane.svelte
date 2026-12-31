<script lang="ts">
  /**
   * Settings → Agent permissions (docs/agent-grants-design.md). What AI agents
   * may do in each area: the Assistant panel and MCP connections each have a
   * level, for every universe, one universe, or one work. The most specific
   * setting wins. Stored in app-data, never in the universe.
   */
  import { onMount } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import {
    agentGrantsGet,
    agentGrantsSet,
    formatInvokeError,
    settingsProviderStatus,
    universeCurrent,
    universeListRecents,
    type InvokeError,
    type LibraryCaseDto,
  } from "../ipc";
  import type { AgentGrantsView, AgentLevel, AgentSurface, GrantStore, SurfaceGrants } from "../ipc.gen";
  import { flags, refreshFlags } from "../flags.svelte";
  import {
    allOff,
    allToRead,
    areaText,
    cell,
    cleared,
    EVERY,
    INHERIT,
    levelName,
    ownScopes,
    sameScope,
    savedAt,
    universeRows,
    withLevel,
    type Scope,
    type UniverseRow,
  } from "./grants";

  let {
    onError,
    onNavigate,
  }: {
    onError?: (err: InvokeError) => void;
    onNavigate?: (pane: "connections" | "outside") => void;
  } = $props();

  const SURFACES: { id: AgentSurface; name: string }[] = [
    { id: "panel", name: "Assistant panel" },
    { id: "mcp", name: "MCP connections" },
  ];

  let view = $state.raw<AgentGrantsView | null>(null);
  let cases = $state.raw<LibraryCaseDto[]>([]);
  let open = $state.raw<UniverseRow | null>(null);
  let loaded = $state(false);
  /** False on a device that cannot run the MCP server (Android). */
  let mcpAvailable = $state(true);
  let kind = $state<Scope["kind"]>("every");
  let universe = $state("");
  let work = $state("");
  let message = $state("");
  /** Redraws the choices after a failed save, so the same one can be picked again. */
  let failures = $state(0);

  const rows = $derived(universeRows(view, cases, open));
  const row = $derived(rows.find((item) => item.id === universe));
  const scope = $derived<Scope | null>(
    kind === "every"
      ? EVERY
      : !row
        ? null
        : kind === "universe"
          ? { kind, universe: row.id }
          : row.works.some((item) => item.id === work)
            ? { kind, universe: row.id, work }
            : null,
  );
  const others = $derived(view ? ownScopes(view).filter((item) => !scope || !sameScope(item, scope)) : []);
  const damaged = $derived(view ? SURFACES.filter((surface) => view?.[surface.id].problem) : []);

  function fail(err: unknown) {
    onError?.(formatInvokeError(err));
  }

  async function load() {
    try {
      view = await agentGrantsGet();
      await refreshFlags();
    } catch (err) {
      fail(err);
    }
    try {
      cases = await universeListRecents();
    } catch (err) {
      fail(err);
    }
    try {
      const { universe: current } = await universeCurrent();
      open = { id: current.id, name: current.name, works: current.books.map((book) => ({ id: book.id, title: book.title })) };
    } catch {
      // No universe is open.
    }
    try {
      mcpAvailable = (await settingsProviderStatus()).mcpAvailable !== false;
    } catch {
      // The note about this device is left out.
    }
    if (universe === "") universe = rows[0]?.id ?? "";
    loaded = true;
  }

  onMount(() => {
    void load();
  });

  /** Saves run one after another, each on what the one before it left. */
  let queue: Promise<void> = Promise.resolve();

  function save(surface: AgentSurface, change: (side: SurfaceGrants) => GrantStore | null, done: string) {
    queue = queue.then(async () => {
      const store = view && change(view[surface]);
      if (!store) return;
      try {
        view = await agentGrantsSet(surface, store);
        // Clearing a universe or work that is gone takes it off the list.
        if (!scope) kind = "every";
        message = `Saved. ${done}`;
      } catch (err) {
        message = "";
        fail(err);
        failures += 1;
      }
    });
  }

  function pick(surface: (typeof SURFACES)[number], at: Scope, area: string, value: string) {
    const level = value === INHERIT ? null : (value as AgentLevel);
    save(
      surface.id,
      (side) => withLevel(side.grants, at, area, level),
      `${areaText(area).name}, ${surface.name}: ${level ? levelName(level) : "uses the settings above"}.`,
    );
  }

  function go(to: Scope) {
    kind = to.kind;
    if (to.kind !== "every") universe = to.universe;
    if (to.kind === "work") work = to.work;
    message = "";
  }

  function scopeName(item: Scope): string {
    if (item.kind === "every") return "Every universe";
    const found = rows.find((candidate) => candidate.id === item.universe);
    if (item.kind === "universe") return found?.name ?? item.universe;
    return `${found?.works.find((candidate) => candidate.id === item.work)?.title ?? item.work}, in ${found?.name ?? item.universe}`;
  }
</script>

<div class="permissions" data-testid="agent-permissions">
  <h2>Agent permissions</h2>
  <p class="aa-lede">
    Choose what AI agents may do. The <strong>Assistant panel</strong> is the AI inside AuthorAssist.
    <strong>MCP connections</strong> are outside AI apps, such as Claude Desktop, that you connect yourself.
  </p>

  <dl class="levels">
    <dt>Off</dt>
    <dd>The agent cannot use this area.</dd>
    <dt>Read</dt>
    <dd>The agent can look. It changes nothing.</dd>
    <dt>Propose</dt>
    <dd>The agent can suggest changes. They wait in your Inbox until you accept them.</dd>
    <dt>Act</dt>
    <dd>The agent can make changes at once. Each area says what that covers.</dd>
  </dl>

  {#if view && damaged.length > 0}
    {const which = $derived(damaged.length === 1 ? damaged[0] : undefined)}
    <section class="notice" aria-label="Permissions file problem" data-testid="agent-problem">
      <p>
        <strong>{which ? `Every permission for ${which.id === "panel" ? "the " : ""}${which.name} is Off.` : "Every permission is Off."}</strong>
        AuthorAssist could not read its permissions file, so it turned {which ? "these" : "everything"} off to be safe.
      </p>
      <p>
        Choose a level for each area you want to turn on. Your first choice repairs the file. Every area you do not
        choose stays Off.
        {#if view.panel.problem}The Assistant panel can still read your universe to answer you.{/if}
      </p>
      <p class="detail">{view[damaged[0]!.id].problem}</p>
    </section>
  {/if}

  {#if view && loaded}
    <section class="where" aria-label="Where these settings apply">
      <div class="aa-field">
        <span>Settings for</span>
        <ChoiceSelect
          value={kind}
          ariaLabel="Settings for"
          options={[
            { value: "every", label: "Every universe" },
            { value: "universe", label: "One universe" },
            { value: "work", label: "One work" },
          ]}
          data-testid="agent-scope"
          onchange={(next) => {
            kind = next as Scope["kind"];
            message = "";
          }}
        />
      </div>
      {#if kind !== "every" && rows.length > 0}
        <div class="aa-field">
          <span>Universe</span>
          <ChoiceSelect
            value={universe}
            ariaLabel="Universe"
            options={rows.map((item) => ({ value: item.id, label: item.name }))}
            data-testid="agent-universe"
            onchange={(next) => {
              universe = next;
              work = "";
              message = "";
            }}
          />
        </div>
      {/if}
      {#if kind === "work" && row && row.works.length > 0}
        <div class="aa-field">
          <span>Work</span>
          <ChoiceSelect
            value={row.works.some((item) => item.id === work) ? work : ""}
            ariaLabel="Work"
            options={[
              { value: "", label: "Choose a work" },
              ...row.works.map((item) => ({ value: item.id, label: item.title })),
            ]}
            data-testid="agent-work"
            onchange={(next) => {
              work = next;
              message = "";
            }}
          />
        </div>
      {/if}
    </section>

    {#if kind !== "every"}
      <p class="note" data-testid="agent-scope-note">
        {#if rows.length === 0}
          There are no universes yet. Create or open one in the Library to give it its own settings.
        {:else if kind === "work" && row && row.works.length === 0}
          This universe has no works yet, so there is nothing to set here.
        {:else if kind === "work" && !scope}
          Choose a work to see its settings.
        {:else if kind === "work"}
          An area you do not set here uses the settings above it: the universe's, then every universe's.
        {:else}
          An area you do not set here uses the settings above it: every universe's. A work can have its own.
        {/if}
      </p>
    {/if}
    {#if others.length > 0}
      <div class="note" data-testid="agent-own">
        <p id="agent-own-title">
          {kind === "every" ? "These have their own settings, which win over the ones here:" : "Also with their own settings:"}
        </p>
        <ul aria-labelledby="agent-own-title">
          {#each others as item (JSON.stringify(item))}
            <li><Button class="link" onclick={() => go(item)}>{scopeName(item)}</Button></li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if !mcpAvailable}
      <p class="note" data-testid="agent-mcp-off">
        Outside apps cannot connect on this device, so the MCP connections column does nothing here.
      </p>
    {:else if !flags.mcpServer}
      <p class="note" data-testid="agent-mcp-off">
        The MCP server is off, so no outside app can connect. The MCP connections column applies when you turn it on in
        <Button class="link" onclick={() => onNavigate?.("connections")}>MCP server</Button>.
      </p>
    {/if}

    <p class="status" role="status" data-testid="agent-status">{message}</p>
    {#if scope}
      {#key `${failures} ${JSON.stringify(scope)}`}
        {@render table(view, scope)}
      {/key}
    {/if}
  {/if}

  <p class="note">
    In a chat, the switch under the message box can lower the level for one message. It never raises it. No setting here
    gives an agent your keys, files outside the universe, or control of a work's form, release dates, or collection
    members.
  </p>
</div>

{#snippet table(data: AgentGrantsView, at: Scope)}
  <div class="table">
    <div class="row head">
      <span>Area</span>
      {#each SURFACES as surface (surface.id)}<span>{surface.name}</span>{/each}
    </div>
    <div class="row" role="group" aria-label="All areas">
      <div>
        <p class="name">All areas</p>
        <p class="help">An area that is Off stays Off.</p>
      </div>
      {#each SURFACES as surface (surface.id)}
        {const side = $derived(data[surface.id])}
        <div class="cell">
          <span class="surface">{surface.name}</span>
          <Button
            class="tool"
            focusableWhenDisabled
            disabled={!allToRead(side, at)}
            aria-label={`Set all to Read, ${surface.name}`}
            data-testid={`agent-read-${surface.id}`}
            onclick={() => save(surface.id, (now) => allToRead(now, at), `${surface.name}: nothing is above Read.`)}
          >
            Set all to Read
          </Button>
          {#if at.kind !== "every"}
            <Button
              class="tool"
              focusableWhenDisabled
              disabled={Object.keys(savedAt(side.grants, at)).length === 0}
              aria-label={`Use the settings above, ${surface.name}`}
              data-testid={`agent-clear-${surface.id}`}
              onclick={() =>
                save(surface.id, (now) => cleared(now.grants, at), `${surface.name}: every area uses the settings above.`)}
            >
              Use the settings above
            </Button>
          {/if}
          {#if at.kind === "every" && !side.problem && allOff(side)}
            <p class="help warn">Every area is Off. Choose a level below to turn one on.</p>
          {/if}
        </div>
      {/each}
    </div>
    {#each data.areas as area (area)}
      {const text = $derived(areaText(area))}
      <div class="row" role="group" aria-label={text.name} data-testid={`agent-area-${area}`}>
        <div>
          <p class="name">{text.name}</p>
          <div id={`agent-help-${area}`}>
            <p class="help">{text.help}</p>
            {#if text.act}<p class="help"><strong>Act:</strong> {text.act}</p>{/if}
          </div>
        </div>
        {#each SURFACES as surface (surface.id)}
          {const side = $derived(data[surface.id])}
          {const shown = $derived(cell(side, at, area))}
          <div class="cell" data-testid={`agent-${surface.id}-${area}`}>
            <span class="surface">{surface.name}</span>
            {#if shown.kind === "none"}
              <span class="fixed faint">Not available</span>
            {:else if shown.kind === "fixed"}
              <span class="fixed">{levelName(shown.level)}</span>
            {:else if shown.kind === "universe"}
              <span class="fixed">{levelName(shown.level)}</span>
              <p class="help">Set for the whole universe.</p>
            {:else}
              <ChoiceSelect
                value={shown.value}
                ariaLabel={`${text.name}, ${surface.name}`}
                aria-describedby={`agent-help-${area}`}
                options={shown.options}
                onchange={(next) => pick(surface, at, area, next)}
              />
              {#if shown.damaged && !side.problem}
                <p class="help warn">Turned off because the permissions file was damaged.</p>
              {/if}
            {/if}
          </div>
        {/each}
      </div>
    {/each}
    <div class="row wide">
      <p class="name">Selection rewrite</p>
      <p class="fixed">You always apply it. An agent never does.</p>
    </div>
    <div class="row wide">
      <p class="name">Outside tools</p>
      <p class="fixed">
        Set for each server in <Button class="link" onclick={() => onNavigate?.("outside")}>Outside tools</Button>.
      </p>
    </div>
  </div>
{/snippet}

<style>
  .permissions {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-4);
    width: min(52rem, 100%);
  }

  h2,
  p {
    margin: 0;
  }

  h2 {
    font-size: var(--aa-text-lg);
    font-weight: 600;
  }

  .levels {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--aa-space-1) var(--aa-space-3);
    margin: 0;
    font-size: var(--aa-text-sm);
  }

  .levels dt {
    font-weight: 600;
  }

  .levels dd {
    margin: 0;
    color: var(--aa-muted);
  }

  .notice {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding: var(--aa-space-3);
    border: 1px solid var(--aa-warning);
    border-radius: var(--aa-radius-md);
    font-size: var(--aa-text-sm);
  }

  .detail {
    color: var(--aa-muted);
    font-size: var(--aa-text-xs);
    overflow-wrap: anywhere;
  }

  .where {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--aa-space-3);
  }

  .note,
  .status {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  /* Keeps its line, so the table does not move when a save is confirmed. */
  .status {
    min-height: 1.5em;
  }

  .note ul {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-1) var(--aa-space-4);
    margin: var(--aa-space-1) 0 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr) minmax(0, 1fr);
    gap: var(--aa-space-2) var(--aa-space-4);
    align-items: start;
    padding: var(--aa-space-3) 0;
    border-top: 1px solid var(--aa-hairline);
  }

  .row.wide .fixed {
    grid-column: span 2;
    padding: 0;
  }

  .row.head {
    padding: 0 0 var(--aa-space-2);
    border-top: none;
    font-size: var(--aa-text-sm);
    font-weight: 600;
    color: var(--aa-muted);
  }

  .name {
    font-size: var(--aa-text-md);
    font-weight: 600;
  }

  .help {
    margin-top: var(--aa-space-1);
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .help.warn {
    color: var(--aa-warning);
  }

  .cell {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--aa-space-1);
    min-width: 0;
  }

  .surface {
    display: none;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .fixed {
    padding: 0.4rem 0;
    font-size: var(--aa-text-sm);
  }

  .faint {
    color: var(--aa-muted);
  }

  .permissions :global(button.link) {
    padding: 0;
    border: 0;
    background: none;
    color: var(--aa-accent);
    font: inherit;
    text-align: left;
    text-decoration: underline;
    cursor: pointer;
  }

  .cell :global(button.tool) {
    border: 1px solid var(--aa-hairline);
  }

  .cell :global(button[aria-disabled="true"]) {
    opacity: 0.45;
    cursor: default;
  }

  @media (max-width: 720px) {
    .where,
    .row {
      grid-template-columns: minmax(0, 1fr);
    }

    .row.wide .fixed {
      grid-column: auto;
    }

    .cell {
      display: grid;
      grid-template-columns: 8rem minmax(0, 1fr);
      align-items: center;
    }

    .cell > :global(:not(.surface)) {
      grid-column: 2;
    }

    .row.head {
      display: none;
    }

    .surface {
      display: block;
    }
  }
</style>
