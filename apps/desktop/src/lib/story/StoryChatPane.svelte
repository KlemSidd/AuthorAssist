<script lang="ts">
  import { Meter, MeterIndicator, MeterTrack } from "@ui-sdk/svelte/meter";
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { RadioGroup } from "@ui-sdk/svelte/radio";
  import AaCheck from "../shell/AaCheck.svelte";
  import AaRadio from "../shell/AaRadio.svelte";
  import ChoiceSelect from "../shell/ChoiceSelect.svelte";
  import EdgeChevron from "../shell/EdgeChevron.svelte";
  import { assistantLayout, updateLayout } from "../assistant/state.svelte";
  import { toggled, type Section } from "../assistant/layout";
  import ModelSetupGuide from "../assistant/ModelSetupGuide.svelte";
  import { providerName, readiness } from "../assistant/modelAccess";
  import { modelAccess, refreshModelAccess, watchModelAccess } from "../assistant/modelAccess.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  /**
   * Story chat workspace (design § Story chat). A conversation with the
   * writer's own model about attached story context. The pane shows the
   * context budget before and after each send. It never offers Accept,
   * Reject, or a rewrite of the manuscript.
   */
  import { listen } from "@tauri-apps/api/event";
  import { onDestroy, onMount, untrack } from "svelte";
  import { listenerBag } from "../shell/listeners";
  import { syncOutside } from "../shell/syncOutside.svelte";
  import { afterDelay, type Delay } from "../shell/windowClose";
  import { chatCopyStash } from "../cm/attribution";
  import { flags } from "../flags.svelte";
  import { levelTitle } from "../forms/forms";
  import {
    agentLevels,
    formatInvokeError,
    jobToolApprove,
    type JobEvent,
  } from "../ipc";
  import type {
    AgentLevel,
    CompendiumMeta,
    DirtyFile,
    ItemDto,
    ModelWindow,
    OutsideToolChoice,
    PackEntry,
    PackReport,
    ReserveSize,
    StoryAttachment,
    StoryCatalog,
    StoryEvent,
    StoryPlan,
    StorySession,
    StorySessionKind,
    StorySessionMeta,
    WorkLevelKind,
    WorkLevels,
  } from "../ipc.gen";
  import {
    storyAbort,
    storyModelWindow,
    storyOutsideTools,
    storyPreview,
    storySend,
    storySessionCreate,
    storySessionSetPlan,
    storySessionDelete,
    storySessionLoad,
    storySessionRename,
    storySessionSetContext,
    storySessionSetModel,
    storySessionsList,
    storySetWindow,
    storySources,
  } from "./ipc";
  import {
    Combobox,
    ComboboxChip,
    ComboboxChipRemove,
    ComboboxChips,
    ComboboxContent,
    ComboboxEmpty,
    ComboboxGroup,
    ComboboxGroupLabel,
    ComboboxInput,
    ComboboxItem,
    ComboboxItemIndicator,
    ComboboxLabel,
    ComboboxList,
    ComboboxValue,
  } from "@ui-sdk/svelte/combobox";
  import {
    Tree,
    TreeGroup,
    TreeItem,
    TreeItemCheckbox,
    TreeItemIndicator,
    TreeItemLabel,
  } from "@ui-sdk/svelte/tree";
  import { levelOptions, lowered, switchOffText, type SwitchArea } from "./levels";
  import { contextTree, keyDiff, levelOf, tokens, type ContextNode } from "./view";

  let {
    placement = "full",
    follow = null,
    books = [],
    trees = [],
    compEntries = [],
    levels = null,
    openBookId = null,
    seed = null,
    planStep = null,
    planMethod = null,
    dirtyFiles,
    onOpenSettings,
    onPatch,
    onReviewPatch,
    onShowActivity,
    onBusy,
  }: {
    /** Docked beside the editor, or the Chat view at full width (design § Assistant panel). */
    placement?: "dock" | "full";
    /** The open scene, chapter, or entry a docked session follows. */
    follow?: { attachment: StoryAttachment; title: string } | null;
    books?: { id: string; title: string }[];
    trees?: { bookId: string; items: ItemDto[] }[];
    compEntries?: CompendiumMeta[];
    /** The open work's level labels, so a serial says Episode. */
    levels?: WorkLevels | null;
    openBookId?: string | null;
    /** Start a session with this attachment pinned (the scene-or-chapter case, #116; Workshop). */
    seed?: {
      attachment: StoryAttachment | null;
      title: string;
      nonce: number;
      kind?: StorySessionKind;
      plan?: StoryPlan | null;
      /** Text to put in the composer, or to send when autoSend is set. */
      message?: string;
      /** Send `message` as soon as the session exists. */
      autoSend?: boolean;
      /** `summarize` queues one plan note. `summarize-rows` fills empty scene-list cells. */
      intent?: "summarize" | "summarize-rows" | null;
    } | null;
    /** The plan step open in the Plan view; a Snowflake session follows it. */
    planStep?: StoryPlan | null;
    /** The open work's planning method, for a planning session's chip (WM2). */
    planMethod?: string | null;
    dirtyFiles?: () => Promise<DirtyFile[]>;
    onOpenSettings?: (pane: string) => void;
    onPatch?: () => void;
    /** Open a queued plan note in the Inbox. */
    onReviewPatch?: (id: string) => void;
    /** Show the changes applied at Act, with Undo. */
    onShowActivity?: () => void;
    /** A turn started or ended, for the collapsed rail. */
    onBusy?: (busy: boolean) => void;
  } = $props();

  let sessions = $state<StorySessionMeta[]>([]);
  let session = $state<StorySession | null>(null);
  let catalogs = $state<Record<string, StoryCatalog>>({});
  let window_ = $state<ModelWindow | null>(null);
  let preview = $state<PackReport | null>(null);
  let shownReport = $state<PackReport | null>(null);
  let shownTurn = $state<string | null>(null);
  let draft = $state("");
  let streaming = $state("");
  let liveTools = $state<{ name: string; status: string; reason?: string | null }[]>([]);
  /** The session whose reply is running. Story chat runs one reply at a time. */
  let busyId = $state<string | null>(null);
  const busy = $derived(busyId !== null);
  /** The running reply belongs to the session on screen. */
  const busyHere = $derived(busyId !== null && busyId === session?.id);
  /** A Summarize click is in flight. The thread says what it is doing. */
  let summarizing = $state(false);
  let error = $state<string | null>(null);
  let errorCode = $state<string | null>(null);
  /**
   * The writer's setting for each area with a message switch (SD12, AG5), for
   * the work this session is about. Rust checks the setting again on send.
   */
  let settings = $state<Record<SwitchArea, AgentLevel>>({ Compendium: "propose", Planning: "propose" });
  /** What the writer picked for the next message; null follows the setting. */
  let choices = $state<Record<SwitchArea, AgentLevel | null>>({ Compendium: "read", Planning: null });
  const compendiumLevel = $derived(lowered(settings.Compendium, choices.Compendium));
  const planLevel = $derived(lowered(settings.Planning, choices.Planning));

  /** The work `story_send` resolves this session's settings for. */
  function workOf(s: StorySession): string | null {
    return s.plan?.bookId ?? s.anchor.bookId ?? null;
  }

  async function settingsFor(work: string | null): Promise<Record<SwitchArea, AgentLevel>> {
    try {
      const { areas } = await agentLevels(work);
      return { Compendium: areas.Compendium ?? "off", Planning: areas.Planning ?? "off" };
    } catch {
      return { Compendium: "propose", Planning: "propose" };
    }
  }

  /** The work `settings` was read for. */
  let settingsWork: string | null = null;
  let settingsSeq = 0;

  async function refreshSettings() {
    if (!session) return;
    const mine = ++settingsSeq;
    const work = workOf(session);
    settingsWork = work;
    const next = await settingsFor(work);
    if (mine === settingsSeq) settings = next;
  }
  let outsideChoices = $state<OutsideToolChoice[]>([]);
  let outsideKind = $state<StorySessionKind | null>(null);
  const providers = $derived(modelAccess.providers ?? []);
  /** Whether this chat's model can answer; the composer waits on it. */
  const access = $derived(readiness(modelAccess.providers, session?.model?.provider ?? null));
  let showTree = $state(false);
  let stopWatching: (() => void) | null = null;
  let windowDraft = $state("");
  let modelDraft = $state("");
  type PendingCall = { callId: string; server: string; tool: string; argsPreview: string };
  let pendingCalls = $state<PendingCall[]>([]);
  // What the picker shows while a change is on its way to the session.
  let pendingKeys = $state<string[] | null>(null);
  let pendingCount = 0;
  // Context changes run one at a time so quick ticks do not overwrite each other.
  let contextChain: Promise<void> = Promise.resolve();
  let lastSeed = 0;
  const listeners = listenerBag();
  let previewTimer: Delay | null = null;

  type PickOption = { key: string; label: string; attachment: StoryAttachment };

  /** Each work and its attachable outline, for the tree. */
  const workTrees = $derived(
    books.map((book) => ({
      book,
      nodes: contextTree(trees.find((t) => t.bookId === book.id)?.items ?? []),
    })),
  );

  /** Compendium entries by type, for the tree's second section. */
  const compTypes = $derived.by(() => {
    const byType = new Map<string, CompendiumMeta[]>();
    for (const entry of compEntries) {
      const list = byType.get(entry.type) ?? [];
      list.push(entry);
      byType.set(entry.type, list);
    }
    return [...byType.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([type, entries]) => ({
        type,
        entries: [...entries].sort((a, b) => a.name.localeCompare(b.name)),
      }));
  });

  function itemLabel(item: ItemDto): string {
    return `${label(levelOf(item))} · ${item.name}`;
  }

  function entryLabel(entry: CompendiumMeta): string {
    return `${entry.type} · ${entry.name}${entry.includeInAi ? "" : " (hidden from AI)"}`;
  }

  /** Everything the chat can attach, grouped for search, and by key. */
  const searchGroups = $derived.by(() => {
    const groups: { name: string; options: PickOption[] }[] = [];
    groups.push({
      name: "Works",
      options: books.map((book) => {
        const attachment = blank("book", book.id);
        return { key: keyOf(attachment), label: book.title, attachment };
      }),
    });
    for (const { book, nodes } of workTrees) {
      const options: PickOption[] = [];
      const walk = (list: ContextNode[]) => {
        for (const node of list) {
          const attachment = blank("item", book.id, node.item.handle);
          options.push({ key: keyOf(attachment), label: itemLabel(node.item), attachment });
          walk(node.children);
        }
      };
      walk(nodes);
      if (options.length > 0) {
        groups.push({ name: book.id === openBookId ? `In ${book.title} (open)` : `In ${book.title}`, options });
      }
    }
    groups.push({
      name: "Compendium",
      options: compEntries.map((entry) => {
        const attachment = blank("compendium", entry.id);
        return { key: keyOf(attachment), label: entryLabel(entry), attachment };
      }),
    });
    return groups.filter((group) => group.options.length > 0);
  });
  const optionsByKey = $derived(
    new Map(searchGroups.flatMap((group) => group.options.map((option) => [option.key, option] as const))),
  );

  const attachedList = $derived(pendingKeys ?? (session?.attachments ?? []).map((a) => keyOf(a)));
  const attachedKeys = $derived(new Set(attachedList));
  const workChecked = $derived(attachedList.filter((key) => !key.startsWith("compendium:")));
  const compChecked = $derived(attachedList.filter((key) => key.startsWith("compendium:")));
  const openWork = $derived(openBookId ? [`book:${openBookId}`] : []);
  // The trees bind their checkboxes; these follow the session and the search box.
  let treeWorks = $state<string[]>([]);
  let treeComp = $state<string[]>([]);
  syncOutside(() => {
    treeWorks = workChecked;
    treeComp = compChecked;
  });
  const hiddenKeys = $derived(
    new Set(compEntries.filter((entry) => !entry.includeInAi).map((entry) => `compendium:${entry.id}`)),
  );

  function label(kind: WorkLevelKind | null): string {
    return kind ? levelTitle(levels, kind) : "Document";
  }

  function fail(e: unknown) {
    const err = formatInvokeError(e);
    errorCode = err.code;
    error = err.message;
  }

  /**
   * Take an updated session only if it is still the chat on screen. A reply
   * for a chat the writer has left must not bring it back (or its draft).
   */
  function adopt(next: StorySession): boolean {
    if (session?.id !== next.id) return false;
    session = next;
    return true;
  }

  /** Show an error on the chat it belongs to, now or when it opens. */
  function failFor(sid: string, e: unknown) {
    if (session?.id === sid) {
      fail(e);
    } else {
      const err = formatInvokeError(e);
      leaveFor(sid, { error: err.message, code: err.code });
    }
  }

  async function refreshSessions() {
    try {
      sessions = await storySessionsList();
    } catch (e) {
      fail(e);
    }
  }

  /** Bumped by every open(); a loader started before the last open() drops its result. */
  let loadSeq = 0;

  async function loadCatalogs(s: StorySession) {
    const seq = loadSeq;
    const next: Record<string, StoryCatalog> = {};
    for (const att of s.attachments) {
      try {
        const cat = await storySources(att);
        next[cat.key] = cat;
      } catch {
        // A missing item shows as missing in the report.
      }
    }
    // A newer open() moved on, even if it came back to this session.
    if (seq === loadSeq && session?.id === s.id) catalogs = next;
  }

  /**
   * What a send left for a chat that was not on screen when it finished: its
   * error, the blocked report, or the unsent text. Shown when that chat opens.
   */
  const missed = new Map<string, { error?: string; code?: string | null; preview?: PackReport }>();

  function leaveFor(sid: string, note: { error?: string; code?: string | null; preview?: PackReport }) {
    missed.set(sid, { ...missed.get(sid), ...note });
  }

  /** Each chat keeps its own composer text while another chat is shown. */
  const drafts = new Map<string, string>();

  /** Put unsent text back in front of what the composer of `sid` already holds. */
  function restoreDraft(sid: string, text: string) {
    const held = session?.id === sid ? draft : (drafts.get(sid) ?? "");
    const next = held.trim() ? `${text}\n\n${held}` : text;
    if (session?.id === sid) draft = next;
    else drafts.set(sid, next);
  }

  // Quick clicks between sessions: only the last open() lands.
  let openTicket = 0;
  async function open(id: string) {
    const mine = ++openTicket;
    loadSeq++;
    try {
      const loaded = await storySessionLoad(id);
      if (mine !== openTicket) return;
      // Read first, so the switch never shows another chat's setting.
      const work = workOf(loaded);
      const allowed = await settingsFor(work);
      if (mine !== openTicket) return;
      error = null;
      errorCode = null;
      if (session && session.id !== loaded.id) drafts.set(session.id, draft);
      if (session?.id !== loaded.id) {
        draft = drafts.get(loaded.id) ?? "";
        drafts.delete(loaded.id);
      }
      session = loaded;
      shownTurn = null;
      shownReport = null;
      preview = null;
      const note = missed.get(id);
      if (note) {
        missed.delete(id);
        if (note.preview) preview = note.preview;
        if (note.error) {
          error = note.error;
          errorCode = note.code ?? null;
        }
      }
      settingsSeq++;
      settingsWork = work;
      settings = allowed;
      // Only a Workshop starts able to queue Compendium changes.
      choices = { Compendium: session.kind === "workshop" ? "propose" : "read", Planning: null };
      modelDraft = session.model?.modelId ?? "";
      await loadCatalogs(session);
      if (mine !== openTicket) return;
      await refreshWindow();
      if (mine !== openTicket) return;
      void refreshOutside(session.kind);
      schedulePreview();
    } catch (e) {
      if (mine === openTicket) fail(e);
    }
  }

  async function newChat(
    attachments: StoryAttachment[] = [],
    title = "",
    kind: StorySessionKind = "chat",
    plan: StoryPlan | null = null,
    opts: {
      message?: string;
      autoSend?: boolean;
      intent?: "summarize" | "summarize-rows" | null;
    } = {},
  ) {
    error = null;
    // A new docked session follows the open document (design § Follow the open document).
    // Summarize does not: the open document is the empty plan note, which has no draft.
    const followIt = placement === "dock" && attachments.length === 0 && follow != null && !opts.autoSend;
    const start = followIt && follow ? [{ ...follow.attachment, pinned: true }] : attachments;
    try {
      const made = await storySessionCreate(
        title ||
          (kind === "workshop"
            ? "Workshop"
            : kind === "planning"
              ? "Snowflake coach"
              : followIt && follow
                ? follow.title
                : "Story chat"),
        start,
        kind,
        kind === "planning" ? plan : null,
      );
      if (followIt && follow) {
        setFollowing(made.id, keyOf(follow.attachment));
      }
      await refreshSessions();
      await open(made.id);
      // The writer may have clicked another chat meanwhile; never send there.
      if (session?.id !== made.id) return;
      if (opts.autoSend && opts.message?.trim()) {
        if (kind === "planning" && (planLevel === "off" || planLevel === "read")) {
          error =
            planLevel === "off"
              ? "Planning is off for this work, so Summarize cannot queue this step. Set it in Settings → Agent permissions."
              : "Planning is set to Talk only, so Summarize cannot queue this step. Set Planning to Queue plan changes or Apply plan changes.";
          return;
        }
        summarizing = opts.intent === "summarize" || opts.intent === "summarize-rows";
        draft = opts.message;
        await send(opts.intent ?? null);
      }
    } catch (e) {
      summarizing = false;
      fail(e);
    }
  }

  // ---- Follow the open document -------------------------------------------

  const followingKey = $derived(session ? (assistantLayout.following[session.id] ?? null) : null);

  function setFollowing(id: string, key: string | null) {
    const next = { ...assistantLayout.following };
    if (key) next[id] = key;
    else delete next[id];
    updateLayout({ following: next });
  }

  /** Stop following and keep the attachment. */
  function keepFollowed() {
    if (session) setFollowing(session.id, null);
  }

  /** Follow the open document again, replacing nothing the writer pinned. */
  async function startFollowing() {
    if (!session || !follow) return;
    const key = keyOf(follow.attachment);
    setFollowing(session.id, key);
    if (!session.attachments.some((a) => keyOf(a) === key)) {
      await setAttachments([...session.attachments, { ...follow.attachment, pinned: true }]);
    }
  }

  // Swap the followed attachment when the writer opens another document.
  syncOutside(() => {
    if (placement !== "dock" || !follow || !session || !followingKey) return;
    const want = keyOf(follow.attachment);
    if (want === followingKey) return;
    const old = followingKey;
    const sid = session.id;
    const kept = session.attachments.filter((a) => keyOf(a) !== old && keyOf(a) !== want);
    setFollowing(sid, want);
    void setAttachments([...kept, { ...follow.attachment, pinned: true }]);
  });

  // ---- Model and context window (design § In-panel configuration) ---------

  const defaultProvider = $derived(providers.find((p) => p.isDefault) ?? providers[0] ?? null);
  const chosenProvider = $derived(
    session?.model ? (providers.find((p) => p.provider === session?.model?.provider) ?? null) : defaultProvider,
  );
  const chosenModel = $derived(session?.model?.modelId ?? defaultProvider?.modelId ?? "");
  const modelLabel = $derived(
    access.state === "none"
      ? "No model set up"
      : window_
        ? `${providerName(window_.provider)} · ${window_.model || "no model"}`
        : chosenProvider
          ? `${providerName(chosenProvider.provider)} · ${chosenModel}`
          : "Model",
  );
  const providerOptions = $derived(
    providers.map((p) => ({
      value: p.provider,
      label: `${providerName(p.provider)}${p.isDefault ? " (default)" : ""}${p.hasKey ? "" : " — not set up"}`,
    })),
  );
  const modelSuggestions = $derived.by(() => {
    const p = chosenProvider;
    if (!p) return [];
    return [...new Set([p.modelId, ...(p.recentModels ?? [])].filter((m) => m))];
  });

  // A provider saved in Settings (another window) changes the window and the pack.
  let seenProviders: unknown = null;
  syncOutside(() => {
    const list = modelAccess.providers;
    if (!list || list === seenProviders) return;
    const first = seenProviders === null;
    seenProviders = list;
    if (!first) {
      untrack(() => {
        void refreshWindow().then(() => schedulePreview());
      });
    }
  });

  function windowPhrase(w: ModelWindow): string {
    if (w.overrideTokens || w.source === "override") return "your override";
    if (w.source === "published") return "reported by the provider";
    if (w.source === "default" || w.isDefault) return "a guess — set the real size";
    return "known for this model";
  }

  const windowIsGuess = $derived(
    window_ != null && !window_.overrideTokens && (window_.source === "default" || window_.isDefault),
  );

  async function refreshWindow() {
    const sid = session?.id ?? null;
    const seq = loadSeq;
    try {
      const next = await storyModelWindow(sid);
      if (seq !== loadSeq || (session?.id ?? null) !== sid) return;
      window_ = next;
      windowDraft = next.overrideTokens ? String(next.overrideTokens) : "";
    } catch (e) {
      if (seq === loadSeq && (session?.id ?? null) === sid) fail(e);
    }
  }

  async function refreshOutside(kind: StorySessionKind) {
    if (!flags.mcpClient) {
      outsideChoices = [];
      return;
    }
    if (outsideKind === kind && outsideChoices.length > 0) return;
    const sid = session?.id ?? null;
    const seq = loadSeq;
    const still = () => seq === loadSeq && (session?.id ?? null) === sid;
    try {
      const next = await storyOutsideTools(kind);
      if (!still()) return;
      outsideChoices = next;
      outsideKind = kind;
    } catch (e) {
      if (still()) fail(e);
    }
  }


  async function setModel(provider: string | null, modelId: string | null) {
    if (!session) return;
    const sid = session.id;
    error = null;
    try {
      const model = provider && modelId?.trim() ? { provider, modelId: modelId.trim() } : null;
      const updated = await storySessionSetModel(session.id, model, session.reserve);
      if (!adopt(updated)) return;
      modelDraft = session.model?.modelId ?? "";
      await refreshWindow();
      schedulePreview();
    } catch (e) {
      failFor(sid, e);
    }
  }

  function chooseProvider(provider: string) {
    const p = providers.find((x) => x.provider === provider);
    if (!p) return;
    if (p.isDefault && !session?.model) return;
    void setModel(p.provider, p.modelId);
  }

  async function setReserve(reserve: ReserveSize) {
    if (!session || reserve === session.reserve) return;
    const sid = session.id;
    try {
      const updated = await storySessionSetModel(session.id, session.model ?? null, reserve);
      if (!adopt(updated)) return;
      schedulePreview();
    } catch (e) {
      failFor(sid, e);
    }
  }

  async function saveWindow(clear = false) {
    const provider = chosenProvider?.provider;
    const model = window_?.model || chosenModel;
    if (!provider || !model) return;
    const n = clear ? null : Number(windowDraft.replace(/[,\s_]/g, ""));
    if (!clear && (!Number.isFinite(n) || n === null || n < 1024)) {
      error = "Enter a window of at least 1,024 tokens.";
      errorCode = null;
      return;
    }
    error = null;
    try {
      window_ = await storySetWindow(provider, model, n);
      windowDraft = window_.overrideTokens ? String(window_.overrideTokens) : "";
      await refreshModelAccess();
      schedulePreview();
    } catch (e) {
      fail(e);
    }
  }

  // ---- Story-time anchor ---------------------------------------------------

  const anchorOptions = $derived.by(() => {
    const opts = [{ value: "", label: "Earliest attachment (default)" }];
    for (const a of session?.attachments ?? []) {
      if (a.kind === "item" && a.bookId && a.handle) {
        opts.push({ value: `${a.bookId}/${a.handle}`, label: catalogs[keyOf(a)]?.label ?? keyOf(a) });
      }
    }
    return opts;
  });
  const anchorValue = $derived(
    session?.anchor.chosen && session.anchor.bookId && session.anchor.handle
      ? `${session.anchor.bookId}/${session.anchor.handle}`
      : "",
  );

  async function setAnchor(value: string) {
    if (!session || value === anchorValue) return;
    const sid = session.id;
    const [bookId, handle] = value ? value.split("/") : [null, null];
    try {
      const updated = await storySessionSetContext(
        session.id,
        session.attachments,
        value
          ? { bookId, handle, published: session.anchor.published, chosen: true }
          : { ...session.anchor, chosen: false },
        session.outsideTools,
      );
      if (!adopt(updated)) return;
      schedulePreview();
    } catch (e) {
      failFor(sid, e);
    }
  }

  // ---- Each-call approvals for outside tools -------------------------------

  async function decideCall(callId: string, allow: boolean) {
    try {
      await jobToolApprove(callId, allow);
    } catch (e) {
      fail(e);
    } finally {
      pendingCalls = pendingCalls.filter((row) => row.callId !== callId);
    }
  }

  // ---- Layout --------------------------------------------------------------

  const sessionsShut = $derived(assistantLayout.railsShut.includes("sessions"));
  const contextShut = $derived(assistantLayout.railsShut.includes("context"));

  function sectionOpen(section: Section): boolean {
    return assistantLayout.sectionsOpen.includes(section);
  }

  function setSection(section: Section, open: boolean) {
    if (open !== sectionOpen(section)) {
      updateLayout({ sectionsOpen: toggled(assistantLayout.sectionsOpen, section) });
    }
  }

  const sessionOptions = $derived(
    sessions.map((row) => ({
      value: row.id,
      label: `${KIND_PREFIX[row.kind]}${row.title}`,
    })),
  );

  async function setAttachments(next: StoryAttachment[]) {
    if (!session) {
      return;
    }
    const sid = session.id;
    try {
      const updated = await storySessionSetContext(
        session.id,
        next,
        session.anchor.chosen ? session.anchor : { ...session.anchor, chosen: false },
        session.outsideTools,
      );
      if (!adopt(updated)) return;
      await loadCatalogs(session);
      schedulePreview();
    } catch (e) {
      failFor(sid, e);
    }
  }

  function blank(kind: "book" | "item" | "compendium", a: string, b = ""): StoryAttachment {
    if (kind === "book") {
      return { kind: "book", bookId: a, handle: null, compendiumId: null, pinned: false };
    }
    if (kind === "item") {
      return { kind: "item", bookId: a, handle: b, compendiumId: null, pinned: false };
    }
    return { kind: "compendium", bookId: null, handle: null, compendiumId: a, pinned: false };
  }

  function keyOf(a: StoryAttachment): string {
    if (a.kind === "book") return `book:${a.bookId ?? ""}`;
    if (a.kind === "item") return `item:${a.bookId ?? ""}/${a.handle ?? ""}`;
    return `compendium:${a.compendiumId ?? ""}`;
  }

  function keyLabel(key: string): string {
    const known = optionsByKey.get(key);
    if (known) return known.label;
    const att = session?.attachments.find((a) => keyOf(a) === key);
    return (att && catalogs[keyOf(att)]?.label) || key;
  }

  /**
   * Add and remove context keys. Changes run one at a time against the
   * session as it is then, so quick clicks in the tree and the search box do
   * not overwrite each other. The picker shows the result right away.
   */
  function changeKeys(added: string[], removed: string[]) {
    if (added.length === 0 && removed.length === 0) return;
    const gone = new Set(removed);
    const shown = attachedList.filter((key) => !gone.has(key));
    pendingKeys = [...shown, ...added.filter((key) => !shown.includes(key))];
    pendingCount += 1;
    contextChain = contextChain
      .then(async () => {
        const current = session?.attachments ?? [];
        const kept = current.filter((a) => !gone.has(keyOf(a)));
        const have = new Set(kept.map((a) => keyOf(a)));
        const fresh = added
          .filter((key) => !have.has(key))
          .map((key) => optionsByKey.get(key)?.attachment)
          .filter((a): a is StoryAttachment => a != null);
        if (!session) {
          if (fresh.length > 0) await newChat(fresh);
          return;
        }
        if (fresh.length === 0 && kept.length === current.length) return;
        await setAttachments([...kept, ...fresh]);
      })
      .finally(() => {
        pendingCount -= 1;
        if (pendingCount === 0) pendingKeys = null;
      });
  }

  function clearContext() {
    changeKeys([], [...attachedList]);
  }

  async function removeAttachment(key: string) {
    if (!session) return;
    await setAttachments(session.attachments.filter((a) => keyOf(a) !== key));
  }

  async function togglePin(key: string) {
    if (!session) return;
    await setAttachments(
      session.attachments.map((a) => (keyOf(a) === key ? { ...a, pinned: !a.pinned } : a)),
    );
  }

  async function togglePublished() {
    if (!session) return;
    const sid = session.id;
    try {
      const updated = await storySessionSetContext(
        session.id,
        session.attachments,
        { ...session.anchor, published: !session.anchor.published },
        session.outsideTools,
      );
      if (!adopt(updated)) return;
      schedulePreview();
    } catch (e) {
      failFor(sid, e);
    }
  }

  async function toggleTool(id: string) {
    if (!session) return;
    const sid = session.id;
    const has = session.outsideTools.includes(id);
    try {
      const updated = await storySessionSetContext(
        session.id,
        session.attachments,
        session.anchor,
        has ? session.outsideTools.filter((t) => t !== id) : [...session.outsideTools, id],
      );
      if (!adopt(updated)) return;
    } catch (e) {
      failFor(sid, e);
    }
  }

  function schedulePreview() {
    previewTimer?.cancel();
    previewTimer = afterDelay(250, () => {
      previewTimer = null;
      void runPreview();
    });
  }

  /** Only the newest preview lands, even for the same chat. */
  let previewSeq = 0;

  async function runPreview() {
    if (!session) {
      preview = null;
      return;
    }
    const sid = session.id;
    const mine = ++previewSeq;
    try {
      const next = await storyPreview(sid, draft || "…");
      if (mine === previewSeq && session?.id === sid) preview = next;
    } catch (e) {
      if (mine === previewSeq && session?.id === sid) fail(e);
    }
  }

  async function send(intent: "summarize" | "summarize-rows" | null = null) {
    if (!session || busy || !draft.trim()) {
      return;
    }
    error = null;
    errorCode = null;
    // Everything this send needs is taken now. The writer may switch chats
    // during the save or the call, and nothing may leak into the other chat.
    const text = draft;
    const sid = session.id;
    const levels =
      session.kind === "planning"
        ? { Compendium: compendiumLevel, Planning: planLevel }
        : { Compendium: compendiumLevel };
    busyId = sid;
    onBusy?.(true);
    streaming = "";
    liveTools = [];
    draft = "";
    /** Put the text back in its own chat's composer, keeping anything typed since. */
    const giveBack = () => restoreDraft(sid, text);
    const settle = () => {
      if (busyId === sid) {
        busyId = null;
        summarizing = false;
        onBusy?.(false);
      }
    };
    try {
      const dirty = (await dirtyFiles?.()) ?? [];
      const report = await storySend(sid, text, levels, dirty, intent);
      if (report.blocked) {
        settle();
        if (!intent) giveBack();
        if (session?.id === sid) preview = report;
        else leaveFor(sid, { preview: report });
        return;
      }
      if (session?.id !== sid) return;
      preview = report;
      shownReport = report;
      shownTurn = null;
      // The reply is running now; a failed reload must not undo the send.
      void storySessionLoad(sid)
        .then((loaded) => {
          if (session?.id === sid) session = loaded;
        })
        .catch(() => {});
    } catch (e) {
      settle();
      giveBack();
      if (session?.id === sid) {
        fail(e);
      } else {
        const err = formatInvokeError(e);
        leaveFor(sid, { error: err.message, code: err.code });
      }
    }
  }

  async function stop() {
    try {
      await storyAbort();
    } catch (e) {
      fail(e);
    }
  }

  async function rename(title: string) {
    if (!session || !title.trim() || title === session.title) return;
    const sid = session.id;
    try {
      const updated = await storySessionRename(session.id, title);
      if (!adopt(updated)) return;
      await refreshSessions();
    } catch (e) {
      failFor(sid, e);
    }
  }

  async function remove() {
    if (!session) return;
    try {
      setFollowing(session.id, null);
      await storySessionDelete(session.id);
      session = null;
      preview = null;
      shownReport = null;
      await refreshSessions();
    } catch (e) {
      fail(e);
    }
  }

  function copyText(text: string) {
    if (!session) return;
    chatCopyStash.current = { text, sessionId: session.id };
    void navigator.clipboard?.writeText(text).catch(() => {});
  }

  function onThreadCopy() {
    const picked = window.getSelection()?.toString() ?? "";
    if (session && picked.trim()) {
      chatCopyStash.current = { text: picked, sessionId: session.id };
    }
  }

  function onEvent(ev: StoryEvent) {
    // The running reply may belong to a session that is no longer on screen.
    if (ev.sessionId !== busyId && ev.sessionId !== session?.id) {
      return;
    }
    const here = session?.id === ev.sessionId;
    const running = ev.sessionId === busyId;
    if (ev.type === "pack") {
      if (here) shownReport = ev.report;
    } else if (ev.type === "delta") {
      if (running) streaming += ev.delta;
    } else if (ev.type === "tool") {
      if (running) liveTools = [...liveTools, { name: ev.name, status: ev.status, reason: ev.reason }];
    } else if (ev.type === "end") {
      if (running) {
        busyId = null;
        onBusy?.(false);
        pendingCalls = [];
        streaming = "";
        liveTools = [];
        summarizing = false;
      }
      if (here) {
        if (ev.turn?.report) {
          shownReport = ev.turn.report;
          shownTurn = ev.turn.id;
        }
        if (ev.error) {
          error = ev.error;
        }
      } else if (ev.error) {
        leaveFor(ev.sessionId, { error: ev.error });
      }
      if ((ev.turn?.proposals.length ?? 0) > 0) {
        onPatch?.();
      }
      void storySessionLoad(ev.sessionId).then((s) => {
        if (session?.id === s.id) session = s;
      });
      void refreshSessions();
      schedulePreview();
    }
  }

  function showTurn(id: string, report: PackReport | null | undefined) {
    if (!report) return;
    shownTurn = id;
    shownReport = report;
  }

  function statusWord(e: PackEntry): string {
    if (e.status === "included") return "Included";
    if (e.status === "partial") return "Partly included";
    return "Left out";
  }

  const report = $derived(shownReport ?? preview);

  /** What a closed Context section still tells the writer: what the chat reads. */
  const contextSummary = $derived.by(() => {
    const list = session?.attachments ?? [];
    if (list.length === 0) return "";
    const names = list.map((a) => {
      const name = catalogs[keyOf(a)]?.label ?? keyLabel(keyOf(a));
      return followingKey === keyOf(a) ? `${name} (following)` : name;
    });
    return names.join(", ");
  });

  const KIND_TAG = $derived<Record<StorySessionKind, string>>({
    chat: "Chat",
    workshop: "Workshop",
    planning: planMethod ?? "Planning",
  });
  const KIND_PREFIX = $derived<Record<StorySessionKind, string>>({
    chat: "",
    workshop: "Workshop · ",
    planning: `${planMethod ?? "Planning"} · `,
  });

  const starters = [
    "What does this set up for later?",
    "Where does the pacing drag?",
    "Does anything here contradict the Compendium?",
  ];

  // A new session that follows the seed prop (the scene-or-chapter case, Workshop).
  syncOutside(() => {
    if (seed && seed.nonce !== lastSeed) {
      lastSeed = seed.nonce;
      const attachments = seed.attachment ? [{ ...seed.attachment, pinned: true }] : [];
      const message = seed.message;
      const autoSend = seed.autoSend === true;
      const intent = seed.intent ?? null;
      void newChat(attachments, seed.title, seed.kind ?? "chat", seed.plan ?? null, {
        message,
        autoSend,
        intent,
      }).then(() => {
        if (message && !autoSend) draft = message;
      });
    }
  });

  // A Snowflake session follows the step open in the Plan view.
  syncOutside(() => {
    const s = session;
    const step = planStep;
    if (!s || s.kind !== "planning" || !step) return;
    if (s.plan?.bookId === step.bookId && s.plan?.step === step.step) return;
    void storySessionSetPlan(s.id, step)
      .then((next) => {
        if (session?.id === next.id) session = next;
      })
      .catch(fail);
  });

  // Another work can have its own settings: the plan step, the anchor, or the
  // followed document moved.
  syncOutside(() => {
    if (session && workOf(session) !== settingsWork) untrack(() => void refreshSettings());
  });

  onMount(() => {
    listeners.add(listen<StoryEvent>("story:event", (e) => onEvent(e.payload)));
    listeners.add(listen("agent:permissions", () => void refreshSettings()));
    listeners.add(
      listen<JobEvent>("job:event", (e) => {
        const p = e.payload;
        // A story chat turn has no job id; a job's own approvals are not ours.
        if (!busy || p.jobId || p.type !== "tool_approval_needed" || !p.callId) return;
        const callId = p.callId;
        if (!pendingCalls.some((row) => row.callId === callId)) {
          pendingCalls = [
            ...pendingCalls,
            { callId, server: p.server ?? "", tool: p.tool ?? "", argsPreview: p.argsPreview ?? "" },
          ];
        }
      }),
    );
    stopWatching = watchModelAccess();
    void (async () => {
      await refreshSessions();
      await refreshWindow();
      if (!session && sessions[0] && !seed) {
        await open(sessions[0].id);
      }
    })();
  });

  onDestroy(() => {
    listeners.dispose();
    stopWatching?.();
    previewTimer?.cancel();
  });
