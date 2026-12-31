# Writing methods: design

| Field | Value |
| --- | --- |
| **Title** | Other writing methods on the one plan |
| **Date** | 2026-12-03 (research); 2026-12-04 (design, decisions WM1–WM22 approved) |
| **Status** | Design. The decisions in [Decisions](#decisions) are approved. The sketches below are the contract for each pack, read with those decisions. |
| **Builds on** | [`snowflake-design.md`](snowflake-design.md), especially the Summary, the research table, Fit, SD1, SD10–SD12, The writer is in charge, Agent permissions, Components, MCP, Attribution, the work plan, and Risks. The Draft/Expand limits are in [`v1-design.md`](v1-design.md) (the status list, the jobs paragraph, and [Recap job](v1-design.md#recap-job-narrow-exception-to-no-draftexpand)). |

The Snowflake epic (#415) shipped on 2026-12-04 and is the substrate. This design records the writer's decisions of 2026-12-04, including the plan-text job value (WM1), which amends the matching lines in `AGENTS.md` and `v1-design.md` in the same change. The [Work plan](#work-plan) splits the build into issues.

---

## Summary

Build **one plan**. Put methods on it as **packs**. Do not build a second plan system per method.

The Snowflake design already specifies the substrate every later method needs: the `work.json` `plan` block, plan notes outside the Novel root, the Planning grant (off / read / propose / act, at application, universe, and work), the Planning MCP tools, scenarios A–D, Review marks, local tests that warn, and a Plan view on the paved roads. A method pack supplies only what changes with the method: the step set, the local tests, the coach skills, a Compendium field namespace, the `plan_method` text, and the coach prompt.

On `main` that substrate is built **as the Snowflake method**. `PLAN_METHOD_SNOWFLAKE` is `"snowflake"`. The step table (`STEPS`), the sizing (`plan_sizing`), the step checks (`plan_text::step_checks`), the coach skills, the Plan Check prompt, the character field group (`fields.snowflake`), `StorySessionKind::Snowflake`, and `JobName::Snowflake` are wired to that method. The first work item turns that wiring into pack #1 with no change in behaviour (WM6). Later methods add packs beside it. Copying `plan.rs` into a sibling module would fork the plan.

**Four packs are worth building after the Snowflake epic, in this order:**

1. **Revision map.** A draft already exists. The writer reverse-outlines it and marks keep, cut, or move. This is a different job from scenario D, which still climbs the Snowflake ladder.
2. **Misbelief.** The other way in before a draft. The scene exists to pressure a false belief. Lisa Cron's misbelief and K.M. Weiland's lie, want, and need are one family. Snowflake is plot-first and fractal. This entry is character-first.
3. **Discovery.** For a writer who will not outline. A log and questions while drafting. Tentpoles are optional and off by default. Story chat already declines to draft; it does not keep a plan the writer can resume.
4. **Shape.** One catalog of turns, not six products: three-act, a short commercial-turn list, seven-point built backward, the hero's journey as three optional question families, Freytag's five parts, and four-part contrast (kishōtenketsu / qǐ chéng zhuǎn hé). The same marks can sit on any other method's scene list.

**Not workflows:** thread nesting (Card's MICE, Kowal's first-in-last-out nesting) as optional columns; a serial-season method (season plans, shipped in #433, plus the Recap job already cover it); Swain's scene and sequel as optional tests; Dramatica as a model the writer must complete; worldbuilding as a plan method; index cards as their own plan; any coach that writes manuscript prose.

**Accepted plan text is `tooling-llm` with `job: "plan"`** (WM1, approved 2026-12-04). The method is on `plan.method`, so the attribution report can name it. Spans already accepted as `job: "snowflake"` stay valid and mean the same thing.

Writer freedom (SD10) and coaching both have to survive each pack. The app warns and suggests. It does not gate a save, a step, or a build. The coach asks the method's questions, applies the method's tests as suggestions, and invents no plot.

**Extensibility stops at data.** A writer can already reshape a plan, and a custom method is more of that same data. A plugin does not load from the book, does not add a tool, and does not replace the coach's safety lines. Someone who wants a different coach uses their own client through the Planning MCP tools and the `plan_coach` prompt (WM3). See [Extensibility](#extensibility). The steps, and the skill texts for the in-app coach and for the writer's own client, are in [`custom-pack.md`](custom-pack.md).

**A shipped pack stays the original.** Customizing its defaults stores a user-owned version: their configuration on top of that pack, not an edit of the copy that shipped. Settings can reset that version back to the product defaults, and the reset warns before it discards anything. An upgrade migrates the user's configuration onto the new base. It does not replace their version with the new original.

---

## Decisions

Approved by the writer on 2026-12-04. Each row is the default the research proposed, or the recommendation of the implementation review, unless it says otherwise.

| # | Decision |
| --- | --- |
| **WM1** | **Plan-text job value is `job: "plan"`.** Accepted plan text from any in-app planning coach is `tooling-llm` with `job: "plan"`; the method lives on `plan.method`. `JobName::Plan` replaces `JobName::Snowflake` for new records; `"snowflake"` still parses and attributes as before. `AGENTS.md` and `v1-design.md` change in the same edit. Outside connections are unchanged (`tooling-llm` with `origin`). |
| **WM2** | **One Planning session kind.** `StorySessionKind::Planning` replaces `Snowflake`. Its skill follows the pinned plan's `plan.method`. A stored `snowflake` session loads as Planning. The chip shows the method's name. |
| **WM3** | **One outside coach prompt, `plan_coach`,** listed beside `story_editor` and `snowflake_coach` while the connection can read Planning. It describes whatever `plan.method` the work uses, including a custom ladder. `snowflake_coach` stays as an alias that renders the same text for a Snowflake plan. No per-method prompt. |
| **WM4** | **Packs, in order:** Revision map, Misbelief, Discovery, Shape. All four. |
| **WM5** | **Character fields are per work, not per season.** `fields.<pack>.<bookId>` uses the work's id even when the plan is a season or story scope (`<bookId>#<group>`), as Snowflake's step 3 already does. |
| **WM6** | **Pack registry first.** A behaviour-preserving refactor turns Snowflake into pack #1: a compiled `PlanPack` record with id, version, steps, sizing by form, named checks, scene-list column definitions, character field schema, coach skills, Plan Check text, and `plan_method` text. Plan code asks the work's pack instead of naming Snowflake. |
| **WM7** | **Two kinds of checks.** Shipped packs keep named checks compiled into the app (`sentence.length`, …). Steps the writer adds pick from the closed generic list (`{ kind, args }`: word count, sentence count, required column, non-empty field, a name not in the Compendium). Unknown kinds are reported and skipped. Both warn; neither blocks. |
| **WM8** | **Pack-defined scene-list columns.** A pack declares its `%Plan.*` columns and their type (free text, or a choice list such as Revision's keep / cut / move / unsure, or Shape's turns). The grid draws from that. Unknown columns still round-trip as free text. |
| **WM9** | **Pack-defined character fields.** A pack declares the field group the Compendium sheet shows for this work (Snowflake's step 3, Misbelief's sheet). The sheet draws from that instead of a Snowflake-only group. |
| **WM10** | **Aim line.** A step gains an optional `aim` field, written by the writer (and by Save as my default). The coach receives it quoted as the writer's words under the packaged skill. |
| **WM11** | **`plan.packVersion`.** A work records the product pack version it started from, and the user-version id when it started from one. Additive key. Existing Snowflake plans read as version 1. |
| **WM12** | **Discovery tentpoles ship,** off by default, empty, unnamed. The log is the pack. |
| **WM13** | **Revision's marks are labels only.** Keep / cut / move / unsure never call an outline command. No reorder button. The writer moves scenes in the outline. |
| **WM14** | **Misbelief's "no false belief" and "already knows the truth" are complete sheets.** |
| **WM15** | **Names on controls:** Revision, Misbelief, Discovery, Shape. Shape presets: Three acts, Commercial turns, Seven points, Transformation, Five parts, Four-part contrast. Book titles only in help citations. |
| **WM16** | **One grid change** carries Revision's Mark column and Shape's turn columns, as part of WM8. Shape's pack still ships fourth. |
| **WM17** | **Sizing estimates first.** New packs ship with estimated bands; the writer tunes them on one short story and one novel after each pack lands. |
| **WM18** | **No third-party method packages** in this work. A Settings-installed package stays a later product. |
| **WM19** | **The writer's saved version of a pack stays in app-data** and does not travel with universe sync. Each work already carries the ladder it started with. The writer can carry it in a settings file (#678). |
| **WM20** | **Plan Check per pack.** Each pack ships its own Check text for `scope: "plan"`. A custom plan gets a generic text: notes against each other, against the scene list, and against canon at the work's place. Findings only. |
| **WM21** | **No in-place method switch.** Starting a different method after Remove plan picks up notes whose step names match; the rest stay as ordinary plan notes. The Start dialog says which. |
| **WM22** | **Group plans carry their own method.** A season or story scope (`<bookId>#<group>`, shipped in #433) has its own `plan.method`, so one season can use Revision while another uses Snowflake. |

The sketches below are written with these rows applied. Where a sketch and a row disagree, the row wins.

---

## One plan, and a method pack

![One plan, a shipped pack, and the writer's version](images/writing-methods/01-one-plan.png)

### What is already specified

Snowflake's design is the contract for the plan, whether or not every phase has landed. These pieces are method-blind, and a later pack reuses them unchanged:

| Piece | Role for every method |
| --- | --- |
| Plan notes | FileFormatSpec 1.5 NOTE documents in a Plan folder under the Plot root, role `plan`. Outside the Novel root. Not manuscript, not export, not counted words. |
| `work.json` `plan` | Method id, sizing, targets, ignored checks, step order, step state. Review is derived from `basedOn` hashes. Form and release keys stay user-only. |
| Scenarios A–D | New work; new work in a series; start fresh from a draft as a new version (`versionOf`, source read-only); plan in place. |
| Planning grant | Off / read / propose / act, at application, universe, and work. Panel default Propose. MCP default Read. A per-message switch can lower the level and cannot raise it. |
| MCP tools | The design's Planning tools run the same Rust commands as the Plan view. Tool text describes. It does not script the outside agent. |
| Review marks | Upstream changed. **Still fine** clears the mark. Nothing locks. |
| Local tests | Deterministic, on save, warnings only. **Ignore for this work.** |
| Paved-road Plan view | Ladder, step page in the main editor, scene-list grid as a `<table>` of SDK controls, Start and Build dialogs, Compendium field group. No raw button, input, select, textarea, or dialog. |
| Coach limits | Editor, never a character. Ask before proposing. Invent nothing. Quote the writer. One plan note or one Compendium entity per patch. Never manuscript prose. Plan is intent, not canon. |
| Build outline | User IPC, no model. Headings, `@pov:`, `%Synopsis:` only. Adds rows. Does not rewrite existing scenes. |
| Check | `scope: "plan"` and opt-in `scope: "plan-vs-draft"` are findings only. Manuscript Check does not treat the plan as canon. |

All of this shipped with the Snowflake epic (#415): the plan module and sizing, the Plan view and grid, scenarios A–D, `propose_plan_patch` and `propose_scene_rows`, the Planning MCP tools and `snowflake_coach`, the Planning levels with Activity and Undo, and season and story plans. A pack reuses it; WM6 only moves the Snowflake-specific parts behind the pack record.

### What a pack adds

| Pack piece | Snowflake today | A later method |
| --- | --- | --- |
| Step set | The ten steps, sized by form | A different default list passed to the same `plan_start` |
| Local tests | Word counts, disaster tags, empty fields, rows without conflict | That method's own warnings |
| Coach skills | `snowflake-session.md` and `snowflake/<step>.md`, packaged | That method's skills, packaged, never loaded from the replica |
| Field namespace | `fields.snowflake.<bookId>` | A different key. Do not move Snowflake's key. |
| `plan_method` text | Descriptive reference, including the writer's overrides | That method's reference, same rule: describe, do not direct |
| Coach prompt | `snowflake_coach` beside `story_editor` | `plan_coach` describes it (WM3). No new prompt. |
| Scene-list columns | Snowflake's `%Plan.*` columns | That method's columns and their types (WM8) |
| Character fields | Step 3's group | That method's field group (WM9) |
| Plan Check text | The Snowflake plan check | That method's text (WM20) |
| Job id | `job: "plan"` (WM1) | The same. |

In the sketches, "reused unchanged" means the shipped Planning commands and MCP tools. A new method does not add a parallel tool list.

Custom steps already have a generic skill: ask what the writer wants from the step. That skill is freedom without a method's coaching. A pack exists only when the questions and the tests are specific enough to teach.

### One scene list

Turns, thread types, and keep/cut/move are columns on the scene-list note (`%Plan.*:`), which the grid already keeps when it does not recognize them. A second board, a second spreadsheet, or a second set of plan notes for the same scenes would drift. Build outline, row links, and import-from-outline stay one path.

A work has one `plan.method`. A pack flag may add columns and tests without changing the method id, so a Snowflake plan can wear a shape. Starting a shape-only plan sets the method to `shape` and leaves the fractal steps off. Removing a plan clears the block and the roles. The notes stay. Starting again can pick them up. That is Snowflake's `plan_remove`, reused.

### The job value (decided, WM1)

SD1 named the attribution of accepted plan text `job: "snowflake"`. A second method would either mislabel its notes as Snowflake or need a new value. The writer chose one generic value: accepted plan text from any in-app planning coach is `tooling-llm` with `job: "plan"`, and the method is read from `plan.method`. `AGENTS.md` and `v1-design.md` say so as of this change.

- `JobName::Plan` (serialized `"plan"`) names new plan patches and accepted plan text. `JobName::Snowflake` stays as a parse alias so existing records and spans read as before.
- `propose_plan_patch` and `propose_scene_rows` accept a Planning session (WM2) or an MCP call. The path rules (one plan-role note of this work, caps, no `*.nwx`) are unchanged.
- `patch.enqueue` validates `job: "plan"` exactly as it validated `job: "snowflake"`: every manuscript file must be an existing plan-role note.
- Outside agents are unchanged. SD1 does not bind them. Accepted MCP text is `tooling-llm` with `origin`.

### What every pack must keep

These are Snowflake's rules, restated because each pack has to pass them:

- The writer works in any order, skips steps, adds steps, renames them, ignores any check, and drops the method. Targets are warnings.
- The coach invents no plot. Gaps stay questions. Options are labeled as options and are not queued until the writer picks or answers.
- No character role-play. No Draft, no Expand, no next scene, no "write the middle." Selection rewrite and the Recap job stay the only prose exceptions, and neither is a planning tool.
- Rust writes. The in-app agent enqueues. Act applies the same command Accept runs. Form and release data stay user-only.
- Every Plan action has an MCP tool. Descriptions describe the call. Server checks enforce the limits.
- Controls come from `@ui-sdk/svelte` on the paved roads. The scene grid stays a `<table>` of SDK cells. Drag keeps a menu equivalent.
- Every form is sized. A compiled collection has no plan of its own. Shorter works get fewer steps and smaller targets. The writer can turn any step on.
- Review marks, and does not lock.
- Design stays original. No worksheet copied from a book. No percentage table stored as targets. Book titles and trademarked method names stay in citations, not in feature names.

---

## How the sources were read

Publication facts below were checked against the author's book, essay, lecture, or a translation. Where the account comes from a summary, the row says so. Steps are in our words. Worksheets, beat-percentage tables, and excerpts are not reproduced.

| Mark | Meaning |
| --- | --- |
| Primary | The author's own book, essay, lecture, or a translation of it. Contents pages count for what a chapter is called. They do not count as a reading of the chapter. |
| Secondary | A recap, a craft essay, or a workshop account. |
| Tertiary | An encyclopedia summary of a popular claim. |

---

## Survey

### Shape catalogs, one family

These are ways of naming the turns of a story. They differ in how many turns they count and in whether they demand a disaster. They do not differ in kind. Shipping each as a product would give the writer six ladders and one scene.

| Shape | Source | What it is | What is worth taking | What stays out |
| --- | --- | --- | --- | --- |
| Three-act | Syd Field, *Screenplay: The Foundations of Screenwriting* (Dell, 1979). Primary for the book and the date. The usual account of his paradigm (setup, a long middle, resolution, a plot point at each act break) is secondary; this pass did not re-read the chapter. Aristotle's *Poetics* 7 says a whole has a beginning, a middle, and an end. That is not a screenplay percentage sheet. | A feature-script map: a short opening movement, a middle about twice as long, a short closing movement, and a hinge at each break. | Two hinges and an optional midpoint, as labels the writer may put on rows. Snowflake step 2 already places its disasters at the end of the first movement, the middle, and the end of the second. Those are the same rows, not a second outline. | Page quotas. A test that fails a short story for having one turn. |
| Commercial fifteen-beat sheet | Blake Snyder, *Save the Cat!* (Michael Wiese Productions, 2005), written for a feature script, with a page target on each turn. Jessica Brody, *Save the Cat! Writes a Novel* (Ten Speed Press, 2018), retargets that sheet by share of a novel. Primary for the books and the dates. The percentage tables repeated online are secondary, and they are not copied here. | A fine-grained commercial sheet. The title is a trademark. | The idea of a before-picture and an after-picture, a disruption, a commitment, a middle reversal, a loss, and a last attempt. About seven jobs, in our words. The writer who wants finer marks adds columns and names them. | His beat names, his page numbers, Brody's percentages, and the title as a feature name. |
| Seven-point, built backward | Dan Wells, lecture at Life, the Universe, and Everything, 13 February 2010, posted in five parts (part 1: [youtube.com/watch?v=KcmiqQ9NpPE](https://www.youtube.com/watch?v=KcmiqQ9NpPE); part 5: [youtube.com/watch?v=jD-T-ku4ynk](https://www.youtube.com/watch?v=jD-T-ku4ynk)). Primary. He says he took the seven labels from a role-playing narrator's guide. Secondary one-page notes name a *Star Trek* narrator's guide; that book was not confirmed. In part 5 he says the points are not hard rules. | Fill the end first, then an opening that contrasts with it, then the pivot, then the bridges, then the pressures. Narrative order is the reverse of that fill. He says an outliner can use it up front and a discovery writer can find the same points in revision (that last pairing is the secondary recap of the lecture). | The backward fill as the coach's question order. Seven labels in our words: end state, opening contrast, pivot, first turn, last turn, first pressure, second pressure. Useful on short work, where ten Snowflake steps are heavy. | His examples. A required percentage for each point. Treating the role-playing source's labels as a locked vocabulary. |
| Hero's journey | Joseph Campbell, *The Hero with a Thousand Faces* (Pantheon, 1949). A pattern he reported across myths: departure, initiation, return. Not a novel worksheet and not a page budget. Christopher Vogler, a 1985 studio memo, then *The Writer's Journey* (Michael Wiese Productions, 1992), compresses that pattern into a twelve-stage film guide. Primary for the books, the memo's date, and Vogler's own statement that the teller should bend the myth. The stage list is not reproduced. | An optional catalog of transformation questions. Campbell describes. Vogler prescribes more. | Three question families: leaving a familiar world, an ordeal that changes the person, and a return with something the old world can use. The writer may split a family into more marks. | A required stage list. Vogler's twelve names as shipped steps. A test that fails a story whose protagonist does not transform. |
| Freytag | Gustav Freytag, *Die Technik des Dramas* (1863). English: *Technique of the Drama*, trans. Elias J. MacEwan (S. C. Griggs, Chicago). Primary. The translation maps five acts to introduction, rising action, climax, return, and catastrophe. The climax is the middle act's turning scene. A secondary quotation of MacEwan also names three moments between the parts (an exciting force, a tragic force, a last suspense) and says only the first is necessary to every play. | Five parts. The turn is in the middle. The fall has to do work of its own. Later classroom pyramids that put the climax at the end as the biggest spectacle are a simplification. | Five labels in our words, with the turn defined as the middle change of direction. A warning, if the writer asked for this shape, when the fall is empty. | The classroom diagram. Percentages. A required tragic ending. |
| Four-part contrast | Chinese 起承轉合 (qǐ chéng zhuǎn hé), a composition pattern for verse. Xiaowei Zhang's abstract in *Theoretical Studies in Literature and Art* 35, no. 4 (2015) credits Yang Zai and Fan Peng, in the Yuan dynasty, with stating the four-couplet structure of regulated verse as introduction, development, contrast, and conclusion. Japanese 起承転結 (kishōtenketsu) is the same four characters used for essays, four-panel comics, and narrative. The popular English line that the form "has no conflict" is tertiary (Wikipedia records it as a popular description, and notes that works in the pattern often do contain conflict). | The third part brings in material that makes the reader reread the first two. A disaster is not a required part. Conflict may still be present. | Four labels in our words: introduce, develop, recontextualize, settle. The local test looks for a turn of meaning. It does not look for a disaster. Strong on short work and on stories that are not conflict engines. | A rule that conflict is forbidden. A claim that the pattern is a thousand-year novel outline. The blogs' sample poems. |

Snowflake step 2 is already a three-disaster paragraph in three-act positions. A shape preset must attach to those sentences and to scene-list rows. It must not create a parallel synopsis that can disagree in silence.

### Character-first: the misbelief family

Snowflake grows a plot sentence outward, and meets characters at steps 3, 5, and 7 (motivation, goal, conflict, epiphany, then a synopsis, then a chart). The misbelief family starts at the other end. The external plot matters because of what it does to a false belief.

| | |
| --- | --- |
| **Lisa Cron** | *Story Genius* (Ten Speed Press, 2016; subtitle *How to Use Brain Science to Go Beyond Outlining and Write a Riveting Novel*) and, earlier, *Wired for Story* (2012). Primary for the books. Her 27 September 2016 essay on Writers Helping Writers is her own account of the origin scene: the past moment that locked the false belief in place, and the question of why the protagonist believes something that is wrong. Secondary reviews agree on the rest of the working set: a concrete want, the false belief that blocks it, and an internal line through each scene (she calls that line the third rail). Her worksheets and the sample novel inside the book are not copied. |
| **K.M. Weiland** | *Creating Character Arcs* (2016) and her essays, in particular "The Lie Your Character Believes" (16 February 2014) and the ghost essay that follows it. Primary. The lie is a limited belief the story will press. The want is the concrete external goal. The need is the truth the lie obscures. The ghost is why the lie stuck. She distinguishes a change arc, a negative arc (the lie hardens), and a flat arc (the protagonist already holds the truth, and the world holds the lie). She also maps arcs onto three-act beats. That mapping belongs to the shape pack, not to a second character method. |

Same family, one sheet. Differences worth keeping as writer choices, not as two products:

- Cron wants one dramatized past scene for the belief, and she wants every scene to touch the internal line.
- Weiland separates want from need, and she treats "already knows the truth" as a valid arc.

A scene earns its place, in this family, by pressuring the belief. A scene that only advances the external plot is a question for the coach ("what does this do to the belief?"), not a failed save. A story with no false belief is a valid sheet: flat arc, or "this story is not a belief story." Milieu stories and idea stories exist. The pack must not tell them they are unfinished novels.

### Discovery writing

| | |
| --- | --- |
| **Stephen King** | *On Writing: A Memoir of the Craft* (Scribner, 2000). The 1 October 2000 *Guardian* extract is his text. He plots as infrequently as he can. He distrusts plot because life is largely plotless and because, in his account, plotting and the spontaneity of making a story fight each other. He starts from a situation, often a what-if, puts people in a predicament, and watches them try to get free. He also describes stories as found things, like fossils: the writer's job is to get the fossil out intact, and plot is a jackhammer. Primary for that stance. |
| **Tentpoles** | Not King's. Alexandra Sokoloff's *Screenwriting Tricks for Authors* teaches six "tentpole" scenes, and they are the hinges of a three-act shape (hook, act turns, midpoint, loss, climax, resolution). That is the shape pack in disguise. A discovery practice that required those six would betray the King stance. |

What the app can honestly offer is a log, not a pre-outline. During drafting the writer notes a situation, questions, surprises, and decisions. Tentpoles, if used, are a few scenes the writer already knows, any number including zero, with no names and no percentages. The path between them stays blank until the draft fills it. The coach asks what the draft just revealed. It does not design the missing middle, and it does not write the next scene.

Story chat already has the editor stance and already declines to draft. It does not leave a plan note the writer can return to, and it does not know to stay quiet about outlines. That is the gap. It is a small gap. The pack stays thin so it cannot grow into Snowflake by another name.

Discovery is also how scenario C starts its questions. Snowflake already says the coach, on a fresh version, tells the writer what the draft appears to be about and waits for a yes, a change, or a no. Discovery is that stance as a method for people who never want the ladder.

### Revision map

A reverse outline is an outline made after the draft exists. In composition teaching it is one line per paragraph, asking what that paragraph does (CUNY Graduate Center Writing Center; Baylor Graduate Writing Center, 2024). Primary for that academic practice. Fiction has no single owner of the term that this pass could find. The adaptation is one row per scene the manuscript already has.

The aim of a pass is Shawn Coyne's question in *The Story Grid: What Good Editors Know* (Black Irish Entertainment, 2015): does this unit work? He answers with a five-part unit test he calls commandments, and with genre material this note does not adopt. The question is the aim. The commandments are not rules, not local tests, and not a worksheet in the product. Naming them once here is so the pack does not absorb them later: inciting incident, progressive complication, crisis, climax, resolution, required at every scale. A writer who wants that vocabulary adds a custom step. The generic skill serves it.

Dwight V. Swain, *Techniques of the Selling Writer* (University of Oklahoma Press, 1965), describes a scene as goal, conflict, and disaster, and a sequel as reaction, dilemma, and decision. The scene triad is his chapter's own frame. The sequel triad is confirmed by secondary quotations of the book; this pass does not quote him. These are optional local tests on a row. A scene without a disaster is not a failure unless the writer turned the test on. Swain's "disaster" is a scene outcome. Snowflake's "disaster" is a quarter of the book. The coach must not mix them.

Keep, cut, and move are plan marks. Cut does not delete a scene. Move does not reorder the outline. The writer moves a scene with the outline command they already have. Canon stays on Check. A plan that disagrees with the prose is intent. `plan-vs-draft` stays findings-only.

Scenario D of Snowflake imports the outline and then asks for a one-sentence summary and three disasters. Many drafts do not want that climb. Revision is the method for "show me what I have." A writer who later wants the fractal turns Snowflake on, or adds its steps. They do not get a second plan.

### Thread nesting

Orson Scott Card, *Characters and Viewpoint* (Writer's Digest Books, 1988), contents: a section called "The MICE Quotient," with milieu, idea, character, and event. The same four appear in the contents of *How to Write Science Fiction and Fantasy* (Writer's Digest Books, 1990), in the chapter on where a story begins and ends. Primary for the name and the four terms. This pass did not copy either chapter. The usual account of how each thread opens and closes (enter a place / leave it, pose a question / answer it, upset a role / settle it, break a status quo / restore or replace it) is secondary, and it matches the way Mary Robinette Kowal teaches the quotient.

Kowal teaches it as a tool for where to start and what to leave out. Writing Excuses 8.20 (her journal, 21 May 2013) points back to episode 6.10 and uses the quotient when cutting toward a short story. Her class page calls it an organizational structure. Her 2025 teaching slides rename Idea to Inquiry (milieu, inquiry, character, event). First-in-last-out nesting, the part her students describe as brackets, is her pedagogy on top of Card. Her 2017 infographic post is aimed at that nesting diagram; the diagram itself was not opened (it sits behind a patronage page). Secondary writeups agree on the rule of thumb: the first thread opened is the last one closed, because that is what a reader can hold.

That is a column set and a thread map, not a workflow. The sources teach a diagnostic and a way of deciding what to omit. They do not teach a setup sequence comparable to Snowflake or to the misbelief sheet. An optional `%Plan.thread:` and `%Plan.nest:` on any method's scene list, plus a derived map, carries it. A warning when an inner thread closes after the thread that contains it is enough, and only when the writer turned the check on. The UI uses Card's four words. The writer may rename them. Inquiry is mentioned in the help as Kowal's later label, not shipped as a fifth type.

### Serial season

A serial is one work. Seasons are folders. Episodes are the H2 unit. Release order drives numbering, export, and recaps. Story order drives continuity. The Recap job may draft only the body of one recap-role document the writer already created. It is not "write the next episode."

Season plans shipped in #433: a season is a plan scope (`<bookId>#<group>`) with its own plan, and a read-only ladder on Android. Because a scope carries its own `plan.method` (WM22), a season can use any pack. A season method of its own would be a second ladder on the same episodes.

An episode's internal shape, if the writer wants one, is a shape-pack preset (a turn for the episode and a turn for the season, as two optional columns) on the season's scene list. It is not a method, and it does not draft installment prose.

---

## What survives

Prefer fewer workflows that compose. The pressure test for each candidate was: a writer can ignore it without being blocked, and a coach who has read the method can still ask a question the generic skill would not ask.

| Candidate | Freedom | Coaching | Verdict |
| --- | --- | --- | --- |
| Six shape products | Six ladders, six ways to be "behind." | Real, and duplicated. | Collapse to one pack. |
| Shape as only a custom column | Total freedom. | The generic skill asks "what do you want from this step?" and does not know the backward fill, the middle-turn definition, or that a disaster is optional. | The pack earns its place. It does not earn an epic per shape. |
| Misbelief | Fails if a flat arc or a non-belief story cannot be a finished sheet. | Real, and it is a different entry from the fractal. | Build it, with an explicit "no lie" state. |
| Discovery | Fails if any note is required before the writer may type a scene. | Real only while the coach refuses to become an outliner. | Build it thin. Drop it if the writer wants three packs. Story chat remains. |
| Revision | Fails if cut deletes prose, or if the coach requires a Snowflake sentence. | Real: the unit question, the reverse outline, the marks. | Build it first among the new packs. |
| MICE as a method | A required nesting would gate braided stories. | The questions are real and they fit in a column. | Columns, not a method. |
| Swain as a method | A required scene disaster gates quiet scenes and four-part contrast. | Useful as a test the writer turns on. | Optional tests. |
| Serial season | A second ladder on episodes a season plan already owns. | Any pack's coach on a season scope asks that season's questions. | No new method. |
| Coyne's commandments | Required at every scale, they are a gate. | The aim ("does this unit work?") is the revision coach's question. | The question stays. The commandments do not ship. |
| Dramatica | A complete story, in Melanie Anne Phillips and Chris Huntley's *Dramatica: A New Theory of Story* (1994), is a closed argument: a story mind, four throughlines, a fixed set of variations. A missing cell is a structural flaw. Their preface offers the model as a way to find flaws and to build "flawless structure." | Deep, and incompatible with SD10. | Reject as a workflow. A custom step named by the writer remains available. |
| Worldbuilding-first | The Compendium is already the world. A plan method that starts from setting and asks the model for a plot invents the story. | Extract and the Compendium coach already work this ground. | Not a plan method. A custom "World" step remains available. |
| Index cards | A second scene list. | None that the grid does not already have. | The grid is the card. |
| Any prose-drafting path | The writer asked for a scene and received one they did not write. | That is Draft/Expand. | Out. |

Composition, one plan at a time:

| The writer is… | Method | Packs they can also turn on |
| --- | --- | --- |
| Growing a story from a sentence | Snowflake (shipped) | Shape marks, thread columns, Swain tests |
| Starting from a false belief | Misbelief | Shape marks, thread columns |
| Drafting to find the story | Discovery | Tentpoles off by default; thread column on the log if they want it |
| Looking at a draft they mean to keep or rebuild | Revision | Shape as a lens, Swain tests, thread columns |
| Only marking turns | Shape, fractal steps off | Thread columns |

![Start a plan, including a version the writer saved](images/writing-methods/02-start-method.png)

---

## Sketch: revision map

### Research

See [Revision map](#revision-map). Take the reverse outline, Coyne's question as the coach's aim, and keep/cut/move as marks. Leave his commandments and his genre sheets out. Swain's scene and sequel are off-by-default tests, not steps.

### Fit

| Need | Already specified or shipped | Gap |
| --- | --- | --- |
| A row per existing scene | Snowflake `plan_import_outline`, row links, the grid | A step set that stops at the map. Scenario D continues into the fractal. |
| What the scene does | `%Synopsis:` and the What-happens column | A pass question on the row: what this unit does, and whether anything changes |
| A judgment that is not a delete | Review marks, Ignore | Keep / cut / move / unsure, stored as a column, with no effect on the Novel root |
| "Does it work?" | Plan Check, findings only | A coach skill whose question is that, and whose tests are the ones the writer turned on |
| Canon | Check, `compendium_as_of` | Nothing. The plan must not become canon. |

### Decisions

| # | Proposed default | Alternative | Why it matters |
| --- | --- | --- | --- |
| **RV1** | One method id `revision`. Steps: the map (the scene list), and an optional pass note the writer names (structure, character, language). Import runs first on a work that has scenes. | Teach revision as Snowflake scenario D with the early steps turned off. | D's coach is still the Snowflake coach. A writer who opens step 1 gets a fifteen-word sentence exercise. The skill has to be different or the coaching is the wrong method. |
| **RV2** | Keep, cut, move, and unsure are `%Plan.mark:` values. Cut and move change no manuscript item. | Applying move calls the existing outline reorder, as its own writer command, never as a coach action. | The alternative is convenient and easy to mistake for the agent rearranging the book. Default keeps the mark dumb. The writer reorders in the outline when they are ready. |
| **RV3** | Swain tests ship inside this pack, default off, and any other method may turn them on. They are not a `plan.method`. | A fifth method. | A scene test is a column check. A method would imply a ladder. |
| **RV4** | The coach queues marks and pass-note text as `job: "plan"` (WM1), within the writer's Planning level. | Findings and questions only. | Decided by WM1. |

### Scenarios

| | A. New | B. Series | C. Start fresh | D. In place |
| --- | --- | --- | --- | --- |
| What happens | Revision of an empty work is an empty map. The dialog also offers Snowflake, misbelief, discovery, or shape. | The new work does not import the previous work's scenes. Canon questions go to Check. | The source is read-only. Import builds the new version's map. Carry (copy text or reference) is Snowflake's per-row salvage, reused. Left-behind stays. | Import links rows to the existing scenes. Marks never move or delete them. |
| Coach reads | The empty map, and says so | Canon as of the new work's place, only when the writer asks a continuity question | The source outline, synopses, and scenes it opens, with a pack report | The linked draft, same reading order Snowflake already specifies: outline, synopses, POV tags, then scenes |
| Build outline | Builds only rows the writer marked as new | Same | Copies text only for rows set to copy | Adds only unlinked rows, by the placement rules already specified. Existing items stay. |

### Coach

Allowed: ask what each unit does; ask whether anything changes from its start to its end; name a row the writer marked unsure; offer keep, cut, or move as labels, and queue a mark only after the writer chooses; quote the draft; say when two rows do the same job; suggest a Swain test without turning it on.

Not allowed: delete or reorder manuscript items; treat a missing commandment as a defect; require a one-sentence summary; invent the scene that "should" be there; write replacement prose; treat the plan as canon; raise an ignored check.

### MCP

Reused unchanged: `plan_get`, `plan_tests`, `plan_scene_list`, `plan_import_outline`, `plan_link_row`, `plan_build_preview`, `plan_build_outline`, `plan_left_behind`, `plan_what_changed`, `plan_set_step`, `plan_still_fine`, `plan_ignore_check`, `plan_restore_check`, `plan_add_step`, `plan_rename_step`, `plan_reorder_steps`, `plan_set_targets`, `plan_start`, `plan_new_version`, `plan_remove`, `propose_scene_rows` (the mark is a column), `job_start` scopes `plan` and `plan-vs-draft`.

Method-specific text: `plan_method` for these steps, described through `plan_coach` (WM3). No new write tool. `propose_plan_patch` stays the one plan-text tool. Do not add `propose_revision_patch`.

### UI

The Start dialog gains a method choice (SDK `radio`) beside Snowflake. The grid gains a Mark column (`select`: keep, cut, move, unsure). Pass notes are plan notes in the main editor. Swain is a `toggle` on the step tests, default off. Ignore, Still fine, and Remove plan stay as specified. No new widget.

![Revision scene map. Marks stay on the plan.](images/writing-methods/03-revision.png)

### Attribution

Writer-typed marks and notes are `user`. A queued mark or pass note is `tooling-llm` with `job: "plan"`. Import keeps the synopsis source it copied, as Snowflake import already does.

### Must not

Gate a save because a row is cut, unsure, or missing a goal. Delete a cut scene. Reorder on the writer's behalf. Import Coyne's commandments as checks. Conflate a scene-level Swain disaster with a book-level Snowflake disaster. Draft the replacement scene.

---

## Sketch: misbelief

### Research

See [Character-first](#character-first-the-misbelief-family). One sheet: false belief (or an explicit "none"), where it came from, concrete want, cost of the belief, what would count as changing their mind, arc (changes, hardens, already knows, not this kind of story). Scene question: what this row does to the belief. Cron's worksheets and Weiland's beat checklist are not the UI.

### Fit

| Need | Already specified or shipped | Gap |
| --- | --- | --- |
| A character sheet the other jobs can see | Compendium entries, `propose_compendium_patch`, `fields.snowflake.<bookId>` | A `fields.misbelief.<bookId>` block. Do not store this inside `fields.snowflake` and do not rename that key. |
| Per book, per version | Snowflake's book-id key, for the same reason: a person believes different things in book 2 and in a new version | The same shape, a different namespace, until the writer chooses to unify |
| A scene list that serves the sheet | The grid and `%Plan.*:` columns | One column, `%Plan.pressure:`, free text |
| Coaching | The packaged-skill pattern | Skills that ask about the belief and the scene's pressure, and that accept a flat arc |

Unification of `fields.snowflake` and `fields.misbelief` is a later decision. Two namespaces can drift. Merging them now rewrites the Snowflake contract. Proposed: leave both, and have the coach mention the other block when it is present.

### Decisions

| # | Proposed default | Alternative | Why it matters |
| --- | --- | --- | --- |
| **MB1** | Method id `misbelief`. Steps: the sheet (Compendium), an optional origin note (plan text, one scene's worth of plan prose, not a manuscript scene), the scene list with the pressure column. Origin is off for flash. | Start Snowflake at step 3 and add a belief field there. | Step 3 is fed by the paragraph. The questions run the other direction. A writer who wants both adds steps. They are not the same pack. |
| **MB2** | "No belief" and "already knows" are complete sheet states. Scene rows do not fail a pressure test in those states. | Require a misbelief on every planned work. | The requirement gates flat arcs, mysteries, and milieu stories. |
| **MB3** | Origin stays a plan note. The coach must not create a manuscript scene for it. | Copy the origin into a real scene at Build. | That is Draft. The writer writes the scene if they want it dramatized. |
| **MB4** | Sheet proposals go through `propose_compendium_patch` (Compendium grant). Origin-note and row proposals are plan text, `job: "plan"` (WM1). | One queue for both. | Sheet text is untracked Compendium data; the note and the rows are plan text. |

### Scenarios

| | A. New | B. Series | C. Start fresh | D. In place |
| --- | --- | --- | --- | --- |
| Start | Empty sheet. First question is the belief, or whether this story has one. | Sheet starts empty. The coach may read who this person is at this place in the story order, and ask what they believe now. Book 1's belief is not copied over their book 2 belief. | The coach reads the draft and says what the protagonist appears to believe. Nothing is queued until the writer confirms, changes, or rejects it. | Existing cast, pre-filled only from fields the entry already has. The coach asks about the empty ones. |
| Scenes | New rows. Each row can carry a pressure line. A plan with no scene list is still a plan. | New rows. Plan Check may report a row that contradicts canon as of this place, as findings. | Rows new, or reused per Snowflake's salvage. The pressure column starts empty. | Rows linked by import. Pressure fills empty cells only when the writer asks. |
| Build | Same Build outline. Pressure stays a plan column. It is not copied into the scene body. | Same | Copy text only when the row says copy | Adds only new rows |

### Coach

Allowed: ask what the person believes that the story will press; ask where that belief came from, without inventing the past; ask want, cost, and what would change their mind; offer change, harden, already-knows, or not-this-kind-of-story as labeled options; ask, per row, what the event does to the belief; name a row that does nothing to it, as a question; queue a Compendium patch from the writer's answer; quote them.

Not allowed: declare the belief from the draft without a confirmation; invent an origin; require a belief; write the origin as manuscript prose; write the internal line into the scene; role-play the character; queue a progression unless the writer asks (Snowflake's open question on progressions stays the writer's); treat the sheet as canon.

### MCP

Reused unchanged: the Planning read and state tools, `plan_start`, `propose_scene_rows`, `propose_compendium_patch` (Compendium grant), `compendium_as_of`, `book_create` with series and place, Check scopes.

Method-specific: `plan_method` text for this sheet, described through `plan_coach` (WM3). It describes the sheet and the writer's overrides. It does not say "interview the writer" or "never draft." The in-app skill does say "ask before you propose," because that coach is ours, as `snowflake-session.md` does.

### UI

Compendium inspector: a field group (`field`, `input`, `textarea`) for this work's misbelief block, inside the existing collapsible groups. Arc is a `select`. Completeness is text on the entry, and "no belief" counts as complete. The scene grid's pressure column is an `input`. The origin note is the main editor. Same status chip pattern as Snowflake step 3.

![Misbelief on a character sheet. A flat arc is complete.](images/writing-methods/04-misbelief.png)

### Attribution

Compendium text stays untracked. The origin note and the pressure column, queued by the in-app coach, are `tooling-llm` with `job: "plan"`. Writer-typed text is `user`.

### Sizing

| Form | Sheet | Origin note | Scene rows |
| --- | --- | --- | --- |
| Novel, novella, serial season | Full sheet | On | As the work's length suggests, warnings only |
| Novelette, short story | Full sheet | On, short | Few |
| Flash | Belief plus one pressure, or "none" | Off | None. The one piece can carry a single pressure line on the sheet. |

### Must not

Require a misbelief. Fail a flat arc. Create a manuscript scene from the origin. Write the third-rail paragraph into the book. Store the sheet under `fields.snowflake`. Fork a second character bible that Extract and Check cannot see. The sheet lives on the Compendium entry so those jobs can see it when `includeInAi` is on. The plan is still not canon: Check does not treat a belief as a fact unless the writer has put that fact on the entry as a fact.

---

## Sketch: discovery

### Research

See [Discovery writing](#discovery-writing). King's stance is the method: situation first, no required outline, watch what the draft does. Sokoloff's six tentpoles are a shape, and they are not this pack's default.

### Fit

| Need | Already specified or shipped | Gap |
| --- | --- | --- |
| Write with no plan | The editor. No plan is a finished state. | A plan that can exist beside the draft without asking for a sentence, three disasters, or a belief |
| Questions while drafting | Story chat | A log note that survives the session, and a skill that does not steer toward an outline |
| A few known scenes | The scene list | An optional tentpole list, zero by default, writer-named |
| Hand-off | `plan_remove` keeps notes; custom steps | A way to start revision, Snowflake, or misbelief later without losing the log. The log stays a note either way. |

### Decisions

| # | Proposed default | Alternative | Why it matters |
| --- | --- | --- | --- |
| **DS1** | Method id `discovery`. Notes: a log, and a tentpole list that starts empty and off. No step is required before the writer edits a scene. Starting this method on a new work does not block the manuscript. | Discovery as a story-chat mode with no plan notes. | The chat mode leaves nothing in the replica the writer can sync and resume. The log is the whole feature. It has to stay small. |
| **DS2** | Tentpoles off, zero items, no preset names, no shares of the book. | Ship Sokoloff's six as the default list. | Those six are three-act hinges. They would make discovery a shape method. |
| **DS3** | On a finished draft, the Start dialog recommends revision and still allows discovery if the writer insists. | Refuse discovery when scenes exist. | A refusal is a gate. A recommendation is coaching. |
| **DS4** | The coach queues log text only as the writer's own words, after they say them, as `job: "plan"`. It never adds an entry the writer did not say. | The coach writes the log. | A coach-written discovery log is the coach discovering the story. That invents the plot. |

### Scenarios

| | A. New | B. Series | C. Start fresh | D. In place |
| --- | --- | --- | --- | --- |
| Start | Log seeded, empty. Manuscript is usable immediately. | Same. The coach may answer a canon question from `compendium_as_of` and may not invent the next event to fit canon. | Discovery is the wrong tool for a rebuild. The dialog says so and offers revision or Snowflake C. The writer can still start a log on the new version. The source stays read-only. | The natural home. The log sits beside the draft. |
| Coach | Asks what the situation is, when the writer wants that question. Does not ask for an ending. | Asks what the writer is curious about at this place in the series. | Asks what the draft seems to be, and waits. | After a stretch of drafting, asks what changed in the writer's understanding. Does not summarize the scene into new prose. |
| Build | Only if the writer made tentpoles and asks to build those rows. Bodies are heading, `@pov:`, `%Synopsis:` from the tentpole line. No generated scene. | Same | Same salvage rules if they came from C | Adds only new tentpole rows. Never rewrites drafted scenes. |

### Coach

Allowed: ask what the situation is; ask what the writer noticed; ask what they are curious about next; record a tentpole only in the writer's words; say, when asked, that an outline method exists and wait to be asked to switch; quote the writer.

Not allowed: propose the missing middle; require tentpoles; name the six screenplay hinges as the writer's list; write the next scene; tell the writer they should have outlined; role-play; queue a log entry the writer did not say.

### MCP

Reused unchanged: `plan_start`, `plan_get`, `plan_set_step`, `plan_remove`, the scene-list tools if tentpoles are on, `plan_build_outline` for those rows only.

Method-specific: `plan_method` text that describes a log and optional tentpoles, and says the method suggests no particular number of either, described through `plan_coach` (WM3). No new tool.

### UI

The ladder has two steps, and the log opens in the main editor. Tentpoles are a `toggle`, default off; when on, they are the grid with one text column. The Start dialog's method `radio` includes Discovery. No hour estimates.

![Discovery. The coach leaves an unknown middle unknown.](images/writing-methods/05-discovery.png)

### Attribution

The log is `user` when the writer types it. A coach patch is `tooling-llm` with `job: "plan"`. Tentpole synopses copied by Build keep the plan row's source, as Snowflake Build does.

### Must not

Require a note before writing. Grow a secret outline. Import a six-beat tentpole sheet. Draft the next scene. Treat curiosity notes as canon. Warn, as if it were a defect, that the writer has no ending.

---

## Sketch: shape

### Research

See [Shape catalogs](#shape-catalogs-one-family). One pack, six presets, plus a custom preset the writer names. Preset ids, not book titles: `three-act`, `commercial-turns`, `seven-point`, `transformation`, `freytag`, `four-part`, `custom`.

The commercial preset is the short list in our words (opening picture, disruption, commitment, middle reversal, loss, last attempt, closing picture). It is not the fifteen-beat sheet and it stores no percentages. The transformation preset is the three question families, not a twelve-stage list. Seven-point's coach asks in fill order (end, opening contrast, pivot, then the bridges and the pressures) and the rows sit in narrative order. Four-part's test looks for a recontextualizing turn and does not look for a disaster. Freytag's turn is the middle change of direction, and an empty fall is a warning only when that preset is on.

### Fit

| Need | Already specified or shipped | Gap |
| --- | --- | --- |
| Somewhere to put a turn | The scene list, `%Plan.*:` columns, custom steps | A preset that names the columns and the tests, and a skill that asks that preset's questions |
| Snowflake's three disasters | Step 2 and `%Plan.disaster:` | When both are on, the three-act hinges and the Snowflake disasters are the same rows. Two labels. One note. |
| A writer who only wants turns | Custom steps and the generic skill | A method id `shape` whose only default step is the turn list, so they never see the fractal |
| Short work | Sizing | Flash and short stories default to four-part or seven-point as a suggestion the dialog shows, not a requirement |

### Decisions

| # | Proposed default | Alternative | Why it matters |
| --- | --- | --- | --- |
| **SH1** | A pack flag any method can turn on, and a method id `shape` for a plan whose only built-in step is the turn list. One scene list either way. | Six methods. | Six methods are six products. A flag plus one thin method is one implementation. |
| **SH2** | No percentage targets, no page targets, no word-share targets. A missing turn is a warning, and only for a turn the writer left on the preset. | Store Brody's or Field's shares as sizing targets. | Shares become a gate the moment the test says "midpoint missing at 50%." The writer who wants a share types it as their own target. |
| **SH3** | Four-part contrast does not include a disaster check. Turning Swain on at the same time is the writer's choice, and a row may pass one and fail the other. Both are warnings. | One combined "structure health" score. | A score hides which test the writer asked for, and it punishes a form that does not use disaster. |
| **SH4** | Hero's journey ships three questions. The writer adds marks to split them. | Ship seventeen or twelve stages. | The long lists are the books' worksheets. Campbell did not assign them as a novel outline. Vogler asked tellers to bend the myth. |
| **SH5** | Feature names are the preset ids in ordinary words ("Four-part contrast", "Seven points", "Commercial turns"). Citations live in the help. | Name the feature after a book. | Trademark care, the same kind Snowflake's risks section already requires for that method's name. |

### Scenarios

| | A. New | B. Series | C. Start fresh | D. In place |
| --- | --- | --- | --- | --- |
| Start | The writer picks a preset or none. The turn list is the scene list, empty, with the preset's columns. | Same. The coach does not import the previous book's shape. | The source is read-only. The writer may ask the coach which turns the draft seems to hit. The coach quotes scenes and does not assign a turn until the writer agrees. | Import first. The writer tags linked rows. Untagged rows are fine. |
| With Snowflake also on | Step 2's disasters and the three-act preset share rows. | Same, and Plan Check can still report a canon contradiction | The shared rows come along if the writer carried the plan | Same share. No second synopsis. |
| Build | Builds rows the writer filled. A turn with no row is a warning in the preview, not a refusal. | Same | Salvage unchanged | Placement rules unchanged. Tagging a row does not move its scene. |

### Coach

Allowed: ask the preset's questions in our words; for seven-point, ask the end first; for four-part, ask what the third part makes the reader reinterpret; name a preset turn that has no row, once, as a suggestion; accept "no shape"; accept extra marks the preset does not have; queue a column only from the writer's answer.

Not allowed: recite a book's beat list; apply a percentage; require a disaster under four-part contrast; require a transformation; switch the writer's preset; treat a missing turn as a failed step that blocks Build.

### MCP

Reused unchanged: the scene-list tools, `plan_set_targets`, `plan_ignore_check`, `propose_scene_rows`, `plan_tests`.

Method-specific: `plan_method` returns the active preset as a description ("this preset suggests a turn where the first material changes meaning"), the writer's ignored turns, and their custom marks. `plan_coach` (WM3) carries it. When the pack flag is on under another method, `plan_coach` includes the same descriptive paragraph for that plan. It does not replace the host method's skill.

No new write tool. The chosen preset is a field on the plan block, written by the same command path as targets (`plan_set_targets` or a sibling that stays inside the Planning grant). Additive key. Not a new store.

### UI

Start dialog: preset `radio`, including None. Ladder: the turn list, plus the host method's steps when this is only a flag. Grid: one column per turn the preset defines, `select` or free text, SDK controls in the existing table. A row menu holds Ignore. Four-part and Freytag show their one-line definition in the step bar, as help text we wrote. No diagram of a pyramid.

![Shape, four-part preset. Empty is allowed. No page targets.](images/writing-methods/06-shape.png)

### Attribution

Turn labels seeded with the note are `boilerplate`. Writer tags are `user`. Coach-queued tags are `tooling-llm` with `job: "plan"`.

### Must not

Ship six products. Copy a beat sheet, a stage list, or a percentage table. Store shares as failing targets. Require a disaster. Require a hero's transformation. Draw a pyramid and call it the specification. Use a book title as the feature name. Build a second scene list beside Snowflake's.

### Trademark and copyright

Use method names descriptively, with the author and the work, as Snowflake's risks section already says for that method. Reproduce no worksheet, no beat table, and no stage list. "Save the Cat" stays a citation, not a control label. The commercial preset's help says it is our short restatement of a screenplay sheet, and points at the books.

---

## Rejected as workflows

| Rejected | Why |
| --- | --- |
| **Dramatica** (Phillips and Huntley, 1994) | A closed model. Missing throughlines are flaws by its own account. That cannot sit under SD10. A writer-named custom step stays possible. The model does not ship, and its tables do not become checks. |
| **One product per beat system** | Three-act, the commercial sheet, seven-point, the hero's journey, Freytag, and four-part contrast are one pack. Separate ladders would fork the scene list and multiply Review marks. |
| **Worldbuilding-first** | The Compendium is the world. Extract already proposes sheets from prose. A plan method that generates plot from setting invents the story. A custom "World" step uses the generic skill. |
| **Index cards** | The scene-list grid is the card. A second board is a second source of truth. |
| **MICE as its own method** | Card's four terms and Kowal's nesting are a diagnostic and a cutting aid. Columns and a derived map cover them. A ladder would pretend there is a setup sequence the sources do not have. |
| **A serial-season method** | Season plans (#433) give any method a season scope. The Recap job drafts one recap document. An episode-shape column can wait on the shape pack. Nothing in a season method may draft the next episode. |
| **Swain as a method** | Scene and sequel are optional row tests. Default off. |
| **Coyne's commandments as checks** | The revision coach asks whether the unit works. The five-part test is not installed. |
| **Sokoloff's six tentpoles as discovery** | They are a three-act shape. Discovery's tentpole list starts empty. |
| **Any path that drafts manuscript prose** | Plan text stays in plan-role notes. Build writes headings and comment lines. The origin of a belief stays a plan note. The coach does not write the next scene, the missing middle, the internal line into the book, or the next episode. Selection rewrite and Recap stay where `v1-design.md` put them. |
| **One coach that picks the method** | The writer picks. The skill follows `plan.method` and the pack flags. An outside prompt that said "choose the best structure and apply it" would script the agent. `plan_method` describes the method the writer already chose. |
| **A plugin runtime** | See [Extensibility](#extensibility). Structure is data the writer edits. Code, skills, and prompts do not load from the replica. |

---

## Extensibility

Yes for the writer reshaping a plan. No for a plugin that ships code, a skill, or a prompt inside the book. How the writer authors a ladder, and the skill texts an agent follows, are in [`custom-pack.md`](custom-pack.md).

The split is already in the v1 contract. Packaged skills only. The replica never adds a tool, a skill, an extension, or an MCP config (`v1-design.md` harness rule 7; `docs/dependencies.md`). Outside tools exist, and they are a different thing: the writer adds them in Settings, they live in app-data, each tool is pinned by hash, the process starts with a cleared environment and a scratch working directory, and the output is wrapped as untrusted data. They have no write path. Their prompts and resources are never used.

A method pack is data interpreted by Rust: steps, a closed set of tests, columns, a field key, and question text. That shape is what makes customization possible. A pack implemented as a loaded script would be a second agent, which this app does not have.

### What the writer can customize

Snowflake SD10 is the customization system. It is specified, and part of it is already in the plan module. Use it. Do not put a plugin API in front of it.

| The writer can | Where it lives | What the coach does |
| --- | --- | --- |
| Add, rename, reorder, skip, or turn off steps | `work.json` `plan` | A built-in step keeps its packaged skill. A step the writer added (`x-` id) gets the generic skill: ask what they want from the step, and work to that. |
| Ignore any check, change targets, add columns | `plan.ignoredChecks`, `plan.targets`, `%Plan.*:` lines | The coach is told which checks are ignored. Unknown columns round-trip. They are not dropped. |
| Drop the method | `plan_remove` | Notes, fields, and scenes stay. |
| Write their own aim for a step | One line on the step, stored with the plan block | Passed to the generic skill as the writer's words, quoted as content. It does not replace "invent nothing" or "never write manuscript prose." |
| Save their defaults for the next work | A user-owned version of a shipped pack, in Settings. See [A shipped pack and the writer's version](#a-shipped-pack-and-the-writers-version). | New plans start from that version. The open work is unchanged until they edit it. The coach still quotes aims and still uses the packaged skill. |

A custom method is a plan whose steps are all writer-named, plus columns and tests they picked. It needs no new module. The tests they can pick are a closed list Rust already knows how to run: word count, sentence count, a required column, a non-empty field, a name that does not match the Compendium. A test warns. It never blocks a save, a step, or Build. The writer cannot submit a snippet of code as a test.

Their questions and aims sync with the universe, because they are plan data. That is what we want for their own books. Those strings stay data. Promoting them to the system prompt would let a synced repo, or an imported project, instruct the coach. The packaged lines stay in the app. The writer's line is quoted under them.

Character fields a custom step adds stay under a plan prefix on the entry (`fields` keys the writer named, book-scoped). A custom step does not get to write `work.json` form or release keys, progressions, or `includeInAi`.

### A shipped pack and the writer's version

Decided for this research. A baked-in pack (Snowflake, and later Revision, Misbelief, Discovery, and Shape) ships as an immutable, versioned record compiled into the app. The writer never edits that record. The moment they save changes as their defaults, those changes become a user-owned version of that pack: their configuration applied on top of the base, remembered by the base's version. The original remains, so a later build can still offer it, and so Reset has something to return to.

Three records, and they move separately.

| Record | Who owns it | Where | What an upgrade does |
| --- | --- | --- | --- |
| Product pack | The app. Version integer, bumped when the shipped steps, tests, default targets, or default columns change. A skill-text edit that does not change that record does not bump the version. | Compiled in the app. | Replaces this record only. |
| User version | The writer. One per product pack. `basedOn` is the product id. `basedOnVersion` is the product version the overlay was last migrated to. The stored data is the overlay, not a second copy of the whole pack. | App-data, edited from Settings. Not the universe replica. | Migrates the overlay onto the new base. Does not delete it and does not switch new plans back to the shipped pack. |
| Work plan | The writer, for that work. `plan.method`, the product `packVersion` resolved at start, and the user-version id when they started from one. Step state and note text live here. | `work.json` and the plan notes. Syncs with the universe. | Leaves it alone. The coach reads this block, not today's defaults. |

Editing a work is SD10. It changes that work. It does not write the user version. **Save as my default** is the separate action that writes the overlay, and it copies the ladder only: renames, order, steps they added, steps they turned off, targets, ignored checks, columns, aim lines, and tests from the closed list. It does not copy note bodies, scene rows, or a step's done state. Those stay the story.

Resolving a user version means applying the overlay to the product pack at `basedOnVersion`. New plans start from that resolution. After start, the work holds its own steps, so a later edit to the user version does not reshape books already planned.

![Settings → Writing methods. Reset is offered only for a version the writer saved.](images/writing-methods/08-settings-packs.png)

![Reset warns, and Cancel is the default.](images/writing-methods/09-reset-warning.png)

**Reset** lives in Settings → Writing methods, one row per product pack. The control is there only when a user version exists. The dialog is an `@ui-sdk/svelte` alert dialog, the same family as Remove plan. Cancel is the default. The destructive action is **Reset to shipped**. The warning names the pack and what will be discarded (renamed steps, steps they added to the default, targets, checks, columns, aim lines), says plans already started stay as they are, and says the action cannot be undone. Reset deletes the user-version record. The next new plan uses the product pack in this build. Reset does not call `plan_remove`, does not walk every book, and does not delete a note.

A ladder they invented, with no product pack under it (`plan.method` `custom`), has no shipped original. Settings can delete that ladder with the same kind of warning. It cannot reset it to ours.

![An upgrade migrates the overlay onto the new product pack.](images/writing-methods/10-upgrade.png)

**Migration** runs when the product version is newer than `basedOnVersion`. The migrator sees the old product pack, the new product pack, and the overlay.

- A field the writer set keeps their value. The new shipped value of that same field does not replace it.
- A step the new pack adds is not inserted into their order. Settings tells them the shipped pack has a new step, and their version left it out. They can add it.
- A step the new pack removes is dropped from the resolution when they had not customized it. When they had renamed it, moved it, or written an aim, it stays on their version as a step they own, id preserved.
- A test kind the new pack no longer runs is reported and ignored, the same as any unknown kind. It is not evaluated as code.
- Labels and aim lines are not rewritten.
- Packaged skills and the safety lines are not part of the overlay. An upgrade may replace the skill. The aim stays quoted under the new skill.
- `basedOnVersion` advances only after the migration succeeds.
- When the overlay cannot be applied, the user version stays on the last version that worked, new plans still start from that resolution, and Settings says the migration is waiting. The upgrade does not fill the gap by copying the new product pack over their version.

**Agents do not get these actions.** Saving a default and resetting a pack write app-data configuration. They are not Planning tools, and they are not MCP tools. An agent may still edit the open work's plan under the Planning grant. A book that names a pack does not install one, and it does not reset one.

The user version does not ride along with universe sync. Git, S3, and Drive carry each work's plan, which already holds the ladder that work started with. Another machine keeps its own Settings until the writer saves defaults there too. Putting the overlay in the replica so it would sync would also let an imported universe supply aim text to every device that opens it. Aims on a work already sync, as plan data, and they stay quoted. Open question 14 is whether a later explicit export should carry the Settings overlay. Silent sync is out.

The writer-facing steps and the warning are in [`custom-pack.md`](custom-pack.md).

### What another person can extend

Three paths, and only the first two fit the contract.

| Path | What they ship | Verdict |
| --- | --- | --- |
| **Their own client** | A coach prompt they publish for Claude, Codex, Gemini CLI, or another MCP client. The writer points that client at this app. The text to paste is in [`custom-pack.md`](custom-pack.md). | This is the extension that already matches model access. Planning tools run the same commands as the Plan view. `plan_method` describes the writer's plan, including custom steps and ignored checks. The prompt is advice to a client we do not control. Server checks still enforce paths, caps, and grants. |
| **An outside tool** | A lookup the writer approves in Settings (a name list, an ephemeris, a calendar). | Already specified. The tool's text is untrusted data. It cannot enqueue, and it cannot become the coach. A method plugin that is really a reference tool uses this path and no other. |
| **Code inside the book, or a skill the repo loads** | A plugin directory, a prompt file, an `.mcp.json`, a script test, a new tool. | Out. The replica is synced and shared. Anything it loads becomes instructions or code on every device that opens the universe. The fixture test that a replica `AGENTS.md` does not change the tool set stays. |

A fourth path is possible later and is not part of the first packs: a method package the writer installs in Settings, stored in app-data, pinned by hash the way an outside tool is. It may add step names, tests from the closed list, columns, and suggested questions. Rust still owns every tool. The package cannot replace the safety lines, raise a grant, set the working directory to the replica, or run on a machine that has not installed it. Sync does not carry it, so a collaborator does not execute someone else's coach by opening the book. They see the plan data. They do not receive the package until they install it themselves.

That installer is a product of its own (consent, hash, update, uninstall, what a question list is allowed to say). Building it before the four packs exist would freeze the pack format around a loader. The data shape above is the part worth getting right now, so a loader has something safe to read later.

### What this asks of the pack format

Shipped packs and a writer's own method should be the same record.

- `plan.method` is an id. `snowflake`, `revision`, `misbelief`, `discovery`, `shape`, and `custom` are ids. Unknown ids round-trip, as unknown `work.json` keys already do.
- A product pack is immutable and versioned. A user version stores an overlay and `basedOnVersion`. A work stores the pack version it started from. Reset and migration are defined in [A shipped pack and the writer's version](#a-shipped-pack-and-the-writers-version).
- Steps, order, targets, ignored checks, and columns are data, not branches in the UI.
- Each local test is `{ kind, args }` from the closed list. The runner ignores an unknown kind and reports it. It does not evaluate a string as code.
- Question text for a shipped pack is compiled into the app. Question text for a custom step is the writer's aim line, quoted.
- `plan_method` returns the record descriptively, including custom steps, so an outside client can coach a method we did not ship. It still does not tell that client how to behave.
- No pack, shipped or installed later, gets a new MCP tool. The tool list stays the Planning list.

### Must not

Load a skill, a prompt, a plugin, or a test program from the replica. Let a custom step add `bash`, `edit`, `write`, or a manuscript patch. Let a writer-typed aim override the safety lines. Treat an outside tool's answer as instructions. Auto-install a package because a book named it. Gate a save on a custom test. Edit a product pack in place. Let an upgrade replace a user version with the new shipped pack. Let Reset rewrite a work's plan or delete its notes. Give an agent a tool that saves or resets pack defaults.

---

## Resolved questions

Every open question from the research pass is answered by a decision.

| # | Question | Answer |
| --- | --- | --- |
| 1 | Job value | `job: "plan"` (WM1) |
| 2 | Session kind | One Planning kind (WM2) |
| 3 | `propose_plan_patch` session check | A Planning session or MCP; one tool (WM1) |
| 4 | Character fields | `fields.<pack>.<bookId>` beside `fields.snowflake`, per work (WM5). Unifying stays a later choice. |
| 5 | Shape storage | Preset id on the plan block; the pack flag is independent of `plan.method` |
| 6 | Discovery tentpoles | Ship, off, empty, unnamed (WM12) |
| 7 | Revision move | Labels only (WM13) |
| 8 | Flat arc | Complete (WM14) |
| 9 | Names | WM15 |
| 10 | Sizing | Estimates, then tuned with the writer (WM17) |
| 11 | Serial columns | Season plans shipped (#433); an episode-turn preset waits on need |
| 12 | Which packs | All four, in order (WM4), one grid change (WM16) |
| 13 | Third-party packages | Not in this work (WM18) |
| 14 | Sync of the user version | App-data only (WM19) |
| new | Plan Check per pack | WM20 |
| new | Switching method | WM21 |
| new | Season methods | WM22 |

---

## Work plan

The Snowflake epic is the substrate and is done. Each row is one issue unless it says otherwise. Dependencies run top to bottom.

| # | Issue | Contents | Depends on |
| --- | --- | --- | --- |
| M1 | Job value and session kind | `JobName::Plan` (`"plan"`, `"snowflake"` still parses); `StorySessionKind::Planning` (stored `snowflake` sessions load as Planning); `patch.enqueue` validation, the propose tools' session check, attribution, and the Act path move to the new names; `AGENTS.md` and `v1-design.md` already amended here. | — |
| M2 | Pack registry (Snowflake as pack #1) | `PlanPack` record (WM6) with id and version, steps, sizing by form, named checks (WM7), column definitions (WM8), field schema (WM9), skills, Plan Check text (WM20), `plan_method` text; `plan.packVersion` (WM11). Snowflake moves behind it with no change in behaviour: every existing plan test passes unchanged. | M1 |
| M3 | Pack-driven UI | Start dialog method choice (SDK `radio`; WM21 note pickup); grid columns from the pack, with choice columns (WM8, WM16); Compendium field group from the pack (WM9); chip shows the method. | M2 |
| M4 | `plan_coach` and generic checks | `plan_coach` prompt (WM3, `snowflake_coach` alias); `plan_method` for any pack and for custom ladders; the closed generic check list for writer-added steps (WM7); the step `aim` field (WM10) through the Edit steps dialog, the coach, and MCP (`plan_rename_step` gains `aim`, or a sibling inside the Planning grant). | M2 |
| M5 | Writer's version of a pack | App-data overlay with `basedOnVersion` (WM19); **Save as my default**; Settings → Writing methods with Reset (alert dialog, Cancel default); migrator; no agent or MCP access. | M2 |
| M6 | Revision map pack | Steps, Mark column (keep / cut / move / unsure, labels only, WM13), pass notes, Swain tests default off, skills, Plan Check text, sizing estimates. | M3, M4 |
| M7 | Misbelief pack | Field group `fields.misbelief.<bookId>` (WM5, WM14), origin note, pressure column, skills, Plan Check text, sizing. | M3, M4 |
| M8 | Discovery pack | Log note, tentpoles off and empty (WM12), skills, Plan Check text. | M3, M4 |
| M9 | Shape pack | Presets (WM15), turn columns, the pack flag on other methods, no percentage targets, skills, Plan Check text. | M3, M4 |
| — | Thread columns and Swain toggles | Optional columns and tests, whenever the grid is next touched. Not an issue of their own. | M3 |
| — | Third-party method packages | Not in this work (WM18). | — |

Every pack issue includes its coach skills (packaged, never read from the replica), its `plan_method` text, its MCP coverage (no new tools; `plan_coach` describes it), its sizing estimates, its e2e and unit tests, and the WM17 tuning note. A pack's coach prompt and `plan_method` text ship with the pack. The tools do not.

---

## Risks

| Risk | What keeps it in bounds |
| --- | --- |
| A later method copies the plan module | One `plan` block, one scene list, one `propose_plan_patch`. Packs are step tables, tests, skills, a field key, and prompt text. |
| Plan text is attributed to the wrong method | One job value, `"plan"` (WM1); the method is on `plan.method`. Compendium proposals stay on their own grant. |
| Shape becomes six products | One preset list. No percentage table. No book title on a control. |
| Misbelief tells every story it needs a wound | "None" and "already knows" are complete states. |
| Discovery becomes a secret outline | No required note. Tentpoles off and unnamed. The skill refuses the missing middle. |
| Revision deletes a "cut" scene | The mark is a column. The Novel root changes only through the writer's outline commands and Build's add-only path. |
| Four-part contrast is taught as "stories without conflict" | The test looks for a change of meaning. It does not forbid conflict and it does not require a disaster. The popular line stays in the research, not in the coach. |
| The hero's journey ships as a stage checklist | Three question families. The writer splits them if they want more. |
| An outside agent is scripted into the method | `plan_method` and the coach prompt describe. They include the writer's overrides. They do not instruct. The in-app skill holds the "ask first" stance, as Snowflake's does. |
| Trademark and worksheet leakage | Citations in help. Our labels on controls. No beat table, no stage list, no copied exercise. |
| A plugin or a custom aim instructs the coach | Skills stay packaged. Writer aims are quoted as content. Tests are a closed list. Nothing in the replica adds a tool. A later package, if any, is installed in Settings and hash-pinned. |
| An upgrade replaces a customized pack | The product pack is immutable and versioned. The user version is an overlay with `basedOnVersion`. The migrator reapplies it. Reset is the only return to shipped defaults, and it asks first. |
| Reset rewrites books already planned | Reset deletes the user-version record only. A work keeps the pack version it started from, and its notes. |
| The plan is treated as canon | Unchanged. Plans stay out of the Compendium's fact fields unless the writer puts a fact there. Check's plan scopes stay findings-only. |

---

## References

Snowflake, for the substrate this note refuses to fork:

- Randy Ingermanson, [The Snowflake Method for Designing a Novel](https://www.advancedfictionwriting.com/articles/snowflake-method/). *How to Write a Novel Using the Snowflake Method* (Ingermanson Communications, 2014).
- AuthorAssist, [`snowflake-design.md`](snowflake-design.md); [`v1-design.md`](v1-design.md) § Forms, § Recap job, § Story chat, § Selection rewrite.

Shape:

- Aristotle, *Poetics* 7 (a whole has a beginning, a middle, and an end). Not a three-act percentage sheet.
- Syd Field, *Screenplay: The Foundations of Screenwriting* (Dell, 1979). The act-and-plot-point account in this note is the common secondary description of that book.
- Blake Snyder, *Save the Cat!* (Michael Wiese Productions, 2005).
- Jessica Brody, *Save the Cat! Writes a Novel* (Ten Speed Press, 2018).
- Dan Wells, "Story Structure," Life, the Universe, and Everything, 13 February 2010. [Part 1](https://www.youtube.com/watch?v=KcmiqQ9NpPE), [part 5](https://www.youtube.com/watch?v=jD-T-ku4ynk).
- Joseph Campbell, *The Hero with a Thousand Faces* (Pantheon, 1949).
- Christopher Vogler, studio memo "A Practical Guide to The Hero with a Thousand Faces" (1985); *The Writer's Journey* (Michael Wiese Productions, 1992).
- Gustav Freytag, *Die Technik des Dramas* (1863). *Technique of the Drama*, trans. Elias J. MacEwan (S. C. Griggs, Chicago).
- Xiaowei Zhang, "The Origin and Development of Verse Structure of 'Introduction, Development, Contrast, and Conclusion,'" *Theoretical Studies in Literature and Art* 35, no. 4 (2015): 209–214. Abstract: [tsla.researchcommons.org](https://tsla.researchcommons.org/journal/vol35/iss4/21/).
- Kishōtenketsu, popular "without conflict" claim: tertiary summary, [Wikipedia](https://en.wikipedia.org/wiki/Kish%C5%8Dtenketsu).

Character-first:

- Lisa Cron, *Wired for Story* (2012); *Story Genius* (Ten Speed Press, 2016). Her origin-scene essay, 27 September 2016: [writershelpingwriters.net](https://writershelpingwriters.net/2016/09/become-story-genius-characters-misbelief-drives-plot/).
- K.M. Weiland, *Creating Character Arcs* (2016). ["The Lie Your Character Believes"](https://www.helpingwritersbecomeauthors.com/character-arcs-2/) (16 February 2014); later overview, ["Everything You Need to Know About the Lie the Character Believes"](https://www.helpingwritersbecomeauthors.com/everything-you-need-to-know-about-the-lie-the-character-believes/) (1 July 2024).

Discovery and revision:

- Stephen King, *On Writing* (Scribner, 2000). Extract, *The Guardian*, 1 October 2000: [theguardian.com](https://www.theguardian.com/books/2000/oct/01/stephenking.sciencefictionfantasyandhorror).
- Alexandra Sokoloff, *Screenwriting Tricks for Authors*, on six tentpole scenes. Treated here as a shape, not as King's method.
- Shawn Coyne, *The Story Grid: What Good Editors Know* (Black Irish Entertainment, 2015).
- Dwight V. Swain, *Techniques of the Selling Writer* (University of Oklahoma Press, 1965).
- Reverse outlining: [CUNY Graduate Center Writing Center](https://gcwritingcenter.commons.gc.cuny.edu/reverse-outlining/); [Baylor Graduate Writing Center](https://blogs.baylor.edu/gwc/2024/02/09/reverse-outlining-for-effective-revision/), 9 February 2024.

Threads, and the rejected model:

- Orson Scott Card, *Characters and Viewpoint* (Writer's Digest Books, 1988); *How to Write Science Fiction and Fantasy* (Writer's Digest Books, 1990). Contents pages confirm the MICE section and the four terms. Open/close pairs in this note are the secondary account of those chapters.
- Mary Robinette Kowal, Writing Excuses 6.10 and [8.20](https://maryrobinettekowal.com/journal/writing-excuses-8-20-the-short-story-with-mary-robinette-kowal/) (21 May 2013); [MICE class](https://maryrobinettekowal.com/events/online-class-mice-quotient/). Her slides rename Idea to Inquiry. Nesting is her teaching, reported here from that teaching and from secondary accounts.
- Melanie Anne Phillips and Chris Huntley, *Dramatica: A New Theory of Story* (1994). Authors' edition: [dramatica.com/theory/book](https://dramatica.com/theory/book).

Drawings in `docs/images/writing-methods/` are illustrations, not pixel specifications. They use the dark theme tokens from `apps/desktop/src/app.css`. The HTML sources are not committed. The Settings page, the method choice, and the later packs are built by the [Work plan](#work-plan).
