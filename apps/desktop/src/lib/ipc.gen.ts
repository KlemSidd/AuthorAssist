// Generated from crates/aa-ipc by `cargo test -p aa-ipc ipc_typescript_is_fresh`.
// Do not edit by hand.

export type JsonValue = number | string | boolean | Array<JsonValue> | { [key in string]: JsonValue } | null;

export type ModelRef = { provider: string, id: string, };

export type Lease = { schemaVersion: number, deviceId: string, name: string, 
/**
 * RFC 3339 UTC. Empty or expired means no holder.
 */
until: string, };

export type LeaseStatus = { ours: boolean, name: string, until: string, };

export type UniverseDto = { path: string, universe: Universe, };

export type RecentDto = { path: string, name: string, id: string, openedAt: string, };

export type LibraryBookDto = { id: string, title: string, };

export type LibraryShelfDto = { id: string, name: string, books: Array<LibraryBookDto>, };

export type LibraryCaseDto = { name: string, id: string, openedAt: string, shelves: Array<LibraryShelfDto>, };

export type SeriesRef = { id: string, name: string, bookIds: Array<string>, };

export type Universe = { schemaVersion: number, id: string, name: string, createdAt?: string | null, updatedAt?: string | null, books: Array<BookRef>, 
/**
 * Shelves of existing books. Absent or empty means one shelf in `books[]` order.
 * A book id belongs to the first shelf that lists it.
 */
series?: Array<SeriesRef> | null, compendiumTypes?: Array<string> | null, compendiumFolders?: { [key in string]: JsonValue } | null, settings?: UniverseSettings | null, };

export type BookRef = { id: string, slug: string, title: string, order: number, path: string, };

export type EpubExport = { epub: string, warnings: Array<string>, };

export type ItemCreate = { parent?: string | null, itemType: string, class: string, layout?: string | null, name: string, 
/**
 * `H1` title page, `H2` chapter, `H3` scene. Omitted FILE seeds as `H3`.
 */
heading?: string | null, };

export type ItemSplit = { bookId: string, handle: string, expectedHash: string, above: string, below: string, kind: string, name: string, };

export type ItemSplitResult = { item: ItemDto, hash: string, };

export type ItemDto = { handle: string, parent?: string | null, order: number, itemType: string, class: string, layout?: string | null, name: string, rel?: string | null, wordCount?: number | null, 
/**
 * First heading in the `.nwd` (`H1`–`H4`, or `H0` if none).
 */
heading?: string | null, };

export type BoardCard = { handle: string, 
/**
 * `title`, `act`, `chapter`, or `scene`.
 */
role: string, name: string, 
/**
 * First synopsis line, otherwise the first short line. Blank for folders.
 */
description: string, rel?: string | null, 
/**
 * The work's word for this card's level ("Chapter", "Episode", ...).
 */
label?: string | null, 
/**
 * Role from `work.json` (recap, author note, story, front or back matter).
 */
workRole?: NodeRole | null, 
/**
 * `%Story.hook:` note. Shown on the card, never exported.
 */
hook?: string | null, 
/**
 * Words in this document (nwx meta), or the sum for a folder.
 */
words?: number | null, targetWords?: number | null, 
/**
 * Number readers see, by release order, when the unit level is numbered.
 */
releaseNumber?: number | null, releaseState?: ReleaseState | null, 
/**
 * A published episode whose body changed since Mark published.
 */
publishedEdit?: boolean | null, };

export type BoardChapter = { card: BoardCard, scenes: Array<BoardCard>, };

export type BoardBand = { act?: BoardCard | null, chapters: Array<BoardChapter>, };

export type BookBoard = { novelRoot: string, novelName: string, title?: BoardCard | null, bands: Array<BoardBand>, 
/**
 * The work's form. `novel` when there is no `work.json`.
 */
form: WorkForm, 
/**
 * A `work.json` backs this board. Without one the board shows exactly
 * today's strings: no word badges, targets, or release chips.
 */
stored: boolean, 
/**
 * Level labels and use flags. Today's novel labels when there is no `work.json`.
 */
levelLabels?: WorkLevels | null, 
/**
 * Levels the outline uses or the work turns on, in slot order.
 */
levelsInUse: Array<WorkLevelKind>, 
/**
 * The unit level is unused: scene cards render as one flat strip.
 */
flat: boolean, };

export type WorkForm = "novel" | "novella" | "novelette" | "short-story" | "flash" | "serial" | "collection" | "custom";

export type CollectionKind = "written-as-one" | "compiled";

export type WorkLevelKind = "group" | "title" | "unit" | "scene" | "section";

export type WorkLevel = { label: string, use: boolean, numbered?: boolean | null, };

export type WorkLevels = { group: WorkLevel, title: WorkLevel, unit: WorkLevel, scene: WorkLevel, section: WorkLevel, };

export type OmnibusOrder = "release" | "story";

export type LengthScheme = "sfwa" | "flash-1000" | "flash-1500" | "none";

export type LengthCategory = "flash" | "short-story" | "novelette" | "novella" | "novel";

export type NodeRole = "front-matter" | "back-matter" | "recap" | "author-note" | "story" | "plan";

export type ReleaseState = "draft" | "scheduled" | "published";

export type ReleaseLink = { label: string, url: string, };

export type Release = { index?: number | null, state: ReleaseState, scheduledAt?: string | null, publishedAt?: string | null, 
/**
 * `sha256:<hex>` of the body when marked published.
 */
publishedHash?: string | null, links?: Array<ReleaseLink> | null, };

export type Publication = { releaseIndex?: number | null, publishedAt?: string | null, };

export type NodeMeta = { role?: NodeRole | null, targetWords?: number | null, release?: Release | null, 
/**
 * Episode handles a `recap` document summarizes.
 */
recapOf?: Array<string> | null, 
/**
 * Plan step id a `plan` note belongs to.
 */
planStep?: string | null, 
/**
 * Scene-list row id this item was built from or linked to.
 */
planRow?: string | null, };

export type WorkMember = { bookId: string, titleOverride?: string | null, };

export type WorkMeta = { schemaVersion: number, form: WorkForm, levels: WorkLevels, lengthScheme: LengthScheme, targetWords?: number | null, publication?: Publication | null, collectionKind?: CollectionKind | null, 
/**
 * Serial omnibus order in the finished book. Absent means release order.
 */
omnibusOrder?: OmnibusOrder | null, nodes: { [key in string]: NodeMeta }, members: Array<WorkMember>, 
/**
 * The Snowflake plan (`docs/snowflake-design.md`). Absent means none.
 */
plan?: PlanMeta | null, };

export type PlanStepState = "todo" | "active" | "done" | "skipped" | "off";

