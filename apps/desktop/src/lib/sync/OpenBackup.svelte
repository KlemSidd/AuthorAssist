<script lang="ts">
  /**
   * "Open existing universe" from an S3 or Google Drive backup: connect the
   * storage if needed, list the universes in it, and open one.
   */
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Button } from "@ui-sdk/svelte/button";
  import { onDestroy, onMount } from "svelte";
  import {
    driveListUniverses,
    driveOpenUniverse,
    driveSignOut,
    driveStatus,
    formatInvokeError,
    s3ListUniverses,
    s3OpenUniverse,
    s3Status,
    type DriveStatus,
    type InvokeError,
    type RemoteUniverse,
    type S3BackupStatus,
  } from "../ipc";
  import { formatOpened } from "../shell/opened";
  import DriveConnect from "./DriveConnect.svelte";
  import S3Connect from "./S3Connect.svelte";

  let {
    service,
    known = [],
    busy = $bindable(false),
    onCancel,
    onAdded,
  }: {
    service: "s3" | "drive";
    /** Ids of the universes already in the Library. */
    known?: string[];
    /** A download is running. */
    busy?: boolean;
    onCancel: () => void;
    onAdded: (id: string) => void;
  } = $props();

  let s3 = $state<S3BackupStatus | null>(null);
  let drive = $state<DriveStatus | null>(null);
  let connecting = $state(false);
  let looking = $state(false);
  let found = $state<RemoteUniverse[] | null>(null);
  let failed = $state<string | null>(null);
  /** The key of the universe being downloaded. */
  let opening = $state<string | null>(null);
  let gone = false;
  onDestroy(() => {
    gone = true;
    busy = false;
  });

  const connected = $derived(
    service === "s3" ? Boolean(s3?.configured && s3.hasKeys) : Boolean(drive?.signedIn),
  );

  onMount(async () => {
    try {
      if (service === "s3") s3 = await s3Status();
      else drive = await driveStatus();
    } catch (e) {
      failed = formatInvokeError(e).message;
      return;
    }
    if (connected) await look();
  });

  function explain(err: InvokeError): string {
    switch (err.code) {
      case "s3":
        return `Could not reach your storage. Check your internet connection and the storage settings. (${err.message})`;
      case "drive":
        return `Could not reach Google Drive. Check your internet connection, then try again. (${err.message})`;
      case "denied":
      case "auth-timeout":
        return "Google sign-in was not finished, so nothing changed. Choose Connect Google Drive to try again.";
      case "need-auth":
        return service === "s3"
          ? "Enter your access key and secret in the storage settings."
          : "Google asks you to sign in again.";
      case "not-found":
        return "That backup is no longer there. Choose Refresh.";
      case "sync-running":
        return "Sync is running. Try again when it finishes.";
      default:
        return err.message;
    }
  }

  function showError(err: InvokeError) {
    failed = explain(err);
    if (err.code === "need-auth" && drive) drive = { ...drive, signedIn: false };
  }

  async function look() {
    looking = true;
    found = null;
    failed = null;
    try {
      const rows = service === "s3" ? await s3ListUniverses() : await driveListUniverses();
      if (!gone) found = rows;
    } catch (e) {
      showError(formatInvokeError(e));
    } finally {
      looking = false;
    }
  }

  async function signOut() {
    try {
      drive = await driveSignOut();
      found = null;
      failed = null;
    } catch (e) {
      showError(formatInvokeError(e));
    }
  }

  async function add(row: RemoteUniverse) {
    if (busy) return;
    busy = true;
    opening = row.key;
    failed = null;
    try {
      const added =
        service === "s3"
          ? await s3OpenUniverse(row.key, row.universeId ?? null)
          : await driveOpenUniverse(row.key);
      // The writer left the Library meanwhile: leave them where they are.
      if (gone) return;
      busy = false;
      onAdded(added.universe.id);
    } catch (e) {
      busy = false;
      showError(formatInvokeError(e));
    } finally {
      opening = null;
    }
  }

  function when(row: RemoteUniverse): { day: string; time: string } {
    const day = formatOpened(row.latestAt);
    const time = day
      ? new Intl.DateTimeFormat(undefined, { timeStyle: "short" }).format(new Date(row.latestAt))
      : "";
    return { day, time };
  }

  function title(row: RemoteUniverse): string {
    if (row.name) return row.name;
    const { day } = when(row);
    return day ? `Universe backed up ${day}` : "Universe with no name";
  }
</script>

