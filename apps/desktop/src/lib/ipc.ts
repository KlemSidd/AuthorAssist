import { invoke } from "@tauri-apps/api/core";

import type {
  AgentActivity,
  AgentLevels,
  AgentGrantsView,
  AgentSurface,
  GrantStore,
  UniverseDto,
  LibraryCaseDto,
  SeriesRef,
  BookRef,
  EpubExport,
  ItemCreate,
  ItemSplit,
  ItemSplitResult,
  ItemDto,
  BookBoard,
  WorkInfo,
  WorkMeta,
  PlanStart,
  PlanStatus,
  PlanScope,
  PlanStepEdit,
  PackVersionInfo,
  PlanStepState,
  PlanTargets,
  PlanPreview,
  PlanCheck,
  PlanSceneRow,
  PlanMethodRef,
  PlanBuildPreview,
  PlanBuildResult,
  PlanWhatChanged,
  PlanRowLink,
  PlanNewVersion,
  PlanNewVersionResult,
  PlanDraftScene,
  WorkPreset,
  WorkPlace,
  WorkStatus,
  ContactProfile,
  SettingsFilePreview,
  SettingsFileSummary,
  SettingsImportResult,
  SettingsSection,
  ManuscriptSpec,
  ReleaseChange,
  ReleaseRow,
  ReadingOrderRow,
  Publication,
  StoryPoint,
  InstallmentSpec,
  InstallmentWritten,
  HoldingsItem,
  HoldingsTree,
  FactRetarget,
  DocStub,
  NwdRead,
  WriteAck,
  InterchangePreview,
  InterchangeImportSpec,
  InterchangeImportResult,
  OrphanNwd,
  DiagSnapshot,
  UniverseSettings,
  SpellHit,
  FeatureFlags,
  BookIndex,
  CompendiumEntry,
  CompendiumMeta,
  CompendiumRead,
  CompendiumResolved,
  StorySlice,
  PatchRecord,
  ResolvedFile,
  ApplyRemainingReport,
  PatchPreview,
  SyncMode,
  ConflictedPath,
  SyncStatus,
  SyncReport,
  ProviderConfig,
  ProviderStatus,
  ImportedChat,
  DirtyFile,
  JobStartResult,
  JobStatus,
  JobSpec,
  OutsideToolChoice,
  AttributionPolicy,
  AttributionSpanMap,
  AttributionChange,
  AttributionInspect,
  AttributionReport,
  S3BackupPrefs,
  S3BackupStatus,
  S3SnapshotInfo,
  DriveStatus,
  RemoteUniverse,
} from "./ipc.gen";

export type * from "./ipc.gen";

export type InvokeError = {
  code: string;
  message: string;
};

export function universeOpen(id: string, clearLock = false) {
  return invoke<UniverseDto>("universe_open", { id, clearLock });
}

export function universeCreate(name: string) {
  return invoke<UniverseDto>("universe_create", { name });
}

/** Add a universe from its Git remote to the Library. `universeOpen` it next. */
export function universeOpenRemote(url: string) {
  return invoke<UniverseDto>("universe_open_remote", { url });
}

/** Add a universe from an exported folder to the Library. `universeOpen` it next. */
export function universeOpenFolder(src: string) {
  return invoke<UniverseDto>("universe_open_folder", { src });
}

/**
 * Copy a whole universe to a new folder inside `dest`; resolves to its path.
 * Fails with `export-exists` when an earlier export is there, unless `replace`.
 */
export function universeExport(id: string, dest: string, replace = false) {
  return invoke<string>("universe_export", { id, dest, replace });
}

/** Universes with a backup in the writer's bucket. Needs no open universe. */
export function s3ListUniverses() {
  return invoke<RemoteUniverse[]>("s3_list_universes");
}

export function driveListUniverses() {
  return invoke<RemoteUniverse[]>("drive_list_universes");
}

/** Add a universe from its S3 backup to the Library. `universeOpen` it next. */
export function s3OpenUniverse(key: string, universeId: string | null) {
  return invoke<UniverseDto>("s3_open_universe", { key, universeId });
}

export function driveOpenUniverse(key: string) {
  return invoke<UniverseDto>("drive_open_universe", { key });
}

export function universeListRecents() {
  return invoke<LibraryCaseDto[]>("universe_list_recents");
}

/** Rename a universe by id. Returns the stored name. */
export function universeRename(id: string, name: string) {
  return invoke<string>("universe_rename", { id, name });
}

/** Delete a closed universe's local replica. `confirmName` must be its name. Remotes stay. */
export function universeDelete(id: string, confirmName: string) {
  return invoke<void>("universe_delete", { id, confirmName });
}

export function universeClearLock(id: string) {
  return invoke<void>("universe_clear_lock", { id });
}