export type PlanSizing = { form: WorkForm, basisWords: number, };

export type PlanStep = { state: PlanStepState, 
/**
 * Writer's name for the step. Absent means the built-in name.
 */
label?: string | null, 
/**
 * A step the writer added (ids start with `x-`).
 */
custom: boolean, 
/**
 * Hash of this step's content when it was last marked done.
 */
hash?: string | null, 
/**
 * Upstream step id → that step's hash when this one was marked done
 * (or confirmed Still fine).
 */
basedOn: { [key in string]: string }, doneAt?: string | null, 
/**
 * Compendium entries in a character step's cast.
 */
compendiumIds: Array<string>, 
/**
 * The writer's aim for this step, in their words
 * (docs/writing-methods.md WM10). Quoted to the coach as content.
 */
aim?: string | null, 
/**
 * Checks the writer picked from the closed list (WM7). Warnings only.
 */
tests: Array<PlanTest>, };

export type PlanMeta = { method: string, sizing?: PlanSizing | null, 
/**
 * Writer overrides of sizing targets, by target id.
 */
targets: { [key in string]: number }, 
/**
 * Check ids the writer chose to ignore for this work.
 */
ignoredChecks: Array<string>, 
/**
 * Step ids in the writer's order. Steps missing here follow in the
 * built-in order.
 */
order: Array<string>, steps: { [key in string]: PlanStep }, startedAt?: string | null, 
/**
 * The method pack's version this plan started from
 * (docs/writing-methods.md WM11). `None` reads as version 1.
 */
packVersion?: number | null, 
/**
 * When the writer's saved version this plan started from was saved.
 */
userVersion?: string | null, 
/**
 * A shape preset marked on the scene list (docs/writing-methods.md
 * SH1): `three-act`, `commercial-turns`, `seven-point`,
 * `transformation`, `five-parts`, or `four-part`. Any method may carry one.
 */
shape?: string | null, };

export type PlanStart = { bookId: string, 
/**
 * The method pack (docs/writing-methods.md). Absent means Snowflake.
 */
method?: string | null, 
/**
 * Step ids to turn on. Absent means the sizing defaults.
 */
steps?: Array<string> | null, 
/**
 * The step 3 cast.
 */
compendiumIds: Array<string>, 
/**
 * Start from the outline: fill the scene list from the work's scenes,
 * each row linked to its scene (scenario D).
 */
fromOutline: boolean, 
/**
 * Start from the pack as shipped, not the writer's saved version.
 */
shipped: boolean, 
/**
 * The writer's saved version, filled in by Rust from app-data. Never
 * taken from an agent or from the universe.
 */
overlay?: PackOverlay | null, 
/**
 * When the overlay was saved (recorded on the plan, WM11).
 */
userVersion?: string | null, 
/**
 * A shape preset to mark on the scene list (SH1).
 */
shape?: string | null, };

export type PlanStepStatus = { id: string, 
/**
 * Built-in number (1–10), absent for a custom step.
 */
number?: number | null, label: string, state: PlanStepState, custom: boolean, 
/**
 * An upstream step changed since this one was marked done.
 */
review: boolean, 
/**
 * Upstream steps whose content changed.
 */
reviewOf: Array<string>, 
/**
 * The step's plan note, when it has one.
 */
noteRel?: string | null, noteHandle?: string | null, 
/**
 * Hours the method suggests (a gentle guide, hideable).
 */
hours?: number | null, optional: boolean, 
/**
 * The writer's aim for this step (WM10).
 */
aim?: string | null, 
/**
 * Checks the writer picked for this step (WM7).
 */
tests: Array<PlanTest>, 
/**
 * What the method's step is for, in one line (the pack's reference).
 */
goal?: string | null, };

export type PlanCastFill = "empty" | "partial" | "complete";

export type PlanCastMember = { id: string, name: string, 
/**
 * The entry no longer exists.
 */
missing: boolean, fill: PlanCastFill, 
/**
 * Step 3 fields that have a value, of [`PLAN_CAST_FIELDS`].
 */
filled: number, };

export type PlanStatus = { bookId: string, 
/**
 * `None` when the work has no plan.
 */
plan?: PlanMeta | null, 
/**
 * Steps in display order, `off` steps included.
 */
steps: Array<PlanStepStatus>, done: number, 
/**
 * Steps that are not `off`.
 */
total: number, 
/**
 * Sizing in effect: the work's form and target length now.
 */
sizing?: PlanSizing | null, 
/**
 * Effective targets: the writer's overrides, then the sizing. Every
 * target is a warning, never a limit.
 */
targets: { [key in string]: number }, 
/**
 * The step 3 cast, with how far each sheet is filled in.
 */
cast: Array<PlanCastMember>, 
/**
 * The work this one is a new version of (scenario C).
 */
versionOf?: PlanWorkRef | null, editable: boolean, 
/**
 * The plan's method pack (Snowflake when the work has no plan yet).
 */
pack: PlanPackInfo, 
/**
 * The shape presets a plan can mark (SH1).
 */
shapes: Array<PlanShapeInfo>, 
/**
 * Scenes Undo build left in place because they hold prose.
 */
kept: Array<string>, };

export type PlanTargets = { bookId: string, targets: { [key in string]: number | null }, };

export type PlanStepPreview = { id: string, number: number, label: string, 
/**
 * On by default for this work's sizing.
 */
on: boolean, optional: boolean, hours?: number | null, };

export type PlanPreview = { bookId: string, sizing: PlanSizing, steps: Array<PlanStepPreview>, targets: { [key in string]: number }, 
/**
 * A compiled collection has no plan of its own.
 */
compiled: boolean, 
/**
 * The work already has a plan.
 */
started: boolean, 
/**
 * What the work's draft already has, when it has scenes.
 */
draft?: PlanDraftSummary | null, 
/**
 * The method this preview is for.
 */
method: string, 
/**
 * Every method this build offers, in the Start dialog's order.
 */
packs: Array<PlanPackInfo>, 
/**
 * Notes already in this plan's folder that starting would pick back
 * up (same step names), and the others, which stay ordinary plan notes
 * (docs/writing-methods.md WM21).
 */
pickup: Array<string>, leftAsNotes: Array<string>, 
/**
 * When the writer's saved version of this method was saved, if any.
 */
userVersion?: string | null, 
/**
 * The shape presets a plan can mark (SH1).
 */
shapes: Array<PlanShapeInfo>, };

export type PlanDraftSummary = { scenes: number, chapters: number, words: number, withSynopsis: number, withPov: number, };

export type PlanCheckLevel = "ok" | "warn" | "info";

