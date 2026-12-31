<script lang="ts">
  /**
   * The Library's "Open existing universe" form: from a Git address (with
   * sign-in if asked), from an S3 or Google Drive backup, or from an exported
   * folder.
   */
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import { onDestroy } from "svelte";
  import { flags } from "../flags.svelte";
  import { formatInvokeError, universeOpenRemote, type InvokeError } from "../ipc";
  import AaRadio from "../shell/AaRadio.svelte";
  import { canPickFolder } from "../shell/folderPicker";
  import OpenBackup from "./OpenBackup.svelte";
  import OpenFolder from "./OpenFolder.svelte";
  import SignIn from "./SignIn.svelte";

  const sources = [
    { value: "git", name: "Git", about: "The remote you use for Sync" },
    { value: "s3", name: "S3 backup", about: "Your own S3 storage bucket" },
    { value: "drive", name: "Google Drive backup", about: "A backup in your Drive" },
    { value: "folder", name: "Folder", about: "A copy made with Export universe" },
  ] as const;
  type Source = (typeof sources)[number]["value"];

  let {
    known = [],
    busy = $bindable(false),
    onCancel,
    onAdded,
  }: {
    /** Ids of the universes already in the Library. */
    known?: string[];
    /** A download is running. */
    busy?: boolean;
    onCancel: () => void;
    onAdded: (id: string) => void;
  } = $props();

  let source = $state<Source>("git");
  let address = $state("");
  /** The last failure, with the address it happened to. */
  let failed = $state<{ err: InvokeError; url: string } | null>(null);
  let note = $state("");
  let signInBusy = $state(false);
  let signInError = $state<InvokeError | null>(null);
  let signIn = $state<ReturnType<typeof SignIn> | null>(null);
  let gone = false;
  onDestroy(() => {
    gone = true;
    busy = false;
  });

  /** `ssh://…` or `user@host:path`; a drive letter is not a host. */
  function isSsh(url: string): boolean {
    return /^(ssh|git\+ssh|ssh\+git):\/\//i.test(url) || (!url.includes("://") && /^[^/\\]{2,}:/.test(url));
  }

  const controls = $derived.by(() => {
    if (!failed) return null;
    const { code } = failed.err;
    if (!["need-auth", "need-ssh-key", "ssh-host-unknown", "ssh-host-changed", "git"].includes(code)) {
      return null;
    }
    const ssh = isSsh(failed.url);
    const github = !ssh && flags.githubEasyButton && /^https?:\/\/([^/]*@)?github\.com[/:]/i.test(failed.url);
    // A new server needs one decision, so show only that. A key, if it turns
    // out to be needed, is the next answer.
    if (code === "ssh-host-unknown") {
      return { hostTrust: true };
    }
    return { ssh, github, https: !ssh && !github };
  });

  function explain(err: InvokeError): string {
    switch (err.code) {
      case "need-auth":
        return "That server asks you to sign in. Sign in below, then choose Try again.";
      case "need-ssh-key":
        return "That server did not accept an SSH key from this computer. Add your key below, then choose Try again.";
      case "ssh-host-unknown":
        return "This computer has not connected to that server before. Check its fingerprint below, then choose Try again.";
      case "git":
        return `Could not get the universe from that address. Check the address and your sign-in. (${err.message})`;
      case "sync-running":
        return "Sync is running. Try again when it finishes.";
      default:
        return err.message;
    }
  }

  async function submit() {
    const url = address.trim();
    if (!url || busy) return;
    busy = true;
    failed = null;
    note = "";
    signInError = null;
    try {
      const added = await universeOpenRemote(url);
      // The writer left the Library meanwhile: leave them where they are.
      if (gone) return;
      busy = false;
      onAdded(added.universe.id);
    } catch (e) {
      const err = formatInvokeError(e);
      failed = { err, url };
      busy = false;
      if (err.code === "ssh-host-unknown") {
        await signIn?.checkHost();
      }
    }
  }
</script>