</script>

  {#snippet workNode(bookId: string, node: ContextNode, covered: string | null)}
    {const key = $derived(`item:${bookId}/${node.item.handle}`)}
    <TreeItem
      value={key}
      label={node.item.name}
      class={covered ? "ctx-row covered" : "ctx-row"}
      title={covered ? `Already in this chat with ${covered}` : undefined}
    >
      <TreeItemLabel class="ctx-label">
        {#if node.children.length > 0}
          <TreeItemIndicator class="ctx-chevron">▸</TreeItemIndicator>
        {:else}
          <span class="ctx-chevron" aria-hidden="true"></span>
        {/if}
        <TreeItemCheckbox class="ctx-check" />
        <span class="ctx-name">{node.item.name}</span>
        <span class="ctx-level" aria-hidden="true">{label(levelOf(node.item))}</span>
      </TreeItemLabel>
      {#if node.children.length > 0}
        <TreeGroup>
          {#each node.children as child (child.item.handle)}
            {@render workNode(bookId, child, covered ?? (attachedKeys.has(key) ? node.item.name : null))}
          {/each}
        </TreeGroup>
      {/if}
    </TreeItem>
  {/snippet}

{#snippet sessionsList()}
  <div class="new-row">
    <Button class="primary" data-testid="story-new" onclick={() => void newChat()}>New chat</Button>
    {#if flags.workshopEnabled}
      <Button class="tool" data-testid="story-new-workshop" onclick={() => void newChat([], "", "workshop")}>New Workshop</Button>
    {/if}
  </div>
  <ul>
    {#each sessions as row (row.id)}
      <li>
        <Button
          class="session{session?.id === row.id ? ' on' : ''}"
          onclick={() => void open(row.id)}
        >
          <span class="name">{row.title}</span>
          <span class="meta">{KIND_PREFIX[row.kind]}{row.turns} {row.turns === 1 ? "message" : "messages"}</span>
        </Button>
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet levelSwitch(area: SwitchArea, level: AgentLevel, testId: string)}
  {const off = $derived(switchOffText(area, settings[area]))}
  {#if off}
    <span class="meta level-off" data-testid={testId}>
      {off} <Button class="link" onclick={() => onOpenSettings?.("agents")}>Settings → Agent permissions</Button>.
    </span>
  {:else}
    <label class="check">
      {area}
      <ChoiceSelect
        value={level}
        ariaLabel={`${area} for this message`}
        disabled={busyHere}
        options={levelOptions(area, settings[area])}
        data-testid={testId}
        onchange={(next) => (choices[area] = next as AgentLevel)}
      />
    </label>
  {/if}
{/snippet}

{#snippet threadCol()}
    {#if session}
      {#if placement === "full"}
      <header class="thread-head">
        <Input
          class="title"
          aria-label="Chat title"
          value={session.title}
          onchange={(e) => void rename((e.currentTarget as HTMLInputElement).value)}
        />
        {#if session.kind !== "chat"}
          <span class="kind-tag" data-testid="story-kind">{KIND_TAG[session.kind]}</span>
        {/if}
        <Button class="tool" onclick={() => void remove()}>Delete chat</Button>
      </header>
      {/if}
      {#if session.turns.length === 0 && !busyHere}
        <div class="starter" data-testid="story-starter">
          {#if session.kind === "planning"}
            <p>
              This coach writes the open step from your draft when you press Summarize. A queued note waits in the Inbox until you Accept it.
            </p>
          {:else if session.attachments.length === 0}
            <p>
              Add a scene, chapter, or Compendium entry under Context so the editor has something to read.
              {#if placement === "dock"}Open a scene and the chat follows it.{/if}
            </p>
          {:else}
            <p>
              The editor reads {session.attachments.map((a) => catalogs[keyOf(a)]?.label ?? keyLabel(keyOf(a))).join(", ")}.
            </p>
          {/if}
          {#if session.kind !== "planning"}
          <p class="meta">Try asking:</p>
          <ul class="prompts">
            {#each starters as prompt (prompt)}
              <li>
                <Button class="prompt" onclick={() => { draft = prompt; schedulePreview(); }}>{prompt}</Button>
              </li>
            {/each}
          </ul>
          <p class="meta">It answers from what fits in the model's context window and says what it left out. It does not write your prose.</p>
          {/if}
        </div>
      {/if}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <ol class={["thread", { blank: session.turns.length === 0 && !busyHere }]} oncopy={onThreadCopy} aria-label="Messages">
        {#each session.turns as t (t.id)}
          <li class="turn {t.role}" data-testid="story-turn" data-role={t.role}>
            <p class="who">{t.role === "writer" ? "You" : "Editor"}</p>
            {#if t.error && !t.text}
              <p class="turn-error">{t.error}</p>
            {:else}
              <div class="text">{t.text}</div>
            {/if}
            {#if t.role === "editor"}
              <div class="turn-actions">
                {#if t.text}
                  <Button class="tool" onclick={() => copyText(t.text)}>Copy</Button>
                {/if}
                {#if t.report}
                  <Button
                    class="tool{shownTurn === t.id ? ' on' : ''}"
                    data-testid="story-turn-report"
                    onclick={() => showTurn(t.id, t.report)}>What it read</Button
                  >
                {/if}
                {#if t.applied.length > 0}
                  <span class="meta" data-testid="story-applied">
                    Applied {t.applied.length} {t.applied.length === 1 ? "change" : "changes"}.
                  </span>
                  <Button class="tool" data-testid="story-show-activity" onclick={() => onShowActivity?.()}>
                    See {t.applied.length === 1 ? "it" : "them"} in Activity
                  </Button>
                {/if}
                {#if t.proposals.length > 0 && session.kind === "planning"}
                  {const proposalId = $derived(t.proposals[0])}
                  <span class="meta" data-testid="story-queued">
                    Queued this step. Accept it in the Inbox to fill the note.
                  </span>
                  {#if proposalId}
                    <Button class="primary" data-testid="story-review-patch" onclick={() => onReviewPatch?.(proposalId)}>
                      Review in the Inbox
                    </Button>
                  {/if}
                {:else if t.proposals.length > 0}
                  <span class="meta">Queued {t.proposals.length} Compendium {t.proposals.length === 1 ? "change" : "changes"} in the Inbox</span>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
        {#if busyHere}
          <li class="turn editor live" aria-live="polite">
            <p class="who">Editor</p>
            <div class="text">{streaming || (summarizing ? "Reading the draft and writing this step…" : "Thinking…")}</div>
            {#each liveTools as tool, i (i)}
              <p class="meta">{tool.name}: {tool.status === "included" ? "read" : `left out — ${tool.reason ?? ""}`}</p>
            {/each}
          </li>
        {/if}
      </ol>
      {#each busyHere ? pendingCalls : [] as row (row.callId)}
        <div class="approval" data-testid="tool-approval" role="alert">
          <p>{row.server} / {row.tool} wants to run.</p>
          {#if row.argsPreview}
            <pre class="args">{row.argsPreview}</pre>
          {/if}
          <div class="approval-actions">
            <Button class="primary" onclick={() => void decideCall(row.callId, true)}>Allow</Button>
            <Button class="tool" onclick={() => void decideCall(row.callId, false)}>Deny</Button>
          </div>
        </div>
      {/each}
      {#if access.state === "missing"}
        <p class="notice" role="status" data-testid="story-model-notice">
          {providerName(access.provider)} is not set up, so this chat cannot send.
          <Button class="link" onclick={() => onOpenSettings?.("llm")}>Set it up in Settings → LLM</Button>
          or
          <Button class="link" onclick={() => void setModel(null, null)}>use the default provider</Button>.
        </p>
      {:else if access.state === "failed"}
        <p class="notice" role="status" data-testid="story-model-notice">
          The last connection test of {providerName(access.provider)} failed: {access.message}
          <Button class="link" onclick={() => onOpenSettings?.("llm")}>Settings → LLM</Button>
        </p>
      {:else if access.state === "ready" && access.untested}
        <p class="notice quiet" role="status" data-testid="story-model-notice">
          {providerName(access.provider)} has not been tested since it was saved.
          <Button class="link" onclick={() => onOpenSettings?.("llm")}>Test it in Settings → LLM</Button>
        </p>
      {/if}
      {#if windowIsGuess && window_}
        <p class="notice" role="status" data-testid="story-window-guess">
          {window_.model || "This model"} did not report a context window, so this chat uses {window_.window.toLocaleString()} tokens until you set the real size.
          <Button class="link" onclick={() => setSection("model", true)}>Set the window</Button>
        </p>
      {/if}
      <form
        class="composer"
        onsubmit={(e) => {
          e.preventDefault();
          void send();
        }}
      >
        <Textarea
          data-testid="story-composer"
          aria-label="Message"
          bind:value={draft}
          oninput={() => schedulePreview()}
          rows={3}
          placeholder="Ask about pacing, continuity, an arc, or what a scene sets up."
          disabled={busyHere}
          onkeydown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              void send();
            }
          }}
        ></Textarea>
        <div class="composer-row">
          {@render levelSwitch("Compendium", compendiumLevel, "story-compendium-level")}
          {#if session.kind === "planning"}
            {@render levelSwitch("Planning", planLevel, "story-plan-level")}
          {/if}
          {#if session.kind === "workshop"}
            <span class="meta">Calculator on</span>
          {/if}
          {#if busyHere}
            <Button class="tool" data-testid="story-stop" onclick={() => void stop()}>Stop</Button>
          {:else}
            {#if busy}
              <span class="meta" data-testid="story-busy-elsewhere">A reply is still running in another chat.</span>
            {/if}
            <Button
              type="submit"
              class="primary"
              data-testid="story-send"
              disabled={busy || !draft.trim() || !!preview?.blocked || access.state === "missing"}>Send</Button
            >
          {/if}
        </div>
      </form>
      {#if preview?.blocked}
        <p class="notice" role="alert" data-testid="story-blocked-inline">{preview.blocked}</p>
      {/if}
    {:else}
      <div class="empty">
        {#if placement === "dock"}
          <p>Talk with an editor about {follow ? follow.title : "your story"}. New chat follows the document you have open.</p>
          <Button class="primary" data-testid="story-start" onclick={() => void newChat()}>New chat</Button>
        {:else}
          <p>Talk with an editor about your own story. Tick the books, parts, chapters, scenes, or Compendium entries this chat should read under Context, then ask.</p>
        {/if}
        <p class="meta">The editor answers from what fits in your model's context window and says what it left out. It does not write your prose.</p>
      </div>
    {/if}
    {#if error}
      <p class="error" role="alert">
        {error}
        {#if errorCode === "no-api-key" || errorCode === "settings"}
          <Button class="link" onclick={() => onOpenSettings?.("llm")}>Settings → LLM</Button>
          <Button class="link" onclick={() => onOpenSettings?.("connections")}>Settings → MCP server</Button>
        {/if}
      </p>
    {/if}
{/snippet}

{#snippet contextBody()}
    <div class="picker" data-testid="story-context-picker">
      <Combobox
        multiple
        keepQuery
        value={attachedList}
        itemToLabel={keyLabel}
        onValueChange={(next) => {
          const diff = keyDiff(attachedList, (next ?? []) as string[]);
          changeKeys(diff.added, diff.removed);
        }}
      >
        <ComboboxLabel class="picker-label">Search to add</ComboboxLabel>
        <ComboboxChips class="chips" data-testid="story-context-chips">
          <ComboboxValue>
            {#snippet children(state)}
              {#each state.value as string[] as value, index (value)}
                <ComboboxChip {value} class="chip" data-testid="story-context-chip">
                  <span class="chip-text">{state.labels[index]}</span>
                  <ComboboxChipRemove class="chip-remove" aria-label={`Remove ${state.labels[index]}`}>×</ComboboxChipRemove>
                </ComboboxChip>
              {/each}
            {/snippet}
          </ComboboxValue>
          <ComboboxInput
            class="chips-input"
            data-testid="story-context-search"
            placeholder={attachedList.length ? "Add more…" : "Works, chapters, scenes, Compendium…"}
          />
        </ComboboxChips>
        <ComboboxContent class="aa-select-pop picker-pop">
          <ComboboxEmpty class="meta">Nothing matches.</ComboboxEmpty>
          <ComboboxList>
            {#each searchGroups as group (group.name)}
              <ComboboxGroup>
                <ComboboxGroupLabel class="picker-group">{group.name}</ComboboxGroupLabel>
                {#each group.options as option (option.key)}
                  <ComboboxItem value={option.key} label={option.label}>
                    <span class="opt-text">{option.label}</span>
                    <ComboboxItemIndicator class="opt-check">✓</ComboboxItemIndicator>
                  </ComboboxItem>
                {/each}
              </ComboboxGroup>
            {/each}
          </ComboboxList>
        </ComboboxContent>
      </Combobox>

      {#if placement === "dock"}
        <Button class="link" data-testid="story-context-browse" aria-expanded={showTree} onclick={() => (showTree = !showTree)}>
          {showTree ? "Hide the outline" : "Browse the outline…"}
        </Button>
      {/if}
      {#if placement === "full" || showTree}
      <div class="ctx-tree" data-testid="story-context-tree">
        <Tree
          aria-label="Works"
          checkable
          mode="none"
          checkStrategy="independent"
          bind:checked={treeWorks}
          defaultExpanded={openWork}
          onCheckedChange={(next) => {
            const diff = keyDiff(workChecked, next);
            changeKeys(diff.added, diff.removed);
          }}
        >
          {#each workTrees as { book, nodes } (book.id)}
            {const key = $derived(`book:${book.id}`)}
            <TreeItem value={key} label={book.title} class="ctx-row">
              <TreeItemLabel class="ctx-label">
                {#if nodes.length > 0}
                  <TreeItemIndicator class="ctx-chevron">▸</TreeItemIndicator>
                {:else}
                  <span class="ctx-chevron" aria-hidden="true"></span>
                {/if}
                <TreeItemCheckbox class="ctx-check" />
                <span class="ctx-name">{book.title}</span>
              </TreeItemLabel>
              {#if nodes.length > 0}
                <TreeGroup>
                  {#each nodes as node (node.item.handle)}
                    {@render workNode(book.id, node, attachedKeys.has(key) ? book.title : null)}
                  {/each}
                </TreeGroup>
              {/if}
            </TreeItem>
          {/each}
        </Tree>
        {#if compTypes.length > 0}
          <Tree
            aria-label="Compendium"
            checkable
            mode="none"
            checkStrategy="leaf"
            bind:checked={treeComp}
            onCheckedChange={(next) => {
              const diff = keyDiff(compChecked, next);
              // Ticking a whole type leaves out entries hidden from AI. Those
              // come in only when ticked or searched on their own.
              const added =
                diff.added.length > 1 ? diff.added.filter((key) => !hiddenKeys.has(key)) : diff.added;
              changeKeys(added, diff.removed);
            }}
          >
            <TreeItem value="compendium-root" label="Compendium" class="ctx-row">
              <TreeItemLabel class="ctx-label">
                <TreeItemIndicator class="ctx-chevron">▸</TreeItemIndicator>
                <TreeItemCheckbox class="ctx-check" />
                <span class="ctx-name">Compendium</span>
              </TreeItemLabel>
              <TreeGroup>
                {#each compTypes as group (group.type)}
                  <TreeItem value={`type:${group.type}`} label={group.type} class="ctx-row">
                    <TreeItemLabel class="ctx-label">
                      <TreeItemIndicator class="ctx-chevron">▸</TreeItemIndicator>
                      <TreeItemCheckbox class="ctx-check" />
                      <span class="ctx-name">{group.type}</span>
                      <span class="meta" aria-hidden="true">{group.entries.length}</span>
                    </TreeItemLabel>
                    <TreeGroup>
                      {#each group.entries as entry (entry.id)}
                        <TreeItem value={`compendium:${entry.id}`} label={entryLabel(entry)} class="ctx-row">
                          <TreeItemLabel class="ctx-label">
                            <span class="ctx-chevron" aria-hidden="true"></span>
                            <TreeItemCheckbox class="ctx-check" />
                            <span class="ctx-name">{entry.name}</span>
                            {#if !entry.includeInAi}
                              <span class="meta" aria-hidden="true">hidden from AI</span>
                            {/if}
                          </TreeItemLabel>
                        </TreeItem>
                      {/each}
                    </TreeGroup>
                  </TreeItem>
                {/each}
              </TreeGroup>
            </TreeItem>
          </Tree>
        {/if}
      </div>
      {/if}

      <div class="picker-foot">
        <span class="meta">
          {attachedKeys.size === 1 ? "1 item" : `${attachedKeys.size} items`} in this chat. Each chat keeps its own context.
        </span>
        {#if attachedKeys.size > 0}
          <Button class="tool" onclick={() => clearContext()}>Clear</Button>
        {/if}
      </div>
    </div>

    {#if session}
      <ul class="attachments">
        {#each session.attachments as a (keyOf(a))}
          {const cat = $derived(catalogs[keyOf(a)])}
          <li data-testid="story-attachment">
            <div class="att-main">
              <span class="att-level">
                {cat?.levelLabel ?? a.kind}
                {#if followingKey === keyOf(a)}
                  <span class="following" data-testid="story-following">Following</span>
                {/if}
              </span>
              <span class="att-name">{cat?.label ?? keyOf(a)}</span>
              {#if cat}
                <span class="meta">{cat.words.toLocaleString()} words · about {tokens(cat.bytes)} tokens</span>
              {/if}
            </div>
            <div class="att-actions">
              {#if followingKey === keyOf(a)}
                <Button
                  class="tool"
                  data-testid="story-keep"
                  title="Stop following the open document and keep this item in the chat."
                  onclick={() => keepFollowed()}>Keep</Button
                >
              {/if}
              <Button
                class="tool{a.pinned ? ' on' : ''}"
                data-testid="story-pin"
                aria-pressed={a.pinned}
                title="A pinned item is never dropped. If it does not fit, the send is refused."
                onclick={() => void togglePin(keyOf(a))}>{a.pinned ? "Pinned" : "Pin"}</Button
              >
              <Button class="tool" aria-label={`Remove ${cat?.label ?? keyOf(a)}`} onclick={() => void removeAttachment(keyOf(a))}>Remove</Button>
            </div>
          </li>
        {/each}
      </ul>
      {#if placement === "dock" && follow && !followingKey}
        <Button class="tool" data-testid="story-follow" onclick={() => void startFollowing()}>
          Follow the open {follow.attachment.kind === "compendium" ? "entry" : "document"}
        </Button>
      {/if}
      <label class="field">
        <span class="meta">Facts as of</span>
        <ChoiceSelect
          value={anchorValue}
          options={anchorOptions}
          ariaLabel="Story-time anchor"
          data-testid="story-anchor"
          onchange={(v) => void setAnchor(v)}
        />
      </label>
      <label class="check">
        <AaCheck checked={session.anchor.published} onToggle={() => void togglePublished()} />
        Only what readers have seen (release order)
      </label>
      {#if outsideChoices.length > 0}
        <div class="outside" data-testid="outside-tools">
          <p class="meta">
            Outside tools for this {session.kind === "workshop" ? "Workshop" : "chat"}. Text you allow the agent to send to outside tools leaves AuthorAssist. Their output is untrusted and counts against the budget.
          </p>
          {#each outsideChoices as tool (tool.id)}
            <label class="check">
              <AaCheck checked={session.outsideTools.includes(tool.id)} onToggle={() => void toggleTool(tool.id)} />
              {tool.serverLabel} / {tool.tool}
            </label>
          {/each}
        </div>
      {/if}
    {/if}

{/snippet}

{#snippet modelBody()}
  <div class="model" data-testid="story-model">
    {#if !session}
      <p class="meta">Open or start a chat to choose its model.</p>
    {:else if access.state === "none" || providers.length === 0}
      <p class="meta">
        No model is set up.
        <Button class="link" onclick={() => onOpenSettings?.("llm")}>Settings → LLM</Button>
      </p>
    {:else}
      <label class="field">
        <span class="meta">Provider</span>
        <ChoiceSelect
          value={chosenProvider?.provider ?? ""}
          options={providerOptions}
          ariaLabel="Provider"
          data-testid="story-provider"
          onchange={(v) => chooseProvider(v)}
        />
      </label>
      <label class="field">
        <span class="meta">Model</span>
        <span class="row">
          <Input
            aria-label="Model id"
            data-testid="story-model-id"
            list="story-model-ids"
            bind:value={modelDraft}
            placeholder={chosenModel}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void setModel(chosenProvider?.provider ?? null, modelDraft || chosenModel);
              }
            }}
          />
          <Button
            class="tool"
            data-testid="story-model-save"
            onclick={() => void setModel(chosenProvider?.provider ?? null, modelDraft || chosenModel)}>Use</Button
          >
        </span>
        <datalist id="story-model-ids">
          {#each modelSuggestions as m (m)}
            <option value={m}></option>
          {/each}
        </datalist>
      </label>
      {#if session.model}
        <Button class="link" data-testid="story-model-default" onclick={() => void setModel(null, null)}>
          Use the default provider ({defaultProvider ? providerName(defaultProvider.provider) : "none"})
        </Button>
      {:else}
        <p class="meta">This chat uses the default provider.</p>
      {/if}
      {#if chosenProvider && !chosenProvider.hasKey}
        <p class="meta warn">
          {chosenProvider.provider} has no key or endpoint yet.
          <Button class="link" onclick={() => onOpenSettings?.("llm")}>Settings → LLM</Button>
        </p>
      {/if}
      <div class="field">
        <span class="meta">Context window</span>
        {#if window_}
          <span class="meta" data-testid="story-window">
            {window_.window.toLocaleString()} tokens · {windowPhrase(window_)}
          </span>
        {/if}
        <span class="row">
          <Input
            aria-label="Context window override in tokens"
            data-testid="story-window-input"
            inputmode="numeric"
            bind:value={windowDraft}
            placeholder="Override, e.g. 32768"
          />
          <Button class="tool" data-testid="story-window-save" onclick={() => void saveWindow()}>Set</Button>
          {#if window_?.overrideTokens}
            <Button class="tool" onclick={() => void saveWindow(true)}>Clear</Button>
          {/if}
        </span>
      </div>
      <div class="field">
        <span class="meta" id="story-reserve-label">Kept for the answer</span>
        <RadioGroup
          class="reserve"
          aria-labelledby="story-reserve-label"
          value={session.reserve}
          onValueChange={(v) => {
            if (v) void setReserve(v as ReserveSize);
          }}
        >
          <label><AaRadio value="auto" data-testid="story-reserve-auto" /> Auto</label>
          <label><AaRadio value="short" data-testid="story-reserve-short" /> Short</label>
          <label><AaRadio value="medium" data-testid="story-reserve-medium" /> Medium</label>
          <label><AaRadio value="long" data-testid="story-reserve-long" /> Long</label>
        </RadioGroup>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet reportBody()}
    <section class="budget" data-testid="story-budget" aria-label="Context budget">
      <h3>{shownTurn ? "What that answer read" : "Before you send"}</h3>
      {#if report}
        <Meter class="meter" value={report.used} min={0} max={Math.max(report.budget, 1)} aria-label="Context used">
          <MeterTrack class="meter-track">
            <MeterIndicator class={report.blocked ? "meter-fill over" : "meter-fill"} />
          </MeterTrack>
        </Meter>
        <p class="meta">
          About {report.used.toLocaleString()} of {report.budget.toLocaleString()} tokens.
          Window {report.window.toLocaleString()}, {report.reserve.toLocaleString()} kept for the answer.
        </p>
        {#if report.windowIsDefault}
          <p class="meta warn">
            {report.model || "This model"} did not report a context window, so this chat uses {report.window.toLocaleString()} tokens until you set the real size.
            <Button class="link" onclick={() => setSection("model", true)}>Set the window</Button>
          </p>
        {/if}
        {#if report.blocked}
          <p class="blocked" data-testid="story-blocked" role="alert">{report.blocked}</p>
        {/if}
        <ul class="entries">
          {#each report.entries as e (e.key)}
            <li data-testid="story-report-entry" data-status={e.status}>
              <span class="entry-name">{e.label}</span>
              <span class="entry-status">{statusWord(e)}</span>
              {#if e.status === "partial" && e.firstIncluded}
                <span class="meta">{e.firstIncluded}{e.lastIncluded && e.lastIncluded !== e.firstIncluded ? ` through ${e.lastIncluded}` : ""} ({e.includedSources} of {e.totalSources})</span>
              {/if}
              {#if e.reason}
                <span class="meta">{e.reason}</span>
              {/if}
            </li>
          {/each}
        </ul>
        {#if report.droppedTurns > 0}
          <p class="meta">{report.droppedTurns} older {report.droppedTurns === 1 ? "message was" : "messages were"} left out.</p>
        {/if}
      {:else if window_}
        <p class="meta">Window {window_.window.toLocaleString()} tokens{window_.isDefault ? " (a guess)" : ""}.</p>
      {/if}
    </section>
{/snippet}

{#snippet modelSection()}
  <Collapsible open={sectionOpen("model")} onOpenChange={(o) => setSection("model", o)} data-testid="story-section-model">
    <CollapsibleTrigger class="aa-disclosure section-head">Model</CollapsibleTrigger>
    <CollapsiblePanel class="section-body">{@render modelBody()}</CollapsiblePanel>
  </Collapsible>
{/snippet}

{#snippet sections()}
  <Collapsible open={sectionOpen("context")} onOpenChange={(o) => setSection("context", o)} data-testid="story-section-context">
    <CollapsibleTrigger class="aa-disclosure section-head">
      Context{session ? ` (${session.attachments.length})` : ""}
      {#if !sectionOpen("context") && contextSummary}
        <span class="section-summary">{contextSummary}</span>
      {/if}
    </CollapsibleTrigger>
    <CollapsiblePanel class="section-body">{@render contextBody()}</CollapsiblePanel>
  </Collapsible>
  {@render modelSection()}
  <Collapsible open={sectionOpen("report")} onOpenChange={(o) => setSection("report", o)} data-testid="story-section-report">
    <CollapsibleTrigger class="aa-disclosure section-head">
      {shownTurn ? "What it read" : "Budget"}
    </CollapsibleTrigger>
    <CollapsiblePanel class="section-body">{@render reportBody()}</CollapsiblePanel>
  </Collapsible>
{/snippet}

<section
  class={[`story ${placement}`, { "sessions-shut": placement === "full" && sessionsShut, "context-shut": placement === "full" && contextShut, setup: access.state === "none" || access.state === "loading" }]}
  data-testid="story-chat"
  data-placement={placement}
  aria-label="Story chat"
>
  {#if access.state === "loading"}
    <!-- The provider list is a local read; show nothing rather than a chat that may not work. -->
  {:else if access.state === "none"}
    <ModelSetupGuide subscriptionRoute={access.subscriptionRoute} {onOpenSettings} />
  {:else if placement === "full"}
    <aside class={["rail sessions", { shut: sessionsShut }]} id="story-sessions-rail" data-testid="story-sessions-rail">
      <div class="rail-head">
        <EdgeChevron
          edge="left"
          expanded={!sessionsShut}
          label={sessionsShut ? "Show chats" : "Hide chats"}
          controls="story-sessions-rail"
          onToggle={() => updateLayout({ railsShut: toggled(assistantLayout.railsShut, "sessions") })}
        />
        {#if !sessionsShut}<h2>Chats</h2>{/if}
      </div>
      {#if !sessionsShut}
        {@render sessionsList()}
      {/if}
    </aside>
    <div class="thread-col">
      {@render threadCol()}
    </div>
    <aside class={["rail context", { shut: contextShut }]} id="story-context-rail" data-testid="story-context-rail" aria-label="Context">
      <div class="rail-head end">
        {#if !contextShut}
          <Button class="chip" data-testid="story-model-chip" title="Model for this chat" onclick={() => setSection("model", !sectionOpen("model"))}
            >{modelLabel}</Button
          >
        {/if}
        <EdgeChevron
          edge="right"
          expanded={!contextShut}
          label={contextShut ? "Show context" : "Hide context"}
          controls="story-context-rail"
          onToggle={() => updateLayout({ railsShut: toggled(assistantLayout.railsShut, "context") })}
        />
      </div>
      {#if !contextShut}
        <!-- The Chat view has room: context and the report stay open; only Model folds. -->
        <div class="rail-sections">
          <section class="rail-block" aria-label="Context">
            <h3>Context{session ? ` (${session.attachments.length})` : ""}</h3>
            {@render contextBody()}
          </section>
          {@render modelSection()}
          {@render reportBody()}
        </div>
      {/if}
    </aside>
  {:else}
    <header class="dock-head">
      <div class="row session-row">
        {#if sessionOptions.length > 0}
          <ChoiceSelect
            value={session?.id ?? ""}
            options={sessionOptions}
            ariaLabel="Chat"
            data-testid="story-session-select"
            onchange={(id) => void open(id)}
          />
        {/if}
        {#if session && session.kind !== "chat"}
          <span class="kind-tag" data-testid="story-kind">{KIND_TAG[session.kind]}</span>
        {/if}
        <Button class="tool" data-testid="story-new" onclick={() => void newChat()}>New chat</Button>
        {#if session}
          <Button class="tool" data-testid="story-delete" title="Delete this chat" onclick={() => void remove()}>Delete</Button>
        {/if}
      </div>
      <div class="row">
        <Button
          class="chip"
          data-testid="story-model-chip"
          title="Model for this chat"
          onclick={() => setSection("model", !sectionOpen("model"))}>{modelLabel}</Button
        >
        {#if report}
          <Meter class="meter mini" value={report.used} min={0} max={Math.max(report.budget, 1)} aria-label="Context used">
            <MeterTrack class="meter-track">
              <MeterIndicator class={report.blocked ? "meter-fill over" : "meter-fill"} />
            </MeterTrack>
          </Meter>
        {/if}
      </div>
    </header>
    <div class="thread-col">
      {@render threadCol()}
    </div>
    <div class="sections">{@render sections()}</div>
  {/if}
</section>

<style>
  .story {
    flex: 1 1 auto;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    color: var(--aa-ink);
    background: var(--aa-surface);
  }

  /* Chat view: two side rails that each collapse to a thin strip.
     The row is allowed to shrink, so a long thread list scrolls inside the
     rail instead of growing the window over the workspace tabs. */
  .story.full {
    display: grid;
    grid-template-columns: minmax(10rem, 14rem) minmax(0, 1fr) minmax(16rem, 22rem);
    grid-template-rows: minmax(0, 1fr);
  }

  .story.full.sessions-shut {
    grid-template-columns: 2.25rem minmax(0, 1fr) minmax(16rem, 22rem);
  }

  .story.full.context-shut {
    grid-template-columns: minmax(10rem, 14rem) minmax(0, 1fr) 2.25rem;
  }

  .story.full.sessions-shut.context-shut {
    grid-template-columns: 2.25rem minmax(0, 1fr) 2.25rem;
  }

  .rail {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding: var(--aa-space-2) var(--aa-space-3) var(--aa-space-3);
    overflow: auto;
    min-height: 0;
    min-width: 0;
    background: var(--aa-panel, var(--aa-surface));
  }

  .rail.shut {
    padding: var(--aa-space-2) 0;
    align-items: center;
    overflow: hidden;
  }

  .rail.sessions {
    border-right: 1px solid var(--aa-hairline);
  }

  .rail.context {
    border-left: 1px solid var(--aa-hairline);
  }

  .rail-head {
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
    min-height: 1.75rem;
  }

  .rail-head.end {
    justify-content: space-between;
  }

  .rail.shut .rail-head {
    justify-content: center;
  }

  .new-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }

  /* Docked: one column beside the editor. The thread takes the height. */
  .story.dock {
    display: flex;
    flex-direction: column;
  }

  .story.dock .thread-col {
    flex: 1 1 auto;
  }

  /* No model yet: the setup guide alone, centered, in either placement. */
  .story.setup,
  .story.full.setup {
    display: flex;
    flex-direction: column;
    overflow: auto;
  }

  .dock-head {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: var(--aa-space-2) var(--aa-space-3);
    border-bottom: 1px solid var(--aa-hairline);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    min-width: 0;
  }

  .dock-head .session-row > :global(:first-child) {
    flex: 1;
    min-width: 0;
  }

  * :global(.chip) {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--aa-text-sm);
    padding: 0.15rem 0.55rem;
    border-radius: 999px;
    background: var(--aa-sunken);
  }

  * :global(.meter.mini) {
    flex: 1;
    min-width: 3rem;
  }

  .sections {
    flex: 0 1 auto;
    max-height: 45%;
    overflow: auto;
    border-top: 1px solid var(--aa-hairline);
    padding: 0 var(--aa-space-3);
  }

  .section-summary {
    flex: 1;
    min-width: 0;
    margin-left: 0.5rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 400;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .rail-sections {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .rail-block {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding-bottom: var(--aa-space-2);
    border-bottom: 1px solid var(--aa-hairline);
  }

  .rail-head :global(.chip) {
    flex: 0 1 auto;
    min-width: 0;
  }

  .sections :global(.section-head),
  .rail-sections :global(.section-head) {
    display: flex;
    width: 100%;
    padding: 0.45rem 0;
    font-weight: 600;
    font-size: var(--aa-text-md);
  }

  .sections :global(.section-body),
  .rail-sections :global(.section-body) {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding-bottom: var(--aa-space-3);
  }

  .model,
  .model-box {
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
  }

  .model-box {
    margin-top: var(--aa-space-2);
    padding-top: var(--aa-space-2);
    border-top: 1px solid var(--aa-hairline);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    min-width: 0;
  }

  .field :global(input) {
    flex: 1;
    min-width: 0;
  }

  .model :global(.reserve) {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 0.9rem;
    font-size: var(--aa-text-sm);
  }

  .model :global(.reserve label) {
    display: inline-flex;
    gap: 0.3rem;
    align-items: center;
  }

  .kind-tag,
  .following {
    font-size: var(--aa-text-xs);
    padding: 0.05rem 0.4rem;
    border-radius: 999px;
    background: var(--aa-selected);
    color: var(--aa-ink);
    white-space: nowrap;
  }

  .following {
    margin-left: 0.35rem;
  }

  .approval {
    margin: 0 var(--aa-space-3);
    padding: var(--aa-space-2);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
    font-size: var(--aa-text-sm);
  }

  .approval p {
    margin: 0 0 0.3rem;
  }

  .approval .args {
    margin: 0 0 0.4rem;
    max-height: 6rem;
    overflow: auto;
    white-space: pre-wrap;
    font-size: var(--aa-text-xs);
  }

  .approval-actions {
    display: flex;
    gap: 0.35rem;
  }

  .sessions ul,
  .attachments,
  .entries,
  .thread {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  * :global(.session) {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    padding: 0.35rem 0.5rem;
    border-radius: var(--aa-radius-md);
    background: transparent;
    text-align: left;
  }

  * :global(.session.on) {
    background: var(--aa-sunken);
  }

  .name,
  .att-name,
  .entry-name {
    font-size: var(--aa-text-md);
    overflow-wrap: anywhere;
  }

  .meta {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
    line-height: 1.4;
  }

  .thread-col {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
  }

  .thread-head {
    display: flex;
    gap: var(--aa-space-2);
    align-items: center;
    padding: var(--aa-space-2) var(--aa-space-3);
    border-bottom: 1px solid var(--aa-hairline);
  }

  * :global(.title) {
    flex: 1;
    min-width: 0;
    font-size: var(--aa-text-md);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--aa-radius-md);
    padding: 0.2rem 0.35rem;
    color: inherit;
  }

  * :global(.title:focus) {
    border-color: var(--aa-hairline);
  }

  .thread {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: var(--aa-space-3);
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-3);
  }

  .thread.blank {
    display: none;
  }

  .starter {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: var(--aa-space-2);
    padding: var(--aa-space-3);
    max-width: 34rem;
    margin: 0 auto;
    width: 100%;
    box-sizing: border-box;
    line-height: 1.5;
  }

  .starter p {
    margin: 0;
  }

  .prompts {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .prompts :global(.prompt) {
    width: 100%;
    text-align: left;
    padding: 0.45rem 0.7rem;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  .prompts :global(.prompt:hover) {
    background: var(--aa-hover);
  }

  .notice {
    margin: 0 var(--aa-space-3);
    padding: var(--aa-space-2);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
    font-size: var(--aa-text-sm);
    line-height: 1.45;
  }

  .notice.quiet {
    background: transparent;
    color: var(--aa-muted);
  }

  .turn {
    max-width: 46rem;
  }

  .turn.writer {
    align-self: flex-end;
    background: var(--aa-sunken);
    border-radius: var(--aa-radius-md);
    padding: 0.5rem 0.7rem;
  }

  .who {
    margin: 0 0 0.2rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    line-height: 1.5;
    user-select: text;
  }

  .turn-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    align-items: center;
    margin-top: 0.3rem;
  }

  .turn-error,
  .error,
  .blocked {
    color: var(--aa-danger, var(--aa-ink));
    font-size: var(--aa-text-sm);
    margin: 0;
  }

  .error {
    padding: var(--aa-space-2) var(--aa-space-3);
  }

  .composer {
    flex: 0 0 auto;
    display: flex;
    flex-direction: column;
    gap: var(--aa-space-2);
    padding: var(--aa-space-3);
    border-top: 1px solid var(--aa-hairline);
  }

  .composer :global(textarea) {
    width: 100%;
    resize: vertical;
    font: inherit;
  }

  .composer-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--aa-space-2);
    flex-wrap: wrap;
  }

  /* Send keeps its place when the switches wrap. */
  .composer-row > :global(:last-child) {
    margin-left: auto;
  }

  .level-off {
    flex: 1 1 12rem;
    min-width: 0;
  }

  .check {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    font-size: var(--aa-text-sm);
  }

  .empty {
    margin: auto;
    max-width: 30rem;
    padding: var(--aa-space-4, 1.5rem);
    text-align: center;
  }

  h2,
  h3 {
    margin: 0;
    font-size: var(--aa-text-md);
    font-weight: 600;
  }

  .picker {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .picker :global(.picker-label) {
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
  }

  .picker :global(.chips) {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    align-items: center;
    padding: 0.25rem;
    background: var(--aa-sunken);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
  }

  .picker :global(.chips:focus-within) {
    outline: 2px solid var(--aa-focus);
    outline-offset: 1px;
  }

  .picker :global(.chip) {
    display: inline-flex;
    align-items: center;
    gap: 0.2rem;
    max-width: 100%;
    padding: 0.1rem 0.15rem 0.1rem 0.45rem;
    border-radius: 999px;
    background: var(--aa-selected);
    font-size: var(--aa-text-sm);
  }

  .picker :global(.chip[data-highlighted]) {
    outline: 2px solid var(--aa-focus);
  }

  .chip-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .picker :global(.chip-remove) {
    border: none;
    background: transparent;
    color: inherit;
    padding: 0 0.3rem;
    border-radius: 999px;
    cursor: pointer;
    font: inherit;
    line-height: 1.2;
  }

  .picker :global(.chip-remove:hover) {
    background: var(--aa-hover);
  }

  .picker :global(.chips-input) {
    flex: 1 1 8rem;
    min-width: 6rem;
    border: none;
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: var(--aa-text-sm);
    padding: 0.2rem 0.25rem;
    outline: none;
  }

  :global(.picker-pop) {
    max-height: 22rem;
    min-width: 16rem;
  }

  :global(.picker-pop [role="option"]) {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  :global(.picker-pop .opt-check) {
    margin-left: auto;
    color: var(--aa-muted);
  }

  :global(.picker-group) {
    display: block;
    margin: 0.45rem 0.5rem 0.15rem;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .ctx-tree {
    max-height: 18rem;
    overflow: auto;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.2rem;
  }

  .ctx-tree :global([role="tree"]) {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .ctx-tree :global([data-slot="tree-group"]) {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .ctx-tree :global([data-slot="tree-group"][data-closed]) {
    display: none;
  }

  .ctx-tree :global(.ctx-label) {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.15rem 0.25rem;
    padding-left: calc(0.25rem + (var(--tree-level, 1) - 1) * 0.9rem);
    border-radius: var(--aa-radius-sm);
    font-size: var(--aa-text-sm);
    cursor: default;
  }

  .ctx-tree :global([role="treeitem"]:focus-visible > .ctx-label) {
    outline: 2px solid var(--aa-focus);
    outline-offset: -2px;
  }

  .ctx-tree :global(.ctx-label:hover) {
    background: var(--aa-hover);
  }

  .ctx-tree :global(.ctx-chevron) {
    display: inline-flex;
    width: 0.9rem;
    flex: 0 0 0.9rem;
    justify-content: center;
    color: var(--aa-muted);
    transition: transform 120ms ease;
  }

  .ctx-tree :global(.ctx-chevron[data-expanded]) {
    transform: rotate(90deg);
  }

  .ctx-tree :global(.ctx-check) {
    width: 0.95rem;
    height: 0.95rem;
    flex: 0 0 auto;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-sm);
    background: var(--aa-sunken);
    color: var(--aa-canvas);
    font-size: 0.7rem;
    line-height: 1;
    cursor: pointer;
  }

  .ctx-tree :global(.ctx-check[data-checked]),
  .ctx-tree :global(.ctx-check[data-indeterminate]) {
    background: var(--aa-ink);
    border-color: var(--aa-ink);
  }

  .ctx-tree :global(.ctx-check[data-checked])::after {
    content: "✓";
  }

  .ctx-tree :global(.ctx-check[data-indeterminate])::after {
    content: "–";
  }

  .ctx-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-level {
    flex: 0 0 auto;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
  }

  /* Covered by a ticked work or part: still tickable, visibly redundant. */
  .ctx-tree :global(.ctx-row.covered > .ctx-label .ctx-name),
  .ctx-tree :global(.ctx-row.covered > .ctx-label .ctx-check:not([data-checked])) {
    opacity: 0.55;
  }

  .picker-foot {
    display: flex;
    gap: 0.35rem;
    align-items: center;
    justify-content: space-between;
  }

  .attachments li,
  .entries li {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    padding: 0.4rem 0;
    border-bottom: 1px solid var(--aa-hairline);
  }

  .att-main {
    display: flex;
    flex-direction: column;
  }

  .att-level,
  .entry-status {
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .att-actions {
    display: flex;
    gap: 0.3rem;
  }

  * :global(.tool.on) {
    background: var(--aa-sunken);
  }

  .budget {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    margin-top: var(--aa-space-2);
  }

  * :global(.meter) {
    height: 0.4rem;
    border-radius: 999px;
    background: var(--aa-sunken);
    overflow: hidden;
  }

  * :global(.meter-track) {
    height: 100%;
  }

  * :global(.meter-fill) {
    height: 100%;
    background: var(--aa-accent, var(--aa-ink));
  }

  * :global(.meter-fill.over) {
    background: var(--aa-danger, var(--aa-ink));
  }

  .warn {
    color: var(--aa-ink);
  }

  * :global(.link) {
    background: none;
    border: none;
    padding: 0;
    text-decoration: underline;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  /* A narrow Chat view collapses the rails before it squeezes the thread. */
  @media (max-width: 900px) {
    .story.full,
    .story.full.sessions-shut,
    .story.full.context-shut {
      grid-template-columns: 2.25rem minmax(0, 1fr) 2.25rem;
    }

    .story.full .rail:not(.shut) {
      position: absolute;
      z-index: 6;
      top: 0;
      bottom: 0;
      width: min(20rem, 85vw);
      box-shadow: 0 0 0 1px var(--aa-hairline);
    }

    .story.full .rail.sessions:not(.shut) {
      left: 0;
    }

    .story.full .rail.context:not(.shut) {
      right: 0;
    }

    .story.full {
      position: relative;
    }
  }
</style>