export type PlanCheck = { 
/**
 * Stable id, for "Ignore for this work".
 */
id: string, level: PlanCheckLevel, text: string, 
/**
 * The writer chose to ignore this check for this work.
 */
ignored: boolean, };

export type PlanSceneRow = { 
/**
 * `%Plan.row:` id, when the row has one.
 */
rowId?: string | null, 
/**
 * The `##` group the row sits in.
 */
chapter?: string | null, title: string, pov?: string | null, 
/**
 * What happens (`%Synopsis:`).
 */
synopsis?: string | null, 
/**
 * `%Plan.<name>:` values by lowercase name, `row` excluded.
 */
plan: { [key in string]: string }, 
/**
 * Lines the row keeps that no column reads.
 */
notes: Array<string>, };

export type PlanMethodRef = { step: string, label: string, goal: string, 
/**
 * What the method suggests, as plain sentences.
 */
suggests: Array<string>, 
/**
 * Questions writers often find useful at this step.
 */
questions: Array<string>, 
/**
 * Targets for this step in effect for the work (overrides, then sizing).
 */
targets: { [key in string]: number }, 
/**
 * The writer's choices: checks ignored for this work.
 */
ignoredChecks: Array<string>, 
/**
 * Sizing is an AuthorAssist adaptation; the method was written for novels.
 */
sizingNote: string, 
/**
 * The writer's aim for this step, in their words (WM10).
 */
aim?: string | null, 
/**
 * The method's name (`plan.method` resolved to its pack).
 */
method: string, };

export type PlanBuildItem = { 
/**
 * `chapter` (an H2 unit) or `scene` (an H3).
 */
kind: string, title: string, 
/**
 * The scene's chapter, or the chapter itself.
 */
chapter?: string | null, rowId?: string | null, 
/**
 * Reuses an existing chapter (the untouched seed chapter, or one of
 * the same name) instead of creating one.
 */
reuse: boolean, 
/**
 * The new scene's text: heading, `@pov:`, `%Synopsis:`.
 */
body?: string | null, };

export type PlanBuildSkip = { rowId?: string | null, title: string, reason: string, };

export type PlanBuildPreview = { bookId: string, items: Array<PlanBuildItem>, skipped: Array<PlanBuildSkip>, 
/**
 * Suggestions, never blockers.
 */
warnings: Array<string>, chapters: number, scenes: number, };

export type PlanBuiltScene = { rel: string, handle: string, rowId: string, 
/**
 * The heading part of the body (attributed `boilerplate`).
 */
head: string, 
/**
 * The lines copied from the scene-list row, after the heading.
 */
copied: string, 
/**
 * Scene text reused from the first draft (scenario C, carry text):
 * the source scene and the text copied after the row's lines.
 */
carriedFrom?: string | null, carried: string, };

export type PlanBuildResult = { status: PlanStatus, 
/**
 * Every item created (chapters and scenes), for Undo build.
 */
created: Array<string>, scenes: Array<PlanBuiltScene>, 
/**
 * The scene-list note, when row ids were added to it.
 */
sceneListRel?: string | null, };

export type PlanUpstreamChange = { step: string, label: string, 
/**
 * The text when the later step was marked done, from git history.
 * `None` when history does not have it.
 */
before?: string | null, now: string, };

export type PlanWhatChanged = { step: string, label: string, upstream: Array<PlanUpstreamChange>, 
/**
 * The step's own note now.
 */
downstream: string, };

export type PlanRowState = "linked" | "new" | "order-differs" | "in-trash";

export type PlanRowLink = { rowId: string, state: PlanRowState, handle?: string | null, name?: string | null, words?: number | null, };

export type PlanDraftScene = { chapter?: string | null, title: string, rel: string, words: number, pov?: string | null, synopsis?: string | null, 
/**
 * The scene-list row linked to this scene, if any.
 */
rowId?: string | null, };

export type PlanWorkRef = { bookId: string, title: string, };

export type PlanNewVersion = { sourceBookId: string, title: string, 
/**
 * Copy the step 3 cast and its fields for the source work.
 */
cast: boolean, 
/**
 * Copy the source's plan notes (only when it has a plan).
 */
plan: boolean, 
/**
 * Start the scene list from the source outline (rows reference scenes).
 */
sceneList: boolean, };

export type PlanNewVersionResult = { book: BookRef, status: PlanStatus, 
/**
 * New plan notes, for boilerplate attribution.
 */
created: Array<string>, 
/**
 * Plan notes copied from the source, `[source rel, new rel]`.
 */
copiedNotes: Array<[string, string]>, 
/**
 * The source's manuscript documents copied into the new version.
 */
copiedDocs: Array<PlanCopiedDoc>, };

export type PlanCopiedDoc = { sourceRel: string, rel: string, copied: string, text: string, };

export type WorkPlace = { seriesId?: string | null, after?: string | null, before?: string | null, };

export type PlanStateChange = { "change": "setStep", step: string, state: PlanStepState, } | { "change": "stillFine", step: string, } | { "change": "ignoreCheck", check: string, ignore: boolean, } | { "change": "renameStep", step: string, label?: string, } | { "change": "reorderSteps", order: Array<string>, } | { "change": "setTargets", targets: { [key in string]: number | null }, } | { "change": "linkRow", rowId: string, handle?: string, } | { "change": "setCast", ids: Array<string>, } | { "change": "setShape", preset?: string, } | { "change": "editStep", step: string, aim?: string, tests?: Array<PlanTest>, };

export type PlanScope = { 
/**
 * Pass as `bookId` to every plan command.
 */
scope: string, label: string, 
/**
 * Whether this scope already has a plan.
 */
planned: boolean, };

export type PlanShapeInfo = { id: string, label: string, 
/**
 * One line we wrote, never a book's text.
 */
help: string, turns: Array<string>, };

export type PackOverlay = { 
/**
 * The writer's names for shipped steps.
 */
labels: { [key in string]: string }, 
/**
 * Shipped steps that start on. Absent from both lists: the shipped default.
 */
on: Array<string>, 
/**
 * Shipped steps that start off.
 */
off: Array<string>, 
/**
 * The writer's step order (shipped ids and added step labels as `+<label>`).
 */
order: Array<string>, 
/**
 * Steps the writer added.
 */
added: Array<PackAddedStep>, targets: { [key in string]: number }, ignoredChecks: Array<string>, aims: { [key in string]: string }, tests: { [key in string]: Array<PlanTest> }, };

export type PackAddedStep = { label: string, aim?: string | null, tests: Array<PlanTest>, };

export type PackUserVersion = { basedOn: string, 
/**
 * The shipped version the overlay was last migrated to.
 */
basedOnVersion: number, savedAt: string, overlay: PackOverlay, 
/**
 * What the last migration could not carry over, for Settings.
 */
notices: Array<string>, };