<section class="open-existing" aria-labelledby="open-existing-title">
  <h2 id="open-existing-title">Open existing universe</h2>
  <p class="aa-lede">
    Bring a universe you already have onto this computer. Where does your other computer keep it?
  </p>
  <RadioGroup
    class="sources"
    aria-label="Where it is kept"
    value={source}
    onValueChange={(v) => {
      if (v) source = v as Source;
    }}
  >
    {#each sources.filter((s) => s.value !== "folder" || canPickFolder()) as s (s.value)}
      <label>
        <AaRadio value={s.value} disabled={busy} aria-label={s.name} />
        <span><span class="source">{s.name}</span><span class="hint">{s.about}</span></span>
      </label>
    {/each}
  </RadioGroup>

  {#if source === "folder"}
    <OpenFolder bind:busy {onCancel} {onAdded} />
  {:else if source !== "git"}
    {#key source}
      <OpenBackup service={source} {known} bind:busy {onCancel} {onAdded} />
    {/key}
  {:else}
    <p class="aa-lede">On the other computer, run Sync first so the remote is up to date.</p>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <label>
        Git address
        <Input
          bind:value={address}
          disabled={busy}
          aria-describedby="open-existing-hint"
          placeholder="https://github.com/you/my-universe.git"
          autocomplete="off"
          spellcheck="false"
        />
      </label>
      <p class="hint" id="open-existing-hint">
        The address you use for Sync on your other computer. You find it there under Tools → Sync…
      </p>
      <div class="actions">
        <Button disabled={busy} onclick={onCancel}>Cancel</Button>
        <Button type="submit" class="primary" disabled={busy || !address.trim()}>Open</Button>
      </div>
    </form>

    {#if busy}
      <p class="hint" role="status">Getting your universe…</p>
    {:else if failed}
      <p class="problem" role="alert">{explain(failed.err)}</p>
    {/if}

    {#if controls}
      <div class="sign-in">
        {#if signInError}
          <p class="problem" role="alert">{signInError.message}</p>
        {/if}
        {#if note}
          <p class="hint" role="status">{note}</p>
        {/if}
        {#snippet fields()}
          <SignIn
            bind:this={signIn}
            bind:busy={signInBusy}
            opening
            show={controls ?? {}}
            onError={(err) => (signInError = err)}
            onMessage={(text) => {
              note = text;
              signInError = null;
            }}
          />
        {/snippet}
        {#if failed?.err.code === "git"}
          <Collapsible>
            <CollapsibleTrigger class="aa-disclosure">Sign-in settings</CollapsibleTrigger>
            <CollapsiblePanel>
              <div class="fields">{@render fields()}</div>
            </CollapsiblePanel>
          </Collapsible>
        {:else}
          <div class="fields">{@render fields()}</div>
        {/if}
        <div class="actions">
          <Button class="primary" disabled={busy || signInBusy} onclick={() => void submit()}>
            Try again
          </Button>
        </div>
      </div>
    {/if}
  {/if}
</section>

<style>
  .open-existing :global(.sources) {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .open-existing :global(.sources label) {
    flex-direction: row;
    align-items: flex-start;
    gap: var(--aa-space-2);
    color: inherit;
  }

  .open-existing :global(.sources label > span) {
    display: flex;
    flex-direction: column;
  }

  .source {
    font-size: var(--aa-text-md, var(--aa-text-sm));
  }

  .open-existing,
  .sign-in,
  .fields,
  form,
  label {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
  }

  .open-existing {
    width: min(36rem, 100%);
    box-sizing: border-box;
    padding: var(--aa-space-6) var(--aa-space-6) 0;
  }

  label {
    gap: var(--aa-space-1);
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  form {
    gap: var(--aa-space-2);
  }

  label :global(input) {
    width: 100%;
    min-width: 0;
  }

  h2 {
    margin: 0;
    font-size: var(--aa-text-lg);
    font-weight: 600;
  }

  p {
    margin: 0;
  }

  .hint {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .fields {
    padding-top: var(--aa-space-2);
  }

  .problem {
    font-size: var(--aa-text-sm);
    color: var(--aa-danger);
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--aa-space-2);
  }
</style>