export function universeClose() {
  return invoke<void>("universe_close");
}

/** The window reloaded after an MCP switch; its writes are allowed again. */
export function universeFollow() {
  return invoke<void>("universe_follow");
}

export function universeCurrent() {
  return invoke<UniverseDto>("universe_current");
}

export function openUrl(url: string) {
  return invoke<void>("open_url", { url });
}

/** Reading-copy EPUB. `language` is a BCP 47 tag for this export only; null means `en`. */
export function epubExport(bookId: string, dest: string, language: string | null = null) {
  return invoke<EpubExport>("epub_export", { bookId, dest, language });
}

export type InterchangeDocFormat = "txt" | "md" | "odt" | "docx";
/**
 * Export also writes HTML, Word for typesetting tools (`word-styled`: named
 * styles, books and items only), IDML (`idml`: the same styles as one
 * threaded story), and Pandoc Markdown (`pandoc`: one work with a YAML
 * header). Import reads none of them.
 */
export type InterchangeExportFormat =
  | InterchangeDocFormat
  | "html"
  | "word-styled"
  | "idml"
  | "pandoc";

/** An IDML page size in inches, each side 2 to 24. Never stored on the book. */
export type PageSize = { widthIn: number; heightIn: number };

/** Settings a typesetting export asks for in the Export window; never stored. */
export type ExportOptions = {
  /** IDML page size (6 × 9 in when null). */
  page?: PageSize | null;
  /** Pandoc Markdown `lang` tag (`en` when null). */
  language?: string | null;
  /** Pandoc Markdown subtitle. */
  subtitle?: string | null;
};

export function interchangeExport(
  format: InterchangeExportFormat,
  dest: string,
  keys: string[],
  options: ExportOptions = {},
) {
  return invoke<string>("interchange_export", {
    format,
    dest,
    keys,
    page: options.page ?? null,
    language: options.language ?? null,
    subtitle: options.subtitle ?? null,
  });
}

export function interchangePreview(format: InterchangeDocFormat, src: string) {
  return invoke<InterchangePreview>("interchange_preview", { format, src });
}

export function interchangeImport(
  format: InterchangeDocFormat,
  src: string,
  spec: InterchangeImportSpec,
) {
  return invoke<InterchangeImportResult>("interchange_import", { format, src, spec });
}

export function bookListDocs(bookId: string) {
  return invoke<DocStub[]>("book_list_docs", { bookId });
}

export function nwdRead(rel: string) {
  return invoke<NwdRead>("nwd_read", { rel });
}

export function nwdWrite(
  rel: string,
  contents: string,
  expectedHash: string,
  clearLock = false,
) {
  return invoke<WriteAck>("nwd_write", {
    rel,
    contents,
    expectedHash,
    clearLock,
  });
}

export function bookClearLock(bookId: string) {
  return invoke<void>("book_clear_lock", { bookId });
}

export function bookCreate(title: string, slug = "", preset: WorkPreset = "novel", place: WorkPlace | null = null) {
  return invoke<BookRef>("book_create", { title, slug, preset, place });
}

export function bookDelete(bookId: string) {
  return invoke<void>("book_delete", { bookId });
}

export function bookRename(bookId: string, title: string) {
  return invoke<BookRef>("book_rename", { bookId, title });
}

export function seriesCreate(name: string) {
  return invoke<SeriesRef[]>("series_create", { name });
}

export function seriesRename(seriesId: string, name: string) {
  return invoke<SeriesRef[]>("series_rename", { seriesId, name });
}

export function seriesRemove(seriesId: string) {
  return invoke<SeriesRef[]>("series_remove", { seriesId });
}

/** Put a book on a shelf at `index`, or off every shelf when `seriesId` is null. */
export function seriesPlaceBook(bookId: string, seriesId: string | null, index: number | null = null) {
  return invoke<SeriesRef[]>("series_place_book", { bookId, seriesId, index });
}

export function bookTree(bookId: string) {
  return invoke<ItemDto[]>("book_tree", { bookId });
}

export function workGet(bookId: string) {
  return invoke<WorkInfo>("work_get", { bookId });
}

/** The work's Snowflake plan with derived Review marks. */
/** The plans a work can have: its own, and one per season or story folder. */
export function planScopes(bookId: string) {
  return invoke<PlanScope[]>("plan_scopes", { bookId });
}

export function planGet(bookId: string) {
  return invoke<PlanStatus>("plan_get", { bookId });
}

/** What a plan for this work would start with (Start dialog). */
export function planPreview(bookId: string, method: string | null = null) {
  return invoke<PlanPreview>("plan_preview", { bookId, method });
}

/** Seed the Plan folder and notes and start the plan. */
export function planStart(spec: PlanStart, clearLock = false) {
  return invoke<PlanStatus>("plan_start", { spec, clearLock });
}