export type PackVersionInfo = { pack: PlanPackInfo, user?: PackUserVersion | null, };

export type SettingsSection = "methods" | "models" | "backup" | "contact";

export type SettingsEffect = "add" | "change" | "same" | "skip";

export type SettingsFileSummary = { 
/**
 * Planning methods with a saved version, by name.
 */
methods: Array<string>, 
/**
 * Saved providers with their model, the default first.
 */
models: Array<string>, 
/**
 * The S3 bucket, empty when none is set.
 */
backup: string, 
/**
 * Contact details are filled in. They go in only when ticked.
 */
hasContact: boolean, 
/**
 * What is left out of an item, such as a sign-in inside an address.
 */
notes: Array<string>, };

export type SettingsChange = { section: SettingsSection, label: string, effect: SettingsEffect, detail: string, };

export type SettingsFilePreview = { 
/**
 * Import refuses a file that no longer matches this.
 */
hash: string, exportedAt: string, changes: Array<SettingsChange>, };

export type SettingsImportResult = { 
/**
 * What was added or changed.
 */
applied: Array<SettingsChange>, 
/**
 * Providers, and S3, that still need a key on this device.
 */
needKeys: Array<string>, };

export type PlanTest = { kind: string, min?: number, max?: number, key?: string, };

export type PlanStepEdit = { bookId: string, step: string, aim?: string | null, tests?: Array<PlanTest> | null, };

export type PlanPackInfo = { 
/**
 * The `plan.method` id.
 */
id: string, version: number, label: string, 
/**
 * Scene-list columns this pack defines.
 */
columns: Array<PlanColumnInfo>, 
/**
 * Compendium `fields` key for this pack's character fields.
 */
fieldKey: string, fields: Array<PlanFieldInfo>, };

export type PlanColumnInfo = { key: string, label: string, choices: Array<string>, };

export type PlanFieldInfo = { key: string, label: string, long: boolean, hint: string, 
/**
 * Counts toward a complete sheet.
 */
counts: boolean, 
/**
 * A choice list; empty is free text.
 */
choices: Array<string>, };

export type AgentLevel = "off" | "read" | "propose" | "act";

export type GrantStore = { application: { [key in string]: AgentLevel }, universes: { [key in string]: { [key in string]: AgentLevel } }, 
/**
 * Keyed `<universeId>/<bookId>`.
 */
books: { [key in string]: { [key in string]: AgentLevel } }, };

export type AgentSurface = "panel" | "mcp";

export type SurfaceGrants = { 
/**
 * The saved levels, as they apply.
 */
grants: GrantStore, 
/**
 * The levels each area has, lowest first. An area the surface has no
 * tools for is missing.
 */
offered: { [key in string]: Array<AgentLevel> }, 
/**
 * Areas a level for one work would not change ([`set_per_work`]).
 */
universeOnly: Array<string>, 
/**
 * The level of an area with nothing saved.
 */
defaults: { [key in string]: AgentLevel }, 
/**
 * Why every area is off, when the settings file could not be read.
 */
problem: string | null, };

export type AgentGrantsView = { 
/**
 * Every area, in page order.
 */
areas: Array<string>, panel: SurfaceGrants, mcp: SurfaceGrants, };

export type AgentLevels = { 
/**
 * The panel's Planning level.
 */
panel: AgentLevel, 
/**
 * The Planning level for MCP connections.
 */
mcp: AgentLevel, 
/**
 * The panel's level for every area it has.
 */
areas: { [key in string]: AgentLevel }, };

export type ActivityPage = { id: string, name: string, 
/**
 * The change made the page.
 */
created: boolean, };

export type AgentActivity = { id: string, at: string, universeId: string, 
/**
 * `Planning` or `Compendium`. Rows from before #414 are all Planning.
 */
area: string, 
/**
 * The work it changed. None for a Compendium change.
 */
bookId?: string | null, 
/**
 * The Compendium pages it changed.
 */
pages: Array<ActivityPage>, 
/**
 * `panel` or `mcp`.
 */
surface: string, 
/**
 * The session or connection that asked.
 */
who: string, summary: string, 
/**
 * The patch record it applied, when there was one.
 */
patchId?: string | null, undone: boolean, 
/**
 * Works where Undo left a note the change had created, because the writer
 * edited it.
 */
keptNotes: Array<KeptNote>, };

export type KeptNote = { bookId: string, name: string, };

export type WorkInfo = { bookId: string, 
/**
 * `false` means no `work.json`: a novel with today's labels.
 */
stored: boolean, work: WorkMeta, 
/**
 * `false` on Android, which shows labels read-only.
 */
editable: boolean, };

export type WorkPreset = "novel" | "novella" | "novelette" | "short-story" | "flash" | "serial" | "collection" | "compiled-collection" | "custom";

export type PublishedThrough = { handle: string, name: string, 
/**
 * 1-based release number.
 */
number: number, };

export type WorkStatus = { bookId: string, 
/**
 * `false` when there is no `work.json`. The status bar then shows
 * nothing new.
 */
stored: boolean, form: WorkForm, 
/**
 * Active documents under the Novel root, minus the title page and the
 * front matter, back matter, recap, and author-note roles.
 */
countedWords: number, lengthCategory?: LengthCategory | null, targetWords?: number | null, publishedThrough?: PublishedThrough | null, levels: WorkLevels, 
/**
 * Published episodes edited since Mark published (non-blocking warning).
 */
publishedEdits: Array<PublishedEdit>, };

export type ContactProfile = { legalName: string, 
/**
 * One line per address line.
 */
address: string, phone: string, email: string, 
/**
 * The name on the title page. Empty means the legal name.
 */
byline: string, 
/**
 * For the running header. Empty means the last word of the byline.
 */
surname: string, 
/**
 * One word of the title for the running header.
 */
keyword: string, };

export type ManuscriptFormat = "docx" | "odt";

export type ManuscriptVariant = "modern" | "classic";

export type ManuscriptSpec = { bookId: string, format: ManuscriptFormat, variant: ManuscriptVariant, 
/**
 * A centered END after the last line.
 */
endMark: boolean, };

export type ReleaseChange = { "action": "draft" } | { "action": "schedule", at: string, } | { "action": "publish", at: string, links: Array<ReleaseLink>, } | { "action": "unpublish" } | { "action": "links", links: Array<ReleaseLink>, };

export type PublishedEdit = { unit: string, name: string, 
/**
 * The episode and every document under it.
 */
handles: Array<string>, };

export type ReleaseRow = { handle: string, name: string, 
/**
 * 1-based release number.
 */
number: number, 
/**
 * 0-based position in the outline among units (story order).
 */
storyPosition: number, release: Release, editedSincePublish: boolean, };

