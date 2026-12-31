<script lang="ts">
  /**
   * Settings → Settings file (#678). Carry your own choices to another
   * computer in one file, without keys. Import shows what it would do first,
   * and changes nothing until you say so.
   */
  import { onMount } from "svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import AaCheck from "../shell/AaCheck.svelte";
  import { canPickFolder } from "../shell/folderPicker";
  import {
    formatInvokeError,
    settingsFileExport,
    settingsFileImport,
    settingsFilePreview,
    settingsFileSummary,
    type InvokeError,
    type SettingsEffect,
    type SettingsFilePreview,
    type SettingsFileSummary,
    type SettingsImportResult,
    type SettingsSection,
  } from "../ipc";

  const filters = [{ name: "Settings file", extensions: ["json"] }];
  const sections: { id: SettingsSection; label: string }[] = [
    { id: "methods", label: "Planning methods" },
    { id: "models", label: "Models" },
    { id: "backup", label: "S3 backup" },
    { id: "contact", label: "Contact details" },
  ];
  const effects: Record<SettingsEffect, string> = {
    add: "Add",
    change: "Change",
    same: "No change",
    skip: "Not imported",
  };
  const supported = canPickFolder();

  let summary = $state<SettingsFileSummary | null>(null);
  let withContact = $state(false);
  let busy = $state(false);
  let error = $state<InvokeError | null>(null);
  let exported = $state("");
  let src = $state("");
  let preview = $state<SettingsFilePreview | null>(null);
  let off = $state<SettingsSection[]>([]);
  let result = $state<SettingsImportResult | null>(null);

  const nothing = $derived(
    !!summary &&
      !summary.methods.length &&
      !summary.models.length &&
      !summary.backup &&
      !(summary.hasContact && withContact),
  );
  const shown = $derived(
    sections
      .map((s) => ({ ...s, rows: preview?.changes.filter((c) => c.section === s.id) ?? [] }))
      .filter((s) => s.rows.length > 0),
  );
  const changing = (rows: { effect: SettingsEffect }[]) =>
    rows.some((r) => r.effect === "add" || r.effect === "change");
  const wanted = $derived(
    shown.filter((s) => changing(s.rows) && !off.includes(s.id)).map((s) => s.id),
  );

  async function refresh() {
    summary = await settingsFileSummary();
  }

  async function attempt(work: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await work();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    if (supported) void attempt(refresh);
  });

  function exportFile() {
    return attempt(async () => {
      exported = "";
      const dest = await save({
        title: "Export settings",
        defaultPath: "authorassist-settings.json",
        filters,
      });
      if (dest) exported = await settingsFileExport(dest, withContact);
    });
  }

  function chooseFile() {
    return attempt(async () => {
      const picked = await open({ title: "Import settings", multiple: false, filters });
      if (typeof picked !== "string") return;
      preview = null;
      result = null;
      off = [];
      src = picked;
      preview = await settingsFilePreview(picked);
    });
  }

  function importFile() {
    return attempt(async () => {
      if (!preview) return;
      result = await settingsFileImport(src, preview.hash, [...wanted]);
      preview = null;
      await refresh();
    });
  }

  function when(at: string): string {
    const d = new Date(at);
    return Number.isNaN(d.getTime()) ? "" : `, exported ${d.toLocaleString()}`;
  }
</script>

<h2>Settings file</h2>
<p class="aa-lede">
  Carry your settings to another computer in one file. The file never holds a key, a token, or a
  password. What agents may do, MCP connections, outside tools, and trusted SSH hosts stay on this
  computer.
</p>