/** Set one plan step's state. Marking done unlocks nothing. */
export function planSetStep(bookId: string, step: string, stepState: PlanStepState) {
  return invoke<PlanStatus>("plan_set_step", { bookId, step, stepState });
}

/** Add a step the writer names, with its own plan note. */
export function planAddStep(bookId: string, label: string) {
  return invoke<PlanStatus>("plan_add_step", { bookId, label });
}

/** Rename a step; null restores a built-in step's name. */
/** Each shipped planning method and your saved version of it (Settings → Writing methods). */
export function planPackVersions() {
  return invoke<PackVersionInfo[]>("plan_pack_versions");
}

/** Save this work's ladder as your default for new plans with its method. */
export function planPackSaveDefault(bookId: string) {
  return invoke<PackVersionInfo>("plan_pack_save_default", { bookId });
}

/** Forget your saved version of a method; new plans use it as shipped. */
export function planPackReset(packId: string) {
  return invoke<PackVersionInfo>("plan_pack_reset", { packId });
}

/** Mark a shape preset on the scene list, or clear it (docs/writing-methods.md SH1). */
export function planSetShape(bookId: string, preset: string | null) {
  return invoke<PlanStatus>("plan_set_shape", { bookId, preset });
}

/** A step's aim and the checks you picked for it (docs/writing-methods.md WM7, WM10). */
export function planEditStep(spec: PlanStepEdit) {
  return invoke<PlanStatus>("plan_edit_step", { spec });
}

export function planRenameStep(bookId: string, step: string, label: string | null) {
  return invoke<PlanStatus>("plan_rename_step", { bookId, step, label });
}

/** The writer's step order. */
export function planReorderSteps(bookId: string, order: string[]) {
  return invoke<PlanStatus>("plan_reorder_steps", { bookId, order });
}

/** Ignore or restore one step check for this work. */
export function planIgnoreCheck(bookId: string, check: string, ignore: boolean) {
  return invoke<PlanStatus>("plan_ignore_check", { bookId, check, ignore });
}

/** Clear a Review mark without marking the step done again. */
export function planStillFine(bookId: string, step: string) {
  return invoke<PlanStatus>("plan_still_fine", { bookId, step });
}

/** Set the step 3 cast (Compendium ids). */
export function planSetCast(bookId: string, ids: string[]) {
  return invoke<PlanStatus>("plan_set_cast", { bookId, ids });
}

/** The local checks for one plan step (the same the coach and MCP read). */
export function planTests(bookId: string, step: string) {
  return invoke<PlanCheck[]>("plan_tests", { bookId, step });
}

/** The scene-list note's rows. */
export function planSceneList(bookId: string) {
  return invoke<PlanSceneRow[]>("plan_scene_list", { bookId });
}

/** The method's reference for a step, with the writer's choices. */
export function planMethod(bookId: string, step: string) {
  return invoke<PlanMethodRef>("plan_method", { bookId, step });
}

/** What Build outline would create for these rows (all when null). */
export function planBuildPreview(bookId: string, rowIds: string[] | null = null) {
  return invoke<PlanBuildPreview>("plan_build_preview", { bookId, rowIds });
}

/** Build chapters and scenes from scene-list rows. No model call. */
export function planBuildOutline(bookId: string, rowIds: string[] | null = null) {
  return invoke<PlanBuildResult>("plan_build_outline", { bookId, rowIds });
}

/** Undo a build: move the items it created to Trash. */
export function planUnbuild(bookId: string, handles: string[]) {
  return invoke<PlanStatus>("plan_unbuild", { bookId, handles });
}

/** Flash: copy the step 1 sentence into the piece's synopsis line. */
export function planFlashSynopsis(bookId: string) {
  return invoke<string>("plan_flash_synopsis", { bookId });
}

/** The grid's scene-list edits; returns the note for the open editor. */
export function planSetSceneRows(bookId: string, rows: PlanSceneRow[]) {
  return invoke<NwdRead>("plan_set_scene_rows", { bookId, rows });
}

/** For a Review mark: the upstream text then (from git history) and now. */
export function planWhatChanged(bookId: string, step: string) {
  return invoke<PlanWhatChanged>("plan_what_changed", { bookId, step });
}

/** Add a scene-list row for each scene not yet listed, linked to it. */
export function planImportOutline(bookId: string) {
  return invoke<number>("plan_import_outline", { bookId });
}

/** How each scene-list row relates to the draft. */
export function planRowLinks(bookId: string) {
  return invoke<PlanRowLink[]>("plan_row_links", { bookId });
}

/** Link a row to an existing scene, or unlink it (null). */
export function planLinkRow(bookId: string, rowId: string, handle: string | null) {
  return invoke<PlanStatus>("plan_link_row", { bookId, rowId, handle });
}