export type ReadingOrderRow = { bookId: string, title: string, form: WorkForm, 
/**
 * `books[].order`.
 */
storyOrder: number, 
/**
 * 1-based position by release order across works.
 */
releasePosition: number, publication?: Publication | null, publishedThrough?: PublishedThrough | null, };

export type StoryPoint = { 
/**
 * The outline item (group, unit, or scene document).
 */
node: string, 
/**
 * Handle of the item's first story-time slot.
 */
sceneHandle: string, level: WorkLevelKind, 
/**
 * "Season One › Episode 3", using the work's labels.
 */
label: string, depth: number, };

export type InstallmentFormat = "md" | "html" | "txt" | "docx";

export type InstallmentSelect = { "kind": "range", from: number, to: number, } | { "kind": "scheduled" } | { "kind": "since", after: number, };

export type InstallmentSpec = { bookId: string, format: InstallmentFormat, select: InstallmentSelect, 
/**
 * "Episode 7: Title" by release number.
 */
numberedTitles: boolean, 
/**
 * The episode's recap document first.
 */
recapFirst: boolean, 
/**
 * Author-note documents at the end.
 */
authorNotes: boolean, };

export type InstallmentWritten = { files: Array<string>, 
/**
 * Highest release number written, for "since the last export".
 */
lastNumber?: number | null, };

export type HoldingsItem = { handle: string, parent?: string | null, order: number, itemType: string, class: string, layout?: string | null, name: string, rel?: string | null, wordCount?: number | null, heading?: string | null, 
/**
 * First synopsis line, otherwise the first short line. Blank for folders.
 */
description: string, };

export type HoldingsTree = { present: boolean, items: Array<HoldingsItem>, };

export type FactRetarget = { entryName: string, fact: string, 
/**
 * Scene the fact will attach to. Empty when the book has no scene left.
 */
sceneName?: string | null, };

export type DocStub = { bookId: string, handle: string, name: string, rel: string, };

export type NwdRead = { rel: string, text: string, hash: string, };

export type WriteAck = { hash: string, };

export type InterchangePreview = { title?: string | null, chapters: Array<InterchangeChapterPreview>, hasScenes: boolean, 
/**
 * What an import would not copy. `None` when it copies everything.
 */
leftOut?: InterchangeLeftOut | null, };

export type InterchangeLeftOut = { comments: number, deletions: number, pictures: number, };

export type InterchangeChapterPreview = { name: string, words: number, scenes: Array<InterchangeScenePreview>, act?: string | null, };

export type InterchangeScenePreview = { name: string, words: number, };

export type InterchangeImportSpec = { place: string, bookId?: string | null, parent?: string | null, title?: string | null, splitScenes: boolean, compType?: string | null, };

export type InterchangeImportResult = { bookId?: string | null, created: number, rels: Array<string>, };

export type OrphanNwd = { bookId: string, handle: string, rel: string, name?: string | null, };

export type FsChanged = { paths: Array<string>, };

export type DiagMetrics = { jobs: number, jobMs: number, applyOk: number, applyFail: number, syncConflicts: number, nwxErrors: number, sidecarRestarts: number, 
/**
 * MCP server tool calls since process start. Missing in older snapshots is zero.
 */
mcpCalls: number, 
/**
 * MCP server tool calls that failed. Missing in older snapshots is zero.
 */
mcpErrors: number, };

export type DiagSnapshot = { lines: Array<string>, metrics: DiagMetrics, };

export type UniverseSettings = { generateStubNotes?: boolean | null, commitChats?: CommitChats | null, defaultModel?: ModelRef | null, 
/**
 * Missing means on. The writer can turn underlines off without deleting their word list.
 */
spellEnabled?: boolean | null, spellDialect?: SpellDialect | null, 
/**
 * Words this universe accepts on top of English and the Compendium.
 */
spellWords?: Array<string> | null, };

export type SpellDialect = "american" | "british" | "canadian" | "australian" | "indian";

export type SpellHit = { from: number, to: number, word: string, suggestions: Array<string>, };

export type CommitChats = "none" | "research" | "all";

export type FeatureFlags = { jobsEnabled: boolean, workshopEnabled: boolean, githubEasyButton: boolean, 
/**
 * Desktop MCP server. Missing or `{}` stays off so existing installs do not listen.
 */
mcpServer: boolean, 
/**
 * Outside MCP tools for Workshop. Missing or `{}` stays off.
 */
mcpClient: boolean, 
/**
 * Loopback Streamable HTTP. Missing or `{}` stays off. The bind address is always `127.0.0.1`.
 */
mcpServerHttp: boolean, 
/**
 * TCP port for the loopback listener. Ignored while `mcpServerHttp` is off.
 */
mcpHttpPort: number, 
/**
 * The Story chat workspace (design § Story chat). Missing means on.
 */
storyChatEnabled: boolean, };

export type SceneSlot = { sceneHandle: string, sceneOrder: number, headingPath: Array<string>, heading?: string | null, fromLine?: number | null, toLine?: number | null, };

export type IndexTag = { name: string, handle: string, display?: string | null, line?: number | null, };

export type IndexDiagnostic = { code: string, severity: string, message: string, handle: string, line: number, col?: number | null, endCol?: number | null, };

export type BookIndex = { schemaVersion: number, bookId: string, bookOrder: number, scenes: Array<SceneSlot>, tags: Array<IndexTag>, diagnostics: Array<IndexDiagnostic>, };

export type StoryTime = { bookId: string, bookOrder?: number | null, sceneHandle?: string | null, sceneOrder?: number | null, headingPath?: Array<string> | null, };

export type Progression = { id: string, field: string, value: JsonValue, appliesFrom: StoryTime, appliesUntil?: StoryTime | null, note?: string | null, updatedAt?: string | null, };

export type CompendiumRelation = { id: string, kind: string, targetType: string, targetId: string, note?: string | null, };

export type CompendiumImage = { 
/**
 * Replica-relative path (`compendium/.../slug.png`). Never outside the jail.
 */
rel?: string | null, 
/**
 * Detailed visual brief for later AI image generation.
 */
description?: string | null, };

export type CompendiumEntry = { schemaVersion: number, id: string, type: string, name: string, slug: string, nwd: string, aliases: Array<string>, tags: Array<string>, includeInAi?: boolean | null, 
/**
 * Portrait / reference still. `description` is the brief for a future
 * image-generation job; not generated in v1.
 */
image?: CompendiumImage | null, fields?: { [key in string]: JsonValue } | null, relations: Array<CompendiumRelation>, progressions: Array<Progression>, createdAt?: string | null, updatedAt?: string | null, };

