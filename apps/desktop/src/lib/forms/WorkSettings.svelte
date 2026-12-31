<script lang="ts">
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import AaCheck from "../shell/AaCheck.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { onMount } from "svelte";
  import {
    formatInvokeError,
    universeCurrent,
    workGet,
    workSet,
    type InvokeError,
    type LengthScheme,
    type WorkForm,
    type WorkInfo,
    type WorkLevelKind,
    type WorkMeta,
    type BookRef,
  } from "../ipc";
  import { LEVEL_KINDS, NOVEL_LABELS, formName } from "./forms";

  let {
    bookId,
    onClose,
  }: {
    /** The work to edit. Passed in the window URL as `pane`. */
    bookId: string;
    onClose?: () => void;
  } = $props();

  const FORMS: WorkForm[] = [
    "novel",
    "novella",
    "novelette",
    "short-story",
    "flash",
    "serial",
    "collection",
    "custom",
  ];
  const SCHEMES: { value: LengthScheme; label: string }[] = [
    { value: "sfwa", label: "SFWA bands, flash under 1,000 words" },
    { value: "flash-1000", label: "Flash under 1,000 words" },
    { value: "flash-1500", label: "Flash under 1,500 words" },
    { value: "none", label: "No length category" },
  ];
  const SLOT_HELP: Record<WorkLevelKind, string> = {
    group: "Folder under the root",
    title: "Title page or partition (H1). One title page per work.",
    unit: "Numbered unit (H2)",
    scene: "Story-time slot (H3)",
    section: "Section (H4)",
  };

  let info = $state<WorkInfo | null>(null);
  let books = $state<BookRef[]>([]);
  let addPick = $state("");
  let draft = $state<WorkMeta | null>(null);
  let title = $state("");
  let busy = $state(false);
  let error = $state<InvokeError | null>(null);
  let saved = $state(false);

  const readOnly = $derived(info ? !info.editable : true);

  onMount(() => {
    void load();
  });

  async function load() {
    error = null;
    try {
      const uni = await universeCurrent();
      title = uni?.universe.books.find((book) => book.id === bookId)?.title ?? bookId;
      books = uni?.universe.books ?? [];
      info = await workGet(bookId);
      // Keep every key the record has, including ones this build does not know.
      draft = structuredClone($state.snapshot(info.work)) as WorkMeta;
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function setLabel(kind: WorkLevelKind, value: string) {
    if (draft) {
      draft.levels[kind].label = value;
    }
  }

  function setUse(kind: WorkLevelKind, value: boolean) {
    if (draft) {
      draft.levels[kind].use = value;
    }
  }

  const compiled = $derived(
    !!draft &&
      draft.form === "collection" &&
      (draft.collectionKind === "compiled" || draft.members.length > 0),
  );
  /** Works a compiled collection may list: not itself, not already listed. */
  const addable = $derived(
    books.filter((b) => b.id !== bookId && !(draft?.members ?? []).some((m) => m.bookId === b.id)),
  );

  function bookTitle(id: string): string {
    return books.find((b) => b.id === id)?.title ?? `${id} (missing)`;
  }

  function addMember() {
    if (!draft || !addPick) {
      return;
    }
    draft.members = [...draft.members, { bookId: addPick }];
    addPick = "";
  }

  function moveMember(i: number, delta: -1 | 1) {
    if (!draft) {
      return;
    }
    const list = [...draft.members];
    const to = i + delta;
    if (to < 0 || to >= list.length) {
      return;
    }
    const [row] = list.splice(i, 1);
    if (row) {
      list.splice(to, 0, row);
    }
    draft.members = list;
  }

  function removeMember(i: number) {
    if (!draft) {
      return;
    }
    draft.members = draft.members.filter((_, j) => j !== i);
  }

  function parseTarget(value: string): number | null {
    const n = Number(value.replace(/[,\s]/g, ""));
    return Number.isFinite(n) && n > 0 ? Math.round(n) : null;
  }

  const labelProblem = $derived.by(() => {
    if (!draft) {
      return null;
    }
    for (const kind of LEVEL_KINDS) {
      const label = draft.levels[kind].label.trim();
      if (!label) {
        return `${NOVEL_LABELS[kind]} needs a label.`;
      }
      if ([...label].length > 40) {
        return `${NOVEL_LABELS[kind]} label is longer than 40 characters.`;
      }
    }
    return null;
  });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!draft || readOnly || labelProblem) {
      return;
    }
    busy = true;
    error = null;
    saved = false;
    try {
      info = await workSet(bookId, $state.snapshot(draft) as WorkMeta);
      draft = structuredClone($state.snapshot(info.work)) as WorkMeta;
      saved = true;
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="work-settings aa-pane" data-testid="work-settings">
  <header>
    <h1>Work settings</h1>
    <p class="aa-lede">
      {title}. Labels are only words: an H3 is always the story-time slot. Changing the form does not
      move anything in the outline.
    </p>
    {#if onClose}
      <Button class="tool" onclick={() => onClose?.()}>Close</Button>
    {/if}
  </header>

  {#if error}
    <p class="alert" role="alert">{error.message}</p>
  {/if}

  {#if draft && info}
    <form onsubmit={save}>
      {#if !info.stored}
        <p class="note">This work has no work.json yet. It is a novel. Saving creates the file.</p>
      {/if}
      {#if readOnly}
        <p class="note">Read-only on this device.</p>
      {/if}
      <fieldset disabled={readOnly || busy}>
        <label>
          Form
          <ChoiceSelect
            value={draft.form}
            data-testid="work-form"
            options={FORMS.map((form) => ({ value: form, label: formName(form) }))}
            onchange={(next) => {
              if (draft) draft.form = next as WorkForm;
            }}
          />
        </label>

        <table class="levels">
          <thead>
            <tr><th>Level</th><th>Label</th><th>Use</th></tr>
          </thead>
          <tbody>
            {#each LEVEL_KINDS as kind (kind)}
              <tr>
                <td title={SLOT_HELP[kind]}>{SLOT_HELP[kind]}</td>
                <td>
                  <Input
                    value={draft.levels[kind].label}
                    maxlength={40}
                    aria-label={`${NOVEL_LABELS[kind]} label`}
                    data-testid={`work-label-${kind}`}
                    oninput={(e) => setLabel(kind, e.currentTarget.value)}
                  />
                </td>
                <td>
                  <AaCheck
                    checked={draft.levels[kind].use}
                    aria-label={`Use ${NOVEL_LABELS[kind]}`}
                    onToggle={(next) => setUse(kind, next)}
                  />
                </td>
              </tr>
            {/each}
          </tbody>
        </table>

        <label class="inline">
          <AaCheck
            checked={draft.levels.unit.numbered === true}
            onToggle={(next) => {
              if (draft) draft.levels.unit.numbered = next;
            }}
          />
          Number {draft.levels.unit.label.trim() || "units"} by release order
        </label>

        {#if draft.form === "collection"}
          <label>
            Collection
            <ChoiceSelect
              value={draft.collectionKind ?? "written-as-one"}
              data-testid="work-collection-kind"
              options={[
                { value: "written-as-one", label: "Written as one (a folder per story)" },
                { value: "compiled", label: "Compiled (lists works you already have)" },
              ]}
              onchange={(next) => {
                if (draft) draft.collectionKind = next === "compiled" ? "compiled" : "written-as-one";
              }}
            />
          </label>
        {/if}
        {#if compiled}
          <fieldset class="members" data-testid="work-members">
            <legend>Members, in order</legend>
            <p class="note">Each member is read in place. No text is copied. A member's byline is the collection's.</p>
            {#each draft.members as member, i (member.bookId)}
              <div class="member">
                <span class="member-title">{bookTitle(member.bookId)}</span>
                <Input
                  placeholder="Title in this collection"
                  aria-label={`Title for ${bookTitle(member.bookId)}`}
                  value={member.titleOverride ?? ""}
                  oninput={(e) => {
                    if (draft) {
                      const next = [...draft.members];
                      const row = next[i];
                      if (row) {
                        next[i] = { ...row, titleOverride: e.currentTarget.value || null };
                        draft.members = next;
                      }
                    }
                  }}
                />
                <Button class="tool" aria-label="Move earlier" onclick={() => moveMember(i, -1)}>↑</Button>
                <Button class="tool" aria-label="Move later" onclick={() => moveMember(i, 1)}>↓</Button>
                <Button class="tool" onclick={() => removeMember(i)}>Remove</Button>
              </div>
            {/each}
            {#if addable.length > 0}
              <div class="member">
                <ChoiceSelect
                  value={addPick}
                  ariaLabel="Add a member"
                  data-testid="work-member-add"
                  options={[
                    { value: "", label: "Add a work…" },
                    ...addable.map((b) => ({ value: b.id, label: b.title })),
                  ]}
                  onchange={(next) => (addPick = next)}
                />
                <Button class="tool" disabled={!addPick} onclick={addMember}>Add</Button>
              </div>
            {/if}
          </fieldset>
        {/if}

        {#if draft.form === "serial"}
          <label>
            Finished book order
            <ChoiceSelect
              value={draft.omnibusOrder ?? "release"}
              data-testid="work-omnibus-order"
              options={[
                { value: "release", label: "Release order (as readers got it)" },
                { value: "story", label: "Story order (as the outline runs)" },
              ]}
              onchange={(next) => {
                if (draft) draft.omnibusOrder = next === "story" ? "story" : null;
              }}
            />
          </label>
        {/if}

        <label>
          Length category
          <ChoiceSelect
            value={draft.lengthScheme}
            options={SCHEMES.map((row) => ({ value: row.value, label: row.label }))}
            onchange={(next) => {
              if (draft) draft.lengthScheme = next as LengthScheme;
            }}
          />
        </label>

        <label>
          Target words for the work
          <Input
            inputmode="numeric"
            value={String(draft.targetWords ?? "")}
            data-testid="work-target"
            oninput={(e) => {
              if (draft) draft.targetWords = parseTarget(e.currentTarget.value);
            }}
          />
        </label>
      </fieldset>

      {#if labelProblem}
        <p class="alert" role="alert">{labelProblem}</p>
      {/if}
      {#if saved}
        <p class="note" role="status">Saved.</p>
      {/if}
      <div class="aa-actions">
        <Button type="submit" class="primary" disabled={readOnly || busy || !!labelProblem}>Save</Button>
      </div>
    </form>
  {:else if !error}
    <p class="note">Loading…</p>
  {/if}
</section>

<style>
  form,
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    margin: 0;
    padding: 0;
    border: 0;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  label.inline {
    flex-direction: row;
    align-items: center;
  }

  * :global(input),
  * :global(.aa-select) {
    font: inherit;
    color: var(--aa-ink);
    background: var(--aa-panel);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.35em 0.5em;
  }

  .levels {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--aa-text-sm);
  }

  .levels th {
    text-align: left;
    color: var(--aa-faint);
    font-weight: normal;
  }

  .levels td {
    padding: 0.2rem 0.3rem 0.2rem 0;
    color: var(--aa-muted);
  }

  .levels :global(input:not([type="checkbox"])) {
    width: 100%;
  }

  .members {
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.5rem;
  }

  .member {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    align-items: center;
  }

  .member-title {
    flex: 1 1 8rem;
    font-size: var(--aa-text-sm);
  }

  .note {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .alert {
    margin: 0;
    color: var(--aa-danger);
    font-size: var(--aa-text-sm);
  }
</style>