/** Scenario C: a new version of a work in progress. The source is only read. */
export function planNewVersion(spec: PlanNewVersion) {
  return invoke<PlanNewVersionResult>("plan_new_version", { spec });
}

/** First-draft scenes no row of this version reuses. */
export function planLeftBehind(bookId: string) {
  return invoke<PlanDraftScene[]>("plan_left_behind", { bookId });
}

/** A work's scenes with POV and synopsis lines, no prose. */
export function planDraftOutline(bookId: string) {
  return invoke<PlanDraftScene[]>("plan_draft_outline", { bookId });
}

/** Drop the plan. Notes, Compendium fields, and scenes stay. */
export function planRemove(bookId: string) {
  return invoke<PlanStatus>("plan_remove", { bookId });
}

/** Set (a number) or clear (null) the writer's target overrides. */
export function planSetTargets(spec: PlanTargets) {
  return invoke<PlanStatus>("plan_set_targets", { spec });
}

/** Release transition on one episode. Records state; posts nothing. */
export function releaseSet(bookId: string, handle: string, change: ReleaseChange) {
  return invoke<WorkInfo>("release_set", { bookId, handle, change });
}

export function releaseReorder(bookId: string, order: string[]) {
  return invoke<WorkInfo>("release_reorder", { bookId, order });
}

export function publicationSet(bookId: string, publication: Publication | null) {
  return invoke<WorkInfo>("publication_set", { bookId, publication });
}

export function releaseRows(bookId: string) {
  return invoke<ReleaseRow[]>("release_rows", { bookId });
}

/** New recap document under an episode. Returns its `.nwd` path. */
export function recapCreate(bookId: string, episode: string) {
  return invoke<string>("recap_create", { bookId, episode });
}

export function storyPoints(bookId: string) {
  return invoke<StoryPoint[]>("story_points", { bookId });
}

export function readingOrder() {
  return invoke<ReadingOrderRow[]>("reading_order");
}

/** Contact details for standard manuscript format. App-data only. */
export function contactProfileGet() {
  return invoke<ContactProfile>("contact_profile_get");
}

export function contactProfileSet(profile: ContactProfile) {
  return invoke<void>("contact_profile_set", { profile });
}

/** What Export settings would put in the file now (#678). Never a key. */
export function settingsFileSummary() {
  return invoke<SettingsFileSummary>("settings_file_summary");
}

/** Write the settings file. Contact details go in only when `contact` is true. */
export function settingsFileExport(dest: string, contact: boolean) {
  return invoke<string>("settings_file_export", { dest, contact });
}

/** What a settings file would add or change here. Changes nothing. */
export function settingsFilePreview(src: string) {
  return invoke<SettingsFilePreview>("settings_file_preview", { src });
}

/** Import the ticked parts of the file that was previewed. */
export function settingsFileImport(src: string, hash: string, sections: SettingsSection[]) {
  return invoke<SettingsImportResult>("settings_file_import", { src, hash, sections });
}

export function installmentExport(spec: InstallmentSpec, dest: string) {
  return invoke<InstallmentWritten>("installment_export", { spec, dest });
}

export function installmentLast(bookId: string) {
  return invoke<number>("installment_last", { bookId });
}

export function manuscriptExport(spec: ManuscriptSpec, dest: string) {
  return invoke<string>("manuscript_export", { spec, dest });
}

export function workStatus(bookId: string) {
  return invoke<WorkStatus>("work_status", { bookId });
}

/** Writes `books/<slug>/work.json`. User IPC only. */
export function workSet(bookId: string, work: WorkMeta) {
  return invoke<WorkInfo>("work_set", { bookId, work });
}

export function bookBoard(bookId: string) {
  return invoke<BookBoard>("book_board", { bookId });
}

export function itemCreate(bookId: string, spec: ItemCreate) {
  return invoke<ItemDto>("item_create", { bookId, spec });
}

export function itemSplit(spec: ItemSplit) {
  return invoke<ItemSplitResult>("item_split", { spec });
}

export function itemMove(
  bookId: string,
  handle: string,
  newParent: string,
  newOrder: number,
) {
  return invoke<void>("item_move", { bookId, handle, newParent, newOrder });
}

export function itemRename(bookId: string, handle: string, name: string) {
  return invoke<void>("item_rename", { bookId, handle, name });
}

export function itemDelete(bookId: string, handle: string) {
  return invoke<void>("item_delete", { bookId, handle });
}

export function itemEmptyTrash(bookId: string) {
  return invoke<void>("item_empty_trash", { bookId });
}

export function holdingsTree() {
  return invoke<HoldingsTree>("holdings_tree");
}

export function holdingsCreateCollection(name: string) {
  return invoke<HoldingsItem>("holdings_create_collection", { name });
}