export type CompendiumMeta = { id: string, type: string, name: string, slug: string, includeInAi: boolean, nwd: string, };

export type CompendiumRead = { entry: CompendiumEntry, nwd: string, hash: string, entryHash: string, };

export type CompendiumResolved = { id: string, bookId: string, fields: { [key in string]: JsonValue }, };

export type CompendiumFact = { id: string, type: string, name: string, 
/**
 * Covering progression, or the static fields when none cover this moment.
 */
line: string, };

export type StorySlice = { bookTitle: string, 
/**
 * 0-based index order when `known` is true. Omitted when the scene is not in the index.
 */
sceneOrder?: number | null, known: boolean, facts: Array<CompendiumFact>, };

export type FindingSeverity = "info" | "warning" | "error";

export type FindingCode = "contradiction" | "missing-insert" | "stale-reference" | "unknown-tag" | "other";

export type Span = { line?: number | null, col?: number | null, endLine?: number | null, endCol?: number | null, };

export type Finding = { id: string, severity: FindingSeverity, code: FindingCode, message: string, at?: StoryTime | null, compendiumId?: string | null, span?: Span | null, };

export type JobName = "extract" | "check" | "workshop" | "git-merge" | "mcp" | "recap" | "story-chat" | "rewrite" | "plan";

export type PatchOrigin = { kind: PatchOriginKind, connectionId: string, connectionLabel: string, clientName?: string | null, clientVersion?: string | null, };

export type PatchOriginKind = "mcp";

export type PatchStatus = "pending" | "accepted" | "rejected" | "conflict" | "stale";

export type PatchKind = "compendium" | "manuscript" | "finding" | "structure";

export type StructureOp = { "op": "bookCreate", title: string, slug: string, 
/**
 * Series shelf and story-order place (Snowflake scenario B).
 */
place?: WorkPlace, } | { "op": "bookDelete", bookId: string, } | { "op": "seriesCreate", name: string, } | { "op": "seriesRename", seriesId: string, name: string, } | { "op": "seriesRemove", seriesId: string, } | { "op": "seriesPlaceBook", bookId: string, seriesId?: string, index?: number, } | { "op": "itemCreate", bookId: string, spec: ItemCreate, } | { "op": "itemSplit", spec: ItemSplit, } | { "op": "itemMove", bookId: string, handle: string, newParent: string, newOrder: number, } | { "op": "itemRename", bookId: string, handle: string, name: string, } | { "op": "itemDelete", bookId: string, handle: string, } | { "op": "itemEmptyTrash", bookId: string, } | { "op": "holdingsCreateCollection", name: string, } | { "op": "holdingsCreateSnippet", parent: string, name: string, } | { "op": "holdingsSetAside", bookId: string, handle: string, collection: string, } | { "op": "holdingsMoveToBook", sourceBookId: string, handle: string, destBookId: string, parent: string, } | { "op": "holdingsDelete", handle: string, } | { "op": "holdingsEmptyTrash" } | { "op": "holdingsBookFromCollection", collection: string, title: string, } | { "op": "orphanDelete", rel: string, } | { "op": "orphanRestore", bookId: string, handle: string, } | { "op": "compendiumSetImage", id: string, source: string, } | { "op": "planStart", spec: PlanStart, } | { "op": "planAddStep", bookId: string, label: string, } | { "op": "planImportOutline", bookId: string, } | { "op": "planBuildOutline", bookId: string, rowIds?: Array<string>, } | { "op": "planUnbuild", bookId: string, handles: Array<string>, } | { "op": "planFlashSynopsis", bookId: string, } | { "op": "planNewVersion", spec: PlanNewVersion, } | { "op": "planRemove", bookId: string, } | { "op": "planState", bookId: string, change: PlanStateChange, };

export type PatchAuthor = "agent" | "user";

export type PatchFile = { path: string, baseHash: string, proposedText: string, diff?: string | null, newFile: boolean, deleteFile: boolean, };

export type PatchRecord = { schemaVersion: number, id: string, createdAt: string, job: JobName, status: PatchStatus, kind: PatchKind, files: Array<PatchFile>, sessionId?: string | null, groupId?: string | null, summary?: string | null, findings: Array<Finding>, author?: PatchAuthor | null, 
/**
 * Required when `job` is `mcp`. Refused on every other job.
 */
origin?: PatchOrigin | null, 
/**
 * Set when `kind` is `structure`. Empty for every other kind.
 */
structure?: StructureOp | null, };

export type ResolvedFile = { path: string, text: string, };

export type ApplyRemainingReport = { accepted: number, skippedStale: number, ids: Array<string>, paths: Array<string>, };

export type PatchOriginal = { path: string, text: string, hash: string, missing: boolean, };

export type PatchPreview = { record: PatchRecord, originals: Array<PatchOriginal>, };

export type SyncMode = "sync" | "get-latest" | "save-to-remote";

export type SyncChip = "off" | "ahead" | "behind" | "conflict" | "synced";

export type ConflictKind = "nwd" | "json" | "universe" | "nwx" | "other";

export type ConflictedPath = { path: string, kind: ConflictKind, ours: string, theirs: string, binary: boolean, };

export type SyncStatus = { chip: SyncChip, remoteUrl?: string | null, lastSnapshot?: string | null, identityNeeded: boolean, dirty: boolean, conflicts: Array<string>, lease?: LeaseStatus | null, };

export type SyncReport = { mode: SyncMode, committed: boolean, snapshot?: string | null, fetched: boolean, pushed: boolean, status: SyncStatus, conflicts: Array<ConflictedPath>, message: string, };

export type ExtractInput = { type: ExtractKind, scenePath?: string | null, transcriptPath?: string | null, };

export type ExtractKind = "extract";

export type CheckKind = "check";

export type CheckScope = "scene" | "impact" | "recap" | "installment" | "plan" | "plan-vs-draft";

export type CheckFilter = { scope?: CheckScope | null, compendiumIds?: Array<string> | null, };

export type CheckInput = { type: CheckKind, 
/**
 * The document to check. `itemPath` is accepted as an alias: the item
 * may be a scene, an episode, or a recap.
 */
scenePath?: string | null, filter?: CheckFilter | null, };

export type WorkshopKind = "workshop";

export type WorkshopInput = { type: WorkshopKind, userMessage: string, };

export type ProviderConfig = { provider: string, modelId?: string | null, apiKey?: string | null, 
/**
 * Bedrock: `profile` | `keys` | `bearer`.
 */
bedrockAuth?: string | null, awsRegion?: string | null, awsProfile?: string | null, awsAccessKeyId?: string | null, awsSecretAccessKey?: string | null, awsBearerToken?: string | null, awsEndpointUrl?: string | null, awsBedrockSkipAuth?: boolean | null, awsBedrockForceHttp1?: boolean | null, baseUrl?: string | null, 
/**
 * Request format of a local or custom endpoint: `openai-completions`
 * (default), `openai-responses`, `anthropic-messages`, or `ollama`.
 */
apiFamily?: string | null, 
/**
 * Context window override in tokens (story chat). 0 clears it.
 */
contextWindow?: number | null, };