{#if error}
  <p class="error" role="alert">{error.message}</p>
{/if}

{#if !supported}
  <p class="aa-lede">Settings files work in AuthorAssist on a computer, not on Android.</p>
{:else}
  <section data-testid="settings-export">
    <h3>Export</h3>
    {#if summary}
      <dl>
        <dt>Planning methods</dt>
        <dd>{summary.methods.join(", ") || "None saved. All are as shipped."}</dd>
        <dt>Models</dt>
        <dd>{summary.models.join(", ") || "None set up yet."}</dd>
        <dt>S3 backup</dt>
        <dd>{summary.backup ? `Bucket ${summary.backup}` : "Not set up."}</dd>
      </dl>
      {#each summary.notes as note}
        <p class="hint">{note}</p>
      {/each}
      {#if summary.hasContact}
        <label class="aa-choice">
          <AaCheck bind:checked={withContact} data-testid="settings-export-contact" />
          Include my contact details for manuscripts (legal name, address, phone, email)
        </label>
      {:else}
        <p class="hint">You have no contact details saved for manuscripts.</p>
      {/if}
      {#if nothing}
        <p class="hint">
          There is nothing to export yet{summary.hasContact ? ", unless you include your contact details" : ""}.
        </p>
      {/if}
    {/if}
    <div class="aa-actions">
      <Button class="tool" disabled={busy || !summary || nothing} onclick={() => void exportFile()}>
        Export settings…
      </Button>
    </div>
    {#if exported}
      <p class="ok" role="status">Exported to {exported}</p>
    {/if}
  </section>

  <section data-testid="settings-import">
    <h3>Import</h3>
    <p class="hint">
      Choose a file to see what it would change. Settings that are not in the file stay as they are.
    </p>
    <div class="aa-actions">
      <Button class="tool" disabled={busy} onclick={() => void chooseFile()}>Import settings…</Button>
    </div>

    {#if preview}
      <div class="preview" data-testid="settings-import-preview">
        <p class="file">{src}{when(preview.exportedAt)}</p>
        {#each shown as section (section.id)}
          <div>
            {#if changing(section.rows)}
              <label class="aa-choice name">
                <AaCheck
                  checked={!off.includes(section.id)}
                  onToggle={(on) =>
                    (off = on ? off.filter((id) => id !== section.id) : [...off, section.id])}
                />
                {section.label}
              </label>
            {:else}
              <p class="name">{section.label}</p>
            {/if}
            <ul>
              {#each section.rows as row}
                <li>
                  <strong>{effects[row.effect]}</strong>
                  {row.label}{row.detail ? `: ${row.detail}` : ""}
                </li>
              {/each}
            </ul>
          </div>
        {:else}
          <p class="hint">This file has no settings in it.</p>
        {/each}
        {#if shown.length > 0 && !shown.some((s) => changing(s.rows))}
          <p class="hint">There is nothing to import.</p>
        {/if}
        <div class="aa-actions">
          <Button class="tool" disabled={busy} onclick={() => (preview = null)}>Cancel</Button>
          <Button class="primary" disabled={busy || wanted.length === 0} onclick={() => void importFile()}>
            Import
          </Button>
        </div>
      </div>
    {/if}

    {#if result}
      <div role="status" data-testid="settings-import-result">
        <p class="ok">
          Imported {result.applied.length}
          {result.applied.length === 1 ? "setting" : "settings"}.
        </p>
        {#if result.needKeys.length > 0}
          <p>
            Still need a key on this computer: {result.needKeys.join(", ")}. Add model keys under
            LLM, and S3 keys under Backup.
          </p>
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  section {
    max-width: 44rem;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    margin-bottom: var(--aa-space-6);
  }

  h3,
  p,
  dl,
  ul {
    margin: 0;
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--aa-space-1) var(--aa-space-4);
    font-size: var(--aa-text-sm);
  }

  dt {
    color: var(--aa-muted);
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .preview {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    padding: var(--aa-space-3) var(--aa-space-4);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
  }

  .preview ul {
    padding-left: 1.6rem;
    font-size: var(--aa-text-sm);
  }

  .preview li,
  .file {
    overflow-wrap: anywhere;
  }

  .name {
    font-weight: 600;
  }

  .file,
  .hint {
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .error {
    color: var(--aa-danger);
  }

  .ok {
    color: var(--aa-ok);
    overflow-wrap: anywhere;
  }
</style>