export function holdingsCreateSnippet(parent: string, name: string) {
  return invoke<HoldingsItem>("holdings_create_snippet", { parent, name });
}

export function holdingsDeparture(bookId: string, handle: string) {
  return invoke<FactRetarget[]>("holdings_departure", { bookId, handle });
}

export function holdingsSetAside(bookId: string, handle: string, collection: string) {
  return invoke<void>("holdings_set_aside", { bookId, handle, collection });
}

export function holdingsMoveToBook(
  sourceBookId: string,
  handle: string,
  destBookId: string,
  parent: string,
) {
  return invoke<void>("holdings_move_to_book", {
    sourceBookId,
    handle,
    destBookId,
    parent,
  });
}

export function holdingsDelete(handle: string) {
  return invoke<void>("holdings_delete", { handle });
}

export function holdingsEmptyTrash() {
  return invoke<void>("holdings_empty_trash");
}

export function holdingsBookFromCollection(
  collection: string,
  title: string,
  preset: WorkPreset = "novel",
) {
  return invoke<BookRef>("holdings_book_from_collection", { collection, title, preset });
}

export function bookListTags(bookId: string) {
  return invoke<string[]>("book_list_tags", { bookId });
}

export function bookGetIndex(bookId: string) {
  return invoke<BookIndex>("book_get_index", { bookId });
}

export type GrepHit = { path: string; line: number; snippet: string };

export function replicaGrep(pattern: string, path: string) {
  return invoke<GrepHit[]>("replica_grep", { pattern, path });
}

export function compendiumList() {
  return invoke<CompendiumMeta[]>("compendium_list");
}

export function compendiumRead(id: string) {
  return invoke<CompendiumRead>("compendium_read", { id });
}

export function compendiumSetImage(id: string, source: string, expectedEntryHash: string) {
  return invoke<CompendiumRead>("compendium_set_image", { id, source, expectedEntryHash });
}

export function compendiumImageAbs(id: string) {
  return invoke<string | null>("compendium_image_abs", { id });
}

export function compendiumCreate(type: string, name: string) {
  return invoke<CompendiumRead>("compendium_create", { type, name });
}

/** Save a sheet's fields. `expectedEntryHash` is the version they were loaded from. */
export function compendiumWrite(entry: CompendiumEntry, expectedEntryHash: string) {
  return invoke<WriteAck>("compendium_write", { entry, expectedEntryHash });
}

/** Save a sheet's page text. The fields stay as they are on disk. */
export function compendiumWriteText(id: string, nwd: string, expectedHash: string) {
  return invoke<WriteAck>("compendium_write_text", { id, nwd, expectedHash });
}

/** Recreate a page that was deleted while it was open. */
export function compendiumRestore(entry: CompendiumEntry, nwd: string) {
  return invoke<CompendiumRead>("compendium_restore", { entry, nwd });
}

export function compendiumDelete(id: string) {
  return invoke<void>("compendium_delete", { id });
}

export function compendiumResolve(id: string, bookId: string) {
  return invoke<CompendiumResolved>("compendium_resolve", { id, bookId });
}

/** `asOf: "published"` uses only facts readers have seen (release order picks the set). */
export function compendiumAsOf(
  bookId: string,
  sceneHandle: string,
  asOf: "published" | null = null,
  atRelease: string | null = null,
) {
  return invoke<StorySlice>("compendium_as_of", { bookId, sceneHandle, asOf, atRelease });
}

export function patchList() {
  return invoke<PatchRecord[]>("patch_list");
}

export function patchPreview(id: string) {
  return invoke<PatchPreview>("patch_preview", { id });
}

export function patchEnqueue(record: PatchRecord) {
  return invoke<PatchRecord>("patch_enqueue", { record });
}

export function patchApply(id: string, resolvedFiles?: ResolvedFile[] | null) {
  return invoke<WriteAck>("patch_apply", { id, resolvedFiles: resolvedFiles ?? null });
}

export function patchApplyRemaining(
  openId?: string | null,
  resolvedFiles?: ResolvedFile[] | null,
) {
  return invoke<ApplyRemainingReport>("patch_apply_remaining", {
    openId: openId ?? null,
    resolvedFiles: resolvedFiles ?? null,
  });
}

export function patchReject(id: string) {
  return invoke<void>("patch_reject", { id });
}

export function syncStatus() {
  return invoke<SyncStatus>("sync_status");
}

export function syncSetIdentity(name: string, email: string) {
  return invoke<void>("sync_set_identity", { name, email });
}

export function syncSetRemote(url: string) {
  return invoke<void>("sync_set_remote", { url });
}

export function syncRun(mode: SyncMode, steal = false, dirty: DirtyFile[] = []) {
  return invoke<SyncReport>("sync_run", { mode, steal, dirty });
}