export type ProviderStatus = { provider: string, modelId: string, hasKey: boolean, bedrockAuth?: string | null, awsRegion?: string | null, awsProfile?: string | null, awsEndpointUrl?: string | null, awsBedrockSkipAuth?: boolean | null, awsBedrockForceHttp1?: boolean | null, baseUrl?: string | null, apiFamily?: string | null, contextWindow?: number | null, 
/**
 * Last tool-calling probe: `called`, `no-tool-call`, or `failed`.
 */
toolCheck?: string | null, 
/**
 * The provider's error when `tool_check` is `failed`. Keys removed.
 */
toolCheckMessage?: string | null, 
/**
 * False on Android: the phone has no MCP server, so a subscription
 * cannot reach a universe there.
 */
mcpAvailable: boolean, 
/**
 * This saved provider is the default for jobs and new sessions.
 */
isDefault: boolean, 
/**
 * Model ids this install used with this provider, newest first.
 */
recentModels: Array<string>, 
/**
 * Context window overrides for other model ids of this provider.
 */
modelWindows: { [key in string]: number }, };

export type ChatSession = { file: string, job: string, tag: string, producedAcceptedCanon: boolean, };

export type ChatIndex = { schemaVersion: number, sessions: Array<ChatSession>, };

export type ImportedChat = { path: string, name: string, };

export type StoryAttachmentKind = "book" | "item" | "compendium";

export type StoryAttachment = { kind: StoryAttachmentKind, bookId?: string | null, 
/**
 * Outline handle for `item`.
 */
handle?: string | null, 
/**
 * Compendium id for `compendium`.
 */
compendiumId?: string | null, 
/**
 * A pinned attachment is never dropped to make room. If it does not fit, the send is refused.
 */
pinned: boolean, };

export type StorySourceKind = "document" | "compendium" | "facts";

export type StorySource = { 
/**
 * Replica-relative path. `facts:<bookId>/<handle>` for story-time facts.
 */
path: string, kind: StorySourceKind, name: string, bookId?: string | null, handle?: string | null, level?: WorkLevelKind | null, 
/**
 * The work's own label for `level` (Chapter, Episode, Part…).
 */
levelLabel?: string | null, 
/**
 * Pre-order position in the book's outline (story order). 0 for Compendium.
 */
storyIndex: number, 
/**
 * Release number of the unit this document sits in, when the work numbers releases.
 */
releaseNumber?: number | null, 
/**
 * False when the unit is not released yet in a work that tracks release state.
 */
released: boolean, 
/**
 * Words of model-visible prose (comments, synopsis markers, and headings markup removed).
 */
words: number, 
/**
 * UTF-8 bytes of model-visible prose.
 */
bytes: number, };

export type StoryCatalog = { key: string, 
/**
 * "The Harbor Road", "Chapter 2: Arrival", "Mara".
 */
label: string, 
/**
 * The work's label for the attached level ("Book", "Chapter", "Episode", "Character").
 */
levelLabel: string, sources: Array<StorySource>, words: number, bytes: number, };

export type StoryAnchor = { bookId?: string | null, handle?: string | null, 
/**
 * Limit facts and documents to what readers have seen (release order).
 */
published: boolean, 
/**
 * True when the writer set the anchor; false follows the earliest attachment.
 */
chosen: boolean, };

export type PackStatus = "included" | "partial" | "omitted";

export type PackEntry = { 
/**
 * Attachment key, `tool:<name>`, or `turns`.
 */
key: string, label: string, status: PackStatus, reason?: string | null, pinned: boolean, 
/**
 * Estimated tokens that went into the prompt for this entry.
 */
tokens: number, 
/**
 * Estimated tokens the whole entry would need.
 */
wanted: number, firstIncluded?: string | null, lastIncluded?: string | null, includedSources: number, totalSources: number, };

export type PackReport = { model: string, 
/**
 * The model's context window in tokens.
 */
window: number, 
/**
 * True when the window is the 131,072-token guess (issue #473).
 */
windowIsDefault: boolean, 
/**
 * Tokens kept back for the answer (`max_tokens`).
 */
reserve: number, 
/**
 * Tokens the prompt may use: window − reserve.
 */
budget: number, 
/**
 * Estimated tokens the prompt uses.
 */
used: number, systemTokens: number, historyTokens: number, entries: Array<PackEntry>, 
/**
 * Older turns left out of this prompt.
 */
droppedTurns: number, 
/**
 * Set when the send is refused (a pinned attachment does not fit).
 */
blocked?: string | null, };

export type StoryRole = "writer" | "editor";

export type StoryTurn = { id: string, role: StoryRole, text: string, at: string, 
/**
 * Editor turns: what the prompt carried.
 */
report?: PackReport | null, 
/**
 * Patch ids the chat queued in this turn. They wait in the Inbox.
 * Sent when empty too: the UI's type has no missing case.
 */
proposals: Array<string>, 
/**
 * Patch ids applied at Act in this turn. They are in Activity.
 */
applied: Array<string>, 
/**
 * Editor turn that failed or was stopped.
 */
error?: string | null, };

export type StorySession = { schemaVersion: number, id: string, title: string, createdAt: string, updatedAt: string, attachments: Array<StoryAttachment>, anchor: StoryAnchor, 
/**
 * Approved outside tools (`<serverId>/<tool>`) this chat may call.
 */
outsideTools: Array<string>, kind: StorySessionKind, 
/**
 * The writer's provider and model for this session. `None` uses the
 * default saved provider.
 */
model?: StoryModel | null, reserve: ReserveSize, 
/**
 * The plan step a Snowflake session follows.
 */
plan?: StoryPlan | null, turns: Array<StoryTurn>, };

export type StorySessionMeta = { id: string, title: string, updatedAt: string, turns: number, kind: StorySessionKind, };

export type StorySessionKind = "chat" | "workshop" | "planning";

export type StoryPlan = { bookId: string, step: string, };

export type StoryModel = { provider: string, modelId: string, };

export type ReserveSize = "auto" | "short" | "medium" | "long";

export type RewritePreset = "first-person" | "third-person" | "present-tense" | "past-tense" | "dialog-tags" | "punctuation" | "free";

export type RewriteRequest = { 
/**
 * Replica-relative path of the open document (for the error message
 * and the manuscript check only).
 */
path: string, selection: string, before: string, after: string, preset: RewritePreset, 
/**
 * The writer's instruction for `free`, or extra words for a preset.
 */
instruction?: string | null, };