{#snippet storageForm(submitLabel: string)}
  <S3Connect
    status={s3}
    bind:busy={connecting}
    {submitLabel}
    prefixPlaceholder="Leave empty unless you set one"
    onSaved={(next) => {
      s3 = next;
      failed = null;
      if (next.configured && next.hasKeys) void look();
      else failed = "Fill in the endpoint, bucket, access key and secret.";
    }}
    onError={showError}
  />
{/snippet}

<div class="backup">
  <p class="aa-lede">
    {service === "s3"
      ? "For backups made to your own S3 storage. On the other computer they are under Settings → Backup."
      : "For backups made to your own Google Drive. On the other computer they are under Settings → Backup."}
  </p>

  {#if service === "s3" && s3 && !connected}
    <p class="hint">Enter the same storage settings you use on the other computer.</p>
    {@render storageForm("Save and look for backups")}
  {:else if service === "drive" && drive && !connected}
    {#if drive.pkceAvailable}
      <p class="hint">
        Sign in with the Google account you use on the other computer. Google opens in your browser.
      </p>
      <DriveConnect
        status={drive}
        bind:busy={connecting}
        onStart={() => (failed = null)}
        onConnected={(next) => {
          drive = next;
          void look();
        }}
        onError={showError}
      />
      {#if connecting}
        <p class="hint" role="status">Waiting for you to finish signing in, in your browser…</p>
      {/if}
    {:else}
      <p class="hint">
        Google Drive sign-in is not set up in this copy of AuthorAssist, so Drive backups cannot be
        opened here.
      </p>
    {/if}
  {/if}

  {#if connected}
    {#if service === "drive" && drive?.email}
      <p class="hint">Signed in as {drive.email}.</p>
    {/if}
    {#if looking}
      <p class="hint" role="status">Looking for backups…</p>
    {:else if found && found.length === 0}
      <p class="hint" role="status">
        {#if service === "s3"}
          No backups found in bucket “{s3?.bucket}”. On the other computer, choose Backup now under
          Settings → Backup. If it has a Prefix there, enter the same one in the storage settings.
        {:else}
          No backups found in this Google account. On the other computer, choose Backup to Drive
          under Settings → Backup.
        {/if}
      </p>
    {:else if found}
      <ul aria-label="Backed-up universes">
        {#each found as row (row.key)}
          <li>
            <div class="about">
              <span class="name">{title(row)}</span>
              {#if when(row).day}
                <span class="hint">Last backed up {when(row).day}, {when(row).time}</span>
              {/if}
              {#if !row.name}
                <span class="hint">No name was saved with this older backup.</span>
              {/if}
            </div>
            {#if row.universeId && known.includes(row.universeId)}
              <span class="hint">Already on this computer</span>
            {:else}
              <Button
                class="primary"
                aria-label={`Open ${title(row)}`}
                disabled={busy}
                onclick={() => void add(row)}>Open</Button
              >
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if opening}
    <p class="hint" role="status">Getting your universe…</p>
  {:else if failed}
    <p class="problem" role="alert">{failed}</p>
  {/if}

  <div class="actions">
    <Button disabled={busy} onclick={onCancel}>Cancel</Button>
    {#if connected}
      <Button disabled={busy || looking} onclick={() => void look()}>Refresh</Button>
      {#if service === "drive"}
        <Button disabled={busy || looking} onclick={() => void signOut()}>Sign out of Google</Button>
      {/if}
    {/if}
  </div>

  {#if service === "s3" && connected}
    <Collapsible>
      <CollapsibleTrigger class="aa-disclosure" disabled={busy}>Storage settings</CollapsibleTrigger>
      <CollapsiblePanel>
        <div class="settings-form">
          <p class="hint">
            These are also this computer's Settings → Backup. Changing them changes where it backs
            up.
          </p>
          {@render storageForm("Save and look again")}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  {/if}
</div>

<style>
  .backup {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
  }

  p {
    margin: 0;
  }

  .hint {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .problem {
    font-size: var(--aa-text-sm);
    color: var(--aa-danger);
    overflow-wrap: anywhere;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--aa-space-3);
    padding: var(--aa-space-3) 0;
    border-bottom: 1px solid var(--aa-hairline);
  }

  li:first-child {
    border-top: 1px solid var(--aa-hairline);
  }

  .about {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-1);
    min-width: 0;
  }

  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-2);
  }

  .settings-form {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
    padding-top: var(--aa-space-3);
  }
</style>