export function syncConflictFiles() {
  return invoke<ConflictedPath[]>("sync_conflict_files");
}

export function syncResolveFile(path: string, text: string, side?: "ours" | "theirs") {
  return invoke<void>("sync_resolve_file", { path, text, side });
}

export function syncCommitMerge() {
  return invoke<SyncReport>("sync_commit_merge");
}

export function syncAbortMerge() {
  return invoke<void>("sync_abort_merge");
}

export type GithubStatus = {
  signedIn: boolean;
  login?: string | null;
  deviceFlowAvailable: boolean;
};

export type GithubDeviceStart = {
  userCode: string;
  verificationUri: string;
  verificationUriComplete?: string | null;
  interval: number;
  expiresIn: number;
};

export type GithubPoll = {
  status: "pending" | "slow_down" | "signed_in" | string;
  login?: string | null;
};

export type GithubRepo = {
  name: string;
  htmlUrl: string;
  cloneUrl: string;
  private: boolean;
};

export function githubStatus() {
  return invoke<GithubStatus>("github_status");
}

export function githubSignInPat(token: string) {
  return invoke<{ login: string }>("github_sign_in_pat", { token });
}

export function githubSignOut() {
  return invoke<void>("github_sign_out");
}

export type GitHttpsStatus = {
  hasCreds: boolean;
  username?: string | null;
};

export function gitHttpsStatus() {
  return invoke<GitHttpsStatus>("git_https_status");
}

export function gitHttpsSet(username: string, password: string) {
  return invoke<GitHttpsStatus>("git_https_set", { username, password });
}

export function gitHttpsClear() {
  return invoke<GitHttpsStatus>("git_https_clear");
}

export type GitSshTrustedHost = {
  host: string;
  keyType: string;
  fingerprint: string;
};

export type GitSshStatus = {
  hasKey: boolean;
  hasPassphrase: boolean;
  usesAgent: boolean;
  readsSystemKnownHosts: boolean;
  trustedHosts: GitSshTrustedHost[];
};

export type GitSshPendingHost = {
  host: string;
  keyType: string;
  fingerprint: string;
};

export function gitSshStatus() {
  return invoke<GitSshStatus>("git_ssh_status");
}

/** Import a key from a picked file (`source`) or pasted `text`. Empty passphrase clears it. */
export function gitSshSetKey(args: { source?: string; text?: string; passphrase?: string }) {
  return invoke<GitSshStatus>("git_ssh_set_key", {
    source: args.source ?? null,
    text: args.text ?? null,
    passphrase: args.passphrase ?? null,
  });
}

export function gitSshClear() {
  return invoke<GitSshStatus>("git_ssh_clear");
}

export function gitSshPendingHost() {
  return invoke<GitSshPendingHost | null>("git_ssh_pending_host");
}

export function gitSshTrustHost(fingerprint: string) {
  return invoke<GitSshStatus>("git_ssh_trust_host", { fingerprint });
}

export function gitSshForgetHost(host: string) {
  return invoke<GitSshStatus>("git_ssh_forget_host", { host });
}

export function githubDeviceStart() {
  return invoke<GithubDeviceStart>("github_device_start");
}

export function githubDevicePoll() {
  return invoke<GithubPoll>("github_device_poll");
}

export function githubCreatePrivateRepo(name?: string) {
  return invoke<GithubRepo>("github_create_private_repo", { name: name ?? null });
}

export function settingsProviderStatus() {
  return invoke<ProviderStatus>("settings_provider_status");
}

export function settingsProviderSet(config: ProviderConfig) {
  return invoke<ProviderStatus>("settings_provider_set", { config });
}

export function settingsProviderClearKey(provider: string | null = null) {
  return invoke<ProviderStatus>("settings_provider_clear_key", { provider });
}

/** Every saved provider, the default first (design § In-panel configuration). */
export function settingsProvidersList() {
  return invoke<ProviderStatus[]>("settings_providers_list");
}

/** Save a provider without changing the default. */
export function settingsProviderSave(config: ProviderConfig) {
  return invoke<ProviderStatus[]>("settings_provider_save", { config });
}

export function settingsProviderMakeDefault(provider: string) {
  return invoke<ProviderStatus[]>("settings_provider_make_default", { provider });
}

export function settingsProviderRemove(provider: string) {
  return invoke<ProviderStatus[]>("settings_provider_remove", { provider });
}

/** One short tool-calling request to the saved provider. No manuscript text. */
export function settingsProviderTest() {
  return invoke<ProviderStatus>("settings_provider_test");
}

export function settingsFlagsGet() {
  return invoke<FeatureFlags>("settings_flags_get");
}

export function settingsFlagsSet(flags: FeatureFlags) {
  return invoke<FeatureFlags>("settings_flags_set", { flags });
}