export type RewriteResult = { text: string, selectionWords: number, resultWords: number, lengthWarning?: string | null, provider: string, model: string, };

export type WindowSource = "override" | "published" | "known" | "default";

export type ModelWindow = { provider: string, model: string, window: number, isDefault: boolean, 
/**
 * The writer's override in Settings → LLM, when set.
 */
overrideTokens?: number | null, 
/**
 * Override, a provider report, a table row, or the guess.
 */
source: WindowSource, };

export type StorySend = { sessionId: string, text: string, };

export type StoryEvent = { "type": "pack", sessionId: string, report: PackReport, } | { "type": "delta", sessionId: string, delta: string, } | { "type": "tool", sessionId: string, name: string, status: PackStatus, reason?: string | null, } | { "type": "end", sessionId: string, turn?: StoryTurn | null, error?: string | null, };

export type DirtyFile = { rel: string, text: string, expectedHash: string, };

export type JobStartResult = { id: string, frozen: Array<string>, };

export type JobStatus = { running: boolean, syncing: boolean, id?: string | null, frozen: Array<string>, };

export type JobSpec = { "job": "extract", model: ModelRef, explicitCompendiumIds: Array<string>, input: ExtractInput, } | { "job": "check", model: ModelRef, explicitCompendiumIds: Array<string>, input: CheckInput, } | { "job": "workshop", model: ModelRef, explicitCompendiumIds: Array<string>, 
/**
 * `<serverId>/<tool>` ids. Rust resolves them against Settings.
 * The webview cannot pass a command.
 */
externalTools: Array<string>, input: WorkshopInput, } | { "job": "recap", model: ModelRef, input: RecapInput, };

export type RecapKind = "recap";

export type RecapInput = { type: RecapKind, bookId: string, 
/**
 * `books/<slug>/content/<handle>.nwd` of a recap-role document.
 */
recapPath: string, 
/**
 * Handle of the episode the recap opens.
 */
forEpisode: string, 
/**
 * Episode handles to retell. Default: the recap's `recapOf`, else the
 * 1–3 episodes released immediately before `forEpisode`.
 */
sourceEpisodes?: Array<string> | null, 
/**
 * Default 150–300; the tool refuses more than 1,000.
 */
targetWords?: number | null, };

export type OutsideToolChoice = { id: string, serverLabel: string, tool: string, };

export type AttributionSource = "boilerplate" | "user" | "paste" | "tooling-software" | "tooling-ai-ml" | "tooling-llm" | "compendium" | "imported";

export type AttributionOp = "create" | "observe" | "insert" | "delete" | "replace" | "undo" | "redo" | "accept" | "reject" | "policy" | "blocked-paste";

export type AttributionReason = "hash-mismatch" | "import" | "missing-map" | "external-watch" | "restore" | "sync-rebase";

export type AttributionPolicy = { schemaVersion: number, universeId: string, disablePaste: boolean, updatedAt?: string | null, };

export type AttributionPolicyPatch = { disablePaste: boolean, };

export type AttributionSpan = { start: number, end: number, source: AttributionSource, patchId?: string | null, job?: JobName | null, sessionId?: string | null, checkedAgainstCompendium: boolean, 
/**
 * Set only when `job` is `mcp`. Part of provenance, so two connections
 * never coalesce into one span.
 */
origin?: PatchOrigin | null, };

export type AttributionSpanMap = { schemaVersion: number, universeId: string, bookId: string, path: string, bodyHash: string, scalarLen: number, updatedAt?: string | null, spans: Array<AttributionSpan>, 
/**
 * Scalars that entered this file under each source since the map's last
 * reset (`docs/addressing-ai.md` § Visibility). Deletes do not subtract.
 * Empty on maps written before the field existed: read as the current counts.
 */
entered: Array<AttributionSourceCount>, };

export type AttributionEvent = { schemaVersion: number, id: string, ts: string, universeId: string, deviceId: string, op: AttributionOp, source?: AttributionSource | null, bookId?: string | null, path?: string | null, from?: number | null, to?: number | null, insertLen?: number | null, deleteLen?: number | null, bodyHashAfter?: string | null, patchId?: string | null, job?: JobName | null, sessionId?: string | null, checkedAgainstCompendium: boolean, 
/**
 * Set only on accept and reject of a `job: mcp` record.
 */
origin?: PatchOrigin | null, policy?: AttributionPolicyPatch | null, reason?: AttributionReason | null, };

export type AttributionChange = { from: number, to: number, insertLen: number, source: AttributionSource, op?: AttributionOp | null, 
/**
 * Only `story-chat`: text pasted from a story chat answer (`tooling-llm`).
 */
job?: JobName | null, sessionId?: string | null, };

export type AttributionFileCounts = { path: string, bookId: string, scalarLen: number, counts: Array<AttributionSourceCount>, };

export type AttributionSourceCount = { source: AttributionSource, scalars: number, };

export type AttributionInspect = { policy: AttributionPolicy, files: Array<AttributionFileCounts>, events: Array<AttributionEvent>, };

export type AttributionWordCount = { source: AttributionSource, words: number, };

export type AttributionReportFile = { path: string, 
/**
 * The 13-hex file handle, to match the outline.
 */
handle: string, words: Array<AttributionWordCount>, 
/**
 * Surviving scalars by source.
 */
scalars: Array<AttributionSourceCount>, 
/**
 * Scalars that entered by source (see `AttributionSpanMap::entered`).
 */
entered: Array<AttributionSourceCount>, 
/**
 * The body on disk no longer matches the map; counted as imported until
 * the scene is opened again.
 */
stale: boolean, };

export type AttributionReport = { bookId: string, files: Array<AttributionReportFile>, };

export type S3BackupPrefs = { endpoint: string, bucket: string, prefix: string, region: string, };

export type S3BackupStatus = { configured: boolean, hasKeys: boolean, endpoint: string, bucket: string, prefix: string, region: string, };

export type S3SnapshotInfo = { id: string, createdAt: string, universeId: string, universeName: string, hasAttribution: boolean, };

export type DriveStatus = { signedIn: boolean, pkceAvailable: boolean, email?: string | null, };

export type RemoteUniverse = { 
/**
 * What to pass back to open it: an S3 prefix or a Drive file id.
 */
key: string, 
/**
 * Absent only under a custom S3 prefix written by an older version.
 */
universeId?: string | null, 
/**
 * Absent for backups made by older versions.
 */
name?: string | null, latestSnapshotId: string, 
/**
 * RFC 3339, or empty when it is not known.
 */
latestAt: string, };

