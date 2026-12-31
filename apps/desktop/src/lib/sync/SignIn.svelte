<script lang="ts">
  /**
   * Sign-in for a Git remote: HTTPS credentials, SSH key and trusted servers,
   * GitHub, and the new-server check. Sync settings and "Open existing
   * universe" both use it, so none of it may need an open universe.
   */
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { onDestroy, onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { flags } from "../flags.svelte";
  import {
    formatInvokeError,
    gitHttpsClear,
    gitHttpsSet,
    gitHttpsStatus,
    gitSshClear,
    gitSshForgetHost,
    gitSshPendingHost,
    gitSshSetKey,
    gitSshStatus,
    gitSshTrustHost,
    githubDevicePoll,
    githubDeviceStart,
    githubSignInPat,
    githubSignOut,
    githubStatus,
    openUrl,
    type GitHttpsStatus,
    type GitSshPendingHost,
    type GitSshStatus,
    type GithubDeviceStart,
    type GithubStatus,
    type InvokeError,
  } from "../ipc";

  let {
    show,
    busy = $bindable(false),
    opening = false,
    onError,
    onMessage,
    onCreatePrivate,
  }: {
    show: { https?: boolean; ssh?: boolean; github?: boolean; hostTrust?: boolean };
    busy?: boolean;
    /** No universe yet: the writer is bringing one here, not running Sync. */
    opening?: boolean;
    onError?: (err: InvokeError) => void;
    onMessage?: (text: string) => void;
    /** Offered to a signed-in GitHub account. Needs an open universe. */
    onCreatePrivate?: () => void;
  } = $props();

  const who = $derived(opening ? "AuthorAssist" : "Sync");

  let gh = $state<GithubStatus | null>(null);
  let httpsCreds = $state<GitHttpsStatus | null>(null);
  let httpsUser = $state("");
  let httpsPass = $state("");
  let ssh = $state<GitSshStatus | null>(null);
  let sshPass = $state("");
  let sshKeyText = $state("");
  let pendingHost = $state<GitSshPendingHost | null>(null);
  let pat = $state("");
  let device = $state<GithubDeviceStart | null>(null);
  let pollHandle: ReturnType<typeof setInterval> | undefined;

  function stopPoll() {
    if (pollHandle) {
      clearInterval(pollHandle);
      pollHandle = undefined;
    }
  }

  export async function refresh() {
    try {
      gh = await githubStatus();
      httpsCreds = await gitHttpsStatus();
      if (httpsCreds.username && !httpsUser) {
        httpsUser = httpsCreds.username;
      }
      ssh = await gitSshStatus();
      pendingHost = await gitSshPendingHost();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  /** Show the server the last connection refused as unknown. */
  export async function checkHost() {
    pendingHost = await gitSshPendingHost();
  }

  async function saveHttps() {
    busy = true;
    try {
      httpsCreds = await gitHttpsSet(httpsUser, httpsPass);
      httpsPass = "";
      onMessage?.("HTTPS credentials saved in the OS keychain (app-data fallback). Never the universe.");
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function clearHttps() {
    busy = true;
    try {
      httpsCreds = await gitHttpsClear();
      httpsUser = "";
      httpsPass = "";
      onMessage?.("HTTPS credentials removed.");
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function saveSshKey(source?: string) {
    const text = sshKeyText.trim();
    if (!source && !text && !ssh?.hasKey) {
      return;
    }
    busy = true;
    try {
      ssh = await gitSshSetKey({
        source,
        text: source ? undefined : text || undefined,
        // Leave a saved passphrase alone unless the writer typed one.
        passphrase: sshPass ? sshPass : undefined,
      });
      sshKeyText = "";
      sshPass = "";
      onMessage?.("SSH key saved in app data, passphrase in the OS keychain. Never the universe.");
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function pickSshKey() {
    const picked = await open({ multiple: false, directory: false });
    if (!picked || Array.isArray(picked)) {
      return;
    }
    await saveSshKey(picked);
  }

  async function clearSshPassphrase() {
    busy = true;
    try {
      ssh = await gitSshSetKey({ passphrase: "" });
      onMessage?.("SSH passphrase removed.");
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function clearSsh() {
    busy = true;
    try {
      ssh = await gitSshClear();
      sshKeyText = "";
      sshPass = "";
      onMessage?.("SSH key removed.");
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function trustPendingHost() {
    if (!pendingHost) {
      return;
    }
    busy = true;
    try {
      ssh = await gitSshTrustHost(pendingHost.fingerprint);
      onMessage?.(`Trusted ${pendingHost.host}. ${opening ? "Choose Try again." : "Run Sync again."}`);
      pendingHost = null;
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function forgetHost(host: string) {
    busy = true;
    try {
      ssh = await gitSshForgetHost(host);
      onMessage?.(`Forgot ${host}.`);
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function submitPat() {
    const token = pat.trim();
    if (!token) {
      return;
    }
    busy = true;
    try {
      const user = await githubSignInPat(token);
      pat = "";
      onMessage?.(`Signed in to GitHub as ${user.login}.`);
      await refresh();
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function startDevice() {
    busy = true;
    try {
      device = await githubDeviceStart();
      onMessage?.(`Enter ${device.userCode} at ${device.verificationUri}`);
      stopPoll();
      const ms = Math.max(5, device.interval) * 1000;
      pollHandle = setInterval(() => {
        void pollDevice();
      }, ms);
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function pollDevice() {
    try {
      const r = await githubDevicePoll();
      if (r.status === "signed_in") {
        stopPoll();
        device = null;
        onMessage?.(`Signed in to GitHub as ${r.login}.`);
        await refresh();
      }
    } catch (e) {
      stopPoll();
      device = null;
      onError?.(formatInvokeError(e));
    }
  }

  async function signOutGh() {
    busy = true;
    try {
      await githubSignOut();
      await refresh();
      onMessage?.("Signed out of GitHub.");
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void refresh();
  });
  onDestroy(stopPoll);
</script>

{#if show.https}
  <form
    class="ident"
    onsubmit={(e) => {
      e.preventDefault();
      void saveHttps();
    }}
  >
    <h3>HTTPS credentials</h3>
    <p class="aa-lede">
      {#if opening}
        The username and password, or access token, for the server at this address. Save them, then
        choose Try again.
      {:else}
        Username and password or token for remotes other than GitHub. GitHub.com uses the GitHub session
        when you are signed in.
      {/if}
    </p>
    {#if httpsCreds?.hasCreds}
      <p class="msg">Saved as {httpsCreds.username ?? "HTTPS user"}.</p>
    {/if}
    <Input placeholder="username" bind:value={httpsUser} autocomplete="off" />
    <Input
      type="password"
      placeholder={httpsCreds?.hasCreds ? "•••••••• (saved)" : "password or token"}
      bind:value={httpsPass}
      autocomplete="off"
    />
    <div class="aa-actions">
      <Button class="danger" disabled={busy || !httpsCreds?.hasCreds} onclick={() => void clearHttps()}>
        Remove
      </Button>
      <Button type="submit" class="primary" disabled={busy || !httpsUser.trim() || !httpsPass.trim()}>
        Save HTTPS credentials
      </Button>
    </div>
  </form>
{/if}

{#if show.ssh}
  <form
    class="ident"
    onsubmit={(e) => {
      e.preventDefault();
      void saveSshKey();
    }}
  >
    <h3>SSH</h3>
    <p class="aa-lede">
      For <code>ssh://</code> and <code>user@host:path</code> {opening ? "addresses" : "remotes"}.
      {#if ssh?.usesAgent}
        {who} asks your ssh-agent first, then uses the key below.
      {:else}
        {who} uses the key below.
      {/if}
      The key is copied into app data and the passphrase goes in the OS keychain. Neither goes in
      the universe or the remote.
    </p>
    {#if ssh?.hasKey}
      <p class="msg">Key saved{ssh.hasPassphrase ? " with a passphrase" : ""}.</p>
    {/if}
    <div class="aa-actions">
      <Button class="tool" disabled={busy} onclick={() => void pickSshKey()}>
        Choose private key file…
      </Button>
    </div>
    <Collapsible>
      <CollapsibleTrigger class="aa-disclosure">Paste the key instead</CollapsibleTrigger>
      <CollapsiblePanel>
        <Textarea
          rows={4}
          spellcheck="false"
          autocomplete="off"
          placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
          bind:value={sshKeyText}
        ></Textarea>
      </CollapsiblePanel>
    </Collapsible>
    <Input
      type="password"
      placeholder={ssh?.hasPassphrase ? "•••••••• (saved)" : "key passphrase (if it has one)"}
      bind:value={sshPass}
      autocomplete="off"
    />
    <div class="aa-actions">
      <Button class="danger" disabled={busy || !ssh?.hasKey} onclick={() => void clearSsh()}>
        Remove key
      </Button>
      {#if ssh?.hasPassphrase}
        <Button class="tool" disabled={busy} onclick={() => void clearSshPassphrase()}>
          Remove passphrase
        </Button>
      {/if}
      <Button
        type="submit"
        class="primary"
        disabled={busy || (!sshKeyText.trim() && !(ssh?.hasKey && sshPass))}
      >
        Save SSH key
      </Button>
    </div>
    <h4>Trusted servers</h4>
    <p class="aa-lede">
      {who} stops if a server is unknown or its key changes. It never trusts a server on its own.
      {#if ssh?.readsSystemKnownHosts}
        Servers in <code>~/.ssh/known_hosts</code> are trusted too.
      {/if}
    </p>
    {#if ssh?.trustedHosts.length}
      <ul class="hosts">
        {#each ssh.trustedHosts as h (h.host + h.fingerprint)}
          <li>
            <span class="host">{h.host}</span>
            <span class="fingerprint"><span class="kind">{h.keyType}</span> {h.fingerprint}</span>
            <Button class="tool" disabled={busy} onclick={() => void forgetHost(h.host)}>
              Forget
            </Button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="meta">None yet. The first connection to a new server asks you to check its fingerprint.</p>
    {/if}
  </form>
{/if}

{#if show.github && flags.githubEasyButton}
<div class="github">
  <h3>GitHub</h3>
  <p class="aa-lede">
    {opening
      ? "Sign in to the GitHub account that holds this repository, then choose Try again."
      : "Sign in to create a private repo on your GitHub account."}
  </p>
  {#if gh?.signedIn}
    <p class="msg">Signed in as {gh.login ?? "GitHub"}</p>
    <div class="aa-actions">
      <Button class="tool" disabled={busy} onclick={() => void signOutGh()}>Sign out</Button>
      {#if onCreatePrivate}
        <Button class="primary" disabled={busy} onclick={() => onCreatePrivate()}>
          Create private repo
        </Button>
      {/if}
    </div>
  {:else}
    {#if gh?.deviceFlowAvailable}
      <div class="aa-actions">
        <Button class="primary" disabled={busy} onclick={() => void startDevice()}>
          Sign in with GitHub
        </Button>
      </div>
      {#if device}
        <p class="msg">
          Enter code <strong>{device.userCode}</strong> at
          <a
            href={device.verificationUriComplete ?? device.verificationUri}
            target="_blank"
            rel="noreferrer"
            onclick={(e) => {
              e.preventDefault();
              const current = device;
              if (!current) {
                return;
              }
              const href = current.verificationUriComplete ?? current.verificationUri;
              void openUrl(href);
            }}
          >
            {device.verificationUri}
          </a>
        </p>
      {/if}
    {:else}
      <p class="meta">
        {#if opening}
          Paste a GitHub personal access token with repo scope.
        {:else}
          Device flow needs AUTHORASSIST_GITHUB_CLIENT_ID. You can still paste a PAT with repo
          scope.
        {/if}
      </p>
    {/if}
    <form
      class="ident"
      onsubmit={(e) => {
        e.preventDefault();
        void submitPat();
      }}
    >
      <Input
        type="password"
        autocomplete="off"
        placeholder="GitHub personal access token"
        bind:value={pat}
      />
      <div class="aa-actions">
        <Button type="submit" class="tool" disabled={busy || !pat.trim()}>Sign in with token</Button>
      </div>
    </form>
  {/if}
</div>
{/if}

{#if show.hostTrust && pendingHost}
  <div class="ident trust" role="alert">
    <h3>New SSH server</h3>
    <p class="aa-lede">
      AuthorAssist has not connected to <strong>{pendingHost.host}</strong> before. Before you
      trust it, compare this fingerprint with the one from whoever runs the server. If they do
      not match, do not trust it.
    </p>
    <p class="fingerprint"><span class="kind">{pendingHost.keyType}</span> {pendingHost.fingerprint}</p>
    <div class="aa-actions">
      <Button class="tool" disabled={busy} onclick={() => (pendingHost = null)}>
        Not now
      </Button>
      <Button class="primary" disabled={busy} onclick={() => void trustPendingHost()}>
        Trust this server
      </Button>
    </div>
  </div>
{/if}

<style>
  h3,
  h4 {
    margin: 0;
    font-weight: 600;
    color: var(--aa-ink);
  }

  h3 {
    font-size: var(--aa-text-md);
  }

  h4 {
    font-size: var(--aa-text-sm);
  }

  .msg,
  .meta {
    margin: 0;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .ident {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--aa-space-3);
  }

  .ident :global(input) {
    width: 100%;
    min-width: 0;
  }

  .ident :global(textarea) {
    width: 100%;
    min-width: 0;
    font-family: var(--aa-font-mono, ui-monospace, monospace);
    font-size: var(--aa-text-xs);
  }

  .ident :global(button:not(.aa-disclosure)),
  .github :global(button) {
    padding: 0.35em 0.7em;
    font-size: var(--aa-text-sm);
  }

  .github {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .github a {
    color: var(--aa-faint);
  }

  .fingerprint {
    margin: 0;
    font-family: var(--aa-font-mono, ui-monospace, monospace);
    font-size: var(--aa-text-xs);
    overflow-wrap: anywhere;
  }

  .hosts {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .hosts li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
  }

  .host {
    font-size: var(--aa-text-sm);
  }

  .kind {
    color: var(--aa-faint);
    margin-left: 0.4em;
    font-size: var(--aa-text-xs);
    text-transform: uppercase;
  }

  .trust {
    border: 1px solid var(--aa-warning);
    border-radius: var(--aa-radius-md);
    padding: var(--aa-space-3);
  }
</style>