export type McpConnection = {
  id: string;
  label: string;
  universeId: string;
  tools: Record<string, string>;
  createdAt: string;
};

export type McpConnectionCreated = {
  connection: McpConnection;
  token: string;
  snippet: string;
  /** `authorassist-mcp`, or the absolute path when the bridge sits next to the app. */
  command: string;
};

export function mcpConnectionsList() {
  return invoke<McpConnection[]>("mcp_connections_list");
}

export function mcpConnectionCreate(
  label: string,
  universeId: string,
  tools: Record<string, string>,
) {
  return invoke<McpConnectionCreated>("mcp_connection_create", { label, universeId, tools });
}

export function mcpConnectionReveal(id: string) {
  return invoke<McpConnectionCreated>("mcp_connection_reveal", { id });
}

export function mcpConnectionUpdate(
  id: string,
  label: string | null,
  tools: Record<string, string> | null,
) {
  return invoke<McpConnection>("mcp_connection_update", { id, label, tools });
}

export function mcpConnectionRevoke(id: string) {
  return invoke<void>("mcp_connection_revoke", { id });
}

/** What agents may do on both surfaces, and the levels each area has. */
export function agentGrantsGet() {
  return invoke<AgentGrantsView>("agent_grants_get");
}

/** Replaces one surface's levels. The other surface is not touched. */
export function agentGrantsSet(surface: AgentSurface, store: GrantStore) {
  return invoke<AgentGrantsView>("agent_grants_set", { surface, store });
}

/** The Planning levels in force for one work in the open universe. */
export function agentLevels(bookId: string | null) {
  return invoke<AgentLevels>("agent_levels", { bookId });
}

/** Agent actions applied at Act in the open universe, newest first. */
export function agentActivityList() {
  return invoke<AgentActivity[]>("agent_activity_list");
}

/** Undo one applied agent action. Refuses when it was changed since. */
export function agentActivityUndo(id: string) {
  return invoke<AgentActivity>("agent_activity_undo", { id });
}

export function attributionPolicyGet() {
  return invoke<AttributionPolicy>("attribution_policy_get");
}

export function attributionPolicySet(disablePaste: boolean) {
  return invoke<AttributionPolicy>("attribution_policy_set", { disablePaste });
}

export function attributionApply(path: string, body: string, changes: AttributionChange[]) {
  return invoke<AttributionSpanMap>("attribution_apply", { path, body, changes });
}

export function attributionBlockedPaste(path: string, insertLen: number) {
  return invoke<void>("attribution_blocked_paste", { path, insertLen });
}

export function attributionInspect() {
  return invoke<AttributionInspect>("attribution_inspect");
}

export function attributionExport(dest: string) {
  return invoke<string>("attribution_export", { dest });
}

/** Words by source for every tracked scene of one book (Rust reads the bodies). */
export function attributionReport(bookId: string) {
  return invoke<AttributionReport>("attribution_report", { bookId });
}

/** `reset` covers `body` with one imported span even when the stored hash already matches. */
export function attributionObserve(path: string, body: string, reset = false) {
  return invoke<AttributionSpanMap>("attribution_observe", { path, body, reset });
}

export function universeSettingsGet() {
  return invoke<UniverseSettings>("universe_settings_get");
}

export function universeSettingsSet(settings: UniverseSettings) {
  return invoke<UniverseSettings>("universe_settings_set", { settings });
}

export function spellLint(text: string, extraWords: string[] = []) {
  return invoke<SpellHit[] | null>("spell_lint", { text, extraWords }).then((hits) =>
    Array.isArray(hits) ? hits : [],
  );
}

export function spellAddWord(word: string) {
  return invoke<UniverseSettings>("spell_add_word", { word });
}

export function spellRemoveWord(word: string) {
  return invoke<UniverseSettings>("spell_remove_word", { word });
}

export type JobEventFinding = {
  id?: string;
  severity?: string;
  message?: string;
  compendiumId?: string | null;
  span?: { line?: number | null } | null;
};

export type JobEvent = {
  type: string;
  jobId?: string;
  delta?: string;
  toolName?: string;
  toolCallId?: string;
  isError?: boolean;
  patchId?: string;
  summary?: string;
  paths?: string[];
  findings?: JobEventFinding[];
  code?: string;
  message?: string;
  messageCount?: number;
  sessionFile?: string | null;
  reason?: string;
  callId?: string;
  server?: string;
  tool?: string;
  argsPreview?: string;
};

export type OutsideApproval = "per-job" | "each-call";

export function chatsListImported() {
  return invoke<ImportedChat[]>("chats_list_imported");
}

export type OutsideServer = {
  id: string;
  label: string;
  command: string;
  args: string[];
  envNames: string[];
  enabled: boolean;
  jobs: string[];
  timeoutSecs: number;
  approval: OutsideApproval;
  tools: { name: string; sha256: string }[];
};

