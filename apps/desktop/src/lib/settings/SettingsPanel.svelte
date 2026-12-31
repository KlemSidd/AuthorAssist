<script lang="ts">
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { SOURCE_LABELS } from "../cm/sources";
  import DriveConnect from "../sync/DriveConnect.svelte";
  import S3Connect from "../sync/S3Connect.svelte";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { onDestroy } from "svelte";
  import { listenerBag } from "../shell/listeners";
  import { open } from "@tauri-apps/plugin-dialog";
  import AaCheck from "../shell/AaCheck.svelte";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import {
    attributionExport,
    attributionInspect,
    formatInvokeError,
    driveBackup,
    driveList,
    driveRestore,
    driveSignOut,
    driveStatus,
    s3Backup,
    s3ClearKeys,
    s3List,
    s3Restore,
    s3Status,
    settingsProviderClearKey,
    settingsProviderMakeDefault,
    settingsProviderRemove,
    settingsProviderSave,
    settingsProvidersList,
    settingsProviderTest,
    settingsProviderSet,
    settingsProviderStatus,
    spellAddWord,
    spellRemoveWord,
    universeSettingsGet,
    universeSettingsSet,
    type AttributionInspect,
    type CommitChats,
    type SpellDialect,
    type UniverseSettings,
    type DirtyFile,
    type InvokeError,
    type ProviderStatus,
    type DriveStatus,
    type S3BackupStatus,
  } from "../ipc";
  import {
    attributionPolicy,
    refreshAttributionPolicy,
    saveDisablePaste,
  } from "../attribution.svelte";
  import AgentPermissionsPane from "./AgentPermissionsPane.svelte";
  import WritingMethodsPane from "./WritingMethodsPane.svelte";
  import SettingsFilePane from "./SettingsFilePane.svelte";
  import ConnectionsPane from "./ConnectionsPane.svelte";
  import OutsideToolsPane from "./OutsideToolsPane.svelte";
  import { flags, refreshFlags, saveFlags } from "../flags.svelte";

  let {
    onError,
    pane = "llm",
    flushEditors,
    onRestored,
    onNavigate,
  }: {
    onError?: (err: InvokeError) => void;
    pane?: "llm" | "universe" | "flags" | "attribution" | "backup" | "connections" | "outside" | "agents" | "methods" | "file";
    flushEditors?: () => Promise<DirtyFile[]>;
    onRestored?: () => void;
    /** Switch the Settings window to another pane. */
    onNavigate?: (pane: "connections" | "agents" | "outside") => void;
  } = $props();

  const builtins = [
    { id: "xai", label: "xAI (Grok)", model: "grok-4.7" },
    { id: "anthropic", label: "Anthropic", model: "claude-sonnet-5-5" },
    { id: "openai", label: "OpenAI", model: "gpt-5" },
    { id: "gemini", label: "Google Gemini", model: "gemini-2.5-pro" },
    { id: "openrouter", label: "OpenRouter", model: "anthropic/claude-sonnet-5" },
    { id: "amazon-bedrock", label: "Amazon Bedrock", model: "us.anthropic.claude-sonnet-5" },
    { id: "custom", label: "Local or custom endpoint", model: "" },
  ] as const;
  const named = new Set<string>(builtins.filter((b) => b.id !== "custom").map((b) => b.id));
  const formats = [
    { id: "openai-completions", label: "OpenAI chat completions (llama.cpp, vLLM, LM Studio)" },
    { id: "openai-responses", label: "OpenAI Responses" },
    { id: "anthropic-messages", label: "Anthropic Messages" },
    { id: "ollama", label: "Ollama" },
  ] as const;

  let status = $state<ProviderStatus | null>(null);
  /** Every saved provider, the default first (design § In-panel configuration). */
  let providers = $state<ProviderStatus[]>([]);
  /** The form edits the default provider; false while adding or editing another. */
  let editingDefault = $state(true);
  let provider = $state("xai");
  let modelId = $state("grok-4.7");
  let apiKey = $state("");
  let bedrockAuth = $state("profile");
  let awsRegion = $state("us-east-1");
  let awsProfile = $state("");
  let awsAccessKeyId = $state("");
  let awsSecretAccessKey = $state("");
  let awsBearerToken = $state("");
  let awsEndpointUrl = $state("");
  let awsBedrockSkipAuth = $state(false);
  let awsBedrockForceHttp1 = $state(false);
  let baseUrl = $state("");
  let apiFamily = $state("openai-completions");
  /** Story chat context window override in tokens. Empty uses a reported or known size, or the 131,072 guess. */
  let contextWindow = $state("");
  let customId = $state("custom");
  let busy = $state(false);
  let message = $state("");
  let generateStubNotes = $state(false);
  let commitChats = $state<CommitChats>("research");
  let spellEnabled = $state(true);
  let spellDialect = $state<SpellDialect>("american");
  let spellWords = $state<string[]>([]);
  let spellDraft = $state("");
  let universeMsg = $state("");
  let inspect = $state<AttributionInspect | null>(null);
  let s3 = $state<S3BackupStatus | null>(null);
  let s3Snapshots = $state<string[]>([]);
  let s3Pick = $state("");
  let s3Msg = $state("");
  let drive = $state<DriveStatus | null>(null);
  let driveSnapshots = $state<string[]>([]);
  let drivePick = $state("");
  let driveMsg = $state("");

  let testing = $state(false);

  const isBedrock = $derived(provider === "amazon-bedrock");
  const isCustom = $derived(!named.has(provider));
  const keyLabel = $derived(
    provider === "openrouter"
      ? "OPENROUTER_API_KEY"
      : provider === "xai"
        ? "xAI API key"
        : provider === "anthropic"
          ? "Anthropic API key"
          : provider === "openai"
            ? "OpenAI API key"
            : provider === "gemini"
              ? "Gemini API key (Google AI Studio)"
              : "API key (optional)",
  );
  const keyPlaceholder = $derived(
    status?.hasKey && !isCustom
      ? "•••••••• (saved)"
      : provider === "anthropic"
        ? "sk-ant-api…"
        : provider === "openai"
          ? "sk-…"
          : isCustom
            ? "leave empty for a local server"
            : "paste key",
  );
  /** Plain words for the last tool-calling probe. */
  const toolCheckText = $derived(
    status?.toolCheck === "called"
      ? "Connected. This model called the test tool."
      : status?.toolCheck === "no-tool-call"
        ? "Connected, but this model did not call the test tool. Extract, Check, Workshop, and Recap need tool calling."
        : status?.toolCheck === "failed"
          ? `The test failed: ${status.toolCheckMessage || "no answer"}`
          : "",
  );

  function applyStatus(next: ProviderStatus) {
    status = next;
    provider = next.provider;
    modelId = next.modelId;
    bedrockAuth = next.bedrockAuth || "profile";
    awsRegion = next.awsRegion || "us-east-1";
    awsProfile = next.awsProfile || "";
    awsEndpointUrl = next.awsEndpointUrl || "";
    awsBedrockSkipAuth = Boolean(next.awsBedrockSkipAuth);
    awsBedrockForceHttp1 = Boolean(next.awsBedrockForceHttp1);
    baseUrl = next.baseUrl || "";
    apiFamily = next.apiFamily || "openai-completions";
    contextWindow = next.contextWindow ? String(next.contextWindow) : "";
    // A named id saved with a request format is an older custom endpoint.
    const legacyCustom = next.provider !== "amazon-bedrock" && Boolean(next.apiFamily);
    if (!named.has(next.provider) || legacyCustom) {
      customId = next.provider;
      provider = "custom";
    }
  }

  async function testProvider() {
    testing = true;
    try {
      applyStatus(await settingsProviderTest());
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      testing = false;
    }
  }

  async function refresh() {
    try {
      applyStatus(await settingsProviderStatus());
      editingDefault = true;
      providers = await settingsProvidersList();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  function editProvider(row: ProviderStatus) {
    message = "";
    apiKey = "";
    applyStatus(row);
    editingDefault = row.isDefault;
  }

  function addProvider() {
    message = "";
    apiKey = "";
    editingDefault = false;
    status = null;
    provider = "anthropic";
    modelId = builtins.find((b) => b.id === "anthropic")?.model ?? "";
    contextWindow = "";
    baseUrl = "";
    customId = "custom";
  }

  async function makeDefault(id: string) {
    busy = true;
    message = "";
    try {
      providers = await settingsProviderMakeDefault(id);
      await refresh();
      message = `${id} is the default for jobs and new chats.`;
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function removeProvider(id: string) {
    busy = true;
    message = "";
    try {
      providers = await settingsProviderRemove(id);
      if (!editingDefault && (status?.provider === id || provider === id)) {
        await refresh();
      }
      message = `${id} removed, with its credentials.`;
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  function onProviderChange(next: string) {
    provider = next;
    const known = builtins.find((b) => b.id === next);
    if (known) {
      modelId = known.model;
    }
  }

  async function save() {
    busy = true;
    message = "";
    try {
      const id = provider === "custom" ? customId.trim() || "custom" : provider;
      const config = {
        provider: id,
        modelId: modelId.trim() || undefined,
        apiKey: apiKey.trim() ? apiKey.trim() : undefined,
        bedrockAuth: isBedrock ? bedrockAuth : undefined,
        awsRegion: isBedrock ? awsRegion.trim() || "us-east-1" : undefined,
        awsProfile: isBedrock ? awsProfile.trim() : undefined,
        awsAccessKeyId: isBedrock && awsAccessKeyId.trim() ? awsAccessKeyId.trim() : undefined,
        awsSecretAccessKey: isBedrock && awsSecretAccessKey.trim() ? awsSecretAccessKey.trim() : undefined,
        awsBearerToken: isBedrock && awsBearerToken.trim() ? awsBearerToken.trim() : undefined,
        awsEndpointUrl: isBedrock ? awsEndpointUrl.trim() : undefined,
        awsBedrockSkipAuth: isBedrock ? awsBedrockSkipAuth : undefined,
        awsBedrockForceHttp1: isBedrock ? awsBedrockForceHttp1 : undefined,
        baseUrl: isCustom ? baseUrl.trim() : undefined,
        apiFamily: isCustom ? apiFamily.trim() || "openai-completions" : undefined,
        contextWindow: Number.parseInt(contextWindow.replace(/[^0-9]/g, ""), 10) || 0,
      };
      if (!editingDefault) {
        providers = await settingsProviderSave(config);
        const saved = providers.find((p) => p.provider === id);
        if (saved) {
          applyStatus(saved);
        }
        apiKey = "";
        awsAccessKeyId = "";
        awsSecretAccessKey = "";
        awsBearerToken = "";
        message = `Saved ${id}. Make it the default here, or pick it for one chat in the Assistant panel.`;
        return;
      }
      status = await settingsProviderSet(config);
      providers = await settingsProvidersList();
      applyStatus(status);
      apiKey = "";
      awsAccessKeyId = "";
      awsSecretAccessKey = "";
      awsBearerToken = "";
      if (status.hasKey) {
        message = "Provider saved. Testing tool calling…";
        await testProvider();
        message = status?.toolCheck === "called" ? "Provider saved." : "Provider saved with a warning.";
      } else {
        message = "Provider saved. Add credentials to run jobs.";
      }
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function clearKey() {
    busy = true;
    message = "";
    try {
      if (editingDefault) {
        status = await settingsProviderClearKey();
        applyStatus(status);
      } else {
        const id = provider === "custom" ? customId.trim() || "custom" : provider;
        await settingsProviderClearKey(id);
        providers = await settingsProvidersList();
        const row = providers.find((p) => p.provider === id);
        if (row) applyStatus(row);
      }
      apiKey = "";
      awsAccessKeyId = "";
      awsSecretAccessKey = "";
      awsBearerToken = "";
      message = "Credentials removed.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  function applyUniverse(s: UniverseSettings) {
    generateStubNotes = Boolean(s.generateStubNotes);
    commitChats = s.commitChats ?? "research";
    spellEnabled = s.spellEnabled !== false;
    spellDialect = s.spellDialect ?? "american";
    spellWords = s.spellWords ?? [];
  }

  async function refreshUniverse() {
    try {
      applyUniverse(await universeSettingsGet());
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  async function saveUniverse(next?: { generateStubNotes?: boolean; commitChats?: CommitChats }) {
    busy = true;
    universeMsg = "";
    try {
      applyUniverse(
        await universeSettingsSet({
          generateStubNotes: next?.generateStubNotes ?? generateStubNotes,
          commitChats: next?.commitChats ?? commitChats,
        }),
      );
      universeMsg = "Universe settings saved.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function saveSpelling(next: { spellEnabled?: boolean; spellDialect?: SpellDialect }) {
    busy = true;
    universeMsg = "";
    try {
      applyUniverse(await universeSettingsSet(next));
      universeMsg = "Spelling saved.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function addSpellWord() {
    const word = spellDraft.trim();
    if (!word) {
      return;
    }
    busy = true;
    universeMsg = "";
    try {
      applyUniverse(await spellAddWord(word));
      spellDraft = "";
      universeMsg = "Dictionary updated.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function removeSpellWord(word: string) {
    busy = true;
    universeMsg = "";
    try {
      applyUniverse(await spellRemoveWord(word));
      universeMsg = "Dictionary updated.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function saveFlag(
    patch: Partial<{
      jobsEnabled: boolean;
      workshopEnabled: boolean;
      githubEasyButton: boolean;
      storyChatEnabled: boolean;
    }>,
  ) {
    busy = true;
    message = "";
    try {
      await saveFlags({
        jobsEnabled: patch.jobsEnabled ?? flags.jobsEnabled,
        workshopEnabled: patch.workshopEnabled ?? flags.workshopEnabled,
        githubEasyButton: patch.githubEasyButton ?? flags.githubEasyButton,
        mcpServer: flags.mcpServer,
        mcpClient: flags.mcpClient,
        mcpServerHttp: flags.mcpServerHttp,
        mcpHttpPort: flags.mcpHttpPort,
        storyChatEnabled: patch.storyChatEnabled ?? flags.storyChatEnabled,
      });
      message = "Flags saved. No rebuild needed.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function refreshAttribution() {
    try {
      await refreshAttributionPolicy();
      inspect = await attributionInspect();
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  async function exportLog() {
    const dest = await open({
      directory: true,
      multiple: false,
      title: "Export attribution log to…",
    });
    if (typeof dest !== "string") {
      return;
    }
    try {
      await attributionExport(dest);
      message = "Attribution log exported.";
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  async function refreshS3() {
    try {
      const next = await s3Status();
      s3 = next;
      if (next.configured && next.hasKeys) {
        s3Snapshots = await s3List().catch(() => []);
      }
      drive = await driveStatus();
      if (drive.signedIn) {
        driveSnapshots = await driveList().catch(() => []);
      }
    } catch (e) {
      onError?.(formatInvokeError(e));
    }
  }

  async function driveConnected(next: DriveStatus) {
    drive = next;
    driveMsg = next.email
      ? `Connected as ${next.email}. Snapshot only — not Google Docs.`
      : "Connected to Google Drive. Snapshot only — not Google Docs.";
    driveSnapshots = await driveList().catch(() => []);
  }

  async function backupDrive() {
    busy = true;
    driveMsg = "";
    try {
      const dirty = (await flushEditors?.()) ?? [];
      const info = await driveBackup(dirty);
      driveMsg = `Drive backup ${info.id} uploaded. This is a snapshot, not Docs, not Sync.`;
      driveSnapshots = await driveList().catch(() => driveSnapshots);
    } catch (e) {
      onError?.(formatInvokeError(e));
    } finally {
      busy = false;
    }
  }

  async function restoreDrive() {
    const ok = window.confirm(
      "Restore replaces the live universe from the Google Drive snapshot. This is not Google Docs. Continue?",
    );
    if (!ok) {
      return;
    }
    busy = true;
    driveMsg = "";
    try {
      const dirty = (await flushEditors?.()) ?? [];
      const info = await driveRestore({
        confirm: true,
        snapshotId: drivePick || null,
        dirty,
      });
      driveMsg = `Restored ${info.id} from Drive.`;
      onRestored?.();
    } catch (e) {
      const err = formatInvokeError(e);
      if (err.code === "pending-patches") {
        const force = window.confirm(`${err.message}\n\nRestore anyway?`);
        if (force) {
          const dirty = (await flushEditors?.()) ?? [];
          const info = await driveRestore({
            confirm: true,
            force: true,
            snapshotId: drivePick || null,
            dirty,
          });
          driveMsg = `Restored ${info.id} from Drive.`;
          onRestored?.();
          busy = false;
          return;
        }
      }
      onError?.(err);
    } finally {
      busy = false;
    }
  }

  async function s3Saved(next: S3BackupStatus) {
    s3 = next;
    s3Msg = "S3 settings saved.";
    if (next.configured && next.hasKeys) {
      s3Snapshots = await s3List().catch(() => []);
    }
  }

  async function backupNow(steal: boolean) {
    busy = true;
    s3Msg = "";
    try {
      const dirty = (await flushEditors?.()) ?? [];
      const info = await s3Backup(steal, dirty);
      s3Msg = `Backup ${info.id} uploaded. Git remains Sync; this is a snapshot.`;
      s3Snapshots = await s3List().catch(() => s3Snapshots);
    } catch (e) {
      const err = formatInvokeError(e);
      if (err.code === "lease-held") {
        const stealOk = window.confirm(`${err.message}\n\nSteal the S3 backup lock?`);
        if (stealOk) {
          busy = false;
          await backupNow(true);
          return;
        }
      }
      onError?.(err);
    } finally {
      busy = false;
    }
  }

  async function restoreNow() {
    const ok = window.confirm(
      "Restore replaces the live universe from the S3 snapshot. Unsaved work and pending patches can be lost. Continue?",
    );
    if (!ok) {
      return;
    }
    busy = true;
    s3Msg = "";
    try {
      const dirty = (await flushEditors?.()) ?? [];
      const info = await s3Restore({
        confirm: true,
        snapshotId: s3Pick || null,
        dirty,
      });
      s3Msg = `Restored ${info.id}.`;
      onRestored?.();
    } catch (e) {
      const err = formatInvokeError(e);
      if (err.code === "pending-patches") {
        const force = window.confirm(`${err.message}\n\nRestore anyway?`);
        if (force) {
          const dirty = (await flushEditors?.()) ?? [];
          const info = await s3Restore({
            confirm: true,
            force: true,
            snapshotId: s3Pick || null,
            dirty,
          });
          s3Msg = `Restored ${info.id}.`;
          onRestored?.();
          busy = false;
          return;
        }
      }
      if (err.code === "lease-held") {
        const stealOk = window.confirm(`${err.message}\n\nSteal the S3 backup lock and restore?`);
        if (stealOk) {
          const dirty = (await flushEditors?.()) ?? [];
          const info = await s3Restore({
            confirm: true,
            steal: true,
            snapshotId: s3Pick || null,
            dirty,
          });
          s3Msg = `Restored ${info.id}.`;
          onRestored?.();
          busy = false;
          return;
        }
      }
      onError?.(err);
    } finally {
      busy = false;
    }
  }

  // An MCP client opened another universe: show its settings, not the old ones.
  const switchListeners = listenerBag();
  switchListeners.add(
    listen("universe:switched", () => {
      if (pane === "universe") void refreshUniverse();
      else if (pane === "attribution") void refreshAttribution();
      else if (pane === "backup") void refreshS3();
    }),
  );
  onDestroy(() => switchListeners.dispose());

  syncOutside(() => {
    if (pane === "llm") {
      void refresh();
    } else if (pane === "universe") {
      void refreshUniverse();
    } else if (pane === "attribution") {
      void refreshAttribution();
    } else if (pane === "backup") {
      void refreshS3();
    } else if (pane === "flags") {
      void refreshFlags().catch((e) => onError?.(formatInvokeError(e)));
    }
  });
</script>

<section class="settings aa-sheet">
  {#if pane === "backup"}
    <h2>Backup</h2>
    <p class="aa-lede">A snapshot in storage you own. Git stays the live copy.</p>
    <h3>S3 snapshot</h3>
    <p class="aa-note">
      Optional backup to a bucket you own (AWS, MinIO, Garage, R2). This is a snapshot, not Sync
      and not a live worktree. Git remains the live cross-device lock when a remote is configured.
      S3 lease.json in the prefix only serializes backup and restore.
    </p>
    <S3Connect
      status={s3}
      bind:busy
      onSaved={(next) => void s3Saved(next)}
      onError={(err) => onError?.(err)}
    >
      {#snippet actions()}
        <Button
          class="danger"
          disabled={busy || !s3?.hasKeys}
          onclick={() => {
            void s3ClearKeys().then((next) => {
              s3 = next;
              s3Msg = "S3 keys removed.";
            });
          }}>Remove keys</Button
        >
      {/snippet}
    </S3Connect>
    <p class="aa-note">Keys stay in the OS keychain (app-data fallback). Never the universe git tree.</p>
    <div class="row">
      <Button class="tool" disabled={busy || !s3?.configured || !s3?.hasKeys} onclick={() => void backupNow(false)}>
        Backup now
      </Button>
    </div>
    {#if s3Snapshots.length}
      <label>
        Snapshot
        <ChoiceSelect
          value={s3Pick}
          disabled={busy}
          options={[
            { value: "", label: "Latest" },
            ...s3Snapshots.map((id) => ({ value: id, label: id })),
          ]}
          onchange={(next) => (s3Pick = next)}
        />
      </label>
    {/if}
    <div class="row">
      <Button class="tool" disabled={busy || !s3?.configured || !s3?.hasKeys} onclick={() => void restoreNow()}>
        Restore…
      </Button>
    </div>
    {#if s3Msg}
      <p class="msg">{s3Msg}</p>
    {/if}
    <h3>Google Drive snapshot</h3>
    <p class="aa-note">
      Optional backup to <strong>your</strong> Drive. OAuth PKCE on this device. This is a zip
      snapshot, not Google Docs, not live collaboration, and not Sync. Git remains canonical Sync.
    </p>
    {#if drive?.signedIn}
      <p class="ok">Signed in{drive.email ? ` as ${drive.email}` : ""}.</p>
      <div class="aa-actions">
        <Button
          class="tool"
          disabled={busy}
          onclick={() => {
            void driveSignOut().then((next) => {
              drive = next;
              driveSnapshots = [];
              driveMsg = "Signed out of Google Drive.";
            });
          }}>Sign out</Button
        >
        <Button class="primary" disabled={busy} onclick={() => void backupDrive()}>Backup to Drive</Button>
      </div>
      {#if driveSnapshots.length}
        <label>
          Drive snapshot
          <ChoiceSelect
            value={drivePick}
            disabled={busy}
            options={[
              { value: "", label: "Latest" },
              ...driveSnapshots.map((id) => ({ value: id, label: id })),
            ]}
            onchange={(next) => (drivePick = next)}
          />
        </label>
      {/if}
      <div class="row">
        <Button class="tool" disabled={busy} onclick={() => void restoreDrive()}>Restore from Drive…</Button>
      </div>
    {:else}
      <p class="note">
        {#if drive && !drive.pkceAvailable}
          Set AUTHORASSIST_GOOGLE_CLIENT_ID (Desktop OAuth client) to enable Connect.
        {:else}
          Connect opens Google in your browser. AuthorAssist only requests Drive files it creates
          (zip snapshots), not your Docs.
        {/if}
      </p>
      <DriveConnect
        status={drive}
        bind:busy
        onStart={() => (driveMsg = "")}
        onConnected={(next) => void driveConnected(next)}
        onError={(err) => onError?.(err)}
      />
    {/if}
    {#if driveMsg}
      <p class="msg">{driveMsg}</p>
    {/if}
  {:else if pane === "attribution"}
    <h2>Attribution</h2>
    <p class="aa-lede">
      The attribution log records how book text entered AuthorAssist on this computer.
    </p>
    <p class="aa-note">
      It is not a certificate, watermark, or third-party audit. Anyone who can type in the editor —
      including another agent driving this UI — will be recorded as the user. A reviewer should
      trust this log only as far as they trust the person who produced it.
    </p>
    <form class="aa-fields" onsubmit={(e) => e.preventDefault()}>
      <label class="check aa-choice">
        <AaCheck
          checked={attributionPolicy.disablePaste}
          disabled={busy}
          onToggle={(next) => void saveDisablePaste(next)}
        />
        Disable paste into book editors
      </label>
    </form>
    {#if inspect}
      <h3>This universe</h3>
      <p class="note">Words by scene, chapter, and act: Tools → Attribution report in the writing window.</p>
      {#if inspect.files.length === 0}
        <p class="note">No book files attributed yet.</p>
      {:else}
        <ul class="log">
          {#each inspect.files as file}
            <li>
              <code>{file.path}</code>
              {#each file.counts as row}
                <span>{SOURCE_LABELS[row.source]} {Math.round((row.scalars / Math.max(file.scalarLen, 1)) * 100)}%</span>
              {/each}
            </li>
          {/each}
        </ul>
      {/if}
      <h3>Recent events</h3>
      <ul class="log">
        {#each inspect.events.slice().reverse().slice(0, 40) as ev}
          <li>{ev.ts} {ev.op}{ev.source ? ` · ${SOURCE_LABELS[ev.source]}` : ""}{ev.path ? ` · ${ev.path}` : ""}</li>
        {/each}
      </ul>
    {/if}
    <div class="aa-actions">
      <Button class="tool" disabled={busy} onclick={() => void exportLog()}>Export log…</Button>
    </div>
    {#if message}
      <p class="msg">{message}</p>
    {/if}
  {:else if pane === "connections"}
    <ConnectionsPane {onError} onAgentPermissions={() => onNavigate?.("agents")} />
  {:else if pane === "agents"}
    <AgentPermissionsPane {onError} {onNavigate} />
  {:else if pane === "methods"}
    <WritingMethodsPane {onError} />
  {:else if pane === "file"}
    <SettingsFilePane />
  {:else if pane === "outside"}
    <OutsideToolsPane {onError} />
  {:else if pane === "flags"}
    <h2>This install</h2>
    <p class="aa-lede">
      Turns jobs and the GitHub sign-in on or off for this install. The universe is unchanged.
    </p>
    <form class="aa-fields" onsubmit={(e) => e.preventDefault()}>
      <label class="check aa-choice">
        <AaCheck
          checked={flags.jobsEnabled}
          disabled={busy}
          onToggle={(next) => void saveFlag({ jobsEnabled: next })}
        />
        Jobs (Extract and Check)
      </label>
      <label class="check aa-choice">
        <AaCheck
          checked={flags.workshopEnabled}
          disabled={busy}
          onToggle={(next) => void saveFlag({ workshopEnabled: next })}
        />
        Workshop
      </label>
      <label class="check aa-choice">
        <AaCheck
          checked={flags.storyChatEnabled}
          disabled={busy}
          onToggle={(next) => void saveFlag({ storyChatEnabled: next })}
        />
        Story chat
      </label>
      <label class="check aa-choice">
        <AaCheck
          checked={flags.githubEasyButton}
          disabled={busy}
          onToggle={(next) => void saveFlag({ githubEasyButton: next })}
        />
        GitHub easy button
      </label>
    </form>
    {#if message}
      <p class="msg">{message}</p>
    {/if}
  {:else if pane === "universe"}
    <h2>This universe</h2>
    <p class="aa-lede">These choices are saved in the universe and go out with Sync.</p>
    <form
      class="aa-fields"
      onsubmit={(e) => {
        e.preventDefault();
        void saveUniverse();
      }}
    >
      <label class="check aa-choice">
        <AaCheck
          checked={generateStubNotes}
          disabled={busy}
          onToggle={(next) => {
            generateStubNotes = next;
            void saveUniverse({ generateStubNotes: next });
          }}
        />
        Generate stub notes in books
      </label>
      <p class="note">
        When on, a new tagged Compendium entry gets one NOTE under the matching class root
        (CHARACTER, WORLD, OBJECT, CUSTOM). Missing roots are skipped.
      </p>
      <label>
        Chats in Git Sync
        <ChoiceSelect
          value={commitChats}
          disabled={busy}
          options={[
            { value: "none", label: "None — leave chats out" },
            { value: "research", label: "Research — tagged research or accepted canon" },
            { value: "all", label: "All — every non-scratch session" },
          ]}
          onchange={(next) => {
            const policy = next as CommitChats;
            commitChats = policy;
            void saveUniverse({ commitChats: policy });
          }}
        />
      </label>
      <p class="note">
        This applies to Git Sync only. S3 and Google Drive backups always include your chats.
        Scratch chats and raw imported files are left out of both.
      </p>
      <label class="check aa-choice">
        <AaCheck
          checked={spellEnabled}
          disabled={busy}
          onToggle={(next) => {
            spellEnabled = next;
            void saveSpelling({ spellEnabled: next });
          }}
        />
        Spelling underlines
      </label>
      <label>
        English
        <ChoiceSelect
          value={spellDialect}
          disabled={busy || !spellEnabled}
          options={[
            { value: "american", label: "American" },
            { value: "british", label: "British" },
            { value: "canadian", label: "Canadian" },
            { value: "australian", label: "Australian" },
            { value: "indian", label: "Indian" },
          ]}
          onchange={(next) => {
            const dialect = next as SpellDialect;
            spellDialect = dialect;
            void saveSpelling({ spellDialect: dialect });
          }}
        />
      </label>
      <p class="note">
        Checked on this computer. American and British each have a word list; Canadian, Australian,
        and Indian accept both spellings. Comment lines and @ tags are skipped. Names and aliases
        in the Compendium are already known. A suggestion you apply is your edit.
      </p>
      <label>
        Personal dictionary
        <span class="row">
          <Input
            bind:value={spellDraft}
            disabled={busy}
            placeholder="One word"
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void addSpellWord();
              }
            }}
          />
          <Button class="tool" disabled={busy || !spellDraft.trim()} onclick={() => void addSpellWord()}>
            Add
          </Button>
        </span>
      </label>
      {#if spellWords.length > 0}
        <ul class="words">
          {#each spellWords as word (word)}
            <li>
              <span>{word}</span>
              <Button class="danger" disabled={busy} onclick={() => void removeSpellWord(word)}>Remove</Button>
            </li>
          {/each}
        </ul>
      {/if}
      <p class="note">These words are saved in this universe and go out with Sync.</p>
    </form>
    {#if universeMsg}
      <p class="msg">{universeMsg}</p>
    {/if}
  {:else}
  <h2>Writing model</h2>
  <p class="aa-lede">Scenes you check or extract are sent to this provider. The key stays on this computer.</p>
  <p class="meta" data-testid="model-routes">
    {#if status?.mcpAvailable === false}
      Inside AuthorAssist, use your API key or a local model. A Claude, ChatGPT, or other subscription
      connects only through that vendor's own desktop app, which this device does not offer.
    {:else}
      Inside AuthorAssist, use your API key or a local model. To use a subscription, connect your AI app
      in <Button class="linkish" onclick={() => onNavigate?.("connections")}
        >Settings → MCP server</Button
      >.
    {/if}
  </p>
  <section class="saved-providers" data-testid="saved-providers" aria-label="Saved providers">
    <h3>Saved providers</h3>
    <p class="meta">Jobs and new chats use the default. A chat can pick another saved provider in the Assistant panel.</p>
    <ul>
      {#each providers as row (row.provider)}
        <li data-testid="saved-provider" data-provider={row.provider}>
          <span class="who">
            <strong>{row.provider}</strong>
            <span class="meta">{row.modelId || "no model"}{row.hasKey ? "" : " · not set up"}</span>
            {#if row.isDefault}<span class="tag">Default</span>{/if}
          </span>
          <span class="aa-actions">
            <Button class="tool" disabled={busy} onclick={() => editProvider(row)}>Edit</Button>
            {#if !row.isDefault}
              <Button class="tool" disabled={busy} onclick={() => void makeDefault(row.provider)}>Make default</Button>
              <Button class="danger" disabled={busy} onclick={() => void removeProvider(row.provider)}>Remove</Button>
            {/if}
          </span>
        </li>
      {/each}
    </ul>
    <Button class="tool" data-testid="provider-add" disabled={busy} onclick={addProvider}>Add another provider</Button>
  </section>
  <h3 data-testid="provider-form-title">
    {editingDefault ? "Default provider" : status ? `Edit ${status.provider}` : "Add a provider"}
  </h3>
  <form
    class="aa-fields"
    onsubmit={(e) => {
      e.preventDefault();
      void save();
    }}
  >
    <label>
      Provider
      <ChoiceSelect
        value={isCustom ? "custom" : provider}
        disabled={busy}
        options={builtins.map((p) => ({ value: p.id, label: p.label }))}
        onchange={onProviderChange}
      />
    </label>

    {#if isCustom}
      <label>
        Name
        <Input bind:value={customId} placeholder="custom" disabled={busy} autocomplete="off" />
      </label>
      <label>
        Base URL
        <Input
          bind:value={baseUrl}
          placeholder={apiFamily === "ollama" ? "http://localhost:11434" : "http://localhost:8080/v1"}
          disabled={busy}
          autocomplete="off"
          data-testid="endpoint-url"
        />
      </label>
      {#if status?.mcpAvailable === false}
        <p class="meta">The endpoint has to be reachable from this phone, for example a server on your network.</p>
      {/if}
      <label>
        Request format
        <ChoiceSelect
          value={apiFamily}
          disabled={busy}
          data-testid="request-format"
          options={formats.map((f) => ({ value: f.id, label: f.label }))}
          onchange={(next) => (apiFamily = next)}
        />
      </label>
      <p class="meta">
        A local or batch model can stay quiet for minutes before the first token. The job keeps
        running until it answers or you abort.
      </p>
    {/if}

    <label>
      Model id
      <Input bind:value={modelId} placeholder="model id" disabled={busy} autocomplete="off" />
    </label>
    <label>
      Context window (tokens)
      <Input
        inputmode="numeric"
        bind:value={contextWindow}
        placeholder="Reported or known size"
        disabled={busy}
        autocomplete="off"
        data-testid="context-window"
      />
    </label>
    <p class="meta">
      Story chat asks the provider for a context length when that API publishes one. Leave this empty to use
      the reported size, or a known size when the provider cannot say. When neither is available, the chat
      uses 131,072 tokens and asks you to set the real size. A local model still needs the size its server
      was started with.
    </p>

    {#if isBedrock}
      <label>
        Auth mode
        <ChoiceSelect
          value={bedrockAuth}
          disabled={busy}
          options={[
            { value: "profile", label: "AWS profile" },
            { value: "keys", label: "Access key + secret" },
            { value: "bearer", label: "Bearer token" },
          ]}
          onchange={(next) => (bedrockAuth = next)}
        />
      </label>
      <label>
        Region
        <Input bind:value={awsRegion} placeholder="us-east-1" disabled={busy} autocomplete="off" />
      </label>
      {#if bedrockAuth === "profile"}
        <label>
          AWS profile
          <Input bind:value={awsProfile} placeholder="default" disabled={busy} autocomplete="off" />
        </label>
      {:else if bedrockAuth === "keys"}
        <label>
          Access key id
          <Input bind:value={awsAccessKeyId} placeholder="AKIA…" disabled={busy} autocomplete="off" />
        </label>
        <label>
          Secret access key
          <Input type="password" bind:value={awsSecretAccessKey} disabled={busy} autocomplete="off" />
        </label>
      {:else}
        <label>
          AWS_BEARER_TOKEN_BEDROCK
          <Input type="password" bind:value={awsBearerToken} disabled={busy} autocomplete="off" />
        </label>
      {/if}
      <label>
        AWS_ENDPOINT_URL_BEDROCK_RUNTIME (optional)
        <Input
          bind:value={awsEndpointUrl}
          placeholder="https://my.corp.proxy/bedrock"
          disabled={busy}
          autocomplete="off"
        />
      </label>
      <label class="check aa-choice">
        <AaCheck
          checked={awsBedrockSkipAuth}
          disabled={busy}
          onToggle={(next) => (awsBedrockSkipAuth = next)}
        />
        AWS_BEDROCK_SKIP_AUTH (proxy without auth)
      </label>
      <label class="check aa-choice">
        <AaCheck
          checked={awsBedrockForceHttp1}
          disabled={busy}
          onToggle={(next) => (awsBedrockForceHttp1 = next)}
        />
        AWS_BEDROCK_FORCE_HTTP1
      </label>
    {:else}
      <label>
        {keyLabel}
        <Input
          type="password"
          bind:value={apiKey}
          placeholder={keyPlaceholder}
          disabled={busy}
          autocomplete="off"
        />
      </label>
    {/if}

    <div class="aa-actions">
      <Button class="danger" disabled={busy || !status?.hasKey} onclick={() => void clearKey()}>
        Remove credentials
      </Button>
      {#if editingDefault}
        <Button
          class="tool"
          disabled={busy || testing || !status?.hasKey}
          onclick={() => void testProvider()}
          data-testid="provider-test">{testing ? "Testing…" : "Test"}</Button
        >
      {:else}
        <Button class="tool" disabled={busy} onclick={() => void refresh()}>Cancel</Button>
      {/if}
      <Button type="submit" class="primary" disabled={busy} data-testid="provider-save"
        >{editingDefault ? "Save" : "Save provider"}</Button
      >
    </div>
  </form>
  {#if toolCheckText}
    <p
      class={status?.toolCheck === "called" ? "ok" : "warn"}
      data-testid="tool-check"
      role={status?.toolCheck === "called" ? undefined : "alert"}
    >
      {toolCheckText}
    </p>
  {/if}
  {#if status?.hasKey}
    <p class="ok">
      Credentials are in the OS keychain (app-data fallback). Bedrock uses in-process env only. Never the universe
      git repo.
    </p>
  {:else}
    <p class="meta">No credentials yet. Extract, Check, and Workshop need a provider key or a local endpoint.</p>
  {/if}
  {#if message}
    <p class="msg">{message}</p>
  {/if}
  {/if}
</section>

<style>
  .saved-providers ul {
    list-style: none;
    margin: 0 0 var(--aa-space-2);
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .saved-providers li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.4rem;
    padding: 0.35rem 0;
    border-bottom: 1px solid var(--aa-hairline);
  }

  .saved-providers .who {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.4rem;
  }

  .saved-providers .tag {
    font-size: var(--aa-text-xs);
    padding: 0.05rem 0.4rem;
    border-radius: 999px;
    background: var(--aa-selected);
  }

  .settings {
    width: min(36rem, 100%);
  }

  .meta,
  .ok,
  .msg,
  .note {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .ok {
    color: var(--aa-ok);
  }

  .warn {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-warning);
  }

  * :global(.linkish) {
    padding: 0;
    border: 0;
    background: none;
    color: var(--aa-accent);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .msg {
    color: var(--aa-faint);
  }

  .note {
    color: var(--aa-faint);
  }

  .log {
    margin: 0;
    padding-left: 1.1rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
    max-height: 12rem;
    overflow: auto;
  }

  .log code {
    display: block;
    color: var(--aa-ink);
  }

  .row {
    display: flex;
    gap: var(--aa-space-2);
    width: 100%;
  }

  .row :global(input) {
    flex: 1;
    min-width: 0;
  }

  .words {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    max-height: 10rem;
    overflow: auto;
  }

  .words li {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    align-items: center;
  }

</style>
