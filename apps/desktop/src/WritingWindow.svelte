<script lang="ts">
  import AaCheck from "./lib/shell/AaCheck.svelte";
  import { Button } from "@ui-sdk/svelte/button";
  import { Input } from "@ui-sdk/svelte/input";
  import { syncOutside } from "./lib/shell/syncOutside.svelte";
  import { isApple } from "@ui-sdk/core/renderer";
  import {
    createMenuController,
    Menu,
    MenuContent,
    MenuContextTrigger,
    MenuItem,
    MenuSeparator,
    MenuTrigger,
  } from "@ui-sdk/svelte/menu";
  import { Dialog, DialogContent } from "@ui-sdk/svelte/dialog";
  import { Tabs, TabsList, TabsTab } from "@ui-sdk/svelte/tabs";
  import { Popover, PopoverContent, PopoverTrigger } from "@ui-sdk/svelte/popover";
  import { Tooltip, TooltipContent, TooltipShortcut, TooltipTrigger } from "@ui-sdk/svelte/tooltip";
  import { useShortcut } from "@ui-sdk/svelte/shortcuts";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import CompendiumPane from "./lib/compendium/CompendiumPane.svelte";
  import CompendiumSheet from "./lib/compendium/CompendiumSheet.svelte";
  import { keepUnsavedSheet, takeUnsavedSheet } from "./lib/compendium/unsavedSheet";
  import EditorWorkspace from "./lib/cm/EditorWorkspace.svelte";
  import MergeHost from "./lib/cm/MergeHost.svelte";
  import AgentActivityList from "./lib/assistant/AgentActivityList.svelte";
  import JobsPanel from "./lib/jobs/JobsPanel.svelte";
  import PatchInbox from "./lib/patches/PatchInbox.svelte";
  import ExportPane from "./lib/export/ExportPane.svelte";
  import SplitHere from "./lib/cm/SplitHere.svelte";
  import ImportPane from "./lib/export/ImportPane.svelte";
  import ConfigShell from "./lib/settings/ConfigShell.svelte";
  import BookBoard from "./lib/shell/BookBoard.svelte";
  import { shortcutById, shortcutLabelKeys } from "./lib/shell/shortcuts";
  import CommandPalette, { type PaletteCommand } from "./lib/shell/CommandPalette.svelte";
  import HoldingsDialog, { type HoldingsChoice } from "./lib/shell/HoldingsDialog.svelte";
  import NewWorkDialog from "./lib/forms/NewWorkDialog.svelte";
  import ReleasePanel from "./lib/forms/ReleasePanel.svelte";
  import {
    APPROX_TOOLTIP,
    categoryName,
    formName,
    levelTitle,
    levelWord,
    wordsWithTarget,
  } from "./lib/forms/forms";
  import EdgeChevron from "./lib/shell/EdgeChevron.svelte";
  import NavTree from "./lib/shell/NavTree.svelte";
  import PlanLadder from "./lib/plan/PlanLadder.svelte";
  import PlanCast from "./lib/plan/PlanCast.svelte";
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import PlanStepBar from "./lib/plan/PlanStepBar.svelte";
  import PlanStartDialog from "./lib/plan/PlanStartDialog.svelte";
  import PlanEditDialog from "./lib/plan/PlanEditDialog.svelte";
  import PlanSceneGrid from "./lib/plan/PlanSceneGrid.svelte";
  import PlanBuildDialog from "./lib/plan/PlanBuildDialog.svelte";
  import PlanChangedDialog from "./lib/plan/PlanChangedDialog.svelte";
  import PlanFreshDialog from "./lib/plan/PlanFreshDialog.svelte";
  import PlanReuseDialog from "./lib/plan/PlanReuseDialog.svelte";
  import {
    CHARACTER_STEPS,
    loadHideHours,
    loadNavMode,
    saveHideHours,
    saveNavMode,
    type NavMode,
  } from "./lib/plan/steps";
  import AssistantPanel from "./lib/assistant/AssistantPanel.svelte";
  import RewritePanel from "./lib/rewrite/RewritePanel.svelte";
  import type { RewriteTarget } from "./lib/rewrite/types";
  import { assistantLayout, updateLayout } from "./lib/assistant/state.svelte";
  import type { AssistantTab } from "./lib/assistant/layout";
  import type { StoryAttachment } from "./lib/ipc.gen";
  import { scenePlaceLabel } from "./lib/shell/scenePlace";
  import { actOf, chapterOf, formatWords, wordTotals } from "./lib/shell/wordTotals";
  import FormatToolbar from "./lib/cm/FormatToolbar.svelte";
  import SourceBar from "./lib/cm/SourceBar.svelte";
  import { loadShowSources, saveShowSources, SOURCE_LABELS, type SourceShare } from "./lib/cm/sources";
  import { loadEditorLook, saveEditorLook, type EditorLook } from "./lib/cm/formatted";
  import ReportPanel from "./lib/attribution/ReportPanel.svelte";
  import { rollupReport, wordRows } from "./lib/attribution/report";
  import { BOLD, COMMENT, heading, ITALIC, SYNOPSIS, type FormatCommand } from "./lib/cm/format";
  import type { SeriesAction } from "./lib/shell/seriesAction";
  import Switcher from "./lib/shell/Switcher.svelte";
  import {
    type ConfigKind,
    openAppWindow,
    openConfigWindow,
  } from "./lib/shell/configWindows";
  import { afterDelay, beginCloseRequested, type Delay } from "./lib/shell/windowClose";
  import SyncPanel from "./lib/sync/SyncPanel.svelte";
  import { attributionPolicy, refreshAttributionPolicy } from "./lib/attribution.svelte";
  import { flags, refreshFlags } from "./lib/flags.svelte";
  import { appearanceState, setAppearance } from "./lib/appearance.svelte";
  import {
    bookClearLock,
    bookCreate,
    workGet,
    workStatus,
    planGet,
    planScopes,
    planEditStep,
    planPackSaveDefault,
    planSetShape,
    planPreview,
    planSetStep,
    planStart,
    planAddStep,
    planIgnoreCheck,
    planRemove,
    planRenameStep,
    planReorderSteps,
    planStillFine,
    planSetCast,
    planTests,
    planSceneList,
    planSetSceneRows,
    planBuildPreview,
    planBuildOutline,
    planUnbuild,
    planFlashSynopsis,
    planWhatChanged,
    planImportOutline,
    planRowLinks,
    planLinkRow,
    planNewVersion,
    planLeftBehind,
    planDraftOutline,
    nwdRead,
    recapCreate,
    bookDelete,
    bookRename,
    seriesCreate,
    universeDelete,
    universeExport,
    universeRename,
    seriesPlaceBook,
    seriesRemove,
    seriesRename,
    compendiumAsOf,
    compendiumList,
    compendiumResolve,
    compendiumRead,
    bookGetIndex,
    replicaGrep,

    bookBoard,
    bookTree,
    formatInvokeError,
    attributionReport,
    holdingsBookFromCollection,
    holdingsCreateCollection,
    holdingsCreateSnippet,
    holdingsDelete,
    holdingsDeparture,
    holdingsEmptyTrash,
    holdingsMoveToBook,
    holdingsSetAside,
    holdingsTree,
    itemCreate,
    itemSplit,
    itemDelete,
    itemEmptyTrash,
    itemMove,
    itemRename,
    orphanDelete,
    orphanRestore,
    orphansList,
    patchList,
    syncStatus,
    universeClearLock,
    universeClose,
    universeCreate,
    universeCurrent,
    universeFollow,
    universeListRecents,
    universeOpen,
    type FsChanged,
    type AttributionReport,
    type IndexTag,
    type InvokeError,
    type BoardCard,
    type BookBoard as BoardModel,
    type FactRetarget,
    type HoldingsTree,
    type ItemDto,
    type OrphanNwd,
    type LibraryCaseDto,
    type DirtyFile,
    type ImportedChat,
    type JobEvent,
    type SyncChip,
    type UniverseDto,
    type CompendiumMeta,
    type PlanPreview,
    type PlanScope,
    type PlanStatus,
    type PlanStepStatus,
    type PlanCheck,
    type PlanSceneRow,
    type PlanBuildPreview,
    type PlanWhatChanged,
    type PlanRowLink,
    type PlanDraftScene,
    type WorkPlace,
    type StoryPlan,
    type CompendiumRead,
    type StorySlice,
    type GrepHit,
    type PatchPreview,
    type WorkPreset,
    type WorkInfo,
    type WorkStatus,
  } from "./lib/ipc";
  import { open as pickFolder } from "@tauri-apps/plugin-dialog";

  type WritingWs = "books" | "compendium" | "chat";
  type MenuId = "file" | "edit" | "view" | "tools" | null;

  let recents = $state<LibraryCaseDto[]>([]);
  let recentsReady = $state(false);
  let current = $state<UniverseDto | null>(null);
  let error = $state<InvokeError | null>(null);
  let newName = $state("");
  let pendingId = $state<string | null>(null);
  let pendingBookId = $state<string | null>(null);
  let openBookId = $state<string | null>(null);
  let libraryOpen = $state(false);
  let busy = $state(false);
  const HOLDINGS_ID = "holdings";

  let trees = $state<{ bookId: string; items: ItemDto[] }[]>([]);
  let asideTrees = $state<{ bookId: string; items: ItemDto[] }[]>([]);
  let holdings = $state<HoldingsTree>({ present: false, items: [] });
  let holdingsPrompt = $state<{
    mode: "aside" | "into" | "collection" | "snippet" | "book";
    bookId: string;
    handle: string;
    name: string;
    facts: FactRetarget[];
  } | null>(null);
  let board = $state<BoardModel | null>(null);
  /** `work.json` of the open book. `stored: false` keeps every string as today. */
  let openWork = $state<WorkInfo | null>(null);
  let openStatus = $state<WorkStatus | null>(null);
  let boardBookId = $state<string | null>(null);
  let collapsedBands = $state<Record<string, boolean>>({});
  let activeRel = $state<string | null>(null);
  let writingWs = $state<WritingWs>("books");
  let compRel = $state<string | null>(null);
  let compSheet = $state<CompendiumRead | null>(null);
  /** The open sheet came back from a closed window with fields that never saved. */
  let compUnsaved = $state(false);
  type SheetHost = {
    saveNow?: () => Promise<boolean>;
    needsChoice?: () => boolean;
    unsavedCopy?: () => CompendiumRead | null;
  };
  let sheetHost = $state<SheetHost | undefined>();
  let compPane = $state<{ createSheet: (type: string) => Promise<void> } | undefined>(undefined);
  let compEntries = $state<CompendiumMeta[]>([]);
  let compListRev = $state(0);
  let dirty = $state(false);
  let wordCount = $state(0);
  /** Heading level (0–4) of the cursor line in the open editor. */
  let cursorHeading = $state(0);
  /** Show sources overlay (per device). */
  let showSources = $state(loadShowSources());
  /** Words by source in the open book scene. */
  let sceneSources = $state<SourceShare[]>([]);

  /** Formatted (markup always hidden) or Source, per device. */
  let editorLook = $state<EditorLook>(loadEditorLook());

  function setEditorLook(look: EditorLook) {
    editorLook = look;
    saveEditorLook(look);
  }

  /** Attribution report for the open book (words by source per scene). */
  let reportOpen = $state(false);
  let report = $state<AttributionReport | null>(null);
  let reportLoading = $state(false);
  let reportTimer: Delay | undefined;

  async function loadReport() {
    const id = openBookId;
    if (!id) {
      report = null;
      return;
    }
    reportLoading = true;
    try {
      const next = await attributionReport(id);
      if (openBookId === id) {
        report = next;
      }
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      reportLoading = false;
    }
  }

  function openReport() {
    reportOpen = true;
    void loadReport();
  }

  /** Outline source bars while Show sources is on; refreshed after the tree reloads (save, accept). */
  syncOutside(() => {
    const on = showSources;
    const id = openBookId;
    void trees;
    reportTimer?.cancel();
    if (!on || !id) {
      return;
    }
    reportTimer = afterDelay(600, () => void loadReport());
  });

  const outlineSources = $derived.by(() => {
    if (!showSources || !report || report.bookId !== openBookId) {
      return null;
    }
    const rolled = rollupReport(openBookItems, report);
    const out = new Map<string, ReturnType<typeof wordRows>>();
    for (const [handle, agg] of rolled) {
      out.set(handle, wordRows(agg));
    }
    return out;
  });

  function toggleSources() {
    showSources = !showSources;
    saveShowSources(showSources);
  }
  let selected = $state<{ bookId: string; handle: string } | null>(null);
  let story = $state<StorySlice | null>(null);
  let findQuery = $state("");
  let findHits = $state<GrepHit[]>([]);
  let findMsg = $state("");
  let tags = $state<string[]>([]);
  let navMode = $state<NavMode>(loadNavMode());
  let hideHours = $state(loadHideHours());
  let planStatus = $state<PlanStatus | null>(null);
  /** The step the writer chose, including a character step that has no note. */
  let planFocusId = $state<string | null>(null);
  /** The plans the open work can have (its own, then each season or story). */
  let planScopeList = $state<PlanScope[]>([]);
  let planScopeChoice = $state<string | null>(null);
  /** The plan the Plan view shows: the work's own, or one season's or story's. */
  const planScope = $derived(
    planScopeChoice && openBookId && planScopeChoice.startsWith(`${openBookId}#`) ? planScopeChoice : openBookId,
  );
  let planBusy = $state(false);
  let planError = $state<string | null>(null);
  let planStartPreview = $state<PlanPreview | null>(null);
  /** Characters not alive at the work's place in story order. */
  let castLeftOut = $state<string[]>([]);
  let planEditOpen = $state(false);
  /** The scene-list rows, for the grid. */
  let sceneRows = $state<PlanSceneRow[]>([]);
  let sceneView = $state<"grid" | "source">("grid");
  let rowLinks = $state<PlanRowLink[]>([]);
  /** Scenario C: the first draft's scenes, and those no row reuses. */
  let draftScenes = $state<PlanDraftScene[]>([]);
  let leftBehind = $state<PlanDraftScene[]>([]);
  let freshOpen = $state(false);
  let reuseRow = $state<number | null>(null);
  let buildPreview = $state<PlanBuildPreview | null>(null);
  /** The last build, for Undo build while it is fresh. */
  let lastBuild = $state<{ created: string[]; scenes: number } | null>(null);
  let whatChanged = $state<PlanWhatChanged | null>(null);

  async function showWhatChanged(step: PlanStepStatus) {
    const id = openBookId;
    if (!id) return;
    try {
      whatChanged = await planWhatChanged(id, step.id);
    } catch (e) {
      planError = formatInvokeError(e).message;
    }
  }

  /** A Plan Check reads every plan note of the work; any one names the work. */
  function checkPlan() {
    const rel = activePlanStep?.noteRel ?? planStatus?.steps.find((s) => s.noteRel)?.noteRel ?? null;
    if (rel) void jobsHost?.checkScene?.(rel, "plan");
  }
  /** Local step tests by step id, from Rust (the same the coach and MCP read). */
  let planChecksByStep = $state<Record<string, PlanCheck[]>>({});
  let tagIndex = $state<IndexTag[]>([]);
  let indexes = $state<Record<string, IndexTag[]>>({});
  let orphans = $state<OrphanNwd[]>([]);
  let frozenRels = $state<string[]>([]);
  let impactCompendiumIds = $state<string[]>([]);
  let assistantHost = $state<ReturnType<typeof AssistantPanel> | undefined>();
  let importedChats = $state<ImportedChat[]>([]);
  let jobBusy = $state(false);
  let jobHeard = $state(false);
  let jobLabel = $state("Job");
  let jobMessage = $state("");
  let jobSyncing = $state(false);
  let syncOpen = $state(false);
  let pageFocus = $state(false);
  let outlineOpen = $state(false);
  let navCollapsed = $state(false);
  let phoneLayout = $state(false);
  let fieldsOpen = $state(false);
  let inboxPreview = $state<PatchPreview | null>(null);
  /** The Assistant panel shows its Inbox tab (design § Assistant panel → Panel layout). */
  const inboxOpen = $derived(
    !(pageFocus && writingWs !== "chat") &&
      (writingWs === "chat" || assistantLayout.open) &&
      assistantLayout.tab === "inbox",
  );
  let mergeFileIdx = $state(0);
  let mergeLive = $state<Record<string, string>>({});
  let overlay = $state<ConfigKind | null>(null);
  let overlayPane = $state<string | null>(null);
  let exportOpen = $state(false);
  let importOpen = $state(false);
  /** Book whose Release panel is open. */
  let releaseBook = $state<string | null>(null);
  let splitOpen = $state(false);
  /** Menu item that opened the overlay, and the control that remains after that item closes. */
  let overlayItem = $state<HTMLElement | null>(null);
  let overlayFallback = $state<HTMLElement | null>(null);
  let overlayHandledEscape = false;
  let splitAbove = $state("");
  let splitBelow = $state("");
  let splitHash = $state("");
  let splitRel = $state<string | null>(null);
  let menuOpen = $state<MenuId>(null);
  const editorMenuCtl = createMenuController();
  let syncChip = $state<SyncChip>("off");
  let inboxCount = $state(0);
  type Editors = {
    saveNow?: (opts?: { evenIfFrozen?: boolean }) => Promise<boolean>;
    prepareSwitch?: () => Promise<boolean>;
    dirtyBuffer?: () => { rel: string; text: string; expectedHash: string } | null;
    dirtyBuffers?: () => DirtyFile[];
    dropSession?: (rel: string | null) => void;
    dropAll?: () => Promise<void>;
    dropClean?: () => void;
    undoEdit?: () => void;
    redoEdit?: () => void;
    findInDoc?: () => void;
    revealLine?: (line: number) => void;
    format?: (cmd: FormatCommand) => void;
    copyEdit?: () => void;
    cutEdit?: () => void;
    pasteEdit?: () => void;
    selectAllEdit?: () => void;
    peekText?: () => string | null;
    peekTextAt?: (path: string) => string | null;
    appendText?: (path: string, text: string) => boolean;
    splitSource?: () => { text: string; expectedHash: string; above: string; below: string } | null;
    pauseAutosave?: (path: string) => boolean;
    replaceClean?: (
      path: string,
      text: string,
      hash: string,
      opts?: { evenIfDirty?: boolean },
    ) => boolean;
    rewriteSelectionInfo?: () => {
      path: string;
      from: number;
      to: number;
      text: string;
      before: string;
      after: string;
    } | null;
    applyRewrite?: (path: string, from: number, to: number, expected: string, next: string) => boolean;
  };
  let editorHost = $state<Editors | undefined>();
  type InboxHost = {
    accept?: () => Promise<void>;
    reject?: () => Promise<void>;
    openPatch?: (id: string) => Promise<void>;
  };
  let inboxHost = $state<InboxHost | undefined>();
  type JobsHost = {
    extractScene?: (scenePath: string | null, transcriptPath?: string | null) => Promise<void>;
    draftRecap?: (recapPath: string, bookId: string, forEpisode: string) => Promise<void>;
    checkScene?: (
      scenePath: string | null,
      scope?: "scene" | "impact" | "recap" | "installment" | "plan" | "plan-vs-draft",
    ) => Promise<void>;
    abortJob?: () => Promise<void>;
  };
  let jobsHost = $state<JobsHost | undefined>();

  const fileMergeOpen = $derived(
    !!inboxPreview &&
      inboxPreview.record.kind !== "finding" &&
      inboxPreview.record.files.length > 0,
  );
  const showBoard = $derived(writingWs === "books" && !activeRel && !fileMergeOpen);
  const mergeFile = $derived(
    fileMergeOpen && inboxPreview
      ? (inboxPreview.record.files[mergeFileIdx] ?? inboxPreview.record.files[0] ?? null)
      : null,
  );

  async function setWritingWs(next: WritingWs) {
    if (next === writingWs) {
      return;
    }
    writingWs = next;
    try {
      await saveOpen();
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  async function openConfig(kind: ConfigKind, pane?: string) {
    menuOpen = null;
    try {
      await openConfigWindow(kind, pane);
    } catch {
      overlay = kind;
      overlayPane = pane ?? null;
    }
  }

  const sceneTitle = $derived.by(() => {
    if (writingWs === "compendium") {
      return compSheet?.entry.name ?? null;
    }
    if (!selected) {
      return null;
    }
    return itemByHandle(selected.bookId, selected.handle)?.name ?? null;
  });

  const openDocName = $derived.by(() => {
    if (!selected || !activeRel) {
      return null;
    }
    return itemByHandle(selected.bookId, selected.handle)?.name ?? "the open scene";
  });

  const docNames = $derived.by(() => {
    const byPath: Record<string, string> = {};
    const byEntry: Record<string, string> = {};
    for (const tree of trees) {
      for (const item of tree.items) {
        if (item.rel && item.name) {
          byPath[item.rel.replace(/\\/g, "/")] = item.name;
        }
      }
    }
    for (const entry of compEntries) {
      if (!entry.name) {
        continue;
      }
      byEntry[entry.id] = entry.name;
      if (entry.nwd) {
        byPath[entry.nwd.replace(/\\/g, "/")] = entry.name;
      }
    }
    return { byPath, byEntry };
  });

  /**
   * The open document a docked Assistant session follows (design § Follow the
   * open document): the open scene in the Editor, the open sheet in the
   * Compendium. An entry hidden from AI is never followed.
   */
  const followDoc = $derived.by((): { attachment: StoryAttachment; title: string } | null => {
    if (writingWs === "books" && selected && activeRel) {
      const name = itemByHandle(selected.bookId, selected.handle)?.name ?? openDocName ?? "this document";
      return {
        attachment: { kind: "item", bookId: selected.bookId, handle: selected.handle, compendiumId: null, pinned: true },
        title: name,
      };
    }
    if (writingWs === "compendium" && compSheet && compSheet.entry.includeInAi) {
      return {
        attachment: { kind: "compendium", bookId: null, handle: null, compendiumId: compSheet.entry.id, pinned: true },
        title: compSheet.entry.name,
      };
    }
    return null;
  });

  /** The Activity tab is on screen, so the status bar need not repeat the wait line. */
  const activityShown = $derived(
    (writingWs === "chat" || assistantLayout.open) &&
      (assistantLayout.tab === "activity" || !flags.storyChatEnabled),
  );

  async function refreshRecents() {
    try {
      recents = await universeListRecents();
    } finally {
      recentsReady = true;
    }
  }

  async function refreshChip() {
    if (!current) {
      return;
    }
    try {
      syncChip = (await syncStatus()).chip;
    } catch {
      /* keep last */
    }
  }

  async function refreshInboxCount() {
    if (!current) {
      inboxCount = 0;
      return;
    }
    try {
      const items = await patchList();
      inboxCount = items.filter((p) => p.status === "pending" || p.status === "stale").length;
    } catch {
      inboxCount = 0;
    }
  }

  function assignOpenBook(bookId: string | null) {
    const books = current?.universe.books ?? [];
    openBookId = bookId && books.some((book) => book.id === bookId) ? bookId : null;
  }

  async function openAt(id: string, clearLock = false, bookId: string | null = null) {
    // Busy from the first await, so an MCP switch waits for this open.
    busy = true;
    if (current) {
      if (!(await flushAndCloseUniverse())) {
        busy = false;
        return;
      }
      resetWorkspace();
      // The old universe's clean editors can go; one still holding text stays.
      editorHost?.dropClean?.();
    }
    error = null;
    try {
      await adoptOpened(await universeOpen(id, clearLock), bookId);
    } catch (e) {
      const err = formatInvokeError(e);
      error = err;
      if (err.code === "locked") {
        pendingId = id;
        pendingBookId = bookId;
      }
    } finally {
      busy = false;
      settleSwitch();
    }
  }

  /** Show a universe the backend just opened, on `bookId` when it has one. */
  async function adoptOpened(next: UniverseDto, bookId: string | null) {
    current = next;
    pendingId = null;
    pendingBookId = null;
    assignOpenBook(bookId);
    activeRel = null;
    selected = null;
    inboxPreview = null;
    await refreshRecents();
    await refreshTrees();
    await refreshOrphans();
    await refreshChip();
    await refreshInboxCount();
    await refreshAttributionPolicy();
    const kept = takeUnsavedSheet(next.universe.id);
    if (kept) {
      compUnsaved = true;
      applyCompSheet(kept);
      writingWs = "compendium";
      await refreshCompendiumList();
    }
  }

  /**
   * Switch for a Library action. The open universe stays open and shown until
   * the target opens: the backend swaps only on success, so a locked or
   * failing target leaves the writer where they were.
   */
  async function switchKeepingCurrent(id: string, bookId: string | null): Promise<boolean> {
    busy = true;
    try {
      if (!(await leaveOpen())) {
        return false;
      }
      error = null;
      let next: UniverseDto;
      try {
        next = await universeOpen(id, false);
      } catch (e) {
        error = formatInvokeError(e);
        return false;
      }
      resetWorkspace();
      editorHost?.dropClean?.();
      await adoptOpened(next, bookId);
      return true;
    } catch (e) {
      error = formatInvokeError(e);
      return false;
    } finally {
      busy = false;
      settleSwitch();
    }
  }

  /** A switch event came while the window was busy. */
  let switchPending = $state(false);

  /**
   * An MCP connection switched the open universe (`universe:switched`). The
   * backend already closed the old one, so this only reloads what the window
   * shows; it never calls universeOpen or universeClose. While the window is
   * opening a universe itself it waits, then checks what the backend has.
   */
  async function followSwitch() {
    if (busy) {
      switchPending = true;
      return;
    }
    busy = true;
    try {
      const now = await universeCurrent();
      if (!now || now.universe.id === current?.universe.id) {
        await universeFollow();
        return;
      }
      // No buffer from the old universe may save into the new one. Rust
      // refuses window writes until universeFollow below.
      // Clear the active document first, so it is not kept again, then wait
      // for any write in flight.
      resetWorkspace();
      await editorHost?.dropAll?.();
      current = now;
      await universeFollow();
      pendingId = null;
      pendingBookId = null;
      assignOpenBook(null);
      activeRel = null;
      selected = null;
      inboxPreview = null;
      await refreshRecents();
      await refreshTrees();
      await refreshOrphans();
      await refreshChip();
      await refreshInboxCount();
      await refreshAttributionPolicy();
      error = {
        code: "universe-switched",
        message: `An MCP connection opened ${now.universe.name}.`,
      };
    } catch (e) {
      // The window cannot show the new universe; drop the old one's editors
      // anyway, then let writes through so the fence does not stick.
      resetWorkspace();
      await editorHost?.dropAll?.();
      error = formatInvokeError(e);
      await universeFollow().catch(() => {});
    } finally {
      busy = false;
      settleSwitch();
    }
  }

  /** Follow a switch that arrived while the window was busy. */
  function settleSwitch() {
    if (switchPending && !busy) {
      switchPending = false;
      void followSwitch();
    }
  }

  // Any busy section may end while a switch waits, not only the open flows.
  syncOutside(() => {
    if (switchPending && !busy) settleSwitch();
  });

  async function pickCreate() {
    const name = newName.trim();
    if (!name) {
      error = { code: "invalid-name", message: "Name the universe first." };
      return;
    }
    if (busy) {
      return;
    }
    busy = true;
    error = null;
    let closed = false;
    try {
      if (current) {
        if (!(await flushAndCloseUniverse())) {
          return;
        }
        closed = true;
        openBookId = null;
        activeRel = null;
        selected = null;
        trees = [];
        asideTrees = [];
        board = null;
        boardBookId = null;
        compSheet = null;
        compRel = null;
      }
      current = await universeCreate(name);
      newName = "";
      pendingId = null;
      pendingBookId = null;
      openBookId = null;
      activeRel = null;
      selected = null;
      libraryOpen = false;
      await refreshRecents();
      await refreshTrees();
      await refreshChip();
      await refreshAttributionPolicy();
      await refreshInboxCount();
    } catch (e) {
      const err = formatInvokeError(e);
      if (closed) {
        resetWorkspace();
      }
      error = err;
    } finally {
      busy = false;
      settleSwitch();
    }
  }

  async function clearLockAndOpen() {
    if (!pendingId) {
      return;
    }
    busy = true;
    try {
      await universeClearLock(pendingId);
      await openAt(pendingId, true, pendingBookId);
    } catch (e) {
      error = formatInvokeError(e);
      busy = false;
    }
  }

  function rememberOverlayOpener(event?: Event, fallback?: HTMLElement | null) {
    const item = event?.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    let next = fallback instanceof HTMLElement ? fallback : null;
    if (!next && item) {
      const trigger = item.closest(".menu-wrap")?.querySelector("button");
      if (trigger instanceof HTMLElement && trigger !== item) {
        next = trigger;
      }
    }
    overlayItem = item;
    overlayFallback = next;
  }

  // The menu item is still on the page while its menu is open. Once that item
  // closes, focus returns to the menu button or the outline row.
  function overlayFinalFocus(): HTMLElement {
    if (overlayItem?.isConnected) {
      return overlayItem;
    }
    if (overlayFallback?.isConnected) {
      return overlayFallback;
    }
    return document.body;
  }

  function onOverlayOpenChange(
    next: boolean,
    details: { readonly reason: string; readonly canceled: boolean },
    close: () => void,
  ) {
    if (details.canceled || next) {
      return;
    }
    if (details.reason === "escape-key") {
      overlayHandledEscape = true;
      queueMicrotask(() => {
        overlayHandledEscape = false;
      });
    }
    close();
  }

  async function openImport(event?: Event, fallback?: HTMLElement | null) {
    rememberOverlayOpener(event, fallback);
    menuOpen = null;
    try {
      await openAppWindow("import");
    } catch {
      importOpen = true;
    }
  }

  function bookIdFromRel(rel: string | null): string | null {
    if (!rel) {
      return null;
    }
    const parts = rel.replace(/\\/g, "/").split("/");
    return parts[0] === "books" ? (parts[1] ?? null) : null;
  }

  function applyIndexForRel(rel: string | null) {
    const bookId = bookIdFromRel(rel);
    const defs = (bookId && indexes[bookId]) || [];
    tagIndex = defs;
    tags = [...new Set(defs.map((t) => t.name))];
  }

  async function refreshIndexes() {
    if (!current) {
      indexes = {};
      tags = [];
      tagIndex = [];
      return;
    }
    const book = current.universe.books.find((row) => row.id === openBookId);
    const next: Record<string, IndexTag[]> = {};
    if (book) {
      try {
        const index = await bookGetIndex(book.id);
        next[book.id] = index.tags;
        if (book.slug !== book.id) {
          next[book.slug] = index.tags;
        }
      } catch {
        next[book.id] = [];
      }
    }
    indexes = next;
    applyIndexForRel(activeRel);
    void refreshStory(activeRel);
  }

  async function reloadUniverse() {
    if (!current) {
      return;
    }
    try {
      current = await universeCurrent();
    } catch {
      // The rename is already saved. A refresh can wait until the universe lock is free.
    }
  }

  function preferredBoardBook(): string | null {
    const books = current?.universe.books ?? [];
    if (openBookId && books.some((book) => book.id === openBookId)) {
      return openBookId;
    }
    return null;
  }

  async function refreshBoard() {
    const id = preferredBoardBook();
    boardBookId = id;
    if (!id) {
      board = null;
      return;
    }
    try {
      board = await bookBoard(id);
    } catch (e) {
      board = null;
      error = formatInvokeError(e);
    }
  }

  async function refreshTrees() {
    if (!current) {
      trees = [];
      asideTrees = [];
      holdings = { present: false, items: [] };
      holdingsPrompt = null;
      board = null;
      boardBookId = null;
      indexes = {};
      tags = [];
      tagIndex = [];
      return;
    }
    const next: { bookId: string; items: ItemDto[] }[] = [];
    const book = current.universe.books.find((row) => row.id === openBookId);
    if (book) {
      next.push({ bookId: book.id, items: await bookTree(book.id) });
    }
    trees = next;
    asideTrees = asideTrees.filter((tree) => tree.bookId !== openBookId);
    holdings = await holdingsTree();
    await refreshIndexes();
    await refreshBoard();
    await refreshWork();
  }

  async function refreshWork() {
    const id = openBookId;
    if (!id || !current?.universe.books.some((book) => book.id === id)) {
      openWork = null;
      openStatus = null;
      planStatus = null;
      return;
    }
    try {
      openWork = await workGet(id);
      openStatus = await workStatus(id);
    } catch {
      openWork = null;
      openStatus = null;
    }
    void refreshPlan();
  }

  /** The open work's plan, and the saved text of its notes for the step tests. */
  async function refreshPlan() {
    const book = openBookId;
    if (!book) {
      planStatus = null;
      planScopeList = [];
      return;
    }
    try {
      const scopes = await planScopes(book);
      if (openBookId === book) planScopeList = scopes ?? [];
    } catch {
      planScopeList = [];
    }
    const id = planScope;
    if (!id) return;
    try {
      const next = await planGet(id);
      if (planScope !== id) return;
      planStatus = next;
      const checks: Record<string, PlanCheck[]> = {};
      if (next.plan) {
        for (const step of next.steps) {
          if (step.noteRel && step.state !== "off") {
            try {
              checks[step.id] = await planTests(id, step.id);
            } catch {
              checks[step.id] = [];
            }
          }
        }
      }
      if (planScope === id) planChecksByStep = checks;
      const hasScenes = next.plan && next.steps.some((s) => s.id === "scenes" && s.noteRel);
      const rows = hasScenes ? await planSceneList(id).catch(() => []) : [];
      const links = hasScenes ? await planRowLinks(id).catch(() => []) : [];
      const source = next.versionOf?.bookId ?? null;
      const draft = source ? await planDraftOutline(source).catch(() => []) : [];
      const behind = source ? await planLeftBehind(id).catch(() => []) : [];
      if (planScope === id) {
        sceneRows = rows;
        rowLinks = links;
        draftScenes = draft;
        leftBehind = behind;
      }
    } catch (e) {
      planError = formatInvokeError(e).message;
    }
  }

  const planLive = $derived((planStatus?.steps ?? []).filter((s) => s.state !== "off"));
  const focusedPlanStep = $derived(
    planFocusId ? (planLive.find((s) => s.id === planFocusId) ?? null) : null,
  );
  /**
   * A character step has no note. Keep it selected on the plan page instead
   * of leaving for the Compendium (docs/snowflake-design.md § Plan view).
   */
  const characterPlanStep = $derived(
    writingWs === "books" && navMode === "plan" && focusedPlanStep && CHARACTER_STEPS.has(focusedPlanStep.id)
      ? focusedPlanStep
      : null,
  );
  /** The open document is a plan note: show its step bar. */
  const activePlanStep = $derived(
    writingWs === "books" && activeRel ? (planStatus?.steps.find((s) => s.noteRel === activeRel) ?? null) : null,
  );
  const shownPlanStep = $derived(characterPlanStep ?? activePlanStep);
  const planAllChecks = $derived(shownPlanStep ? (planChecksByStep[shownPlanStep.id] ?? []) : []);

  /** The plan's character step number (3 for Snowflake, 1 for Misbelief). */
  const castStepNumber = $derived(planStatus?.steps.find((s) => s.id === "characters")?.number ?? 3);
  const castFill = $derived(
    Object.fromEntries((planStatus?.plan ? planStatus.cast : []).map((c) => [c.id, c.fill])) as Record<
      string,
      "empty" | "partial" | "complete"
    >,
  );
  const castDone = $derived((planStatus?.cast ?? []).filter((c) => c.fill === "complete").length);

  async function setInCast(entryId: string, inCast: boolean) {
    const ids = (planStatus?.cast ?? []).map((c) => c.id).filter((id) => id !== entryId);
    if (inCast) ids.push(entryId);
    await planDo((id) => planSetCast(id, ids));
  }

  const planChecks = $derived(planAllChecks.filter((c) => !c.ignored));
  const planIgnored = $derived(planAllChecks.filter((c) => c.ignored));

  /** Run a plan command for the open work and take its reply. */
  async function planDo(run: (bookId: string) => Promise<PlanStatus>, refreshTree = false) {
    const id = planScope;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      planStatus = await run(id);
      if (refreshTree) await refreshTrees();
      await refreshPlan();
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  function setNavMode(mode: NavMode) {
    navMode = mode;
    saveNavMode(mode);
    if (mode === "plan") {
      void refreshPlan();
      if (compEntries.length === 0) void refreshCompendiumList();
    }
  }

  /** Open one cast member's sheet. The plan step stays selected. */
  async function openCastSheet(entryId: string) {
    await setWritingWs("compendium");
    await openCompEntry(entryId);
  }

  /** The cast chip returns to the character step the writer was on. */
  function backToPlanFromCast() {
    const focused = planLive.find((s) => s.id === planFocusId);
    if (!focused || !CHARACTER_STEPS.has(focused.id)) {
      const step =
        planLive.find((s) => s.id === "characters") ?? planLive.find((s) => CHARACTER_STEPS.has(s.id));
      if (step) planFocusId = step.id;
    }
    void setWritingWs("books").then(() => {
      if (navMode !== "plan") setNavMode("plan");
    });
  }

  async function openPlanStep(step: PlanStepStatus) {
    const id = openBookId;
    if (!id) return;
    planFocusId = step.id;
    if (writingWs !== "books") await setWritingWs("books");
    if (navMode !== "plan") setNavMode("plan");
    if (step.noteHandle) {
      const item = itemByHandle(id, step.noteHandle);
      if (item) {
        await selectItem(id, item);
        return;
      }
    }
    if (CHARACTER_STEPS.has(step.id)) return;
    if (step.id === "draft") {
      if (storedWork?.form === "flash") {
        await flashSynopsis();
        return;
      }
      if (planStatus?.steps.some((s) => s.id === "scenes" && s.noteRel && s.state !== "off")) {
        await beginBuild();
        return;
      }
      backToBoard();
    }
  }

  /** Grid edits: Rust writes the note; the open editor takes the new text. */
  async function saveSceneRows(rows: PlanSceneRow[]) {
    const id = planScope;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      if (!(await ensureSaved("changing the scene list"))) {
        planError = error?.message ?? null;
        return;
      }
      const read = await planSetSceneRows(id, rows);
      editorHost?.replaceClean?.(read.rel, read.text, read.hash);
      sceneRows = await planSceneList(id);
      await refreshPlan();
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  /** A first-draft scene's `%Plan.source` value: `<bookId>/<handle>`. */
  function sourceRef(scene: PlanDraftScene): string {
    const handle = scene.rel.split("/").pop()?.replace(/\.nwd$/, "") ?? "";
    return `${planStatus?.versionOf?.bookId ?? ""}/${handle}`;
  }

  const sourceTitles = $derived(Object.fromEntries(draftScenes.map((s) => [sourceRef(s), s.title])));

  function reuseScene(index: number, scene: PlanDraftScene, carry: "text" | "reference") {
    const rows = sceneRows.map((r) => ({ ...r, plan: { ...r.plan }, notes: [...r.notes] }));
    const row = rows[index];
    if (!row) return;
    row.plan.source = sourceRef(scene);
    row.plan.carry = carry;
    reuseRow = null;
    void saveSceneRows(rows);
  }

  async function confirmFresh(choice: { title: string; cast: boolean; plan: boolean; sceneList: boolean }) {
    const id = openBookId;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      if (!(await ensureSaved("starting a fresh version"))) {
        planError = error?.message ?? null;
        return;
      }
      const result = await planNewVersion({
        sourceBookId: id,
        title: choice.title,
        cast: choice.cast,
        plan: choice.plan,
        sceneList: choice.sceneList,
      });
      freshOpen = false;
      planStartPreview = null;
      await reloadUniverse();
      await switchBook(result.book.id);
      setNavMode("plan");
      await refreshPlan();
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  async function importOutline() {
    const id = planScope;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      if (!(await ensureSaved("importing the outline"))) {
        planError = error?.message ?? null;
        return;
      }
      await planImportOutline(id);
      const rel = planStatus?.steps.find((s) => s.id === "scenes")?.noteRel;
      if (rel) {
        const read = await nwdRead(rel);
        editorHost?.replaceClean?.(rel, read.text, read.hash);
      }
      await refreshPlan();
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  async function beginBuild() {
    const id = planScope;
    if (!id) return;
    planError = null;
    try {
      if (!(await ensureSaved("building the outline"))) {
        planError = error?.message ?? null;
        return;
      }
      buildPreview = await planBuildPreview(id);
    } catch (e) {
      planError = formatInvokeError(e).message;
    }
  }

  async function confirmBuild() {
    const id = planScope;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      if (!(await ensureSaved("building the outline"))) {
        planError = error?.message ?? null;
        return;
      }
      const result = await planBuildOutline(id);
      buildPreview = null;
      lastBuild = { created: result.created, scenes: result.scenes.length };
      planStatus = result.status;
      if (result.sceneListRel) {
        const read = await nwdRead(result.sceneListRel);
        editorHost?.replaceClean?.(result.sceneListRel, read.text, read.hash);
      }
      await refreshTrees();
      await refreshPlan();
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  async function undoBuild() {
    const build = lastBuild;
    if (!build) return;
    await planDo(async (id) => {
      const status = await planUnbuild(id, build.created);
      if (status.kept?.length) {
        planError = `Kept ${status.kept.join(", ")}: those scenes have prose.`;
      }
      return status;
    }, true);
    lastBuild = null;
  }

  async function flashSynopsis() {
    const id = openBookId;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      if (!(await ensureSaved("writing the synopsis"))) {
        planError = error?.message ?? null;
        return;
      }
      const rel = await planFlashSynopsis(id);
      await refreshTrees();
      const item = bookItems(id).find((i) => i.rel === rel);
      if (item) await selectItem(id, item);
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  async function beginPlan(method: string | null = null) {
    const id = openBookId;
    if (!id) return;
    planError = null;
    try {
      if (compEntries.length === 0) await refreshCompendiumList();
      // Characters not alive at this work's place stay out of the starting cast.
      const left: string[] = [];
      for (const entry of compEntries.filter((e) => e.type === "character")) {
        try {
          const resolved = await compendiumResolve(entry.id, id);
          if (resolved.fields.alive === false) left.push(entry.id);
        } catch {
          // Unresolvable entries stay in.
        }
      }
      castLeftOut = left;
      planStartPreview = await planPreview(planScope ?? id, method);
    } catch (e) {
      planError = formatInvokeError(e).message;
    }
  }

  async function confirmPlan(
    steps: string[] | null,
    compendiumIds: string[],
    fromOutline = false,
    shipped = true,
    shape: string | null = null,
  ) {
    const id = planScope;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      planStatus = await planStart({
        bookId: id,
        method: planStartPreview?.method ?? null,
        steps,
        compendiumIds,
        fromOutline,
        shipped,
        shape,
      });
      planStartPreview = null;
      await refreshTrees();
      const scenesStep = fromOutline ? planStatus.steps.find((s) => s.id === "scenes" && s.noteHandle) : undefined;
      const first = scenesStep ?? planStatus.steps.find((s) => s.state !== "off" && s.noteHandle);
      if (first) await openPlanStep(first);
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  async function markPlanStep(step: PlanStepStatus, done: boolean) {
    const id = planScope;
    if (!id) return;
    planBusy = true;
    planError = null;
    try {
      if (!(await ensureSaved("marking the step"))) {
        planError = error?.message ?? null;
        return;
      }
      planStatus = await planSetStep(id, step.id, done ? "done" : "todo");
      await refreshPlan();
    } catch (e) {
      planError = formatInvokeError(e).message;
    } finally {
      planBusy = false;
    }
  }

  /** Your saved version of this plan's method (WM19). */
  let planNotice = $state<string | null>(null);

  async function saveDefault() {
    const id = planScope;
    if (!id) return;
    planError = null;
    try {
      const saved = await planPackSaveDefault(id);
      planNotice = `Saved as your default for new ${saved.pack.label} plans. This work is unchanged; reset it in Settings → Writing methods.`;
    } catch (e) {
      planError = formatInvokeError(e).message;
    }
  }

  async function planFromMenu() {
    await setWritingWs("books");
    setNavMode("plan");
    await refreshPlan();
    if (!planStatus?.plan) await beginPlan();
  }

  const storedWork = $derived(openWork?.stored ? openWork.work : null);

  /** The open scene's handle when it is in the open book (live word count applies). */
  const liveHandle = $derived.by(() => {
    // Off the Editor workspace the bound word count is a Compendium sheet's.
    if (writingWs !== "books" || !activeRel || !openBookId) {
      return null;
    }
    const slug = bookIdFromRel(activeRel);
    const book = current?.universe.books.find((row) => row.id === openBookId);
    if (!book || (slug !== book.slug && slug !== book.id)) {
      return null;
    }
    return handleFromRel(activeRel) || null;
  });
  const openBookItems = $derived(openBookId ? bookItems(openBookId) : []);
  const totals = $derived(
    wordTotals(openBookItems, liveHandle ? { handle: liveHandle, words: wordCount } : null),
  );
  const openChapter = $derived(liveHandle ? chapterOf(openBookItems, liveHandle) : null);
  const openAct = $derived(liveHandle ? actOf(openBookItems, liveHandle) : null);
  /** Book total when each book was first shown, for the "+N this session" figure. */
  const sessionBase = new Map<string, number>();
  const sessionWords = $derived.by(() => {
    if (!openBookId || openBookItems.length === 0) {
      return 0;
    }
    const base = sessionBase.get(openBookId);
    if (base === undefined) {
      sessionBase.set(openBookId, totals.book);
      return 0;
    }
    return totals.book - base;
  });
  /** The open document is a recap in a serial: the Recap job can draft it. */
  const activeRecap = $derived.by(() => {
    if (!activeRel || !openBookId || storedWork?.form !== "serial") {
      return null;
    }
    const handle = activeRel.split("/").pop()?.replace(/\.nwd$/i, "") ?? "";
    if (storedWork.nodes[handle]?.role !== "recap") {
      return null;
    }
    const episode = bookItems(openBookId).find((item) => item.handle === handle)?.parent;
    return episode ? { rel: activeRel, bookId: openBookId, episode } : null;
  });
  /** Non-blocking warning: the open document belongs to an episode edited after publishing (FDD8). */
  const publishedEdit = $derived.by(() => {
    const handle = selected?.handle;
    if (!handle || !openStatus) {
      return null;
    }
    return openStatus.publishedEdits.find((edit) => edit.handles.includes(handle)) ?? null;
  });

  async function newRecap(bookId: string, episode: string) {
    busy = true;
    error = null;
    try {
      await recapCreate(bookId, episode);
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function openWorkSettings(bookId: string) {
    error = null;
    try {
      await openAppWindow("work-settings", bookId);
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function backToBoard() {
    boardBookId = selected?.bookId ?? boardBookId;
    activeRel = null;
    story = null;
    selected = null;
    void refreshBoard();
  }

  async function openBoardCard(card: BoardCard) {
    const id = boardBookId;
    if (!id || !card.rel) {
      return;
    }
    const item = itemByHandle(id, card.handle);
    if (!item) {
      return;
    }
    await selectItem(id, item);
  }

  async function refreshOrphans() {
    if (!current) {
      orphans = [];
      return;
    }
    try {
      orphans = await orphansList();
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function childrenOf(bookId: string, parent: string | null): ItemDto[] {
    const items = trees.find((t) => t.bookId === bookId)?.items ?? [];
    return items
      .filter((i) => (i.parent ?? null) === parent)
      .sort((a, b) => a.order - b.order);
  }

  function itemByHandle(bookId: string, handle: string): ItemDto | undefined {
    return trees.find((t) => t.bookId === bookId)?.items.find((i) => i.handle === handle);
  }

  async function selectItem(bookId: string, item: ItemDto) {
    const nextRel = item.rel ?? null;
    if (nextRel !== activeRel) {
      if (!((await editorHost?.prepareSwitch?.()) ?? true)) {
        return;
      }
    }
    selected = { bookId, handle: item.handle };
    if (bookId !== HOLDINGS_ID) {
      boardBookId = bookId;
    }
    if (nextRel) {
      outlineOpen = false;
      activeRel = nextRel;
      void refreshStory(nextRel);
      applyIndexForRel(nextRel);
    } else {
      activeRel = null;
      story = null;
      if (bookId !== HOLDINGS_ID) {
        void refreshBoard();
      }
    }
  }

  let newWorkOpen = $state(false);
  let newWorkPrefill = $state<{ seriesId: string | null; after: string | null; plan: boolean } | null>(null);

  /** Scenario B: New work on this work's shelf, right after it, with a plan. */
  function planNextWork() {
    const id = openBookId;
    if (!id) return;
    const shelf = (current?.universe.series ?? []).find((s) => s.bookIds.includes(id));
    newWorkPrefill = { seriesId: shelf?.id ?? null, after: id, plan: true };
    newWorkOpen = true;
  }

  function makeBook() {
    if (!current) {
      return;
    }
    error = null;
    newWorkOpen = true;
  }

  async function createWork(choice: { title: string; preset: WorkPreset; plan?: boolean; place?: WorkPlace | null }) {
    if (!current) {
      return;
    }
    busy = true;
    error = null;
    try {
      const book = await bookCreate(choice.title, "", choice.preset, choice.place ?? null);
      newWorkOpen = false;
      if (choice.place) {
        await reloadUniverse();
      } else {
        current = {
          ...current,
          universe: {
            ...current.universe,
            books: [...current.universe.books, book],
          },
        };
      }
      openBookId = book.id;
      selected = null;
      activeRel = null;
      story = null;
      await refreshTrees();
      if (choice.plan) {
        setNavMode("plan");
        await beginPlan();
      }
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  type DocHeading = "H1" | "H2" | "H3";

  function novelRoot(bookId: string): ItemDto | undefined {
    return trees
      .find((t) => t.bookId === bookId)
      ?.items.find((i) => i.itemType === "ROOT" && i.class === "NOVEL");
  }

  function bookItems(bookId: string): ItemDto[] {
    return (
      trees.find((tree) => tree.bookId === bookId)?.items ??
      asideTrees.find((tree) => tree.bookId === bookId)?.items ??
      []
    );
  }

  function titlePage(bookId: string): ItemDto | undefined {
    const root = novelRoot(bookId)?.handle;
    return bookItems(bookId).find(
      (i) => i.itemType === "FILE" && i.heading === "H1" && (i.parent ?? null) === (root ?? null),
    );
  }

  function chaptersOf(bookId: string): ItemDto[] {
    const root = novelRoot(bookId)?.handle;
    return bookItems(bookId)
      .filter(
        (i) =>
          i.itemType === "FILE" && i.heading === "H2" && (i.parent ?? null) === (root ?? null),
      )
      .sort((a, b) => a.order - b.order);
  }

  function parentForScene(bookId: string): string | undefined {
    const sel =
      selected?.bookId === bookId ? itemByHandle(bookId, selected.handle) : undefined;
    if (sel?.itemType === "FILE" && sel.heading === "H2") {
      return sel.handle;
    }
    if (sel?.itemType === "FILE" && sel.heading === "H3") {
      const parent = sel.parent ? itemByHandle(bookId, sel.parent) : undefined;
      if (parent?.heading === "H2") {
        return parent.handle;
      }
    }
    const chapters = chaptersOf(bookId);
    return chapters[chapters.length - 1]?.handle;
  }

  function documentName(bookId: string, heading: DocHeading): string | null {
    const labels: Record<DocHeading, { prompt: string; fallback: string }> = {
      H1: { prompt: "Title page name", fallback: current?.universe.books.find((b) => b.id === bookId)?.title ?? "Title Page" },
      H2: { prompt: "Chapter name", fallback: "Chapter" },
      H3: { prompt: "Scene name", fallback: "Scene" },
    };
    const { prompt, fallback } = labels[heading];
    const entered = window.prompt(prompt, fallback);
    if (entered === null) {
      return null;
    }
    return entered.trim() || fallback;
  }

  async function createDocument(bookId: string, heading: DocHeading, parent: string, name?: string) {
    const chosen = name ?? documentName(bookId, heading);
    if (chosen === null) {
      return;
    }
    busy = true;
    error = null;
    try {
      const item = await itemCreate(bookId, {
        parent,
        itemType: "FILE",
        class: "NOVEL",
        layout: "DOCUMENT",
        name: chosen,
        heading,
      });
      await refreshTrees();
      if (item.rel) {
        if (!((await editorHost?.prepareSwitch?.()) ?? true)) {
          return;
        }
        selected = { bookId, handle: item.handle };
        activeRel = item.rel;
        void refreshStory(item.rel);
      }
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function makeDocument(bookId: string, heading: DocHeading) {
    if (heading === "H1" && titlePage(bookId)) {
      error = {
        code: "invalid-name",
        message: "This novel already has a title page.",
      };
      return;
    }
    const root = novelRoot(bookId)?.handle;
    if (!root) {
      error = { code: "invalid-name", message: "No Novel root to add a document under." };
      return;
    }
    const name = documentName(bookId, heading);
    if (name === null) {
      return;
    }
    let parent = root;
    if (heading === "H3") {
      parent = parentForScene(bookId) ?? "";
      if (!parent) {
        busy = true;
        error = null;
        try {
          const chapter = await itemCreate(bookId, {
            parent: root,
            itemType: "FILE",
            class: "NOVEL",
            layout: "DOCUMENT",
            name: "Chapter",
            heading: "H2",
          });
          parent = chapter.handle;
        } catch (e) {
          error = formatInvokeError(e);
          busy = false;
          return;
        }
        busy = false;
      }
    }
    await createDocument(bookId, heading, parent, name);
  }

  async function makeAct(bookId: string) {
    const entered = window.prompt("Act name", "Act");
    if (entered === null) {
      return;
    }
    const name = entered.trim() || "Act";
    const root = novelRoot(bookId)?.handle;
    if (!root) {
      error = { code: "invalid-name", message: "No Novel root to add an act under." };
      return;
    }
    busy = true;
    error = null;
    try {
      await itemCreate(bookId, {
        parent: root,
        itemType: "FOLDER",
        class: "NOVEL",
        layout: null,
        name,
        heading: null,
      });
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  function targetBookId(): string | undefined {
    if (selected && selected.bookId !== HOLDINGS_ID) {
      return selected.bookId;
    }
    return openBookId ?? undefined;
  }

  async function switchBook(bookId: string) {
    if (!current || bookId === openBookId) {
      return;
    }
    if (!current.universe.books.some((book) => book.id === bookId)) {
      return;
    }
    if (!((await editorHost?.prepareSwitch?.()) ?? true)) {
      return;
    }
    busy = true;
    error = null;
    try {
      openBookId = bookId;
      planFocusId = null;
      selected = null;
      activeRel = null;
      story = null;
      board = null;
      boardBookId = null;
      asideTrees = asideTrees.filter((tree) => tree.bookId !== bookId);
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  function noteDestBook(bookId: string) {
    void ensureBookTree(bookId);
  }

  async function ensureBookTree(bookId: string) {
    if (!bookId || bookId === HOLDINGS_ID) {
      return;
    }
    if (trees.some((tree) => tree.bookId === bookId) || asideTrees.some((tree) => tree.bookId === bookId)) {
      return;
    }
    try {
      const items = await bookTree(bookId);
      if (trees.some((tree) => tree.bookId === bookId) || asideTrees.some((tree) => tree.bookId === bookId)) {
        return;
      }
      asideTrees = [...asideTrees, { bookId, items }];
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  function openSplitHere(event?: Event) {
    if (writingWs !== "books" || !selected || !activeRel) {
      return;
    }
    const cut = editorHost?.splitSource?.();
    if (!cut || !cut.below.trim()) {
      error = {
        code: "empty-selection",
        message: "Place the cursor where the new item should start.",
      };
      return;
    }
    rememberOverlayOpener(event);
    splitAbove = cut.above;
    splitBelow = cut.below;
    splitHash = cut.expectedHash;
    splitRel = activeRel;
    splitOpen = true;
  }

  async function runSplit(kind: "scene" | "chapter" | "act", name: string) {
    if (!selected) {
      return;
    }
    const rel = splitRel;
    if (!rel || editorHost?.peekTextAt?.(rel) !== splitAbove + splitBelow) {
      error = { code: "stale", message: "The document changed. Choose Split here again." };
      splitOpen = false;
      return;
    }
    if (!editorHost?.pauseAutosave?.(rel)) {
      error = { code: "stale", message: "A save is still finishing. Choose Split here again." };
      splitOpen = false;
      return;
    }
    busy = true;
    error = null;
    try {
      const out = await itemSplit({
        bookId: selected.bookId,
        handle: selected.handle,
        expectedHash: splitHash,
        above: splitAbove,
        below: splitBelow,
        kind,
        name,
      });
      const replaced =
        editorHost?.replaceClean?.(rel, splitAbove, out.hash, { evenIfDirty: true }) ?? false;
      await refreshTrees();
      splitOpen = false;
      if (!replaced) {
        error = { code: "stale", message: "The document changed. Choose Split here again." };
        return;
      }
      if (out.item.rel) {
        selected = { bookId: selected.bookId, handle: out.item.handle };
        activeRel = out.item.rel;
        void refreshStory(out.item.rel);
      }
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function openExport(event?: Event) {
    rememberOverlayOpener(event);
    menuOpen = null;
    if (!(await ensureSaved("exporting"))) {
      return;
    }
    try {
      await openAppWindow("export");
    } catch {
      exportOpen = true;
    }
  }

  async function renameSelected() {
    if (!selected || selected.bookId === HOLDINGS_ID) {
      return;
    }
    const item = itemByHandle(selected.bookId, selected.handle);
    const name = window.prompt("Rename", item?.name ?? "");
    if (!name) {
      return;
    }
    busy = true;
    try {
      await itemRename(selected.bookId, selected.handle, name);
      current = await universeCurrent();
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function clearSelectedBookLock() {
    const id = targetBookId();
    if (!id) {
      return;
    }
    busy = true;
    try {
      await bookClearLock(id);
      error = null;
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  function confirmRemoveBook(title: string): boolean {
    return window.confirm(
      `Remove "${title}" from this universe? Its manuscript files will be deleted. Other books stay.`,
    );
  }

  /** Remove one book. `confirmed` is true when the Library already asked. */
  async function removeBook(bookId: string, confirmed = false) {
    const book = current?.universe.books.find((row) => row.id === bookId);
    if (!book || !current) {
      return;
    }
    if (!confirmed && !confirmRemoveBook(book.title)) {
      return;
    }
    busy = true;
    error = null;
    try {
      await bookDelete(bookId);
      for (const item of itemsOf(bookId)) {
        if (item.rel) {
          editorHost?.dropSession?.(item.rel);
        }
      }
      const slug = bookIdFromRel(activeRel);
      if (slug === book.slug || slug === book.id) {
        activeRel = null;
        story = null;
      }
      if (selected?.bookId === bookId) {
        selected = null;
      }
      if (boardBookId === bookId) {
        boardBookId = null;
        board = null;
      }
      const remaining = current.universe.books.filter((row) => row.id !== bookId);
      if (openBookId === bookId) {
        openBookId = remaining[0]?.id ?? null;
        selected = null;
        activeRel = null;
        story = null;
      }
      asideTrees = asideTrees.filter((tree) => tree.bookId !== bookId);
      current = {
        ...current,
        universe: {
          ...current.universe,
          books: remaining,
        },
      };
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function trashSelected() {
    if (!selected) {
      return;
    }
    if (selected.bookId === HOLDINGS_ID) {
      await trashHoldings(selected.handle);
      return;
    }
    busy = true;
    try {
      const rel = activeRel;
      await itemDelete(selected.bookId, selected.handle);
      if (rel?.includes(selected.handle)) {
        editorHost?.dropSession?.(rel);
        activeRel = null;
      }
      selected = null;
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function dropItem(bookId: string, handle: string, newParent: string, newOrder: number) {
    busy = true;
    error = null;
    try {
      await itemMove(bookId, handle, newParent, newOrder);
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function moveSelected(dir: -1 | 1) {
    if (!selected || selected.bookId === HOLDINGS_ID) {
      return;
    }
    const item = itemByHandle(selected.bookId, selected.handle);
    if (!item) {
      return;
    }
    const sibs = childrenOf(selected.bookId, item.parent ?? null);
    const idx = sibs.findIndex((s) => s.handle === item.handle);
    const dest = idx + dir;
    if (dest < 0 || dest >= sibs.length) {
      return;
    }
    busy = true;
    try {
      await itemMove(selected.bookId, item.handle, item.parent ?? "None", dest);
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function emptyTrashFor(bookId: string) {
    if (!window.confirm("Permanently delete items in Trash?")) {
      return;
    }
    busy = true;
    try {
      if (bookId === HOLDINGS_ID) {
        const trash = holdings.items.find((item) => item.class === "TRASH" && item.itemType === "ROOT");
        const captured = trash
          ? subtreeOf(holdings.items, trash.handle)
          : { handles: new Set<string>(), rels: [] as string[] };
        await holdingsEmptyTrash();
        dropCaptured(HOLDINGS_ID, captured);
      } else {
        await itemEmptyTrash(bookId);
      }
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  function subtreeOf(
    items: { handle: string; parent?: string | null; rel?: string | null }[],
    handle: string,
  ): { handles: Set<string>; rels: string[] } {
    const handles = new Set<string>();
    const rels: string[] = [];
    const walk = (currentHandle: string) => {
      if (handles.has(currentHandle)) {
        return;
      }
      handles.add(currentHandle);
      const item = items.find((row) => row.handle === currentHandle);
      if (item?.rel) {
        rels.push(item.rel);
      }
      for (const child of items) {
        if (child.parent === currentHandle) {
          walk(child.handle);
        }
      }
    };
    walk(handle);
    return { handles, rels };
  }

  function dropCaptured(bookId: string, captured: { handles: Set<string>; rels: string[] }) {
    for (const rel of captured.rels) {
      editorHost?.dropSession?.(rel);
    }
    if (activeRel && captured.rels.includes(activeRel)) {
      activeRel = null;
      story = null;
    }
    if (selected && selected.bookId === bookId && captured.handles.has(selected.handle)) {
      selected = null;
    }
  }

  function itemsOf(bookId: string): ItemDto[] {
    if (bookId === HOLDINGS_ID) {
      return holdings.items;
    }
    return trees.find((tree) => tree.bookId === bookId)?.items ?? [];
  }

  async function trashHoldings(handle: string) {
    const captured = subtreeOf(holdings.items, handle);
    busy = true;
    try {
      await holdingsDelete(handle);
      dropCaptured(HOLDINGS_ID, captured);
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  /**
   * Save every open editor before an action reads or rewrites a document on
   * disk. False (and a message) when any save failed; the caller stops.
   */
  async function ensureSaved(before: string): Promise<boolean> {
    let saved = true;
    try {
      saved = (await editorHost?.saveNow?.()) ?? true;
      // The action may rewrite facts on sheets, so unsaved fields go first.
      // Fields that wait for a choice do not stop it; they stay in the pane.
      await sheetHost?.saveNow?.();
    } catch {
      saved = false;
    }
    if (!saved) {
      error = { code: "save-failed", message: `Save the open document before ${before}.` };
    } else if (error?.code === "save-failed") {
      error = null;
    }
    return saved;
  }

  async function savedForMove(): Promise<boolean> {
    return ensureSaved("moving it");
  }

  async function openSetAside(bookId: string, item: ItemDto) {
    busy = true;
    error = null;
    try {
      if (!(await savedForMove())) {
        return;
      }
      const facts = await holdingsDeparture(bookId, item.handle);
      holdingsPrompt = {
        mode: "aside",
        bookId,
        handle: item.handle,
        name: item.name,
        facts,
      };
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  async function openMoveToBook(bookId: string, item: ItemDto) {
    busy = true;
    error = null;
    try {
      if (!(await savedForMove())) {
        return;
      }
      const facts =
        bookId === HOLDINGS_ID ? [] : await holdingsDeparture(bookId, item.handle);
      holdingsPrompt = {
        mode: "into",
        bookId,
        handle: item.handle,
        name: item.name,
        facts,
      };
    } catch (e) {
      error = formatInvokeError(e);
    } finally {
      busy = false;
    }
  }

  function holdingCollections(): { handle: string; name: string }[] {
    const root = holdings.items.find(
      (item) => item.itemType === "ROOT" && item.class === "NOVEL",
    )?.handle;
    return holdings.items
      .filter(
        (item) =>
          item.itemType === "FOLDER" && item.class === "NOVEL" && (item.parent ?? null) === (root ?? null),
      )
      .sort((a, b) => a.order - b.order)
      .map((item) => ({ handle: item.handle, name: item.name }));
  }

  function moveParents(bookId: string): { handle: string; label: string }[] {
    const sourceBookId = holdingsPrompt?.bookId ?? "";
    const sourceHandle = holdingsPrompt?.handle ?? "";
    const items = bookItems(bookId);
    const root = items.find((item) => item.itemType === "ROOT" && item.class === "NOVEL");
    if (!root) {
      return [];
    }
    const blocked = new Set<string>();
    if (sourceBookId === bookId && sourceHandle) {
      const walk = (handle: string) => {
        blocked.add(handle);
        for (const child of items) {
          if (child.parent === handle) {
            walk(child.handle);
          }
        }
      };
      walk(sourceHandle);
    }
    const trashed = (handle: string) => {
      let row = items.find((item) => item.handle === handle);
      const seen = new Set<string>();
      while (row && !seen.has(row.handle)) {
        if (row.class === "TRASH") {
          return true;
        }
        seen.add(row.handle);
        row = row.parent ? items.find((item) => item.handle === row?.parent) : undefined;
      }
      return false;
    };
    const rows: { handle: string; label: string }[] = [];
    if (!blocked.has(root.handle)) {
      rows.push({ handle: root.handle, label: root.name });
    }
    const top = items
      .filter((item) => item.parent === root.handle)
      .sort((a, b) => a.order - b.order);
    for (const item of top) {
      if (blocked.has(item.handle) || trashed(item.handle)) {
        continue;
      }
      if (item.itemType === "FOLDER" && item.class === "NOVEL") {
        rows.push({ handle: item.handle, label: item.name });
        const chapters = items
          .filter(
            (child) =>
              child.parent === item.handle &&
              child.itemType === "FILE" &&
              child.class === "NOVEL" &&
              child.heading === "H2" &&
              child.layout !== "NOTE" &&
              !blocked.has(child.handle) &&
              !trashed(child.handle),
          )
          .sort((a, b) => a.order - b.order);
        for (const chapter of chapters) {
          rows.push({ handle: chapter.handle, label: `${item.name} / ${chapter.name}` });
        }
      } else if (
        item.itemType === "FILE" &&
        item.class === "NOVEL" &&
        item.heading === "H2" &&
        item.layout !== "NOTE"
      ) {
        rows.push({ handle: item.handle, label: item.name });
      }
    }
    return rows;
  }

  async function confirmHoldings(choice: HoldingsChoice) {
    const prompt = holdingsPrompt;
    if (!prompt) {
      return;
    }
    busy = true;
    error = null;
    try {
      if (choice.mode === "aside" || choice.mode === "into") {
        if (!(await savedForMove())) {
          return;
        }
      }
      if (choice.mode === "aside") {
        let collection = choice.collection;
        if (!collection) {
          const created = await holdingsCreateCollection(choice.collectionName);
          collection = created.handle;
        }
        const captured = subtreeOf(itemsOf(prompt.bookId), prompt.handle);
        await holdingsSetAside(prompt.bookId, prompt.handle, collection);
        dropCaptured(prompt.bookId, captured);
      } else if (choice.mode === "into") {
        const sameBook = prompt.bookId !== HOLDINGS_ID && choice.destBookId === prompt.bookId;
        const captured = sameBook ? null : subtreeOf(itemsOf(prompt.bookId), prompt.handle);
        await holdingsMoveToBook(prompt.bookId, prompt.handle, choice.destBookId, choice.parent);
        if (captured) {
          dropCaptured(prompt.bookId, captured);
        }
        asideTrees = asideTrees.filter((tree) => tree.bookId !== choice.destBookId);
      } else if (choice.mode === "collection") {
        await holdingsCreateCollection(choice.name);
      } else if (choice.mode === "book") {
        if (!(await savedForMove())) {
          return;
        }
        const book = await holdingsBookFromCollection(prompt.handle, choice.name, choice.preset);
        if (current) {
          current = {
            ...current,
            universe: {
              ...current.universe,
              books: [...current.universe.books, book],
            },
          };
          openBookId = book.id;
          selected = null;
          activeRel = null;
          story = null;
        }
      } else {
        const item = await holdingsCreateSnippet(prompt.handle, choice.name);
        holdingsPrompt = null;
        await refreshTrees();
        if (item.rel) {
          selected = { bookId: HOLDINGS_ID, handle: item.handle };
          activeRel = item.rel;
          story = null;
        }
        return;
      }
      holdingsPrompt = null;
      await refreshTrees();
    } catch (e) {
      error = formatInvokeError(e);
      try {
        await refreshTrees();
      } catch {
        // The move error is the one to show.
      }
    } finally {
      busy = false;
    }
  }

  function resetWorkspace() {
    current = null;
    openBookId = null;
    pendingBookId = null;
    planFocusId = null;
    activeRel = null;
    story = null;
    writingWs = "books";
    compRel = null;
    compSheet = null;
    compUnsaved = false;
    compEntries = [];
    trees = [];
    asideTrees = [];
    holdings = { present: false, items: [] };
    holdingsPrompt = null;
    board = null;
    boardBookId = null;
    collapsedBands = {};
    selected = null;
    tags = [];
    tagIndex = [];
    indexes = {};
    dirty = false;
    error = null;
    orphans = [];
    editorMenuCtl.close();
    importedChats = [];
    jobBusy = false;
    jobHeard = false;
    jobLabel = "Job";
    jobMessage = "";
    jobSyncing = false;
    inboxPreview = null;
    menuOpen = null;
    syncOpen = false;
    libraryOpen = false;
    pageFocus = false;
    outlineOpen = false;
    fieldsOpen = false;
    frozenRels = [];
    syncChip = "off";
    inboxCount = 0;
  }

  /** Start an Assistant session with a document pinned (#116, Workshop). */
  let chatSeed = $state<{
    attachment: StoryAttachment | null;
    title: string;
    nonce: number;
    kind?: "chat" | "workshop" | "planning";
    plan?: StoryPlan | null;
    message?: string;
    autoSend?: boolean;
    intent?: "summarize" | "summarize-rows" | null;
  } | null>(null);

  /** Open a Snowflake coach session on a plan step. */
  async function askCoach(
    step: PlanStepStatus,
    message?: string,
    opts?: { autoSend?: boolean; intent?: "summarize" | "summarize-rows" },
  ) {
    const id = openBookId;
    if (!id || !flags.storyChatEnabled) return;
    chatSeed = {
      attachment: null,
      title: `Snowflake: ${step.label}`,
      nonce: (chatSeed?.nonce ?? 0) + 1,
      kind: "planning",
      plan: { bookId: id, step: step.id },
      message,
      autoSend: opts?.autoSend,
      intent: opts?.intent ?? null,
    };
    await showAssistant("chat");
  }

  const SUMMARIZE_STEPS = new Set(["sentence", "paragraph", "page", "four-pages", "character-synopses"]);
  const hasDraft = $derived(openBookItems.some((i) => i.class === "NOVEL" && i.heading === "H3" && (i.wordCount ?? 0) > 0));

  function summarizeStep(step: PlanStepStatus) {
    void askCoach(step, `Summarize my draft into the ${step.label} step.`, {
      autoSend: true,
      intent: "summarize",
    });
  }

  function summarizeRows() {
    const step = planStatus?.steps.find((s) => s.id === "scenes");
    if (!step) return;
    void askCoach(step, "Fill the empty POV and What happens cells from the scenes they are linked to.", {
      autoSend: true,
      intent: "summarize-rows",
    });
  }

  /** Selection rewrite (design § Selection rewrite): the span being rewritten. */
  let rewriteTarget = $state<RewriteTarget | null>(null);

  function startRewrite() {
    editorMenuCtl.close();
    menuOpen = null;
    const info = writingWs === "books" ? (editorHost?.rewriteSelectionInfo?.() ?? null) : null;
    if (!info) {
      error = {
        code: "rewrite",
        message: "Select some prose in a manuscript document to rewrite it.",
      };
      return;
    }
    error = null;
    rewriteTarget = info;
  }

  // A rewrite belongs to the document it was asked for.
  syncOutside(() => {
    if (rewriteTarget && (writingWs !== "books" || activeRel !== rewriteTarget.path)) {
      rewriteTarget = null;
    }
  });

  /** Open the docked Assistant on a tab; the Chat view stays full width. */
  async function showAssistant(tab: AssistantTab) {
    assistantHost?.show(tab);
  }

  /** Workshop is a session in the Assistant panel (design § Workshop in the panel). */
  async function openWorkshop() {
    if (!flags.workshopEnabled || !flags.storyChatEnabled) {
      return;
    }
    const doc = followDoc;
    chatSeed = {
      attachment: doc?.attachment ?? null,
      title: doc ? `Workshop: ${doc.title}` : "Workshop",
      nonce: (chatSeed?.nonce ?? 0) + 1,
      kind: "workshop",
    };
    await showAssistant("chat");
  }

  async function chatAbout(level: "scene" | "unit") {
    if (!selected || !flags.storyChatEnabled) {
      return;
    }
    const items = trees.find((t) => t.bookId === selected?.bookId)?.items ?? [];
    const handle =
      level === "unit" ? (chapterOf(items, selected.handle)?.handle ?? null) : selected.handle;
    if (!handle) {
      return;
    }
    const name = itemByHandle(selected.bookId, handle)?.name ?? "";
    chatSeed = {
      attachment: { kind: "item", bookId: selected.bookId, handle, compendiumId: null, pinned: true },
      title: name ? `About ${name}` : "Story chat",
      nonce: (chatSeed?.nonce ?? 0) + 1,
      kind: "chat",
    };
    await showAssistant("chat");
  }

  /** Save the text editors and the open sheet's fields. False when any did not save. */
  async function saveOpen(opts?: { evenIfFrozen?: boolean }): Promise<boolean> {
    const text = (await editorHost?.saveNow?.(opts)) ?? true;
    const fields = (await sheetHost?.saveNow?.()) ?? true;
    return text && fields;
  }

  /**
   * Save the open sheet's fields before another sheet or universe takes its
   * place. False keeps it open, with the choice in view and a message.
   */
  async function leaveSheet(): Promise<boolean> {
    if ((await sheetHost?.saveNow?.()) ?? true) {
      return true;
    }
    if (sheetHost?.needsChoice?.()) {
      writingWs = "compendium";
      libraryOpen = false;
      outlineOpen = false;
      fieldsOpen = true;
      error = {
        code: "sheet-unsaved",
        message: `“${compSheet?.entry.name ?? ""}” has unsaved edits. Choose what to do with them first.`,
      };
    }
    return false;
  }

  /** Save everything before the universe goes away. False keeps it open. */
  async function leaveOpen(): Promise<boolean> {
    const text = (await editorHost?.saveNow?.()) ?? true;
    return (await leaveSheet()) && text;
  }

  /** Save for a window that closes no matter what, and keep what could not be saved. */
  async function saveForClose(opts?: { evenIfFrozen?: boolean }): Promise<boolean> {
    const id = current?.universe.id;
    const keep = () => {
      if (id && sheetHost) {
        keepUnsavedSheet(id, sheetHost.unsavedCopy?.() ?? null);
      }
    };
    keep();
    const saved = await saveOpen(opts);
    keep();
    return saved;
  }

  async function collectDirty(): Promise<DirtyFile[]> {
    await saveOpen();
    const many = editorHost?.dirtyBuffers?.();
    if (many && many.length > 0) {
      return many;
    }
    const d = editorHost?.dirtyBuffer?.();
    return d ? [d] : [];
  }

  function applyCompSheet(next: CompendiumRead) {
    compSheet = next;
    compRel = next.entry.nwd;
    error = null;
  }

  async function refreshCompendiumList() {
    try {
      compEntries = await compendiumList();
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  async function openCompRead(next: CompendiumRead): Promise<boolean> {
    if (!(await leaveSheet())) {
      await refreshCompendiumList();
      return false;
    }
    compUnsaved = false;
    applyCompSheet(next);
    await refreshCompendiumList();
    return true;
  }

  function dropCompSheet() {
    editorHost?.dropSession?.(compRel);
    compSheet = null;
    compRel = null;
    compUnsaved = false;
  }

  function handleFromRel(rel: string | null): string {
    return rel?.split("/").pop()?.replace(/\.nwd$/i, "") ?? "";
  }

  function storySlot(slice: StorySlice): string {
    if (!slice.known || slice.sceneOrder == null) {
      return "scene unknown";
    }
    const slug = bookIdFromRel(activeRel);
    const book = current?.universe.books.find((row) => row.slug === slug || row.id === slug);
    const place = book ? scenePlaceLabel(bookItems(book.id), handleFromRel(activeRel)) : null;
    return place ?? `scene ${slice.sceneOrder + 1}`;
  }

  /** Story-time facts limited to what readers have seen (release order picks the set). */
  let storyPublished = $state(false);
  let factsOpen = $state(false);
  let factsFor = $state<string | null>(null);

  function closeFacts() {
    factsOpen = false;
    factsFor = null;
  }

  /** Drop blank labels such as "appearance:" so an empty sheet is only its name. */
  function factDetail(line: string): string {
    const parts = line
      .split(" · ")
      .map((part) => part.trim())
      .filter((part) => {
        const cut = part.indexOf(":");
        if (cut < 0) {
          return part !== "";
        }
        return part.slice(cut + 1).trim() !== "";
      });
    return parts.join(" · ");
  }

  async function refreshStory(rel: string | null) {
    if (!rel || !current || !rel.includes("/content/") || !rel.endsWith(".nwd")) {
      story = null;
      closeFacts();
      return;
    }
    const slug = bookIdFromRel(rel);
    const book = current.universe.books.find((b) => b.slug === slug || b.id === slug);
    const handle = rel.split("/").pop()?.replace(/\.nwd$/i, "") ?? "";
    if (!book || !handle) {
      story = null;
      closeFacts();
      return;
    }
    try {
      const next = await compendiumAsOf(book.id, handle, storyPublished ? "published" : null);
      if (activeRel === rel) {
        if (factsFor !== rel) {
          factsOpen = false;
          factsFor = rel;
        }
        story = next;
      }
    } catch (e) {
      if (activeRel === rel) {
        story = null;
        closeFacts();
        error = formatInvokeError(e);
      }
    }
  }

  function searchRoot(): string | null {
    if (writingWs === "compendium") {
      return "compendium";
    }
    const bookId =
      selected && selected.bookId !== HOLDINGS_ID ? selected.bookId : (openBookId ?? undefined);
    const book = current?.universe.books.find((b) => b.id === bookId || b.slug === bookId);
    return book ? `books/${book.slug}/content` : null;
  }

  async function runBookFind(event: SubmitEvent) {
    event.preventDefault();
    const root = searchRoot();
    const q = findQuery.trim();
    if (!root || !q) {
      findHits = [];
      findMsg = root ? "" : "Open a book to search it.";
      return;
    }
    try {
      findHits = await replicaGrep(q, root);
      findMsg = findHits.length ? "" : "No matches.";
    } catch (e) {
      findHits = [];
      error = formatInvokeError(e);
    }
  }

  async function openHit(hit: GrepHit) {
    findHits = [];
    if (hit.path.startsWith("compendium/") && hit.path.endsWith(".nwd")) {
      const entries = compEntries.length > 0 ? compEntries : await compendiumList();
      const meta = entries.find((e) => e.nwd === hit.path);
      if (meta) {
        if (await openFact(meta.id)) {
          editorHost?.revealLine?.(hit.line);
        }
      }
      return;
    }
    for (const tree of trees) {
      const item = tree.items.find((i) => i.rel === hit.path);
      if (!item) {
        continue;
      }
      await setWritingWs("books");
      await selectItem(tree.bookId, item);
      editorHost?.revealLine?.(hit.line);
      return;
    }
  }

  async function openFact(id: string): Promise<boolean> {
    const opened = await openCompEntry(id);
    await setWritingWs("compendium");
    return opened;
  }

  /** False when the sheet did not open; the one before it stays. */
  async function openCompEntry(id: string): Promise<boolean> {
    if (compSheet?.entry.id === id && compRel) {
      return true;
    }
    try {
      return await openCompRead(await compendiumRead(id));
    } catch (e) {
      error = formatInvokeError(e);
      return false;
    }
  }

  async function flushAndCloseUniverse(): Promise<boolean> {
    if (!(await leaveOpen())) {
      return false;
    }
    try {
      await universeClose();
    } catch (e) {
      error = formatInvokeError(e);
      return false;
    }
    return true;
  }

  async function openLibrary() {
    menuOpen = null;
    libraryOpen = true;
    void refreshRecents();
  }

  function closeLibrary() {
    if (busy) {
      return;
    }
    libraryOpen = false;
  }

  async function openFromLibrary(id: string, bookId: string | null) {
    if (current && current.universe.id === id) {
      libraryOpen = false;
      if (
        bookId &&
        bookId !== openBookId &&
        current.universe.books.some((book) => book.id === bookId)
      ) {
        await switchBook(bookId);
      }
      return;
    }
    const before = current?.universe.id ?? null;
    await openAt(id, false, bookId);
    if (!current || current.universe.id !== before) {
      libraryOpen = false;
    }
  }

  /**
   * Book commands run on the open universe. A Library action on a book in
   * another universe opens that universe on `bookId` first and keeps the
   * Library showing.
   */
  async function openForLibrary(id: string, bookId: string | null): Promise<boolean> {
    if (current?.universe.id === id) {
      return true;
    }
    if (current) {
      if (!(await switchKeepingCurrent(id, bookId))) {
        return false;
      }
    } else {
      await openAt(id, false, bookId);
    }
    if (current?.universe.id !== id) {
      return false;
    }
    libraryOpen = true;
    return true;
  }

  async function renameBookFromLibrary(id: string, bookId: string, title: string): Promise<boolean> {
    if (busy || !(await openForLibrary(id, bookId))) {
      return false;
    }
    busy = true;
    error = null;
    try {
      const book = await bookRename(bookId, title);
      if (current) {
        current = {
          ...current,
          universe: {
            ...current.universe,
            books: current.universe.books.map((row) => (row.id === book.id ? book : row)),
          },
        };
      }
      await refreshTrees();
      await refreshRecents();
      return true;
    } catch (e) {
      error = formatInvokeError(e);
      return false;
    } finally {
      busy = false;
    }
  }

  async function removeBookFromLibrary(id: string, bookId: string, title: string) {
    if (busy || !confirmRemoveBook(title)) {
      return;
    }
    const other =
      recents
        .find((row) => row.id === id)
        ?.shelves.flatMap((shelf) => shelf.books)
        .find((book) => book.id !== bookId)?.id ?? null;
    if (!(await openForLibrary(id, other))) {
      return;
    }
    await removeBook(bookId, true);
    // A book no series shelf lists is still a book: open it rather than none.
    const first = current?.universe.books[0]?.id;
    if (!openBookId && first) {
      await switchBook(first);
    }
    await refreshRecents();
  }

  /** A Library change to series shelves, in the universe that owns them. */
  async function seriesFromLibrary(id: string, action: SeriesAction): Promise<boolean> {
    if (busy) {
      return false;
    }
    if (
      action.kind === "remove" &&
      !window.confirm(
        `Remove the series "${action.name}"? Its books stay in this universe, on the shelf with books that have no series.`,
      )
    ) {
      return false;
    }
    const books = recents.find((row) => row.id === id)?.shelves.flatMap((shelf) => shelf.books) ?? [];
    const at = action.kind === "place" ? action.bookId : (books[0]?.id ?? null);
    if (!(await openForLibrary(id, at))) {
      return false;
    }
    busy = true;
    error = null;
    try {
      const series =
        action.kind === "create"
          ? await seriesCreate(action.name)
          : action.kind === "rename"
            ? await seriesRename(action.seriesId, action.name)
            : action.kind === "remove"
              ? await seriesRemove(action.seriesId)
              : await seriesPlaceBook(action.bookId, action.seriesId, action.index);
      if (current) {
        current = { ...current, universe: { ...current.universe, series } };
      }
      await refreshRecents();
      return true;
    } catch (e) {
      error = formatInvokeError(e);
      return false;
    } finally {
      busy = false;
    }
  }

  async function renameUniverseFromLibrary(id: string, name: string): Promise<boolean> {
    if (busy) {
      return false;
    }
    busy = true;
    error = null;
    try {
      const stored = await universeRename(id, name);
      if (current && current.universe.id === id) {
        current = { ...current, universe: { ...current.universe, name: stored } };
      }
      await refreshRecents();
      return true;
    } catch (e) {
      error = formatInvokeError(e);
      return false;
    } finally {
      busy = false;
    }
  }

  /**
   * Delete a universe's local copy. For the open one, the editor is saved and
   * the backend closes it (releasing its lease) as part of the delete; the
   * window clears only after that succeeds and then shows the Library. A
   * refusal (a job running, a lock) leaves everything as it was.
   */
  async function deleteUniverseFromLibrary(id: string, typed: string): Promise<boolean> {
    if (busy) {
      return false;
    }
    const wasOpen = current?.universe.id === id;
    busy = true;
    error = null;
    try {
      if (wasOpen && !((await editorHost?.saveNow?.()) ?? true)) {
        return false;
      }
      await universeDelete(id, typed);
      if (wasOpen) {
        resetWorkspace();
        editorHost?.dropClean?.();
      }
      await refreshRecents();
      return true;
    } catch (e) {
      error = formatInvokeError(e);
      if (wasOpen) {
        // The delete may have closed the universe before it failed.
        const still = await universeCurrent().catch(() => null);
        if (!still || still.universe.id !== id) {
          const kept = error;
          resetWorkspace();
          editorHost?.dropClean?.();
          error = kept;
          await refreshRecents();
        }
      }
      return false;
    } finally {
      busy = false;
      settleSwitch();
    }
  }

  /** Copy a whole universe to a folder. Resolves to that folder, or null. */
  async function exportUniverseFromLibrary(id: string, name: string): Promise<string | null> {
    if (busy) {
      return null;
    }
    busy = true;
    error = null;
    try {
      if (current?.universe.id === id && !(await ensureSaved("exporting"))) {
        return null;
      }
      const dest = await pickFolder({
        directory: true,
        multiple: false,
        title: `Export “${name}” into this folder`,
      });
      if (typeof dest !== "string") {
        return null;
      }
      try {
        return await universeExport(id, dest);
      } catch (e) {
        if (
          formatInvokeError(e).code !== "export-exists" ||
          !window.confirm(
            `That folder already has an earlier export of “${name}”. Replace it? Anything changed in that copy is lost. The universe in AuthorAssist is not affected.`,
          )
        ) {
          throw e;
        }
        return await universeExport(id, dest, true);
      }
    } catch (e) {
      const err = formatInvokeError(e);
      // Declining to replace is not a failure.
      error = err.code === "export-exists" ? null : err;
      return null;
    } finally {
      busy = false;
      settleSwitch();
    }
  }

  const libraryBackTo = $derived.by(() => {
    const book = current?.universe.books.find((row) => row.id === openBookId);
    return book?.title || current?.universe.name || "";
  });

  async function restoreOrphan(o: OrphanNwd) {
    try {
      await orphanRestore(o.bookId, o.handle);
      await refreshTrees();
      await refreshOrphans();
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  async function deleteOrphan(o: OrphanNwd) {
    try {
      await orphanDelete(o.rel);
      await refreshOrphans();
    } catch (e) {
      error = formatInvokeError(e);
    }
  }

  const syncNeedsWriter = $derived(syncChip === "behind" || syncChip === "conflict");
  const syncMark = $derived(
    syncChip === "ahead"
      ? "Ahead"
      : syncChip === "behind"
        ? "Behind"
        : syncChip === "conflict"
          ? "Conflict"
          : syncChip === "synced"
            ? "Synced"
            : "Off",
  );

  /** The Inbox is a tab of the Assistant panel, so it never sits beside the chat. */
  function toggleInbox() {
    if (inboxOpen) {
      if (writingWs === "chat") updateLayout({ tab: flags.storyChatEnabled ? "chat" : "activity" });
      else updateLayout({ open: false });
    } else {
      void showAssistant("inbox");
    }
    menuOpen = null;
    syncOpen = false;
    editorMenuCtl.close();
  }

  function setBarMenu(id: Exclude<MenuId, null>, next: boolean) {
    if (next) {
      menuOpen = id;
      syncOpen = false;
      editorMenuCtl.close();
    } else if (menuOpen === id) {
      menuOpen = null;
    }
  }

  function toggleOutline() {
    outlineOpen = !outlineOpen;
    if (outlineOpen) {
      fieldsOpen = false;
    }
  }

  syncOutside(() => {
    const mq = window.matchMedia("(max-width: 720px)");
    const apply = () => {
      phoneLayout = mq.matches;
    };
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  });

  const outlineShown = $derived(phoneLayout ? outlineOpen : !navCollapsed && !pageFocus);

  function showOutline() {
    navCollapsed = false;
    if (pageFocus) {
      pageFocus = false;
    }
    menuOpen = null;
    syncOpen = false;
    editorMenuCtl.close();
  }

  function collapseOutline() {
    if (window.matchMedia("(max-width: 720px)").matches) {
      outlineOpen = false;
      return;
    }
    navCollapsed = true;
  }

  function onOutlineEdge() {
    if (outlineShown) {
      collapseOutline();
    } else {
      showOutline();
    }
  }

  function toggleOutlineColumn() {
    if (window.matchMedia("(max-width: 720px)").matches) {
      toggleOutline();
    } else if (navCollapsed || pageFocus) {
      showOutline();
      return;
    } else {
      navCollapsed = true;
    }
    menuOpen = null;
    syncOpen = false;
    editorMenuCtl.close();
  }

  function toggleFields() {
    fieldsOpen = !fieldsOpen;
    if (fieldsOpen) {
      outlineOpen = false;
    }
  }

  function toggleFocus() {
    if (!pageFocus) {
      outlineOpen = false;
      fieldsOpen = false;
      pageFocus = true;
    } else {
      pageFocus = false;
    }
    menuOpen = null;
    syncOpen = false;
    editorMenuCtl.close();
  }

  function dismissChrome() {
    menuOpen = null;
    syncOpen = false;
    editorMenuCtl.close();
  }

  function openBoard() {
    dismissChrome();
    if (writingWs !== "books") {
      void setWritingWs("books");
    }
    backToBoard();
  }

  let paletteOpen = $state(false);
  let paletteReturn = $state<HTMLElement | null>(null);

  function openPalette() {
    if (paletteOpen) {
      return;
    }
    const focused = document.activeElement;
    paletteReturn = focused instanceof HTMLElement ? focused : null;
    dismissChrome();
    paletteOpen = true;
  }

  function paletteFinalFocus(): HTMLElement {
    if (paletteReturn?.isConnected) {
      return paletteReturn;
    }
    return document.body;
  }

  const whileWriting = () => current !== null;
  const paletteKeys = shortcutById("commandPalette").keys;
  const booksKeys = shortcutById("books").keys;
  const compendiumKeys = shortcutById("compendium").keys;
  const storyChatKeys = shortcutById("storyChat").keys;
  const inboxKeys = shortcutById("inbox").keys;
  const boardKeys = shortcutById("board").keys;
  const focusKeys = shortcutById("focus").keys;
  const syncKeys = shortcutById("sync").keys;
  const settingsKeys = shortcutById("settings").keys;
  const undoKeys = shortcutById("undo").keys;
  const redoKeys = shortcutLabelKeys(shortcutById("redo"), isApple());
  const findKeys = shortcutById("find").keys;
  const boldKeys = shortcutById("bold").keys;
  const italicKeys = shortcutById("italic").keys;
  const commentKeys = shortcutById("comment").keys;
  /** Heading menu rows: body text, then the work's names for H1–H4. */
  const headingRows = $derived([
    { level: 0, label: "Body text", keys: shortcutById("body").keys },
    { level: 1, label: `${levelTitle(storedWork?.levels, "title")} heading`, keys: shortcutById("heading1").keys },
    { level: 2, label: `${levelTitle(storedWork?.levels, "unit")} heading`, keys: shortcutById("heading2").keys },
    { level: 3, label: `${levelTitle(storedWork?.levels, "scene")} heading`, keys: shortcutById("heading3").keys },
    { level: 4, label: `${levelTitle(storedWork?.levels, "section")} heading`, keys: shortcutById("heading4").keys },
  ]);
  useShortcut(paletteKeys, () => {
    openPalette();
  }, { description: "Command palette", when: whileWriting });
  useShortcut(booksKeys, () => {
    dismissChrome();
    void setWritingWs("books");
  }, { description: "Editor", when: whileWriting });
  useShortcut(compendiumKeys, () => {
    dismissChrome();
    void setWritingWs("compendium");
  }, { description: "Compendium", when: whileWriting });
  useShortcut(storyChatKeys, () => {
    if (!flags.storyChatEnabled) {
      return;
    }
    dismissChrome();
    void setWritingWs("chat");
  }, { description: "Story chat", when: whileWriting });
  useShortcut(inboxKeys, () => {
    editorMenuCtl.close();
    toggleInbox();
  }, { description: "Inbox", when: whileWriting });
  useShortcut(focusKeys, () => {
    editorMenuCtl.close();
    toggleFocus();
  }, { description: "Focus", when: whileWriting });
  useShortcut(syncKeys, () => {
    menuOpen = null;
    editorMenuCtl.close();
    syncOpen = true;
  }, { description: "Sync actions", when: whileWriting });
  useShortcut(boardKeys, () => {
    openBoard();
  }, { description: "Board", when: whileWriting });
  useShortcut(settingsKeys, () => {
    void openConfig("settings", "llm");
  }, { description: "Settings", when: whileWriting });

  const editorDocOpen = $derived(
    writingWs === "compendium" ? !!compSheet : writingWs === "books" && !!activeRel,
  );

  const paletteLevels = $derived(storedWork?.levels ?? null);

  const paletteCommands = $derived.by(() => {
    const bookId = targetBookId();
    const hasTitle = bookId ? !!titlePage(bookId) : false;
    const jobs = flags.jobsEnabled;
    const busy = jobBusy || jobSyncing;
    const rows: PaletteCommand[] = [
      { id: "file.newBook", label: "New work…", group: "File" },
      { id: "file.title", label: `New ${levelWord(paletteLevels, "title")}`, group: "File", disabled: !bookId || hasTitle },
      { id: "file.chapter", label: `New ${levelWord(paletteLevels, "unit")}`, group: "File", disabled: !bookId },
      { id: "file.scene", label: `New ${levelWord(paletteLevels, "scene")}`, group: "File", disabled: !bookId },
      { id: "file.workSettings", label: "Work settings…", group: "File", disabled: !bookId },
      ...(storedWork?.form === "serial"
        ? [{ id: "file.release", label: "Release…", group: "File", disabled: !bookId }]
        : []),
      { id: "file.import", label: "Import…", group: "File" },
      { id: "file.export", label: "Export…", group: "File" },
      { id: "file.library", label: "Library", group: "File" },
      { id: "edit.undo", label: "Undo", group: "Edit", disabled: !editorDocOpen, shortcut: undoKeys },
      { id: "edit.redo", label: "Redo", group: "Edit", disabled: !editorDocOpen, shortcut: redoKeys },
      { id: "edit.find", label: "Find", group: "Edit", disabled: !editorDocOpen, shortcut: findKeys },
      { id: "edit.bold", label: "Bold", group: "Edit", disabled: !editorDocOpen, shortcut: boldKeys },
      { id: "edit.italic", label: "Italic", group: "Edit", disabled: !editorDocOpen, shortcut: italicKeys },
      ...headingRows.map((row) => ({
        id: `edit.h${row.level}`,
        label: row.label,
        group: "Edit",
        disabled: !editorDocOpen,
        shortcut: row.keys,
      })),
      { id: "edit.comment", label: "Comment", group: "Edit", disabled: !editorDocOpen, shortcut: commentKeys },
      { id: "edit.synopsis", label: "Synopsis", group: "Edit", disabled: !editorDocOpen },
    ];
    if (writingWs === "books" && activeRel) {
      rows.push({ id: "edit.split", label: "Split here…", group: "Edit" });
    }
    rows.push(
      { id: "view.books", label: "Editor", group: "View", shortcut: booksKeys },
      { id: "view.compendium", label: "Compendium", group: "View", shortcut: compendiumKeys },
      ...(flags.storyChatEnabled
        ? [{ id: "view.chat", label: "Story chat", group: "View", shortcut: storyChatKeys }]
        : []),
      { id: "view.inbox", label: "Inbox", group: "View", shortcut: inboxKeys },
      { id: "view.assistant", label: "Assistant", group: "View", disabled: writingWs === "chat" },
      { id: "view.outline", label: "Outline", group: "View" },
      { id: "view.focus", label: "Focus", group: "View", shortcut: focusKeys },
      { id: "view.dark", label: "Dark", group: "View" },
      { id: "view.light", label: "Light", group: "View" },
      { id: "view.board", label: "Board", group: "View", shortcut: boardKeys },
      { id: "view.sync", label: "Sync actions", group: "View", shortcut: syncKeys },
    );
    if (jobs) {
      rows.push(
        { id: "tools.extract", label: "Extract", group: "Tools", disabled: busy || !activeRel },
        { id: "tools.check", label: "Check", group: "Tools", disabled: busy || !activeRel },
      );
      for (const chat of importedChats) {
        rows.push({
          id: `tools.extractChat:${chat.path}`,
          label: `Extract from ${chat.name}`,
          group: "Tools",
          disabled: busy,
        });
      }
      if (flags.workshopEnabled && flags.storyChatEnabled) {
        rows.push({ id: "tools.workshop", label: "Workshop…", group: "Tools" });
      }
      if (jobBusy) {
        rows.push({ id: "tools.abort", label: "Abort", group: "Tools" });
      }
    }
    if (jobs) {
      rows.push({
        id: "tools.rewrite",
        label: "Rewrite selection…",
        group: "Tools",
        disabled: writingWs !== "books" || !activeRel,
      });
    }
    if (flags.storyChatEnabled) {
      rows.push(
        {
          id: "tools.chatScene",
          label: `Chat about this ${levelWord(paletteLevels, "scene")}`,
          group: "Tools",
          disabled: writingWs !== "books" || !activeRel,
        },
        {
          id: "tools.chatChapter",
          label: `Chat about this ${levelWord(paletteLevels, "unit")}`,
          group: "Tools",
          disabled: writingWs !== "books" || !activeRel,
        },
      );
    }
    rows.push(
      { id: "tools.attribution", label: "Attribution report", group: "Tools", disabled: !openBookId },
      { id: "tools.settings", label: "Settings…", group: "Tools", shortcut: settingsKeys },
      { id: "tools.universe", label: "Universe settings…", group: "Tools" },
      { id: "tools.sync", label: "Sync…", group: "Tools" },
      { id: "tools.diagnostics", label: "Diagnostics…", group: "Tools" },
    );
    return rows;
  });

  function performPalette(id: string) {
    if (id === "file.newBook") {
      makeBook();
      return;
    }
    if (id === "file.workSettings" || id === "file.release") {
      const book = targetBookId();
      if (book && id === "file.workSettings") {
        void openWorkSettings(book);
      } else if (book) {
        releaseBook = book;
      }
      return;
    }
    if (id === "file.title" || id === "file.chapter" || id === "file.scene") {
      const book = targetBookId();
      if (book) {
        void makeDocument(book, id === "file.title" ? "H1" : id === "file.chapter" ? "H2" : "H3");
      }
      return;
    }
    if (id === "file.import") {
      void openImport();
      return;
    }
    if (id === "file.export") {
      void openExport();
      return;
    }
    if (id === "file.library") {
      void openLibrary();
      return;
    }
    if (id === "edit.undo") {
      editorHost?.undoEdit?.();
      return;
    }
    if (id === "edit.redo") {
      editorHost?.redoEdit?.();
      return;
    }
    if (id === "edit.find") {
      editorHost?.findInDoc?.();
      return;
    }
    const formatById: Record<string, FormatCommand> = {
      "edit.bold": BOLD,
      "edit.italic": ITALIC,
      "edit.comment": COMMENT,
      "edit.synopsis": SYNOPSIS,
      "edit.h0": heading(0),
      "edit.h1": heading(1),
      "edit.h2": heading(2),
      "edit.h3": heading(3),
      "edit.h4": heading(4),
    };
    const cmd = formatById[id];
    if (cmd) {
      editorHost?.format?.(cmd);
      return;
    }
    if (id === "edit.split") {
      openSplitHere();
      return;
    }
    if (id === "view.books") {
      void setWritingWs("books");
      return;
    }
    if (id === "view.compendium") {
      void setWritingWs("compendium");
      return;
    }
    if (id === "view.chat") {
      void setWritingWs("chat");
      return;
    }
    if (id === "tools.chatScene" || id === "tools.chatChapter") {
      void chatAbout(id === "tools.chatScene" ? "scene" : "unit");
      return;
    }
    if (id === "view.inbox") {
      toggleInbox();
      return;
    }
    if (id === "view.outline") {
      toggleOutlineColumn();
      return;
    }
    if (id === "view.focus") {
      toggleFocus();
      return;
    }
    if (id === "view.dark") {
      setAppearance("dark");
      return;
    }
    if (id === "view.light") {
      setAppearance("light");
      return;
    }
    if (id === "view.board") {
      openBoard();
      return;
    }
    if (id === "view.sync") {
      menuOpen = null;
      editorMenuCtl.close();
      syncOpen = true;
      return;
    }
    if (id === "tools.extract") {
      void jobsHost?.extractScene?.(activeRel);
      return;
    }
    if (id === "tools.check") {
      void jobsHost?.checkScene?.(activeRel, "scene");
      return;
    }
    if (id.startsWith("tools.extractChat:")) {
      void jobsHost?.extractScene?.(activeRel, id.slice("tools.extractChat:".length));
      return;
    }
    if (id === "tools.workshop") {
      void openWorkshop();
      return;
    }
    if (id === "view.assistant") {
      toggleAssistant();
      return;
    }
    if (id === "tools.rewrite") {
      startRewrite();
      return;
    }
    if (id === "tools.abort") {
      void jobsHost?.abortJob?.();
      return;
    }
    if (id === "tools.settings") {
      void openConfig("settings", "llm");
      return;
    }
    if (id === "tools.attribution") {
      openReport();
      return;
    }
    if (id === "tools.universe") {
      void openConfig("settings", "universe");
      return;
    }
    if (id === "tools.sync") {
      void openConfig("sync-config");
      return;
    }
    if (id === "tools.diagnostics") {
      void openConfig("diagnostics");
    }
  }

  function runPalette(id: string) {
    paletteOpen = false;
    // The dialog returns focus after it closes. A popover opened before that
    // return sees the focus move and dismisses. Wait it out, then run.
    afterDelay(0, () => {
      afterDelay(0, () => performPalette(id));
    });
  }

  function keepEditorSelection(event: MouseEvent) {
    event.preventDefault();
  }

  function runEditorEdit(action: "cut" | "copy" | "paste" | "selectAll") {
    if (action === "cut") {
      editorHost?.cutEdit?.();
    } else if (action === "copy") {
      editorHost?.copyEdit?.();
    } else if (action === "paste") {
      editorHost?.pasteEdit?.();
    } else {
      editorHost?.selectAllEdit?.();
    }
  }

  function toggleAssistant() {
    if (writingWs === "chat") {
      return;
    }
    updateLayout({ open: !assistantLayout.open });
  }

  onMount(() => {
    refreshRecents().catch((e) => {
      error = formatInvokeError(e);
    });
    void refreshFlags().catch((e) => {
      error = formatInvokeError(e);
    });
    const unlistenFs = listen<FsChanged>("fs:changed", (ev) => {
      const paths = ev.payload.paths;
      if (paths.some((p) => p === "universe.json" || p.endsWith("/universe.json"))) {
        void reloadUniverse();
      }
      void refreshTrees();
      void refreshOrphans();
      void refreshChip();
      void refreshInboxCount();
    });
    const unlistenSwitch = listen<{ id: string }>("universe:switched", () => {
      void followSwitch();
    });
    const unlistenWork = listen<string>("work:changed", () => {
      void refreshTrees();
    });
    // An agent's change applied at Act, or its Undo. Open documents follow doc:replaced.
    const unlistenAgent = listen("agent:activity", () => {
      compListRev += 1;
      void refreshCompendiumList();
      void refreshTrees();
      void refreshInboxCount();
    });
    const unlistenJob = listen<JobEvent>("job:event", (ev) => {
      if (ev.payload.type === "patch_enqueued") {
        void refreshInboxCount();
      }
    });
    const unlistenClose = getCurrentWindow()
      .onCloseRequested((event) => {
        // Do not await invoke here: Tauri waits for this handler on the same
        // event loop that delivers IPC replies. preventDefault defers close;
        // destroy() (not close()) finishes it without re-entering this handler.
        beginCloseRequested(event, {
          saveNow: saveForClose,
          closeUniverse: () => universeClose(),
          destroyWindow: () => getCurrentWindow().destroy(),
        });
      })
      .catch(() => {
        /* vite preview has no Tauri window */
        return () => {};
      });
    return () => {
      void unlistenFs.then((fn) => fn());
      void unlistenSwitch.then((fn) => fn());
      void unlistenJob.then((fn) => fn());
      void unlistenWork.then((fn) => fn());
      void unlistenAgent.then((fn) => fn());
      void unlistenClose.then((fn) => fn());
    };
  });
</script>

<svelte:window
  onclick={(e) => {
    const target = e.target;
    if (!(target instanceof Element)) {
      return;
    }
    if (target.closest(".menu-wrap, .sync-wrap, [role='menu'], .sync-pop")) {
      return;
    }
    menuOpen = null;
    syncOpen = false;
    editorMenuCtl.close();
  }}
  onkeydown={(e) => {
    if (e.key === "Escape") {
      if (overlayHandledEscape) {
        return;
      }
      menuOpen = null;
      syncOpen = false;
      editorMenuCtl.close();
      if (libraryOpen && !busy) {
        libraryOpen = false;
      }
    }
  }}
/>

{#if !current}
  <Switcher
    {recents}
    ready={recentsReady}
    {busy}
    {error}
    {pendingId}
    bind:newName
    onOpenBook={(id, bookId) => void openAt(id, false, bookId)}
    onCreate={() => void pickCreate()}
    onClearLock={() => void clearLockAndOpen()}
    onRenameBook={renameBookFromLibrary}
    onRemoveBook={(id, bookId, title) => void removeBookFromLibrary(id, bookId, title)}
    onSeries={seriesFromLibrary}
    onRenameUniverse={renameUniverseFromLibrary}
    onDeleteUniverse={deleteUniverseFromLibrary}
    onExportUniverse={exportUniverseFromLibrary}
  />
{:else}
  <div
    class={["workspace", { focus: pageFocus, "outline-open": outlineOpen, "nav-collapsed": navCollapsed, "fields-open": fieldsOpen }]}
  >
    <header class="menubar">
      <div class="menus">
        <div class="menu-wrap">
          <Menu open={menuOpen === "file"} onOpenChange={(next) => setBarMenu("file", next)} presentation="popover">
            <MenuTrigger class="menu-btn">File</MenuTrigger>
            <MenuContent class="aa-menu">
              <MenuItem onSelect={() => makeBook()}>New work…</MenuItem>
              <MenuItem
                disabled={!targetBookId() || !!titlePage(targetBookId() ?? "")}
                onSelect={() => {
                  const id = targetBookId();
                  if (id) {
                    void makeDocument(id, "H1");
                  }
                }}>New title page</MenuItem
              >
              <MenuItem
                disabled={!targetBookId()}
                onSelect={() => {
                  const id = targetBookId();
                  if (id) {
                    void makeDocument(id, "H2");
                  }
                }}>New chapter</MenuItem
              >
              <MenuItem
                disabled={!targetBookId()}
                onSelect={() => {
                  const id = targetBookId();
                  if (id) {
                    void makeDocument(id, "H3");
                  }
                }}>New scene</MenuItem
              >
              <MenuItem onSelect={(event) => void openImport(event)}>Import…</MenuItem>
              <MenuItem onSelect={(event) => void openExport(event)}>Export…</MenuItem>
              <MenuSeparator />
              <MenuItem onSelect={() => void openLibrary()}>Library</MenuItem>
            </MenuContent>
          </Menu>
        </div>
        <div class="menu-wrap">
          <Menu open={menuOpen === "edit"} onOpenChange={(next) => setBarMenu("edit", next)} presentation="popover">
            <MenuTrigger class="menu-btn">Edit</MenuTrigger>
            <MenuContent class="aa-menu">
              <MenuItem disabled={!editorDocOpen} shortcut={undoKeys} onSelect={() => editorHost?.undoEdit?.()}>Undo</MenuItem>
              <MenuItem disabled={!editorDocOpen} shortcut={redoKeys} onSelect={() => editorHost?.redoEdit?.()}>Redo</MenuItem>
              <MenuItem disabled={!editorDocOpen} shortcut={findKeys} onSelect={() => editorHost?.findInDoc?.()}>Find</MenuItem>
              <MenuSeparator />
              <MenuItem disabled={!editorDocOpen} shortcut={boldKeys} onSelect={() => editorHost?.format?.(BOLD)}>Bold</MenuItem>
              <MenuItem disabled={!editorDocOpen} shortcut={italicKeys} onSelect={() => editorHost?.format?.(ITALIC)}>Italic</MenuItem>
              <MenuSeparator />
              {#each headingRows as row (row.level)}
                <MenuItem
                  disabled={!editorDocOpen}
                  shortcut={row.keys}
                  data-on={editorDocOpen && cursorHeading === row.level ? "" : undefined}
                  onSelect={() => editorHost?.format?.(heading(row.level))}>{row.label}</MenuItem
                >
              {/each}
              <MenuSeparator />
              <MenuItem disabled={!editorDocOpen} shortcut={commentKeys} onSelect={() => editorHost?.format?.(COMMENT)}>Comment</MenuItem>
              <MenuItem disabled={!editorDocOpen} onSelect={() => editorHost?.format?.(SYNOPSIS)}>Synopsis</MenuItem>
              {#if writingWs === "books" && activeRel}
                <MenuSeparator />
                <MenuItem onSelect={(event) => openSplitHere(event)}>Split here…</MenuItem>
              {/if}
            </MenuContent>
          </Menu>
        </div>
        <div class="menu-wrap">
          <Menu open={menuOpen === "view"} onOpenChange={(next) => setBarMenu("view", next)} presentation="popover">
            <MenuTrigger class="menu-btn">View</MenuTrigger>
            <MenuContent class="aa-menu">
              <MenuItem shortcut={booksKeys} onSelect={() => void setWritingWs("books")}>Editor</MenuItem>
              <MenuItem shortcut={compendiumKeys} onSelect={() => void setWritingWs("compendium")}>Compendium</MenuItem>
              {#if flags.storyChatEnabled}
                <MenuItem shortcut={storyChatKeys} onSelect={() => void setWritingWs("chat")}>Story chat</MenuItem>
              {/if}
              <MenuItem label="Inbox" shortcut={inboxKeys} onSelect={toggleInbox}>
                Inbox
                {#if inboxCount > 0}
                  <span class="menu-badge">{inboxCount}</span>
                {/if}
              </MenuItem>
              <MenuItem
                label="Assistant"
                data-on={writingWs === "chat" || assistantLayout.open ? "" : undefined}
                disabled={writingWs === "chat"}
                onSelect={toggleAssistant}>Assistant</MenuItem
              >
              <MenuItem label="Outline" data-on={outlineShown ? "" : undefined} onSelect={toggleOutlineColumn}>Outline</MenuItem>
              <MenuItem
                label="Focus"
                data-on={pageFocus ? "" : undefined}
                shortcut={focusKeys}
                onSelect={toggleFocus}>Focus</MenuItem
              >
              <MenuSeparator />
              <MenuItem data-on={appearanceState.current === "dark" ? "" : undefined} onSelect={() => setAppearance("dark")}>Dark</MenuItem>
              <MenuItem data-on={appearanceState.current === "light" ? "" : undefined} onSelect={() => setAppearance("light")}>Light</MenuItem>
            </MenuContent>
          </Menu>
        </div>
        <div class="menu-wrap">
          <Menu open={menuOpen === "tools"} onOpenChange={(next) => setBarMenu("tools", next)} presentation="popover">
            <MenuTrigger class="menu-btn">Tools</MenuTrigger>
            <MenuContent class="aa-menu" data-testid="tools-menu">
              {#if flags.jobsEnabled}
                <MenuItem
                  disabled={jobBusy || jobSyncing || !activeRel}
                  title={openDocName ? `Extract ${openDocName}` : "Open a scene"}
                  onSelect={() => void jobsHost?.extractScene?.(activeRel)}>Extract</MenuItem
                >
                <MenuItem
                  disabled={jobBusy || jobSyncing || !activeRel}
                  title={openDocName ? `Check ${openDocName}` : "Open a scene"}
                  onSelect={() => void jobsHost?.checkScene?.(activeRel, "scene")}>Check</MenuItem
                >
                {#if activeRecap}
                  {const r = $derived(activeRecap)}
                  <MenuItem
                    disabled={jobBusy || jobSyncing}
                    onSelect={() => void jobsHost?.draftRecap?.(r.rel, r.bookId, r.episode)}>Draft recap…</MenuItem
                  >
                {/if}
                {#each importedChats as chat (chat.path)}
                  <MenuItem
                    disabled={jobBusy || jobSyncing}
                    onSelect={() => void jobsHost?.extractScene?.(activeRel, chat.path)}>Extract from {chat.name}</MenuItem
                  >
                {/each}
                {#if flags.workshopEnabled && flags.storyChatEnabled}
                  <MenuItem onSelect={() => void openWorkshop()}>Workshop…</MenuItem>
                {/if}
                {#if jobBusy}
                  <MenuItem onSelect={() => void jobsHost?.abortJob?.()}>Abort</MenuItem>
                {/if}
                <MenuSeparator />
              {/if}
              {#if flags.jobsEnabled}
                <MenuItem
                  disabled={writingWs !== "books" || !activeRel}
                  onSelect={startRewrite}>Rewrite selection…</MenuItem
                >
              {/if}
              {#if flags.storyChatEnabled}
                <MenuItem
                  disabled={writingWs !== "books" || !activeRel}
                  onSelect={() => void chatAbout("scene")}>Chat about this {levelWord(paletteLevels, "scene")}</MenuItem
                >
                <MenuItem
                  disabled={writingWs !== "books" || !activeRel}
                  onSelect={() => void chatAbout("unit")}>Chat about this {levelWord(paletteLevels, "unit")}</MenuItem
                >
                <MenuSeparator />
              {/if}
              <MenuItem disabled={!openBookId} onSelect={() => void planFromMenu()}>Plan with Snowflake…</MenuItem>
              {#if flags.jobsEnabled}
                <MenuItem disabled={!planStatus?.plan || jobBusy || jobSyncing} onSelect={checkPlan}>Check plan</MenuItem>
              {/if}
              <MenuItem disabled={!openBookId} onSelect={planNextWork}>Plan the next work in the series…</MenuItem>
              <MenuItem
                disabled={!openBookId || !hasDraft}
                onSelect={async () => {
                  await setWritingWs("books");
                  setNavMode("plan");
                  freshOpen = true;
                }}>Start fresh from this draft…</MenuItem
              >
              <MenuItem disabled={!openBookId} onSelect={openReport}>Attribution report</MenuItem>
              <MenuSeparator />
              <MenuItem shortcut={settingsKeys} onSelect={() => void openConfig("settings", "llm")}>Settings…</MenuItem>
              <MenuItem onSelect={() => void openConfig("settings", "universe")}>Universe settings…</MenuItem>
              <MenuItem onSelect={() => void openConfig("sync-config")}>Sync…</MenuItem>
              <MenuItem onSelect={() => void openConfig("diagnostics")}>Diagnostics…</MenuItem>
            </MenuContent>
          </Menu>
        </div>
      </div>
      <Button class="mark" onclick={() => void openLibrary()}>Library</Button>
      <p class="universe-name">{current.universe.name}</p>
      {#if editorDocOpen}
        <p class="doc-title">
          {writingWs === "compendium" ? (compSheet?.entry.name ?? "Select a sheet") : (sceneTitle ?? "Select a document")}
          {#if dirty}
            <span class="unsaved">•</span>
          {/if}
        </p>
      {/if}
      <span class="bar-spacer"></span>
      {#if writingWs === "compendium" && planStatus?.plan && planStatus.cast.length > 0}
        <Button
          class="mark plan-chip"
          data-testid="plan-cast-chip"
          onclick={backToPlanFromCast}>Plan: Step {castStepNumber} · {castDone} / {planStatus.cast.length}</Button
        >
      {/if}
      {#if writingWs === "books" && activeRel}
        <Tooltip shortcut={boardKeys} type="description">
          <TooltipTrigger class="mark" data-testid="back-to-board" onclick={openBoard}>Board</TooltipTrigger>
          <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
        </Tooltip>
      {/if}
      <form class="book-find" onsubmit={runBookFind}>
        <Input
          data-testid="book-find"
          placeholder={writingWs === "compendium" ? "Find in compendium" : "Find in book"}
          bind:value={findQuery}
          autocomplete="off"
        />
      </form>
      <div class="ws-switch">
        <Tabs
          value={writingWs}
          onValueChange={(next) => {
            if (next === "books" || next === "compendium" || next === "chat") {
              void setWritingWs(next);
            }
          }}
        >
          <TabsList aria-label="Workspace">
            <Tooltip shortcut={booksKeys} type="description">
              <TabsTab value="books">
                {#snippet render({ props: tabProps })}
                  <TooltipTrigger>
                    {#snippet render({ props: tipProps })}
                      <button {...tipProps} {...tabProps}>Editor</button>
                    {/snippet}
                  </TooltipTrigger>
                {/snippet}
              </TabsTab>
              <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
            </Tooltip>
            <Tooltip shortcut={compendiumKeys} type="description">
              <TabsTab value="compendium">
                {#snippet render({ props: tabProps })}
                  <TooltipTrigger>
                    {#snippet render({ props: tipProps })}
                      <button {...tipProps} {...tabProps}>Compendium</button>
                    {/snippet}
                  </TooltipTrigger>
                {/snippet}
              </TabsTab>
              <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
            </Tooltip>
            {#if flags.storyChatEnabled}
              <Tooltip shortcut={storyChatKeys} type="description">
                <TabsTab value="chat">
                  {#snippet render({ props: tabProps })}
                    <TooltipTrigger>
                      {#snippet render({ props: tipProps })}
                        <button {...tipProps} {...tabProps}>Story chat</button>
                      {/snippet}
                    </TooltipTrigger>
                  {/snippet}
                </TabsTab>
                <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
              </Tooltip>
            {/if}
          </TabsList>
        </Tabs>
      </div>
      <Tooltip shortcut={inboxKeys} type="description">
        <TooltipTrigger
          class="mark{inboxCount > 0 ? ' signal' : ''}{inboxOpen ? ' on' : ''}"
          onclick={toggleInbox}
        >
          Inbox{#if inboxCount > 0}&nbsp;{inboxCount}{/if}
        </TooltipTrigger>
        <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
      </Tooltip>
      <div class="sync-wrap">
        <Popover
          bind:open={syncOpen}
          presentation="popover"
          onOpenChange={(next) => {
            if (next) {
              menuOpen = null;
              editorMenuCtl.close();
            }
          }}
        >
          <Tooltip shortcut={syncKeys} type="description">
            <PopoverTrigger>
              {#snippet render({ props: popoverProps })}
                <TooltipTrigger>
                  {#snippet render({ props: tipProps })}
                    <button
                      type="button"
                      {...popoverProps}
                      {...tipProps}
                      class={inboxCount === 0 && syncNeedsWriter ? "mark signal" : "mark"}
                      aria-label="Sync: {syncMark}"
                    >
                      {syncMark}
                    </button>
                  {/snippet}
                </TooltipTrigger>
              {/snippet}
            </PopoverTrigger>
            <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
          </Tooltip>
          <PopoverContent class="sync-pop" align="end">
            <SyncPanel
              surface="actions"
              onError={(err) => {
                error = err;
              }}
              onSynced={() => {
                void reloadUniverse();
                void refreshTrees();
                void refreshOrphans();
                void refreshChip();
              }}
              flushEditors={collectDirty}
              onNeedConfig={() => {
                syncOpen = false;
                void openConfig("sync-config");
              }}
            />
          </PopoverContent>
        </Popover>
      </div>
      <Button class="mark phone-only" onclick={toggleOutline}>
        {outlineOpen ? "Page" : "Outline"}
      </Button>
      {#if writingWs === "compendium" && compSheet}
        <Button class="mark phone-only" onclick={toggleFields}>
          {fieldsOpen ? "Page" : "Fields"}
        </Button>
      {/if}
      {#if pageFocus}
        <Tooltip shortcut={focusKeys} type="description">
          <TooltipTrigger class="mark on" onclick={toggleFocus}>Focus</TooltipTrigger>
          <TooltipContent class="aa-tooltip"><TooltipShortcut /></TooltipContent>
        </Tooltip>
      {/if}
    </header>

    <div class="body">
      {#snippet navSwitch()}
        <div class="nav-mode">
          <Tabs value={navMode} onValueChange={(next) => setNavMode(next === "plan" ? "plan" : "outline")}>
            <TabsList aria-label="Outline or plan">
              <TabsTab value="outline" data-testid="nav-mode-outline">Outline</TabsTab>
              <TabsTab value="plan" data-testid="nav-mode-plan">Plan</TabsTab>
            </TabsList>
          </Tabs>
        </div>
      {/snippet}
      <div class="writing-surface" hidden={writingWs === "chat"}>
      {#if writingWs === "books" && navMode === "plan" && openBookId}
        <PlanLadder
          status={planStatus}
          bookTitle={current.universe.books.find((book) => book.id === openBookId)?.title ?? ""}
          selected={shownPlanStep?.id ?? null}
          {hideHours}
          busy={planBusy}
          error={planError}
          compiled={!!storedWork && storedWork.form === "collection" && storedWork.members.length > 0}
          header={navSwitch}
          scopes={planScopeList}
          scope={planScope ?? ""}
          onScope={(next) => {
            planScopeChoice = next;
            planStatus = null;
            void refreshPlan();
          }}
          onSelect={(step) => void openPlanStep(step)}
          onStart={() => void beginPlan()}
          onHideHours={(hide) => {
            hideHours = hide;
            saveHideHours(hide);
          }}
          onEdit={() => (planEditOpen = true)}
          onCheck={flags.jobsEnabled && !jobBusy && !jobSyncing ? checkPlan : null}
        />
      {:else if writingWs === "books"}
        <NavTree
          header={openBookId ? navSwitch : undefined}
          {current}
          {trees}
          {totals}
          sources={outlineSources}
          work={storedWork}
          levelsInUse={board?.levelsInUse ?? []}
          onWorkSettings={(id) => void openWorkSettings(id)}
          onRelease={(id) => (releaseBook = id)}
          onNewRecap={(id, episode) => void newRecap(id, episode)}
          onDraftRecap={(id, rel, episode) => void jobsHost?.draftRecap?.(rel, id, episode)}
          {openBookId}
          {selected}
          {orphans}
          {busy}
          onSelect={selectItem}
          onSwitchBook={(id) => void switchBook(id)}
          onNewBook={() => makeBook()}
          onNewDocument={(id, heading, parent) => {
            if (parent) {
              void createDocument(id, heading, parent);
            } else {
              void makeDocument(id, heading);
            }
          }}
          onNewAct={(id) => void makeAct(id)}
          onRename={() => void renameSelected()}
          onMove={(dir) => void moveSelected(dir)}
          onDrop={(bookId, handle, parent, order) => void dropItem(bookId, handle, parent, order)}
          onTrash={() => void trashSelected()}
          onEmptyTrash={(id) => void emptyTrashFor(id)}
          onRemoveBook={(id) => void removeBook(id)}
          {holdings}
          onSetAside={(bookId, item) => void openSetAside(bookId, item)}
          onMoveToBook={(bookId, item) => void openMoveToBook(bookId, item)}
          onNewCollection={() => {
            holdingsPrompt = {
              mode: "collection",
              bookId: HOLDINGS_ID,
              handle: "",
              name: "",
              facts: [],
            };
          }}
          onNewSnippet={(parent) => {
            holdingsPrompt = {
              mode: "snippet",
              bookId: HOLDINGS_ID,
              handle: parent.handle,
              name: parent.name,
              facts: [],
            };
          }}
          onBookFromCollection={(parent) => {
            holdingsPrompt = {
              mode: "book",
              bookId: HOLDINGS_ID,
              handle: parent.handle,
              name: parent.name,
              facts: [],
            };
          }}
          onHoldingsTrash={(handle) => void trashHoldings(handle)}
          onImport={(event, fallback) => void openImport(event, fallback)}
          onRestoreOrphan={(o) => void restoreOrphan(o)}
          onDeleteOrphan={(o) => void deleteOrphan(o)}
          jobsEnabled={flags.jobsEnabled}
          workshopEnabled={flags.workshopEnabled}
          jobBusy={jobBusy || jobSyncing}
          onExtract={(rel) => void jobsHost?.extractScene?.(rel)}
          onCheck={(rel, scope) => void jobsHost?.checkScene?.(rel, scope ?? "scene")}
          onWorkshop={() => void openWorkshop()}
        />
      {:else if writingWs === "compendium"}
        <CompendiumPane
          bind:this={compPane}
          books={current.universe.books}
          listRev={compListRev}
          {castFill}
          castStep={castStepNumber}
          selectedId={compSheet?.entry.id ?? null}
          selectedName={compSheet?.entry.name ?? null}
          onCreated={(sheet) => {
            void openCompRead(sheet);
          }}
          onOpen={(id) => void openCompEntry(id)}
          workshopEnabled={flags.jobsEnabled && flags.workshopEnabled}
          onWorkshop={(id) => {
            void openCompEntry(id).then((opened) => (opened ? openWorkshop() : undefined));
          }}
          onDeleted={(id) => {
            if (compSheet?.entry.id === id) {
              dropCompSheet();
            }
          }}
          onError={(err) => {
            error = err;
          }}
        />
      {/if}

      {#if !pageFocus}
        <div class={["edge-gutter left desk-only", { shut: !outlineShown }]}>
          <EdgeChevron
            edge="left"
            expanded={outlineShown}
            label={outlineShown ? "Hide outline" : "Show outline"}
            controls="outline-column"
            onToggle={onOutlineEdge}
          />
        </div>
      {/if}

      <div class="center-col">
      {#if rewriteTarget}
        <div class="rewrite-slot">
          {#key rewriteTarget}
            <RewritePanel
              target={rewriteTarget}
              onApply={(t, text) => editorHost?.applyRewrite?.(t.path, t.from, t.to, t.text, text) ?? false}
              onClose={() => (rewriteTarget = null)}
              onOpenSettings={() => void openConfig("settings", "llm")}
            />
          {/key}
        </div>
      {/if}
      {#if showBoard && !characterPlanStep}
        <BookBoard
          bookId={boardBookId}
          {board}
          items={trees.find((t) => t.bookId === boardBookId)?.items ?? []}
          collapsed={collapsedBands}
          {busy}
          error={error?.message ?? null}
          hasBooks={!!openBookId && (current?.universe.books.some((book) => book.id === openBookId) ?? false)}
          onToggle={(key) => {
            collapsedBands = { ...collapsedBands, [key]: !collapsedBands[key] };
          }}
          onOpen={(card) => void openBoardCard(card)}
          onMove={(handle, parent, order) => void dropItem(boardBookId ?? "", handle, parent, order)}
          onCreateScene={(parent) => {
            const id = boardBookId;
            if (id) {
              void createDocument(id, "H3", parent);
            }
          }}
          onCreateChapter={(parent) => {
            const id = boardBookId;
            if (id) {
              void createDocument(id, "H2", parent);
            }
          }}
          onCreateFirst={() => {
            const id = boardBookId;
            if (id) {
              void makeDocument(id, "H3");
            }
          }}
        />
      {/if}
      {#if shownPlanStep && planStatus && (!showBoard || characterPlanStep) && !fileMergeOpen}
        {const step = $derived(shownPlanStep)}
        {const at = $derived(planLive.findIndex((s) => s.id === step.id))}
        <PlanStepBar
          {step}
          shapeHelp={step.id === "scenes"
            ? (planStatus?.shapes.find((s) => s.id === planStatus?.plan?.shape)?.help ?? null)
            : null}
          position={at + 1}
          total={planLive.length}
          checks={planChecks}
          ignored={planIgnored}
          busy={planBusy}
          editable={planStatus.editable}
          prev={at > 0 ? planLive[at - 1] : null}
          next={at >= 0 && at < planLive.length - 1 ? planLive[at + 1] : null}
          onOpen={(s) => void openPlanStep(s)}
          onDone={(done) => void markPlanStep(step, done)}
          onStillFine={() => void planDo((id) => planStillFine(id, step.id))}
          onIgnore={(check, ignore) => void planDo((id) => planIgnoreCheck(id, check.id, ignore))}
          onAsk={flags.storyChatEnabled ? () => void askCoach(step) : null}
          onWhatChanged={() => void showWhatChanged(step)}
          onSummarize={flags.storyChatEnabled && hasDraft && SUMMARIZE_STEPS.has(step.id) ? () => summarizeStep(step) : null}
        />
      {/if}
      {#if characterPlanStep && planStatus && !fileMergeOpen}
        <PlanCast
          cast={planStatus.cast}
          onOpen={(id) => void openCastSheet(id)}
          onCompendium={() => void setWritingWs("compendium")}
        />
      {/if}
      {#if activePlanStep?.id === "scenes" && !characterPlanStep && planStatus && !showBoard && !fileMergeOpen}
        <div class="scene-bar" data-testid="plan-scene-bar">
          <Tabs value={sceneView} onValueChange={(next) => (sceneView = next === "source" ? "source" : "grid")}>
            <TabsList aria-label="Scene list view">
              <TabsTab value="grid" data-testid="scene-view-grid">Grid</TabsTab>
              <TabsTab value="source" data-testid="scene-view-source">Source</TabsTab>
            </TabsList>
          </Tabs>
          <span class="bar-spacer"></span>
          {#if lastBuild}
            <span class="built" data-testid="plan-built">Built {lastBuild.scenes} {lastBuild.scenes === 1 ? "scene" : "scenes"}.</span>
            <Button class="tool" data-testid="plan-undo-build" disabled={planBusy} onclick={() => void undoBuild()}>Undo build</Button>
          {/if}
          {#if flags.jobsEnabled && rowLinks.some((l) => l.handle)}
            <Button
              class="tool"
              data-testid="plan-vs-draft"
              disabled={jobBusy || jobSyncing}
              title="Findings only: where the draft departs from the plan. Nothing changes."
              onclick={() => {
                const rel = planStatus?.steps.find((s) => s.id === "scenes")?.noteRel;
                if (rel) void jobsHost?.checkScene?.(rel, "plan-vs-draft");
              }}>Draft vs plan</Button
            >
          {/if}
          {#if flags.storyChatEnabled && rowLinks.some((l) => l.handle) && sceneRows.some((r) => !r.pov || !r.synopsis)}
            <Button class="tool" data-testid="plan-summarize-rows" onclick={summarizeRows}>Summarize empty cells</Button>
          {/if}
          {#if planStatus.editable && openBookItems.some((i) => i.class === "NOVEL" && i.heading === "H3")}
            <Button class="tool" data-testid="plan-import-outline" disabled={planBusy} onclick={() => void importOutline()}
              >Add rows from the outline</Button
            >
          {/if}
          {#if planStatus.editable}
            <Button class="primary" data-testid="plan-build" disabled={planBusy} onclick={() => void beginBuild()}>Build outline…</Button>
          {/if}
        </div>
        {#if sceneView === "grid"}
          <PlanSceneGrid
            rows={sceneRows}
            names={[...compEntries.filter((e) => e.type === "character").map((e) => e.name), ...tags]}
            editable={planStatus.editable}
            busy={planBusy}
            links={rowLinks}
            onChange={(rows) => void saveSceneRows(rows)}
            onUnlink={(rowId) => void planDo((id) => planLinkRow(id, rowId, null))}
            sources={sourceTitles}
            onReuse={planStatus.versionOf && planStatus.editable ? (index) => (reuseRow = index) : null}
            packColumns={planStatus.pack?.columns ?? []}
          />
          {#if planStatus.versionOf && leftBehind.length > 0}
            <div class="left-behind" data-testid="plan-left-behind">
              <Collapsible>
                <CollapsibleTrigger class="aa-disclosure"
                  >Left behind: {leftBehind.length} first-draft {leftBehind.length === 1 ? "scene" : "scenes"},
                  {leftBehind.reduce((n, s) => n + s.words, 0).toLocaleString()} words</CollapsibleTrigger
                >
                <CollapsiblePanel>
                  <p>No row reuses these yet. Nothing is deleted; the first draft keeps them.</p>
                  <ul>
                    {#each leftBehind as scene (scene.rel)}
                      <li>
                        {scene.chapter ? `${scene.chapter} · ` : ""}{scene.title}
                        <span class="faint">{scene.words.toLocaleString()} w</span>
                      </li>
                    {/each}
                  </ul>
                </CollapsiblePanel>
              </Collapsible>
            </div>
          {/if}
        {/if}
      {/if}
      <section
        class="editor"
        data-testid="editor"
        hidden={fileMergeOpen || showBoard || !!characterPlanStep || (activePlanStep?.id === "scenes" && sceneView === "grid")}
      >
        {#if findHits.length > 0 || findMsg}
          <ul class="find-hits" data-testid="book-find-results">
            {#if findMsg}
              <li class="find-msg">{findMsg}</li>
            {/if}
            {#each findHits as hit (`${hit.path}:${hit.line}:${hit.snippet}`)}
              <li>
                <Button class="find-hit" onclick={() => void openHit(hit)}>
                  <span class="find-where">{hit.path}:{hit.line}</span>
                  <span>{hit.snippet}</span>
                </Button>
              </li>
            {/each}
          </ul>
        {/if}
        {#if writingWs === "books" && story}
          <div class="story-time" data-testid="story-time">
            <p class="slot">
              {story.bookTitle} · {storySlot(story)}
            </p>
            {#if openStatus?.publishedThrough}
              <label class="as-published">
                <AaCheck
                  checked={storyPublished}
                  data-testid="story-as-published"
                  onToggle={(next) => {
                    storyPublished = next;
                    void refreshStory(activeRel);
                  }}
                />
                As published
              </label>
            {/if}
            {#if story.facts.length > 0}
              <Button
                class="facts-toggle"
                data-testid="story-facts-toggle"
                aria-expanded={factsOpen}
                aria-label={`Compendium, ${story.facts.length} ${story.facts.length === 1 ? "entry" : "entries"}`}
                onclick={() => (factsOpen = !factsOpen)}
              >
                Compendium
                <span class="fact-count">{story.facts.length}</span>
              </Button>
            {/if}
            {#if factsOpen && story.facts.length > 0}
              <ul class="facts">
                {#each story.facts as fact (fact.id)}
                  {const detail = $derived(factDetail(fact.line))}
                  <li>
                    <Button
                      class="fact"
                      data-testid="story-fact"
                      onclick={() => void openFact(fact.id)}
                    >
                      <span class="fact-name">{fact.name}</span>
                      <span class="fact-type">{fact.type}</span>
                      {#if detail}
                        <span class="fact-line">{detail}</span>
                      {/if}
                    </Button>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}
        {#if editorDocOpen && !pageFocus}
          <FormatToolbar
            {cursorHeading}
            levels={writingWs === "books" ? storedWork?.levels : null}
            onFormat={(cmd) => editorHost?.format?.(cmd)}
            onUndo={() => editorHost?.undoEdit?.()}
            onRedo={() => editorHost?.redoEdit?.()}
            onFind={() => editorHost?.findInDoc?.()}
          >
            <span class="look-switch" role="group" aria-label="Editor view">
              <Button
                class="tool"
                aria-pressed={editorLook === "formatted"}
                data-testid="look-formatted"
                title="Show formatting only; markup stays hidden"
                onclick={() => setEditorLook("formatted")}>Formatted</Button
              >
              <Button
                class="tool"
                aria-pressed={editorLook === "source"}
                data-testid="look-source"
                title="Show every marker, as the file stores it"
                onclick={() => setEditorLook("source")}>Source</Button
              >
            </span>
            {#if writingWs === "books"}
              {#if showSources}
                <span class="src-legend" data-testid="sources-legend">
                  {#each sceneSources.filter((s) => s.source !== "user") as s (s.source)}
                    <span class="src-chip" data-source={s.source}>{SOURCE_LABELS[s.source]}</span>
                  {:else}
                    <span class="src-none">All written here</span>
                  {/each}
                </span>
              {/if}
              <Button
                class="tool"
                aria-pressed={showSources}
                data-testid="show-sources"
                title="Tint text that you did not write here: AI accepted, pasted, imported, and more"
                onclick={toggleSources}>Show sources</Button
              >
            {/if}
          </FormatToolbar>
        {/if}
        <Menu
          controller={editorMenuCtl}
          presentation="popover"
          onOpenChange={(next) => {
            if (next) {
              menuOpen = null;
              syncOpen = false;
            }
          }}
        >
          <MenuContextTrigger class="editor-body" disabled={!editorDocOpen}>
            <EditorWorkspace
              bind:this={editorHost}
              activeRel={writingWs === "compendium" ? (compSheet?.entry.nwd ?? null) : activeRel}
              {tags}
              {tagIndex}
              frozenRels={frozenRels}
              disablePaste={attributionPolicy.disablePaste}
              bind:dirty
              bind:wordCount
              bind:cursorHeading
              showSources={showSources && writingWs === "books"}
              formatted={editorLook === "formatted"}
              bind:sourceShares={sceneSources}
              onSaved={() => {
                void refreshIndexes();
                if (activePlanStep) void refreshPlan();
              }}
            />
            {#if writingWs === "compendium" ? !compSheet : !activeRel}
              <div class="empty-editor" data-testid="empty-page">
                {#if writingWs === "compendium"}
                  <p>This page opens a sheet.</p>
                  <Button class="primary" onclick={() => void compPane?.createSheet("character")}>
                    New character
                  </Button>
                {:else}
                  <p>This page opens a scene.</p>
                  <Button
                    class="primary"
                    onclick={() => {
                      const id = targetBookId();
                      if (id) {
                        void makeDocument(id, "H3");
                      }
                    }}>New scene</Button
                  >
                {/if}
              </div>
            {/if}
          </MenuContextTrigger>
          <MenuContent class="aa-menu" data-testid="editor-menu">
            <MenuItem onmousedown={keepEditorSelection} onSelect={() => runEditorEdit("cut")}>Cut</MenuItem>
            <MenuItem onmousedown={keepEditorSelection} onSelect={() => runEditorEdit("copy")}>Copy</MenuItem>
            <MenuItem
              disabled={attributionPolicy.disablePaste && writingWs !== "compendium"}
              onmousedown={keepEditorSelection}
              onSelect={() => runEditorEdit("paste")}>Paste</MenuItem
            >
            <MenuItem onmousedown={keepEditorSelection} onSelect={() => runEditorEdit("selectAll")}>Select all</MenuItem>
            {#if flags.jobsEnabled && ((writingWs === "books" && activeRel) || flags.workshopEnabled || jobBusy)}
              <MenuSeparator />
              {#if writingWs === "books" && activeRel}
                <MenuItem
                  disabled={jobBusy || jobSyncing}
                  onmousedown={keepEditorSelection}
                  onSelect={() => void jobsHost?.extractScene?.(activeRel)}>Extract</MenuItem
                >
                <MenuItem
                  disabled={jobBusy || jobSyncing}
                  onmousedown={keepEditorSelection}
                  onSelect={() => void jobsHost?.checkScene?.(activeRel, "scene")}>Check</MenuItem
                >
              {/if}
              {#if flags.workshopEnabled && flags.storyChatEnabled}
                <MenuItem onmousedown={keepEditorSelection} onSelect={() => void openWorkshop()}>Workshop</MenuItem>
              {/if}
              {#if writingWs === "books" && flags.jobsEnabled}
                <MenuItem onmousedown={keepEditorSelection} onSelect={startRewrite}>Rewrite selection…</MenuItem>
              {/if}
              {#if jobBusy}
                <MenuItem onmousedown={keepEditorSelection} onSelect={() => void jobsHost?.abortJob?.()}>Abort</MenuItem>
              {/if}
            {/if}
          </MenuContent>
        </Menu>
      </section>

      {#if fileMergeOpen && inboxPreview && mergeFile}
        <section class="editor merge-slot" data-testid="patch-merge">
          <div class="editor-bar">
            <p class="doc-title">{mergeFile.path}</p>
            <Button class="tool" onclick={() => (inboxPreview = null)}>Back to editor</Button>
            <Button
              class="primary"
              disabled={inboxPreview.record.status === "stale"}
              onclick={() => void inboxHost?.accept?.()}>Accept</Button
            >
            <Button class="tool" onclick={() => void inboxHost?.reject?.()}>Reject</Button>
          </div>
          {#if inboxPreview.record.files.length > 1}
            <div class="tabs">
              {#each inboxPreview.record.files as f, i (f.path)}
                <Button class={`${mergeFileIdx === i ? " on" : ""}`} onclick={() => (mergeFileIdx = i)}>
                  {f.path.split("/").slice(-1)[0]}
                </Button>
              {/each}
            </div>
          {/if}
          {#key mergeFile.path}
            <MergeHost
              path={mergeFile.path}
              original={inboxPreview.originals.find((o) => o.path === mergeFile.path)?.text ?? ""}
              proposed={mergeFile.proposedText}
              fileActions={false}
              onLive={(text) => {
                mergeLive = { ...mergeLive, [mergeFile.path]: text };
              }}
            />
          {/key}
        </section>
      {/if}

      {#if impactCompendiumIds.length > 0 && flags.jobsEnabled}
        <div class="impact-banner" data-testid="impact-banner">
          <p>Compendium accepted. Check later books for stale facts?</p>
          <Button
            class="tool"
            disabled={jobBusy || jobSyncing}
            onclick={() => void jobsHost?.checkScene?.(null, "impact")}>Check impact</Button
          >
          <Button class="tool" onclick={() => (impactCompendiumIds = [])}>Not now</Button>
        </div>
      {/if}

      </div>

      {#if compSheet}
        <!-- Mounted in every workspace, so unsaved fields and a pending choice stay. -->
        <aside class={["inspector", { away: writingWs !== "compendium" }]} data-testid="compendium-inspector">
          {#key compSheet.entry.id}
            <CompendiumSheet
              bind:this={sheetHost}
              sheet={compSheet}
              books={current.universe.books}
              entries={compEntries}
              unsaved={compUnsaved}
              nwdSource={() => (compRel ? (editorHost?.peekTextAt?.(compRel) ?? null) : null)}
              pageUnsaved={() => editorHost?.dirtyBuffers?.().some((d) => d.rel === compRel) ?? false}
              onRestored={(next) => {
                const rel = next.entry.nwd;
                const open = editorHost?.peekTextAt?.(rel) ?? null;
                if (open === null || open === next.nwd) {
                  editorHost?.replaceClean?.(rel, next.nwd, next.hash, { evenIfDirty: true });
                }
                compListRev += 1;
                void refreshCompendiumList();
              }}
              onSaved={(next) => {
                applyCompSheet(next);
                if (planStatus?.plan) void refreshPlan();
              }}
              snowflake={planStatus?.plan && openBookId
                ? {
                    bookId: openBookId,
                    title: current.universe.books.find((book) => book.id === openBookId)?.title ?? "",
                    inCast: planStatus.cast.some((c) => c.id === compSheet?.entry.id),
                    editable: planStatus.editable,
                    onCast: (next) => {
                      const id = compSheet?.entry.id;
                      if (id) void setInCast(id, next);
                    },
                    onAppend: (text) => {
                      const rel = compSheet?.entry.nwd;
                      return rel ? (editorHost?.appendText?.(rel, text) ?? false) : false;
                    },
                    method: planStatus.pack?.label ?? "Snowflake",
                    fieldKey: planStatus.pack?.fieldKey ?? "snowflake",
                    fields: planStatus.pack?.fields ?? [],
                  }
                : null}
              onDeleted={() => {
                dropCompSheet();
                compListRev += 1;
                void refreshCompendiumList();
              }}
              onError={(err) => {
                error = err;
              }}
            />
          {/key}
        </aside>
      {/if}

      </div>
      <AssistantPanel
        bind:this={assistantHost}
        placement={writingWs === "chat" ? "full" : "dock"}
        hidden={(writingWs === "chat" && !flags.storyChatEnabled) || (pageFocus && writingWs !== "chat")}
        chatEnabled={flags.storyChatEnabled}
        jobBusy={jobBusy}
        {inboxCount}
        books={current.universe.books.map((book) => ({ id: book.id, title: book.title }))}
        {trees}
        {compEntries}
        levels={storedWork?.levels ?? null}
        openBookId={targetBookId() ?? null}
        seed={chatSeed}
        planStep={activePlanStep && openBookId ? { bookId: openBookId, step: activePlanStep.id } : null}
        planMethod={planStatus?.pack?.label ?? null}
        follow={followDoc}
        dirtyFiles={collectDirty}
        onOpenSettings={(pane) => void openConfig("settings", pane)}
        onPatch={() => void refreshInboxCount()}
        onReviewPatch={(id) => {
          void showAssistant("inbox");
          void inboxHost?.openPatch?.(id);
        }}
        onBack={() => void setWritingWs("books")}
      >
        {#snippet inbox()}
        <PatchInbox
          bind:this={inboxHost}
          embedMerge={writingWs === "chat"}
          bind:preview={inboxPreview}
          bind:fileIdx={mergeFileIdx}
          bind:live={mergeLive}
          {docNames}
          onError={(err) => {
            error = err;
          }}
          onApplied={(info) => {
            void refreshTrees();
            void refreshInboxCount();
            if (info.kind === "compendium") {
              compListRev += 1;
              void refreshCompendiumList();
              if (info.ids.length > 0) {
                impactCompendiumIds = info.ids;
              }
            }
          }}
          onQueueChange={() => {
            void refreshInboxCount();
          }}
        />
        {/snippet}
        {#snippet activity()}
        <JobsPanel
          bind:this={jobsHost}
          bind:chats={importedChats}
          bind:busy={jobBusy}
          bind:heardModel={jobHeard}
          bind:jobLabel
          bind:message={jobMessage}
          bind:syncing={jobSyncing}
          shown={activityShown}
          bind:impactCompendiumIds
          {docNames}
          onError={(err) => {
            error = err;
          }}
          onFrozen={(paths) => {
            frozenRels = paths;
          }}
          onEnded={() => {
            frozenRels = [];
            void saveOpen();
          }}
          onPatch={(id, queued) => {
            // A run that queues a patch leaves Activity in view and opens the patch in the
            // center merge view. Opening a row goes to the Inbox tab. The Chat view has no
            // center editor, so there the Inbox tab always shows it.
            const onActivity = writingWs !== "chat" && assistantLayout.open && assistantLayout.tab === "activity";
            if (!(queued && onActivity)) void showAssistant("inbox");
            if (id) {
              void inboxHost?.openPatch?.(id);
            }
          }}
          flushEditors={collectDirty}
          onStarted={() => {
            void showAssistant("activity");
          }}
          openSettings={() => {
            void openConfig("settings", "llm");
          }}
        />
        <AgentActivityList
          bookTitle={(id) => current?.universe.books.find((b) => b.id === id)?.title ?? id}
          pageIds={compEntries.map((entry) => entry.id)}
          onOpenPage={(id) => void openFact(id)}
        />
        {/snippet}
      </AssistantPanel>
    </div>

    {#if error}
      <div class="window-error" data-testid="window-error">
        <p class="error" role="alert">{error.message}</p>
        {#if error.code === "book-locked"}
          <Button class="tool" disabled={busy} onclick={() => void clearSelectedBookLock()}>
            Clear lock
          </Button>
        {/if}
      </div>
    {/if}

    <footer class="status">
      <span>{current.universe.name}</span>
      <span>{sceneTitle ?? "No scene"}</span>
      <span data-testid="scene-words" title="Words in this scene">{formatWords(wordCount)} words</span>
      {#if writingWs === "books" && sceneSources.length > 0}
        <span data-testid="scene-sources"><SourceBar shares={sceneSources} /></span>
      {/if}
      {#if openChapter && openChapter.handle !== liveHandle}
        <span data-testid="chapter-words" title={`Words in ${openChapter.name}`}>
          {formatWords(totals.byHandle.get(openChapter.handle) ?? 0)} in {levelWord(storedWork?.levels, "unit")}
        </span>
      {/if}
      {#if openAct}
        <span data-testid="act-words" title={`Words in ${openAct.name}`}>
          {formatWords(totals.byHandle.get(openAct.handle) ?? 0)} in {openAct.name}
        </span>
      {/if}
      {#if openBookId && !openStatus?.stored}
        <span data-testid="book-words" title="Words in the manuscript">{formatWords(totals.book)} in book</span>
      {/if}
      {#if sessionWords !== 0}
        <span data-testid="session-words" title="Change in the book's words since you opened it">
          {sessionWords > 0 ? "+" : "−"}{formatWords(Math.abs(sessionWords))} this session
        </span>
      {/if}
      {#if openStatus?.stored}
        {const cat = $derived(openStatus.lengthCategory)}
        <span data-testid="work-status" title={APPROX_TOOLTIP}>
          {formName(openStatus.form)}: {wordsWithTarget(Number(openStatus.countedWords), openStatus.targetWords == null ? null : Number(openStatus.targetWords))}{#if cat}
            · {categoryName(cat)} (approx.){/if}
        </span>
        {#if publishedEdit}
          <span class="warn" data-testid="published-edit" title="Readers saw an earlier version. Saving still works.">
            Edited after publishing: {publishedEdit.name}
          </span>
        {/if}
        {#if openStatus.publishedThrough}
          {const pt = $derived(openStatus.publishedThrough)}
          <span data-testid="published-through">
            Published through {levelTitle(openStatus.levels, "unit")} {pt.number}: {pt.name}
          </span>
        {/if}
      {/if}
      <span class={{ warn: dirty }}>{dirty ? "Unsaved" : "Saved"}</span>
      {#if frozenRels.length}
        <span class="warn">Scene frozen</span>
      {/if}
      {#if jobBusy || jobMessage}
        <span class="job-status">
          {#if jobBusy}
            <span>{jobLabel}</span>
            {#if !activityShown && !jobHeard}
              <span data-testid="job-wait">
                Working. The model can stay quiet for several minutes while it reads the prompt.
              </span>
            {/if}
            <Button class="tool" onclick={() => void jobsHost?.abortJob?.()}>Abort</Button>
          {/if}
          {#if jobMessage}
            <span>{jobMessage}</span>
          {/if}
        </span>
      {/if}
    </footer>
    <CommandPalette
      bind:open={paletteOpen}
      commands={paletteCommands}
      finalFocus={paletteFinalFocus}
      onRun={runPalette}
    />
  </div>
  {#if overlay}
    <div class="config-overlay">
      <Button class="tool overlay-close" onclick={() => (overlay = null)}>Close</Button>
      <ConfigShell kind={overlay} pane={overlayPane ?? undefined} />
    </div>
  {/if}
  {#if reportOpen}
    <Dialog
      open={reportOpen}
      presentation="dialog"
      onOpenChange={(next, details) => onOverlayOpenChange(next, details, () => (reportOpen = false))}
    >
      <DialogContent class="aa-config-dialog" finalFocus={overlayFinalFocus}>
        <div class="config-overlay">
          <ReportPanel
            bookTitle={current.universe.books.find((b) => b.id === openBookId)?.title ?? "Book"}
            items={openBookItems}
            {report}
            levels={storedWork?.levels}
            loading={reportLoading}
            onOpenScene={(item) => {
              reportOpen = false;
              if (openBookId) {
                void selectItem(openBookId, item);
              }
            }}
            onClose={() => (reportOpen = false)}
          />
        </div>
      </DialogContent>
    </Dialog>
  {/if}
  {#if exportOpen}
    <Dialog
      open={exportOpen}
      presentation="dialog"
      closeOnOutsidePress={false}
      onOpenChange={(next, details) => onOverlayOpenChange(next, details, () => (exportOpen = false))}
    >
      <DialogContent class="aa-config-dialog" finalFocus={overlayFinalFocus}>
        <div class="config-overlay" data-testid="export-overlay">
          <ExportPane bookId={openBookId} onClose={() => (exportOpen = false)} />
        </div>
      </DialogContent>
    </Dialog>
  {/if}
  {#if splitOpen}
    <Dialog
      open={splitOpen}
      presentation="dialog"
      closeOnOutsidePress={false}
      onOpenChange={(next, details) => onOverlayOpenChange(next, details, () => (splitOpen = false))}
    >
      <DialogContent class="aa-config-dialog" finalFocus={overlayFinalFocus}>
        <div class="config-overlay" data-testid="split-overlay">
          <SplitHere
            above={splitAbove}
            below={splitBelow}
            levels={storedWork?.levels ?? null}
            levelsInUse={board?.levelsInUse ?? []}
            {busy}
            onConfirm={(kind, name) => void runSplit(kind, name)}
            onClose={() => (splitOpen = false)}
          />
        </div>
      </DialogContent>
    </Dialog>
  {/if}
  {#if releaseBook}
    {const id = $derived(releaseBook)}
    <Dialog
      open={true}
      presentation="dialog"
      closeOnOutsidePress={false}
      onOpenChange={(next, details) => onOverlayOpenChange(next, details, () => (releaseBook = null))}
    >
      <DialogContent class="aa-config-dialog" finalFocus={overlayFinalFocus}>
        <div class="config-overlay" data-testid="release-overlay">
          <ReleasePanel bookId={id} onClose={() => (releaseBook = null)} onChanged={() => void refreshTrees()} />
        </div>
      </DialogContent>
    </Dialog>
  {/if}
  {#if importOpen}
    <Dialog
      open={importOpen}
      presentation="dialog"
      closeOnOutsidePress={false}
      onOpenChange={(next, details) => onOverlayOpenChange(next, details, () => (importOpen = false))}
    >
      <DialogContent class="aa-config-dialog" finalFocus={overlayFinalFocus}>
        <div class="config-overlay" data-testid="import-overlay">
          <ImportPane onClose={() => (importOpen = false)} />
        </div>
      </DialogContent>
    </Dialog>
  {/if}
  {#if freshOpen && openBookId}
    <PlanFreshDialog
      sourceTitle={current?.universe.books.find((b) => b.id === openBookId)?.title ?? ""}
      sourceHasPlan={!!planStatus?.plan}
      busy={planBusy}
      error={planError}
      onCancel={() => (freshOpen = false)}
      onConfirm={(choice) => void confirmFresh(choice)}
    />
  {/if}
  {#if reuseRow !== null}
    {const row = $derived(sceneRows[reuseRow])}
    {const index = $derived(reuseRow)}
    <PlanReuseDialog
      rowTitle={row?.title ?? ""}
      scenes={draftScenes}
      usedRels={draftScenes.filter((s) => sceneRows.some((r) => r.plan.source === sourceRef(s))).map((s) => s.rel)}
      onCancel={() => (reuseRow = null)}
      onConfirm={(scene, carry) => reuseScene(index, scene, carry)}
    />
  {/if}
  {#if whatChanged}
    {const changed = $derived(whatChanged)}
    <PlanChangedDialog
      {changed}
      onClose={() => (whatChanged = null)}
      onStillFine={() => {
        whatChanged = null;
        void planDo((id) => planStillFine(id, changed.step));
      }}
      onAsk={flags.storyChatEnabled
        ? () => {
            const step = planStatus?.steps.find((s) => s.id === changed.step);
            whatChanged = null;
            if (step) void askCoach(step);
          }
        : null}
    />
  {/if}
  {#if buildPreview}
    <PlanBuildDialog
      preview={buildPreview}
      busy={planBusy}
      error={planError}
      onCancel={() => (buildPreview = null)}
      onConfirm={() => void confirmBuild()}
    />
  {/if}
  {#if planEditOpen && planStatus?.plan}
    <PlanEditDialog
      status={planStatus}
      busy={planBusy}
      error={planError}
      onClose={() => {
        planEditOpen = false;
        planNotice = null;
      }}
      onState={(step, state) => void planDo((id) => planSetStep(id, step.id, state))}
      onRename={(step, label) => void planDo((id) => planRenameStep(id, step.id, label))}
      onMove={(order) => void planDo((id) => planReorderSteps(id, order))}
      onAdd={(label) => void planDo((id) => planAddStep(id, label), true)}
      onEdit={(step, aim, tests) => void planDo((id) => planEditStep({ bookId: id, step: step.id, aim, tests }))}
      onSaveDefault={planStatus.pack?.id && planStatus.pack.id !== "custom" ? () => void saveDefault() : null}
      onShape={(preset) => void planDo((id) => planSetShape(id, preset))}
      notice={planNotice}
      onRemove={() => {
        planEditOpen = false;
        void planDo((id) => planRemove(id));
      }}
    />
  {/if}
  {#if planStartPreview}
    <PlanStartDialog
      preview={planStartPreview}
      busy={planBusy}
      error={planError}
      onCancel={() => {
        planStartPreview = null;
      }}
      characters={compEntries
        .filter((e) => e.type === "character" && !castLeftOut.includes(e.id))
        .map((e) => ({ id: e.id, name: e.name }))}
      leftOut={compEntries.filter((e) => castLeftOut.includes(e.id)).map((e) => e.name)}
      onConfirm={(steps, cast, fromOutline, shipped, shape) =>
        void confirmPlan(steps, cast, fromOutline, shipped, shape)}
      onMethod={(method) => void beginPlan(method)}
      onFresh={() => {
        planStartPreview = null;
        freshOpen = true;
      }}
    />
  {/if}
  {#if newWorkOpen}
    <NewWorkDialog
      {busy}
      shelves={(current?.universe.series ?? []).map((s) => ({ id: s.id, name: s.name, bookIds: s.bookIds }))}
      works={[...(current?.universe.books ?? [])].sort((a, b) => a.order - b.order).map((b) => ({ id: b.id, title: b.title }))}
      prefill={newWorkPrefill}
      error={error?.message ?? null}
      onCancel={() => {
        newWorkOpen = false;
        newWorkPrefill = null;
      }}
      onConfirm={(choice) => void createWork(choice)}
    />
  {/if}
  {#if holdingsPrompt}
    <HoldingsDialog
      mode={holdingsPrompt.mode}
      itemName={holdingsPrompt.name}
      facts={holdingsPrompt.facts}
      collections={holdingCollections()}
      books={current.universe.books}
      parentsFor={moveParents}
      onDestBook={noteDestBook}
      sourceBookId={holdingsPrompt.bookId}
      {busy}
      error={error?.message ?? null}
      onCancel={() => {
        holdingsPrompt = null;
      }}
      onConfirm={(choice) => void confirmHoldings(choice)}
    />
  {/if}
  {#if libraryOpen}
    <div class="library-visit">
      <Switcher
        {recents}
        ready={recentsReady}
        {busy}
        {error}
        {pendingId}
        bind:newName
        onOpenBook={(id, bookId) => void openFromLibrary(id, bookId)}
        onCreate={() => void pickCreate()}
        onClearLock={() => void clearLockAndOpen()}
        onRenameBook={renameBookFromLibrary}
        onRemoveBook={(id, bookId, title) => void removeBookFromLibrary(id, bookId, title)}
        onSeries={seriesFromLibrary}
        onRenameUniverse={renameUniverseFromLibrary}
        onDeleteUniverse={deleteUniverseFromLibrary}
        onExportUniverse={exportUniverseFromLibrary}
        onBack={closeLibrary}
        backTo={libraryBackTo}
      />
    </div>
  {/if}
{/if}

<style>
  /* Fill the frame. 100vh stays at the content height in this webview, so a
     taller window leaves an empty band under the status bar. */
  .workspace {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--aa-canvas);
  }

  .menubar {
    position: relative;
    z-index: 20;
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
    padding: 0 var(--aa-space-2);
    min-height: 2.4rem;
    border-bottom: 1px solid var(--aa-hairline);
    background: var(--aa-panel);
    flex: 0 0 auto;
  }

  .bar-spacer {
    flex: 1 1 auto;
    min-width: var(--aa-space-3);
  }

  :global(.mark) {
    background: transparent;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
    padding: 0.2rem 0.45rem;
  }

  :global(.mark.signal) {
    color: var(--aa-ink);
    font-weight: 600;
  }

  :global(.mark.on) {
    color: var(--aa-ink);
    background: var(--aa-selected);
  }

  * :global(.phone-only) {
    display: none;
  }

  @media (min-width: 721px) {
    .workspace.nav-collapsed .body :global(aside.nav) {
      display: none !important;
    }

    .body :global(aside.nav) {
      padding-right: 1.75rem;
    }
  }

  .sync-wrap {
    position: relative;
  }

  :global(.sync-pop) {
    width: min(28rem, 86vw);
    max-height: 70vh;
    overflow: auto;
    padding: var(--aa-space-3);
    background: var(--aa-raised);
    color: var(--aa-ink);
    border-radius: var(--aa-radius-md);
    box-shadow: var(--aa-shadow);
  }

  :global(.sync-pop .chip) {
    display: none;
  }

  .menus {
    display: flex;
    align-items: center;
  }

  .menu-wrap {
    position: relative;
  }

  :global(.menu-btn) {
    background: transparent;
    border: none;
    padding: 0.35em 0.7em;
    border-radius: var(--aa-radius-sm);
    font-size: var(--aa-text-sm);
  }

  :global(.menu-btn:hover) {
    background: var(--aa-hover);
  }

  .menu-badge {
    display: inline-block;
    margin-left: 0.45em;
    background: var(--aa-accent);
    color: var(--aa-accent-ink);
    border-radius: var(--aa-radius-md);
    padding: 0.05em 0.5em;
    font-size: var(--aa-text-xs);
    font-weight: 700;
  }

  .universe-name {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
    white-space: nowrap;
  }

  .warn {
    color: var(--aa-warning);
  }

  .body {
    position: relative;
    isolation: isolate;
    flex: 1;
    min-height: 0;
    min-width: 0;
    display: flex;
    overflow: hidden;
  }

  .left-behind {
    margin: 0 var(--aa-space-4) var(--aa-space-3);
    padding: var(--aa-space-2) var(--aa-space-3);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    font-size: var(--aa-text-sm);
    background: var(--aa-paper);
  }

  .left-behind p,
  .left-behind ul {
    margin: var(--aa-space-1) 0 0;
    color: var(--aa-muted);
  }

  .left-behind .faint {
    color: var(--aa-faint);
    font-size: var(--aa-text-xs);
  }

  .scene-bar {
    display: flex;
    align-items: center;
    gap: var(--aa-space-2);
    padding: var(--aa-space-2) var(--aa-space-4);
    background: var(--aa-panel);
    border-bottom: 1px solid var(--aa-hairline);
  }

  .scene-bar :global([role="tablist"]) {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
  }

  .scene-bar :global([role="tab"]) {
    padding: 2px 10px;
    border: 0;
    border-radius: var(--aa-radius-sm);
    background: transparent;
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .scene-bar :global([role="tab"][aria-selected="true"]) {
    background: var(--aa-raised);
    color: var(--aa-ink);
  }

  .built {
    font-size: var(--aa-text-sm);
    color: var(--aa-ok);
  }

  .nav-mode {
    padding: var(--aa-space-2) var(--aa-space-2) var(--aa-space-1);
  }

  .nav-mode :global([role="tablist"]) {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--aa-radius-md);
    background: var(--aa-sunken);
  }

  .nav-mode :global([role="tab"]) {
    flex: 1;
    padding: 3px 0;
    border: 0;
    border-radius: var(--aa-radius-sm);
    background: transparent;
    color: var(--aa-muted);
    font-size: var(--aa-text-sm);
  }

  .nav-mode :global([role="tab"][aria-selected="true"]) {
    background: var(--aa-raised);
    color: var(--aa-ink);
  }

  .writing-surface {
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }

  .writing-surface[hidden] {
    display: none;
  }

  .rewrite-slot {
    position: absolute;
    z-index: 7;
    top: var(--aa-space-3);
    left: 50%;
    transform: translateX(-50%);
    width: min(40rem, calc(100% - 2rem));
    display: flex;
    justify-content: center;
  }

  .center-col {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  /* The button keeps its own column. It does not sit on a row or the page. */
  .edge-gutter {
    flex: 0 0 auto;
    width: 1.75rem;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: var(--aa-space-2);
    background: var(--aa-panel);
  }

  .edge-gutter.left:not(.shut) {
    margin-left: -1.75rem;
    position: relative;
    z-index: 2;
    background: transparent;
    pointer-events: none;
  }

  .edge-gutter.left:not(.shut) :global(button) {
    pointer-events: auto;
  }

  .edge-gutter.left.shut {
    box-shadow: inset -1px 0 0 var(--aa-hairline);
  }

  .dock-restore {
    flex: 0 0 auto;
    display: flex;
    justify-content: center;
    background: var(--aa-panel);
    border-top: 1px solid var(--aa-hairline);
  }

  .jobs-dock {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--aa-panel);
  }

  .jobs-dock {
    flex: 0 0 auto;
    max-height: 36vh;
    overflow: auto;
    border-top: 1px solid var(--aa-hairline);
    padding: 0.45rem 0.7rem;
  }

  .jobs-dock[hidden],
  .editor[hidden] {
    display: none !important;
  }

  .merge-slot {
    flex: 1;
    min-height: 0;
    background: var(--aa-paper);
  }

  .impact-banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    padding: 0.35rem 0.7rem;
    border-top: 1px solid var(--aa-hairline);
    background: var(--aa-selected);
  }

  .impact-banner p {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  .ws-switch {
    display: flex;
    flex: 0 0 auto;
    gap: 0.2rem;
    margin-left: 0.5rem;
  }

  .ws-switch > :global(div) {
    display: contents;
  }

  .ws-switch :global([role="tablist"]) {
    display: flex;
    gap: 0.2rem;
  }

  .ws-switch :global(button) {
    background: transparent;
    color: var(--aa-muted);
    border-radius: 0;
    padding: 0.35rem 0.45rem;
  }

  .ws-switch :global(button[aria-selected="true"]) {
    color: var(--aa-ink);
    background: transparent;
    box-shadow: inset 0 -2px 0 var(--aa-ink);
  }

  .inspector {
    width: min(22rem, 38vw);
    flex: 0 0 auto;
    overflow: auto;
    border-left: 1px solid var(--aa-hairline);
    padding: 0.55rem 0.7rem;
    background: var(--aa-paper);
    pointer-events: auto;
  }

  .inspector.away {
    display: none !important;
  }

  .body :global(aside.nav) {
    width: min(17rem, 32vw);
    flex: 0 0 auto;
  }

  .editor {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--aa-paper);
  }

  .editor :global(.pool),
  .editor :global(.host-wrap) {
    flex: 1;
    min-height: 0;
  }

  .editor-bar {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.2rem 0.45rem;
    border-bottom: 1px solid var(--aa-hairline);
    background: var(--aa-paper);
    flex: 0 0 auto;
  }

  * :global(.tool) {
    padding: 0.25em 0.5em;
    font-size: var(--aa-text-sm);
    border-radius: var(--aa-radius-sm);
    background: transparent;
  }

  .book-find {
    flex: 0 1 11rem;
    min-width: 0;
  }

  .book-find :global(input) {
    font: inherit;
    font-size: var(--aa-text-sm);
    color: var(--aa-ink);
    background: var(--aa-sunken);
    border: 1px solid var(--aa-hairline);
    border-radius: var(--aa-radius-md);
    padding: 0.25em 0.5em;
    width: 100%;
  }

  .find-hits {
    list-style: none;
    margin: 0;
    padding: 0.25rem 0.45rem;
    border-bottom: 1px solid var(--aa-hairline);
    max-height: 9rem;
    overflow: auto;
    background: var(--aa-paper);
  }

  * :global(.find-hit),
  .find-msg {
    display: flex;
    gap: 0.5rem;
    width: 100%;
    text-align: left;
    font-size: var(--aa-text-sm);
    padding: 0.2em 0.35em;
  }

  .find-where {
    color: var(--aa-faint);
    flex: 0 0 auto;
  }

  .as-published {
    display: flex;
    gap: var(--aa-space-1);
    align-items: center;
    font-size: var(--aa-text-xs);
    color: var(--aa-muted);
  }

  .story-time {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--aa-space-2) var(--aa-space-3);
    padding: var(--aa-space-2) var(--aa-space-4) 0;
    background: transparent;
  }

  .slot {
    margin: 0;
    font-size: var(--aa-text-sm);
    color: var(--aa-faint);
  }

  * :global(.facts-toggle) {
    display: inline-flex;
    align-items: baseline;
    gap: 0.35rem;
    padding: 0.1rem 0.35rem;
    color: var(--aa-faint);
    font-size: var(--aa-text-sm);
  }

  .fact-count {
    color: var(--aa-faint);
  }

  .facts {
    list-style: none;
    display: flex;
    flex: 1 0 100%;
    flex-direction: column;
    gap: 0.1rem;
    max-height: 7.5rem;
    margin: 0;
    padding: 0;
    overflow: auto;
  }

  * :global(.fact) {
    display: flex;
    gap: var(--aa-space-2);
    align-items: baseline;
    width: 100%;
    padding: 0.05rem 0.2rem;
    font-size: var(--aa-text-sm);
    color: var(--aa-muted);
    background: transparent;
    text-align: left;
  }

  .fact-line {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fact-type,
  .fact-line {
    color: var(--aa-faint);
  }

  .look-switch {
    display: inline-flex;
    margin-right: var(--aa-space-2);
    padding-right: var(--aa-space-2);
    border-right: 1px solid var(--aa-hairline);
  }

  .src-legend {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin-right: var(--aa-space-2);
    font-size: var(--aa-text-xs);
    color: var(--aa-muted);
  }

  .src-chip {
    padding: 0 0.35rem;
    border-radius: var(--aa-radius-sm);
  }

  .src-chip[data-source="tooling-llm"] {
    background: color-mix(in srgb, var(--aa-src-llm) 30%, transparent);
  }

  .src-chip[data-source="paste"] {
    background: color-mix(in srgb, var(--aa-src-paste) 30%, transparent);
  }

  .src-chip[data-source="imported"] {
    background: color-mix(in srgb, var(--aa-src-imported) 30%, transparent);
  }

  .src-chip[data-source="compendium"] {
    background: color-mix(in srgb, var(--aa-src-compendium) 30%, transparent);
  }

  .src-chip[data-source="boilerplate"] {
    background: color-mix(in srgb, var(--aa-src-boilerplate) 30%, transparent);
  }

  .src-chip[data-source="tooling-software"],
  .src-chip[data-source="tooling-ai-ml"] {
    background: color-mix(in srgb, var(--aa-src-software) 30%, transparent);
  }

  .src-none {
    color: var(--aa-faint);
  }

  :global(button.tool[aria-pressed="true"]) {
    background: var(--aa-selected);
  }

  .doc-title {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--aa-text-sm);
    color: var(--aa-ink);
  }

  .unsaved {
    color: var(--aa-faint);
  }

  :global(.editor-body) {
    flex: 1;
    min-height: 0;
    position: relative;
    display: flex;
    flex-direction: column;
  }

  .empty-editor {
    position: absolute;
    inset: 0;
    z-index: 4;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--aa-space-3);
    color: var(--aa-muted);
    padding: var(--aa-space-6);
    text-align: center;
    background: var(--aa-paper);
  }

  .empty-editor p {
    margin: 0;
    max-width: 28rem;
  }

  .tabs {
    display: flex;
    gap: 0.25rem;
    margin-bottom: 0.6rem;
  }

  .tabs :global(button) {
    padding: 0.3em 0.6em;
    font-size: var(--aa-text-sm);
    background: transparent;
  }

  .tabs :global(button.on) {
    border-color: transparent;
    background: var(--aa-selected);
  }

  .status {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem;
    align-items: center;
    padding: 0.2rem 0.75rem;
    font-size: var(--aa-text-xs);
    color: var(--aa-faint);
    border-top: 1px solid var(--aa-hairline);
    background: var(--aa-panel);
    flex: 0 0 auto;
  }

  .job-status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    color: var(--aa-faint);
  }

  .job-status :global(button) {
    padding: 0.1em 0.55em;
    font-size: var(--aa-text-xs);
  }

  .workspace.focus .body :global(aside.nav) {
    display: none !important;
  }

  .library-visit {
    position: fixed;
    inset: 0;
    z-index: 30;
    overflow: auto;
    background: var(--aa-canvas);
  }

  .config-overlay {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: var(--aa-canvas);
    overflow: auto;
  }

  * :global(.overlay-close) {
    position: absolute;
    top: 0.6rem;
    right: 0.75rem;
    z-index: 41;
  }

  .config-overlay :global(header) {
    padding-right: 5.5rem;
  }

  /* Full-window sheet. These rules stay unlayered so they fill the window. */
  :global(.aa-config-dialog) {
    position: fixed;
    inset: 0;
    width: 100%;
    height: 100%;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    overflow: visible;
    background: var(--aa-canvas);
    color: var(--aa-ink);
    border-radius: 0;
    box-shadow: none;
    outline: none;
  }

  /* Phone width: the scene fills the window. Outline, fields, jobs, and
     inbox are visits that cover the page. The menubar stays. */
  @media (max-width: 720px) {
    .menubar {
      flex-wrap: wrap;
      row-gap: var(--aa-space-1);
      padding-top: var(--aa-space-1);
      padding-bottom: var(--aa-space-1);
    }

    .bar-spacer {
      display: none;
    }

    .body {
      position: relative;
      flex-direction: column;
    }

    * :global(.phone-only) {
      display: inline-flex;
      align-items: center;
    }

    .desk-only {
      display: none !important;
    }

    .body :global(aside.nav),
    .inspector {
      display: none !important;
    }

    .workspace.outline-open .body :global(aside.nav),
    .workspace.fields-open .inspector {
      display: flex !important;
      position: absolute;
      inset: 0;
      width: 100%;
      max-height: none;
      z-index: 8;
      overflow: auto;
      border: none;
      background: var(--aa-canvas);
    }

    .jobs-dock:not([hidden]) {
      position: absolute;
      inset: 0;
      width: 100%;
      max-height: none;
      z-index: 8;
      border: none;
      background: var(--aa-canvas);
    }

    .workspace.focus .body :global(aside.nav),
    .workspace.focus .inspector {
      display: none !important;
    }

    :global(.menu-btn),
    :global(.mark),
    * :global(.tool),
    .status :global(button) {
      min-height: 2.4rem;
      padding: 0.45em 0.8em;
    }

    .universe-name,
    .doc-title {
      display: none;
    }

    .book-find :global(input) {
      width: 6.5rem;
    }
  }

  .window-error {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    flex: 0 0 auto;
    background: var(--aa-panel);
    border-top: 1px solid var(--aa-hairline);
  }

  .error {
    color: var(--aa-danger);
    margin: 0.35rem 0.75rem;
    font-size: var(--aa-text-sm);
  }
</style>