export type OutsideConsent = {
  command: string;
  args: string[];
  envNames: string[];
  confirmed: boolean;
};

export type OutsideProbeTool = {
  name: string;
  description: string;
  inputSchema: unknown;
  sha256: string;
};

export type OutsideDraft = {
  label: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  enabled: boolean;
  jobs: string[];
  timeoutSecs: number;
  approval: OutsideApproval;
};

export function outsideServersList() {
  return invoke<OutsideServer[]>("outside_servers_list");
}

export function outsideServerPreview(draft: OutsideDraft) {
  return invoke<OutsideConsent>("outside_server_preview", { draft });
}

export function outsideServerSave(draft: OutsideDraft, consent: OutsideConsent) {
  return invoke<OutsideServer>("outside_server_save", { draft, consent });
}

export function outsideServerReplace(id: string, draft: OutsideDraft, consent: OutsideConsent) {
  return invoke<OutsideServer>("outside_server_replace", { id, draft, consent });
}

export function outsideServerProbe(id: string) {
  return invoke<OutsideProbeTool[]>("outside_server_probe", { id });
}

export function outsideServerApprove(id: string, tools: { name: string; sha256: string }[]) {
  return invoke<OutsideServer>("outside_server_approve", { id, tools });
}

export function outsideServerRemove(id: string) {
  return invoke<void>("outside_server_remove", { id });
}

export function outsideToolsList() {
  return invoke<OutsideToolChoice[]>("outside_tools_list");
}

export function jobStart(spec: JobSpec, dirty: DirtyFile[] = []) {
  return invoke<JobStartResult>("job_start", { spec, dirty });
}

export function jobAbort() {
  return invoke<void>("job_abort");
}

export function jobToolApprove(callId: string, allow: boolean) {
  return invoke<void>("job_tool_approve", { callId, allow });
}

export function jobStatus() {
  return invoke<JobStatus>("job_status");
}

export function orphansList() {
  return invoke<OrphanNwd[]>("orphans_list");
}

export function orphanDelete(rel: string) {
  return invoke<void>("orphan_delete", { rel });
}

export function orphanRestore(bookId: string, handle: string) {
  return invoke<ItemDto>("orphan_restore", { bookId, handle });
}

export function diagSnapshot() {
  return invoke<DiagSnapshot>("diag_snapshot");
}

export function s3Status() {
  return invoke<S3BackupStatus>("s3_status");
}

export function s3Set(prefs: S3BackupPrefs, accessKey?: string, secretKey?: string) {
  return invoke<S3BackupStatus>("s3_set", {
    prefs,
    accessKey: accessKey || null,
    secretKey: secretKey || null,
  });
}

export function s3ClearKeys() {
  return invoke<S3BackupStatus>("s3_clear_keys");
}

export function s3Backup(steal: boolean, dirty: DirtyFile[]) {
  return invoke<S3SnapshotInfo>("s3_backup", { steal, dirty });
}

export function s3List() {
  return invoke<string[]>("s3_list");
}

export function driveStatus() {
  return invoke<DriveStatus>("drive_status");
}

export function driveConnect() {
  return invoke<DriveStatus>("drive_connect");
}

export function driveSignOut() {
  return invoke<DriveStatus>("drive_sign_out");
}

export function driveBackup(dirty: DirtyFile[]) {
  return invoke<S3SnapshotInfo>("drive_backup", { dirty });
}

export function driveList() {
  return invoke<string[]>("drive_list");
}

export function driveRestore(opts: {
  confirm: boolean;
  force?: boolean;
  snapshotId?: string | null;
  dirty: DirtyFile[];
}) {
  return invoke<S3SnapshotInfo>("drive_restore", {
    confirm: opts.confirm,
    force: opts.force ?? false,
    snapshotId: opts.snapshotId ?? null,
    dirty: opts.dirty,
  });
}

export function s3Restore(opts: {
  confirm: boolean;
  steal?: boolean;
  force?: boolean;
  snapshotId?: string | null;
  dirty: DirtyFile[];
}) {
  return invoke<S3SnapshotInfo>("s3_restore", {
    confirm: opts.confirm,
    steal: opts.steal ?? false,
    force: opts.force ?? false,
    snapshotId: opts.snapshotId ?? null,
    dirty: opts.dirty,
  });
}

export function formatInvokeError(err: unknown): InvokeError {
  if (typeof err === "string") {
    return { code: "error", message: err };
  }
  if (err && typeof err === "object") {
    const rec = err as { code?: unknown; message?: unknown };
    const message =
      typeof rec.message === "string" ? rec.message : JSON.stringify(err);
    const code = typeof rec.code === "string" ? rec.code : "error";
    return { code, message };
  }
  return { code: "error", message: String(err) };
}
