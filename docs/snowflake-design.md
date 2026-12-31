# Snowflake planning: design

| Field | Value |
| --- | --- |
| **Title** | Snowflake planning (guided novel setup) |
| **Date** | 2026-12-03 |
| **Status** | Proposed. Not implemented. SD1 and the `work.json` rule change (SD5, SD11, SD12) were approved on 2026-12-03 and are in `AGENTS.md` and `v1-design.md`. The other decisions use their proposed defaults until the writer revisits them. |
| **Builds on** | [`v1-design.md`](v1-design.md): [Forms](v1-design.md#forms), [Story chat](v1-design.md#story-chat), [Assistant panel](v1-design.md#assistant-panel), [Harness](v1-design.md#harness-jobs-tools-sequences), [Compendium overlay](v1-design.md#compendium-overlay-compendiumtypeslugjson); [`addressing-ai.md`](addressing-ai.md) |

---

## Summary

AuthorAssist helps writers keep a book consistent with its canon. It does not yet help a plotter set a book up. This document adds a guided **Snowflake** workflow. The Snowflake method is Randy Ingermanson's ten-step way to grow one sentence into a full novel design. The workflow has five parts:

- **A Plan view in the Editor workspace.** It lists the ten steps and opens each step's note in the main editor.
- **Plan notes inside the book.** These are plain FileFormatSpec 1.5 NOTE documents in the book's Plot root. Character steps go to the Compendium instead.
- **A Snowflake session in the Assistant panel.** It runs a packaged coach skill for each step. The coach asks questions and checks the step against the method's own tests. It queues only what the writer said, through the existing patch queue.
- **Build outline.** This is a deterministic user action. It turns the step 8 scene list into chapters and scenes with headings, `@pov:` tags, and `%Synopsis:` lines. It writes no prose.
- **Review marks.** Ingermanson says going back is "inevitable", so the app supports it. When an earlier step changes, the later steps are marked Review. Nothing is ever locked.
- **Four scenarios** ([Scenarios](#scenarios)): **A**, a new work from scratch; **B**, a new work in a series (a sequel, a prequel, or a tie-in story placed anywhere in the story order); **C**, starting fresh from a work in progress, typically a pantsed draft, as a new version that reuses what the writer chooses; and **D**, planning a work in progress in place. A source work is only ever read.
- **Every form, not only novels.** Novellas, novelettes, short stories, and flash get the method sized to their length: fewer steps, fewer disasters, shorter synopses, and fewer scene rows. Tie-in stories plan against canon as it stands at their place in the series ([Every form](#every-form-sizing-the-method)).
- **Drivable over MCP.** Every action in the Plan view has an MCP tool that runs the same Rust command, under a new **Planning** grant group. An outside agent (Claude Code, Codex, Gemini CLI, …) can run any scenario end to end. Tool descriptions and the optional `snowflake_coach` prompt describe the method and the writer's choices; they do not script the agent ([MCP](#mcp-every-workflow-drivable-from-an-outside-agent)).
- **Export and sync.** All plan data lives in the replica, so Sync, backups, and universe export carry it. The Export window gains Plan notes and a Proposal preset ([Export and sync](#export-and-sync)).

**The method supports the writer and never binds them.** Steps, checks, targets, order, columns, and even the method itself are the writer's to change, skip, or drop. The app warns and suggests; it does not gate ([The writer is in charge](#the-writer-is-in-charge)).

Everything follows the existing contract. Rust writes the replica. The agent only enqueues. `work.json` form and release data stay user-only. Books stay valid 1.5 projects. Two contract rules change, both approved on 2026-12-03: an agent may queue *plan* text (SD1), and the `plan` keys of `work.json` may change through agent actions the writer's permission allows (SD5, SD11, SD12). `AGENTS.md` and `v1-design.md` carry both.

![Workflow overview](images/snowflake/06-flow.png)

---

## The Snowflake method (research)

Source: Randy Ingermanson, ["The Snowflake Method for Designing a Novel"](https://www.advancedfictionwriting.com/articles/snowflake-method/) (Advanced Fiction Writing). The method dates from 2002 and is expanded in his book *How to Write a Novel Using the Snowflake Method* (2014). Secondary summaries agree on the steps: [Reedsy](https://reedsy.com/blog/snowflake-method), [Plottr template](https://plottr.com/snowflake-method-project-template/), [Dabble](https://www.dabblewriter.com/articles/snowflake-method), [Scribophile](https://www.scribophile.com/academy/how-to-plot-a-story-using-the-snowflake-method).

The idea is fractal growth. Start with a small thing that works, then add detail in layers. Each layer is checked against the one before it.

| # | Step | Output | His time estimate | Tests the method itself states |
| --- | --- | --- | --- | --- |
| 1 | One-sentence summary | One sentence | "Take an hour." | "Fewer than 15 words." No character names ("a handicapped trapeze artist", not "Jane Doe"). Ties the big picture to the personal: the character with the most to lose, and what they want to win. Example: "A rogue physicist travels back in time to kill the apostle Paul." |
| 2 | One-paragraph summary | About five sentences | "Another hour." | One sentence for the setup, one for each of **three disasters**, and one for the ending. Each disaster takes about a quarter of the book. Disaster 1 may come from outside. Disasters 2 and 3 come from the hero's own attempts to "fix things". In three-act terms: end of act 1, the midpoint, and the end of act 2. |
| 3 | Character summaries | One page per major character | An hour each | Name; one-sentence storyline; **motivation** (abstract want); **goal** (concrete want); **conflict** (what blocks the goal); **epiphany** (what they learn and how they change); one-paragraph storyline. Revise steps 1 and 2 if a character shows you something new. |
| 4 | Expanded summary | About one page | "Several hours", up to a week | Each step 2 sentence becomes a paragraph. Every paragraph except the last ends in a disaster; the last tells the ending. Usable as a proposal synopsis. |
| 5 | Character synopses | One page per major character, half a page for minor ones | "A day or two" | Told from that character's point of view. |
| 6 | Four-page synopsis | About four pages | "A week" | Each step 4 paragraph becomes about a page. He warns that you will "definitely want to cycle back and fix things in the earlier steps." |
| 7 | Character charts | A full chart per character | "Another week" | Birthdate, description, history, motivation, goal, "etc." The key question: "how will this character change by the end of the novel?" |
| 8 | Scene spreadsheet | One row per scene; often "over 100 lines" | "A week" | Columns: POV character, a wide "what happens" column, optional expected pages. Chapter numbers are added later. |
| 9 | Scene narratives | A few paragraphs per scene; about 50 pages | "A week" | **Optional.** "I don't do this step anymore." Each scene needs its essential conflict. A scene without conflict gets conflict, or it is cut. |
| 10 | First draft | The novel | — | Design takes about 100 hours. With it, he estimates a solid draft in about 150 hours, against 500 for a wandering one. "The design documents are not fixed in concrete, they are a living set of documents." |

Three things the method insists on, which this design keeps:

1. **Going back is expected.** "It's always okay at any stage of the design process to go back and revise earlier stages. In fact, it's not just okay–it's inevitable."
2. **Imperfect is fine, and so is skipping.** "It doesn't have to be perfect." "The best one for you is the one that works for you." Step 9 is optional, and a writer may stop after any step.
3. **Character and plot steps take turns.** Steps 3, 5, and 7 are about characters. Steps 1, 2, 4, and 6 are about plot. Each pass feeds the next.

## Fit with AuthorAssist

| Method need | AuthorAssist already has | Gap this design fills |
| --- | --- | --- |
| Short planning documents the writer keeps editing | 1.5 NOTE documents, the CodeMirror editor, autosave | A home for plan notes, a seed, and a step ladder |
| Character sheets with structured fields | Compendium entries: a `.nwd` page and overlay `fields` | Snowflake fields, step-shaped headings, a completeness mark |
| A coach who asks questions and checks consistency | Story chat (editor, never a character), Workshop sessions, `compendium_as_of`, the patch queue | A Snowflake session kind, per-step packaged skills, a narrow `propose_plan_patch` |
| A scene spreadsheet, then real chapters | The outline, the board, `%Synopsis:`, `@pov:`, New chapter, New scene | A grid view of the scene-list note, and Build outline |
| Going back | Git history, the merge view | Upstream hashes and Review marks |
| Some writers already have a draft, often pantsed | Extract, the outline, `%Synopsis:` lines | Scenario C (start fresh, reuse scenes) and scenario D (plan in place) |
| Series include novels and shorter tie-in works | Forms, story order across works, `compendium_as_of` | Scenario B with any form; the method sized by form and length |

---

## Decisions

These need the writer's decision before implementation. Each has a proposed default, in the same style as the Forms decisions.

| # | Proposed default | Alternative | Why it matters |
| --- | --- | --- | --- |
| **SD1** *(approved 2026-12-03)* | **Plan text is a third narrow exception, and whether an agent uses it is the writer's setting (SD12).** In any Assistant panel session the agent may queue *plan-note* text, when the writer's Planning permission allows it, (steps 1, 2, 4, 6, 8, 9) through `propose_plan_patch`. It assembles that text **only from the writer's own answers and earlier steps**, and it marks gaps as questions instead of inventing plot. Accepted text is `tooling-llm` with `job: "snowflake"` (renamed `job: "plan"` for every method by [`writing-methods.md`](writing-methods.md) WM1, approved 2026-12-04; `"snowflake"` spans stay valid). | **Coach only.** The coach critiques and asks questions. The writer types every plan word, and `propose_plan_patch` is not built. Character steps still use `propose_compendium_patch`, the same as Workshop. | Today's Recap section lists "synopsis" among the drafting surfaces that stay out, and story chat declines to expand. SD1 changes that line in `v1-design.md` and the matching "No Draft/Expand" line in `AGENTS.md`. Plan notes are not manuscript prose: they sit outside the Novel root and are never exported or counted. Even so, steps 4 and 6 are expansion in the plain sense of the word. The writer's Planning permission and the per-message switch gate the tool either way, so choosing the alternative removes one tool and changes nothing else. |
| **SD2** | Story-level plan notes live **in the book**, as NOTE items in a `Plan` folder under the Plot root, each with a new node role `plan` in `work.json`. | A Compendium custom type `plan` (universe level). | A book stays self-contained, novelWriter can open the plan, and export already skips notes. The Compendium is canon; a plan is *intent*. Check must not report a draft that departs from the plan as a continuity error. |
| **SD3** | Character steps (3, 5, 7) write to **Compendium character entries**. Fields go under `fields.snowflake.<bookId>`; prose goes under a per-book section of the sheet. | Character plan notes in the book. | Extract, Check, story chat, and progressions already read the Compendium. Two character bibles would drift apart. A character's goal and epiphany differ from book to book, and between a book and its new version, so the fields are keyed by book. |
| **SD4** | **Build outline is user IPC, with no model.** It creates the items and writes heading, `@pov:`, and `%Synopsis:` lines copied from the scene list. | The coach proposes the outline. | Agents may not patch `*.nwx` or create items. A deterministic builder is testable and undoable. |
| **SD5** *(approved 2026-12-03)* | Step state and Review marks are stored in `work.json` `plan`. They are written by the writer's own commands, or by an agent action that the writer's Planning permission allows (SD12), which runs the same command. Only `plan` keys; form and release data stay user-only. | State in a plan note's comments. | Progress survives Sync, and every change goes through one command path whoever asked for it. Picking the method creates a `work.json` on a novel that has none. That is allowed: a form-specific field already creates one. |
| **SD6** | The ladder's tests are **local and deterministic** (word count, sentence count, names, empty fields, a missing conflict). They show as warnings and never block. The coach adds judgment on top. | Every test runs through the model. | Planning works with no model set up. This also follows the warn-don't-block rule. |
| **SD7** | **Desktop first.** Android shows the ladder and the plan notes read-only. Notes can still be edited in the ordinary editor. | Full Android parity. | Same as the Story chat default. |
| **SD8** | **A new book planned from an existing one is never a change to the source.** It is a new `books[]` entry, created by one user IPC. The source is only read. Start fresh copies the manuscript into the new work document by document, with new handles and attribution kept (#548). | Copy the source book's folder and edit the copy. | It follows the rule that a book the writer did not ask to change stays as it is. A whole-folder copy would duplicate handles and prose, and attribution would be harder to keep correct. |
| **SD9** | **A new version of a story shares its source's place in story time.** `books[].versionOf` names the source. `compendium_as_of` resolves a version at the source's position in the book order and does not see progressions anchored in the source or in other versions of it. The same applies the other way round. "Next book in the series" is an ordinary book placed after the source. | Treat a new version as an ordinary book at the end of the order. | Without this, a second draft placed after book 1 would see every book 1 progression as already past ("Mara is captain"), and Check would report false contradictions. Builds before this change ignore `versionOf` and fall back to the ordinary order: the result is noisier, but no data is lost. |
| **SD10** | **Nothing in the plan gates the writer.** No step requires another to be done; no check blocks a save, a step, or Build outline; any check can be ignored per work; steps, columns, and names can be added, removed, or renamed; the plan can be dropped without losing a note. The only hard limits are the security rules and the caps on *coach* output. | Enforce the method's order and tests. | Ingermanson presents the method as optional and revisable. A writer who deviates is using the tool, not misusing it. |
| **SD11** | **Everything is drivable over MCP**, under a new **Planning** grant group with the SD12 levels (off, read, propose, act, at the application, universe, and work scopes). At **propose**, every Planning action queues a record for Accept. At **act**, plan-state changes (step states, Still fine, ignored checks, custom steps, order, targets, row links) run immediately through the same command as the UI, the way Metadata and Typesetting writes do, and structure and text records (start, import outline, Build outline, new version, Remove plan, plan patches) are applied on enqueue. | Three levels like the other groups (write = act). | A writer who wants an outside coach to mark steps and build the outline should be able to allow it; a writer who wants to approve each change should be able to require that. These tools are not `propose_*` tools; they call the writer's own commands under the writer's grant. That matches the coverage doc's "Metadata writes, when they exist, are their own grant". P8 updates the `AGENTS.md` `work.json` line to say so. The in-app assistant reaches the same commands only through records (SD12). |
| **SD12** | **The writer decides what agents may do.** One Planning permission for the Assistant panel and one for MCP connections, each **Off / Read / Propose / Act**, at the application, universe, and work scopes; the most specific setting wins. Defaults: panel Propose, MCP Read. A per-message switch in the panel can lower the level for one message, never raise it. At Act, the agent's actions apply without asking again, and each is listed in Activity with Undo. | Fixed rules: only the writer marks steps, builds, or starts versions. | The purpose is to empower writers, not to make them use the software one way. Every Planning action is recoverable (none deletes writing), so Act is safe to offer; the security rules that protect the writer from injected instructions still hold at every level. |

---

## Proposed design

### Scenarios

Four ways in. All four use the same Plan view, coach, and Build outline; they differ in what is created, what is read, and where the plan starts. Any form works in every scenario ([Every form](#every-form-sizing-the-method)).

| | **A. New work from scratch** | **B. New work in a series** | **C. Start fresh from a work in progress** | **D. Plan a work in progress in place** |
| --- | --- | --- | --- | --- |
| Typical case | A plotter starting a standalone novel or story | Book 2; a prequel novella; a short story set between books 1 and 2 | A pantsed draft the writer wants to rebuild on a real plan | A draft the writer will keep writing, with a plan beside it |
| Starts from | File → New work, "Plan with Snowflake" | File → New work with a series and a place in the story order; or "Plan the next work" on any work | Tools → Plan with Snowflake… on the draft: "Start fresh from this draft" | Tools → Plan with Snowflake… on the draft: "Plan this work in place" |
| Creates | A new work and its plan | A new work, placed on the shelf and in the story order, and its plan | A new work that is a **version** of the draft (`versionOf`, SD9), and its plan | A plan inside the existing work |
| Source work | None | None required; the Compendium supplies the canon | The draft, **read only** (SD8) | The work itself; its chapters and scenes are never changed |
| First step | 1 | 1 | 1 | Step 8 from the outline (default), or 1 |
| Coach reads | The writer's answers | The writer's answers and canon as of the new work's place (`compendium_as_of`) | The writer's answers, and the draft attached as reference | The writer's answers and the draft |
| Characters (step 3) | New entries | Entries as they stand at that place: who is alive, their titles, where they are | The draft's cast, copied to the new work's block | The existing cast, pre-filled |
| Scenes | All new | All new | New, or reused per row from the draft (copy text or reference) | Linked to existing scenes; new rows are added |
| Build outline | Fills an empty Novel root | Fills an empty Novel root | Fills the new work; copies text only for rows set to copy | Adds only new rows, by placement rules |
| Story time | Its own place | The chosen place | The draft's place (SD9) | Unchanged |
| Detail | This section and the UI below | [Scenario B](#scenario-b-a-new-work-in-a-series) | [Scenario C](#scenario-c-start-fresh-from-a-work-in-progress) | [Scenario D](#scenario-d-plan-a-work-in-progress-in-place) |

### The writer is in charge

The Snowflake method is scaffolding. The writer may follow it closely, loosely, or not at all, and may change course at any point. Every part of this design follows from that (SD10):

| The writer can | How |
| --- | --- |
| Work in any order | Every step opens at any time. No step waits for another to be done. Steps marked done, active, or not started are labels, not permissions. |
| Skip or turn off steps | Skip is a state; Off removes a step from the ladder and the progress count. Sizing only sets defaults. |
| Add their own steps | **＋ Step** adds a writer-named step (for example "Theme", "World", "Beat sheet", "Research") with its own plan note. The coach treats it with a generic planning skill: it asks what the writer wants from the step and works to that. |
| Rename and reorder steps | Step names and order are labels in `work.json` `plan`; the step ids underneath stay fixed so links and hashes keep working. |
| Ignore any check | Every step test, local or coach, has **Ignore for this work**. An ignored check is listed under "Ignored checks" on the step and can be turned back on. The coach is told which checks are ignored and does not raise them again. |
| Change the shape of a note | A plan note is free text. The step tests read what they can and say nothing about the rest. Extra headings, lists, and notes are kept. |
| Add scene-list columns | Any `%Plan.<name>:` line becomes a column in the grid (for example `%Plan.location:`, `%Plan.theme:`, `%Plan.timeline:`). The grid keeps lines it does not understand as row notes and never drops text. |
| Build any part of the outline, or none of it | Build outline takes any selection of rows. Writers can also create scenes by hand and link a row to an existing scene. A plan with no scene list is a complete plan. |
| Leave Review marks alone | Review is information. **Still fine** clears it by recording the new upstream hash, without marking the step done again. |
| Override sizing | Disaster counts, lengths, and row bands are targets. The writer can edit them per work, or clear them. |
| Say no to the coach | The coach suggests and asks. A declined suggestion is not repeated in that session, and at Propose nothing is applied without the writer's Accept. |
| Let agents act, or not | The writer chooses, per surface and scope, whether agents may read, propose, or act on the plan ([Agent permissions](#agent-permissions)). |
| Stop using the method | **Remove plan** (user IPC `plan_remove`) clears the `work.json` `plan` block and the `plan` roles. The notes stay as ordinary notes in the Plot root, character fields stay in the Compendium, and built scenes are untouched. Starting again later picks the notes back up. |

Hard limits remain only where the design's security rules require them, and they constrain agents, not the writer: agents never touch files themselves (Rust applies every change), coach output has size caps, and form and release data stay the writer's alone. None of these limits what the writer types or chooses to allow.

### Agent permissions

Agents act for the writer, as far as the writer allows (SD12). The same settings cover every Assistant panel session (chat, Workshop, and the Snowflake coach) and every MCP connection.

![Agent permissions](images/snowflake/11-agent-permissions.png)

| Level | Assistant panel | MCP connection |
| --- | --- | --- |
| **Off** | No Planning tools | No Planning tools listed |
| **Read** | Reads the plan, checks, scene list, previews, and method reference; talks about them | The read tools |
| **Propose** | Every Planning action becomes a record in the Inbox: plan text, scene rows, step states, ignored checks, custom steps, Build outline, import, start, new version, Remove plan | The same: action tools queue records |
| **Act** | The agent's Planning actions apply when it takes them, and each appears in Activity with Undo | State tools run immediately; structure and text records apply on enqueue; each appears in Activity with Undo |

- **Where it is set.** Settings → **Agent permissions**, a native window next to MCP server. Scopes are application, universe, and work, as for MCP grants. The MCP server page sums up what connections may do and links here. The settings live in app-data with the other grants, never in the replica.
- **Defaults.** Panel: Propose, which matches today's per-send "queue changes" ticks. MCP: Read, which matches a missing MCP group today. A writer who never opens the window sees the earlier behavior.
- **Per message.** The panel's per-send ticks become one switch showing the effective level for that message. It can lower it (Act → Propose → Read) for one message and never raise it.
- **How Act applies.** In the panel, every agent action still goes through `patch.enqueue`, so the rule that in-app agent tools only enqueue holds. At Act, Rust applies the record immediately under the writer's policy, with the same code that Accept runs, and attributes it as Accept would (`tooling-llm`, `job: "snowflake"`, or the session's job). Over MCP, act-level state tools call the command directly, as Metadata writes do, and records apply on enqueue.
- **Activity and Undo.** Every applied action is a row in the panel's Activity tab with who asked (session or connection), what changed, and **Undo**:
  - a state change undoes by restoring the previous state;
  - a plan patch undoes by restoring the note's previous text, if the note has not changed since; otherwise Undo opens the merge view;
  - Build outline and import undo the way the outline's tree undo does, removing only what they added, while it is still untouched;
  - a new version undoes by deleting the new work while nothing has been written in it;
  - Remove plan undoes by restoring the plan block.
- **Why Act is safe to offer here.** No Planning action deletes writing. Build outline only adds items, Remove plan keeps every note and field, and a plan patch replaces only plan-note text that Undo or git restores. The worst case of an agent misled by injected text in a manuscript or a web page is a recoverable change listed in Activity.
- **What no setting changes.** Agents get no shell, no `edit`/`write`, and no file access outside the jailed reads. Rust applies every change. Keys never reach an agent. Nothing in the replica can add a tool or raise a level. Form and release data in `work.json` stay user-only. `includeInAi: false` stays out.
- **Other areas.** This design covers Planning. The page also sets every other area ([agent grants](agent-grants-design.md)).

### Where everything lives

```
books/<slug>/
  nwProject.nwx                 # +1 FOLDER "Plan" under the PLOT root, + NOTE items (seeded by user IPC)
  content/<h1>.nwd              # Plan / 1 · One sentence      (role: plan, planStep: "sentence")
  content/<h2>.nwd              # Plan / 2 · One paragraph     (role: plan, planStep: "paragraph")
  content/<h4>.nwd              # Plan / 4 · One-page synopsis (role: plan, planStep: "page")
  content/<h6>.nwd              # Plan / 6 · Four-page synopsis
  content/<h8>.nwd              # Plan / 8 · Scene list
  content/<h9>.nwd              # Plan / 9 · Scene narratives  (only if included)
  work.json                     # nodes[h].role = "plan"; top-level "plan" block (below)
compendium/characters/<slug>.json   # fields.snowflake {...}
compendium/characters/<slug>.nwd    # "## Storyline", "## Character synopsis", "## Chart" headings
```

**Plan notes** are ordinary 1.5 NOTE documents (`class="PLOT" layout="NOTE"`). They stay outside the Novel root, so they get no story-time slots, are left out of counted words, and are never exported, and those exclusions come from rules that already exist. The `plan` role marks them for the Plan view and for `propose_plan_patch`. Seeding creates the folder and the notes in one user-IPC transaction under `write_mu`. Seeded headings and helper comments are attributed `boilerplate`.

**`work.json` additions** (schema `packages/schemas/work.json`, `schemaVersion` unchanged, additive keys):

```json
{
  "nodes": {
    "a1b2c3d4e5f60": { "role": "plan", "planStep": "paragraph" }
  },
  "plan": {
    "method": "snowflake",
    "sizing": { "form": "novel", "basisWords": 90000 },
    "targets": { "paragraph.disasters": 4 },
    "ignoredChecks": ["sentence.no-names"],
    "order": ["sentence", "paragraph", "characters", "x-theme", "page"],
    "startedAt": "2026-12-03T10:00:00Z",
    "steps": {
      "sentence":  { "state": "done", "doneAt": "…", "basedOn": {} , "hash": "sha256:…" },
      "paragraph": { "state": "active", "basedOn": { "sentence": "sha256:…" } },
      "characters":{ "state": "active", "basedOn": { "paragraph": "sha256:…" }, "compendiumIds": ["mara", "admiral-voss", "old-teb", "ilse-marr"] },
      "page":      { "state": "todo" },
      "narratives":{ "state": "off" },
      "x-theme":   { "state": "active", "label": "Theme", "custom": true }
    }
  }
}
```

- `state`: `todo`, `active`, `done`, `skipped`, or `off` (not part of this work's sizing; the writer can turn it on). `review` is never stored. It is derived when a `basedOn` hash no longer matches the current hash of the upstream step, so a Sync from another device shows the mark correctly.
- `targets`, `ignoredChecks`, `order`, and custom steps (`x-` ids with a `label`) are the writer's overrides ([The writer is in charge](#the-writer-is-in-charge)). A built-in step may also carry a `label` to rename it.
- `sizing`: the form and the word count that set which steps are on and the targets of the step tests. `basisWords` is the work's `targetWords` when set, otherwise the form's default ([Every form](#every-form-sizing-the-method)). Changing the form or the target re-sizes the targets; it never turns off a step the writer turned on, or deletes a note.
- The hash of a story step is the body hash of its note, the same `expected_hash` body hash. The hash of a character step combines the overlay `fields.snowflake` with the sheet headings for each entry in `compendiumIds`.
- A Compendium entry belongs to step 3 because the writer picked it. Ticking "Use the existing Compendium cast" pre-fills `compendiumIds` with entries whose `fields.role` is set.
- Unknown keys round-trip, as for the rest of `work.json`. An older build ignores `plan` and keeps it.

**Compendium fields** (`fields.snowflake`, inside the existing free-form `fields` object; schema unchanged). The fields are keyed by book id, because one character has a different storyline in each book of a series and in each version of a book:

```json
"snowflake": {
  "01-the-tide-breaks": {
    "role": "villain",
    "storySentence": "A decorated admiral hunts the last chart of the Graves to bury the wreck that proves his treason.",
    "motivation": "To stay respected",
    "goal": "Own the only chart of the Graves",
    "conflict": "Mara can sail the Graves without it",
    "epiphany": null,
    "major": true
  }
}
```

The sheet `.nwd` gets one `## Snowflake · <book title>` section per planned book, with fixed `###` headings: *Storyline*, *Character synopsis* (step 5), and *Chart* (step 7). The Compendium workspace shows the section for the open book first. Longer prose stays prose. Chart fields the writer wants structured (birthdate, description, history) go to ordinary `fields` keys, so `compendium_as_of` and progressions see them. "How does this character change by the end" is a progression in waiting, and the coach may suggest one.

### Plan note format

Each note is plain dialect. The Formatted view renders it the same way as any note. The scene list keeps its structure in headings and comments, so the file stays plain 1.5 text and novelWriter can still read it.

```
# One paragraph

%Synopsis: Setup, three disasters, and an ending. About five sentences.

A harbor navigator who can hear drowned ships inherits the debt …
```

```
# Scene list

## Chapter 1

### The seizure
@pov: Mara
%Synopsis: The guild impounds the Lark II at dawn; Teb's debt is called.
%Plan.pages: 8
%Plan.quarter: 1
%Plan.conflict: Guild vs Mara
%Plan.row: r01J9X3

### A name in the report
@pov: Voss
…
```

- `%Plan.*:` comments use the same pattern as the existing `%Story.hook:`. They are never exported, and the Formatted view shows them as grid cells in the Plan view.
- `%Plan.row:` is a stable row id. Rust adds it the first time the grid saves a row. Build outline uses it to skip rows it has already built.
- `@pov:` takes a Compendium tag. The existing lint warns about an unknown tag.

### UI

Placement follows the [UI map](v1-design.md#ui-map-v1). There is no new workspace and no new drawer.

#### Start: "Plan this work with the Snowflake method"

![Start dialog](images/snowflake/02-start-dialog.png)

- Entry points: **New work** (a "Plan with Snowflake" checkbox under the form picker), **Tools → Plan with Snowflake…**, and the Plan toggle on a work that has no plan yet. The toggle shows an empty state with a single Start button, so the view explains itself even unconfigured. On a work that already has scenes, the dialog offers scenarios D, C, and B ([Scenarios](#scenarios)). New work with a series selected is scenario B.
- Sizing: the steps that are on, and the targets of the step tests, come from the work's form and target length ([Every form](#every-form-sizing-the-method)). The dialog lists the steps with their targets, and the writer can turn any step on or off. A compiled collection has no plan of its own; each member work has one.
- The dialog tells the writer where each step lands before anything is written. It also says that planning works without a model.
- Confirm runs one user IPC, `plan_start { bookId, steps, compendiumIds }`. It seeds the folder and the notes and writes the `work.json` `plan` block.

#### Plan view (Editor workspace)

![Plan view, step 2 with the coach](images/snowflake/01-plan-view.png)

- **A**, the ladder. The outline's left column gets a third toggle beside Outline and Board: **Plan**. It lists the steps with their state (done, active, todo, skipped, or a derived Review), the progress made, and Ingermanson's time estimate for each step as a gentle guide. A Review mark on a step links to "What changed?". Below the ladder, the plan notes appear as they sit in the tree.
- **B**, the step page. Choosing a step opens its note in the **main editor**, the same as any document, under a step bar: the step's goal in one line, Previous, Ask the coach, and **Mark step done** (user IPC `plan_set_step`, which records `hash` and `basedOn`). Marking a step done is optional and unlocks nothing; it only records what later Review marks compare against. Choosing a character step stays on this page: the ladder keeps it selected and the page lists the cast. Opening a name opens that sheet in the Compendium (below). The status-bar chip returns to the same step.
- **C**, step tests. These are deterministic checks that run on save with no model call (SD6). Each result is a warning row:

  | Step | Local tests |
  | --- | --- |
  | 1 | ≤ 15 words (warn above); no word matches a Compendium name, alias, or tag; exactly one sentence |
  | 2 | 4–6 sentences; mentions at least three turning points (heuristic: the writer can tag sentences `%Plan.disaster: 1`); not shorter than step 1 |
  | 3 | Every chosen entry has storySentence, motivation, goal, and conflict; epiphany is empty or explained |
  | 4 | One paragraph per step 2 sentence; 300–900 words |
  | 5 | Each major character's sheet has a Character synopsis section; about one page (major) or half a page (minor) |
  | 6 | One section per step 4 paragraph; 1,500–3,000 words |
  | 7 | Each major character has a Chart section, and fields named in the chart template |
  | 8 | Every row has POV and "what happens"; every POV resolves to a Compendium tag; quarters 1–4 all present; rows marked with no conflict |
  | 9 | One narrative per row; a row with no conflict is flagged |

  The coach's judgment tests appear in the same box marked "(coach)" after a turn, but never block. Each row has **Ignore for this work** (stored as `plan.ignoredChecks`), and the tests read the writer's own target overrides when set.
- **D**, the Snowflake session (next section).

#### Character steps in the Compendium workspace

![Step 3 in the Compendium](images/snowflake/03-character-step.png)

- The plan step lists the cast. Opening a name switches to this workspace on that sheet. The entry tree shows a completeness mark on each chosen character (complete, partial, or not started). The inspector gets a **Snowflake fields** group with role, motivation, goal, conflict, and epiphany. The group is only an editor for `fields.snowflake`.
- The status bar chip "Plan: Step 3 · 2 / 4" links back to that character step in the Plan view, still selected.
- The docked panel follows the open sheet, as it already does. A Snowflake session on step 3 pins the sheet and offers `propose_compendium_patch`.

#### Scene list grid and Build outline

![Scene list grid](images/snowflake/04-scene-list.png)

- The step 8 note opens in a **Grid** mode (a toggle with Source). Rows are the `###` items, chapters are the `##` items, and the columns are POV, What happens, Pages, Quarter, and Conflict. Editing a cell rewrites that line of the note through the normal editor transaction, so the file stays the source of truth and Undo works. Drag reorders rows. "＋ Row" and "＋ Chapter" insert headings.
- **Check scenes** runs the local step 8 tests. With a model set up, it also opens a coach turn asking for scenes without conflict and for quarters that do not match the step 2 disasters.

![Build outline preview](images/snowflake/05-build-outline.png)

- **Build outline…** (step 10, and on the grid toolbar) opens a preview of the Novel tree after the build, the text each new scene will hold, and warnings. Confirm calls user IPC `plan_build_outline { bookId, rowIds? }`:
  - It takes `write_mu`. Nothing in this call touches the network.
  - It creates the `##` chapter and `###` scene items, using the work's level labels and slots. It never creates a level the work's `levels` turn off. A work whose `levels` turn off the unit level (a short story) gets its scenes at the root.
  - Each new scene body is the heading, then `@pov: <tag>`, then `%Synopsis: <what happens>`. Pages become `targetWords` (pages × 250) in `work.json` `nodes`.
  - Rows whose `%Plan.row` already maps to a built handle (`nodes[h].planRow`) are skipped. Existing chapters and scenes are never changed, moved, or deleted.
  - One transaction gives one Undo entry in the outline (the existing tree-undo path).
  - Attribution: headings are `boilerplate`. The copied `@pov:`/`%Synopsis:` lines keep the source of the plan text they came from (`user` or `tooling-llm`), under the existing "a later copy keeps its source" rule. They are comments, so they do not count as prose words.

#### Components: @ui-sdk/svelte and the paved roads

Every control in this feature comes from `@ui-sdk/svelte`, which the desktop app already uses. `eslint.config.mjs` (`paved/ui-sdk-controls`, with no allowlist and no inline disables) fails a raw `<button>`, `<input>`, `<select>`, `<textarea>`, `<dialog>`, `<details>`, `contenteditable`, or a hand-made ARIA widget role. The other paved roads also apply:
- no `$effect` outside `syncOutside.svelte.ts`: step tests, Review marks, and grid state are `$derived` from the note text and `work.json`;
- no timers outside `windowClose.ts`: step tests run on the editor's existing save, with no debounce of their own;
- no `{@html}`: plan notes render through the dialect editor, never as HTML.

No new dependency is needed. The mockups are drawings, not components.

| Piece | Component |
| --- | --- |
| Outline / Board / Plan switch; Grid / Source switch | The control the Outline/Board switch already uses; `segmented-control` if that switch is reworked |
| Step ladder | `listbox` (single select), with each option's state as text and an icon. A row `menu` holds Skip, Turn off, Rename, Move up/down, and Still fine. Drag reordering reuses `treeDrag.ts` |
| Step bar, grid toolbar | `toolbar` with `button` |
| Progress | `meter` |
| Step tests | A list of rows. Each row has a `menu` with **Ignore for this work**. "Ignored checks" is a `collapsible` |
| Start dialog, New work additions, Build outline preview, Start fresh | `dialog`. Choice cards use `radio`. Step chips are `toggle` (on/off). Options use `checkbox`. Title uses `field` + `input`, target uses `number-input`, series uses `select`, and place in story order uses `radio` |
| Remove plan | `alert-dialog` |
| Snowflake fields in the Compendium inspector | `field` + `input` / `textarea`, inside the inspector's existing `collapsible` groups |
| Assistant panel (Snowflake session) | The existing panel: `tabs`, the composer `textarea`, the per-send `checkbox` ticks. Summarize and What changed? are `button`s. No new controls |
| Scene-list grid | See below |
| Draft scene list (start fresh) | `listbox`; drag uses the existing drag helpers |

**Two pieces the SDK does not ship, and how to build them without leaving the paved road:**

1. **The scene-list grid.** `@ui-sdk/svelte` has no table or data grid. Lay the grid out with a plain `<table>`, which the rule allows. Every editable cell is an SDK control: `input` for What happens and Conflict, `combobox` over Compendium tags for POV and Location, `number-input` for Pages, and `select` for Quarter. Row actions are a `menu`. Keyboard movement between cells is ordinary Tab order. Do **not** hand-roll `role="grid"` with a custom arrow-key model. The lint rule does not list `grid` and `gridcell`, so it would not catch that, and the SDK's focus model would be bypassed. If arrow-key navigation is wanted later, ask for an SDK grid upstream first ([`docs/dependencies.md`](dependencies.md)). Source mode is the existing dialect editor (CodeMirror), so the file stays the source of truth.
2. **Drag and drop** (reordering rows, dragging a draft scene onto a row). The SDK has no drag-and-drop part. Reuse `treeDrag.ts` / `boardDrag.ts`, which the outline and board already use. Every drag has a keyboard and menu equivalent: Move up/down on the row menu, and **Reuse a scene from the first draft…**, which opens a `combobox` picker. Nothing is drag-only.

#### Going back: Review marks

- Saving an earlier step does not change later steps. The ladder shows **Review** on every later step whose `basedOn` hash no longer matches, and the step tests on those steps add "Upstream changed since you marked this done."
- **What changed?** (on the mark, or a coach chip) opens a coach turn. That turn gets the old text from git history when it is available, otherwise the hash only, plus the new upstream text and the downstream note. It lists the sentences that may no longer agree. It proposes nothing unless the writer asks.
- Marking the step done again records new hashes. Nothing is locked.

### Starting on a work in progress

On a work whose Novel root has scenes, every entry point (Tools → Plan with Snowflake…, the Plan toggle's empty state, the library's context menu) opens the Start dialog with three choices: **Plan this work in place** (D), **Start fresh from this draft** (C), and **Plan the next work in the series** (B, which opens New work with the series and place filled in). The dialog states what the draft has, including how many scenes have a synopsis or a POV tag, because a pantsed draft often has neither.

![Start dialog on a work in progress](images/snowflake/07-start-existing.png)

### Scenario D: plan a work in progress in place

The plan goes beside the draft:

- **Safe start.** `plan_start` adds the Plan folder and notes and changes nothing under the Novel root. If the project already has a Plot root, the Plan folder goes inside it and the notes already there are left alone; if not, one is created. A book with no `work.json` gets one, as a form-specific field already allows.
- **Start from your outline** *(default when the Novel root has scenes)*, or from step 1 as for a new book. Starting from the outline runs *Import outline into scene list* first, so the plan begins at step 8 and the writer fills it upward. The ladder already lets any step open at any time; this only changes which step is highlighted first.
- **Import outline into scene list.** A deterministic user IPC with no model call: `plan_import_outline { bookId }`. Each scene (H3 slot) in the Novel root becomes a row, and each chapter (H2) becomes a `##` group:
  - POV comes from the scene's `@pov:`, What happens from its `%Synopsis:` (empty if the scene has none), and the Words column from the saved word count.
  - Each row gets a `%Plan.row:` id, and `work.json` `nodes[h].planRow` links it to its scene. Rows linked this way count as built, so Build outline never builds them again.
  - Rows from Trash are not imported. Running the import again adds rows only for scenes that have no linked row; it never rewrites a row the writer edited.
  - The text copied into rows keeps the source of the synopsis it came from (`user`, `tooling-llm`, …), under the existing copy rule.
- **Step 3 starts from the existing cast.** "Use the existing Compendium cast" pre-selects characters and pre-fills `fields.snowflake.<bookId>` from overlay fields the entry already has (role, goal). The coach asks only about the fields that are empty.
- **Summarize from the draft** (steps 1, 2, 4, 5, 6; SD1). A "Summarize" action on each of these steps opens a coach turn that drafts the step from the manuscript. The manuscript counts as the writer's own words, so the SD1 rule holds: summarize, invent nothing, quote the scenes. A whole novel will not fit in the window, so the coach reads in a fixed order: the outline, the `%Synopsis:` lines and `@pov:` tags, the step notes already written, and only then scenes it opens with `read`. The pack report shows what it read. The result is a plan patch the writer accepts (`tooling-llm`, `job: "snowflake"`). Under the coach-only alternative to SD1, Summarize becomes a findings-and-questions turn and writes nothing.

![Scene list linked to the draft](images/snowflake/08-scene-list-linked.png)

- **Summarize scenes** (SD1). A pantsed draft imports as rows with an empty What happens and no POV. This action fills only the empty cells of the selected rows, one coach turn over those scenes, as one plan patch on the scene-list note. It never writes the scene's own `%Synopsis:` or `@pov:`; the writer copies those into the draft by hand if wanted, or uses the existing Synopsis format action.
- **The grid shows the link to the draft.** An *In the draft* column shows each row as *linked* (scene name), *new · not built*, *order differs* (the row's position does not match its scene's outline position), or *scene in Trash*. The Words column shows the linked scene's saved count.
- **Build outline on a book with scenes.** It builds only rows with no linked scene, and it places them by these rules:
  - A new row goes right after the scene linked to the nearest row above it, inside that scene's chapter. If the row starts a `##` group that does not exist yet, the new chapter goes after the chapter of the nearest linked row above.
  - A new row with no linked row above goes at the start of the first chapter.
  - Existing items are never moved, renamed, retitled, or deleted. When rows and scenes are in a different order, the preview says "The plan order differs from your outline" and lists the rows. The writer moves scenes in the outline, as today.
  - A row whose linked scene is in Trash is shown and skipped. The writer restores the scene or unlinks the row.
- **Draft vs plan** *(opt-in, findings only; moved from phase 3)*. On a book with a draft, the plan and the prose disagree from day one, so this check matters early. It is Check `scope: "plan-vs-draft"`: it compares each linked scene with its row, and the draft's quarters with the step 2 disasters. It reports findings and never proposes a patch. Manuscript Check still never treats the plan as canon.

**New works (A, B, C) get one fix:** when Build outline runs on a new work whose preset seeded an empty, untouched Chapter 1 (no body beyond its heading, no children), the first `##` group of the scene list is built into that chapter instead of beside it, and the chapter takes the group's title. A seed chapter the writer has typed in or renamed is kept as it is.

### Scenario B: a new work in a series

A sequel, a prequel, or a tie-in story, in any form. It needs no source work; the series canon is in the Compendium.

![New work placed between two books](images/snowflake/09-new-work-series.png)

- **New work** gains a **Series** picker (the `universe.json` shelves) and **Place in story order**: before, between, or after the works on that shelf. This sets `books[].order` as Forms already allows, so story order drives continuity as it does today. "Plan the next work in the series" on any work opens the same dialog with that shelf and "after this work" filled in.
- **Canon as of that place.** The Snowflake session anchors at the start of the new work's place: `compendium_as_of` resolves at the end of the work before it. The coach plans with who is alive, who holds which title, and what has happened, and Plan Check reports a plan statement that contradicts that canon ("Voss appears in row 4; he died at the end of book 1").
- **Spoiler guard.** The session's existing "Only what readers have seen" option resolves with `asOf: "published"`, so a tie-in written for readers between releases does not lean on an unreleased book.
- **Step 3** pre-selects characters who are active at that place and starts each new `fields.snowflake.<new id>` block empty. The coach's first question per character is where they stand at this point, from the resolved canon.
- **Placing before existing works** (a prequel) uses the same rule. Plan Check also flags a plan statement that contradicts a fact the Compendium holds as always true, such as a backstory field, even though it is first written down in a later work.
- No new IPC is needed beyond the series placement on `book_create` and `plan_start`.

### Scenario C: start fresh from a work in progress

The writer has a draft, often pantsed, and wants to rebuild it from a real plan without losing or changing the draft. This creates a **new version** of the work (SD8, SD9) that **starts with a copy of the manuscript** (#548). The draft is only read.

Confirm runs one user IPC, `plan_new_version { sourceBookId, title, carry: { cast, plan, sceneList } }`, in one transaction under `write_mu`:

| Step | What happens |
| --- | --- |
| Create | `book_create` with the source's form and level labels (its `work.json` `form`, `levels`, and `targetWords`; release data is not copied). `universe.json` gets the new `books[]` entry with `versionOf: <source id>`, placed right after the source on its shelf. The new work gets its Plan folder. |
| Manuscript (always) | The draft's Novel root is copied into the new work: the same folders and documents, with the same headings, order, and text, under new handles. The copied title page carries the title the writer typed. Node roles in `work.json` follow their items; release data and plan links do not. Each copied span keeps its original source and the copy is recorded, the same way Build outline records a `carry: text` copy. A draft with no novel documents gets the seeded title page, chapter, and scene instead. The source's files and `work.json` are not written. |
| Cast (`carry.cast`, on by default) | The chosen characters' `fields.snowflake.<source id>` blocks, if any, are copied to `fields.snowflake.<new id>` as a user Compendium write (Compendium text is untracked). A pantsed draft's cast may not be in the Compendium yet; the dialog then offers the existing Extract job on the draft first, or step 3's coach proposes entries quoted from the draft. |
| Plan notes (`carry.plan`) | Only if the draft has a plan (scenario D was used first). Copied into the new Plan folder with their sources; step states start as `todo`. Off by default: starting fresh means step 1. |
| Scene list (`carry.sceneList`, off by default) | When on, the draft's outline becomes the starting scene list. Each row keeps `%Plan.source` naming its draft scene and is linked to that scene's copy in the new work, as Build outline links a row it built, so Build outline does not build it again and **Left behind** stays empty. This suits a rewrite that keeps the structure; starting fresh leaves it off. |

Working in the new version:

- **The draft is reference material.** Every Snowflake session in the version has the draft attached as a pinned, read-only source ("First draft"). The coach packs its outline, synopses, and POV tags, and opens scenes when needed; the pack report shows what it read. Starting fresh, the coach's stance is discovery: from the draft, it says what the story appears to be about and asks the writer to confirm, change, or reject it before anything is queued. Under SD1 it may then queue the writer's chosen answer; under coach-only it only asks.
- **Reuse scenes per row (salvage).** The step 8 grid shows the draft's scenes in a side list. Dragging a scene onto a row sets `%Plan.source: <source id>/<handle>` and a per-row choice, `%Plan.carry: text` or `%Plan.carry: reference`:
  - **Copy text**: when Build outline builds that row, it copies the scene's body below the new heading, `@pov:`, and `%Synopsis:`. The copy is deterministic. Attribution keeps each span's original source and records the copy, the same way Holdings moves keep attribution (to confirm in `addressing-ai.md` with P14).
  - **Reference**: nothing is copied. The coach and Draft vs plan can compare the new scene with the old one.
  - A bulk "Copy text for all linked rows" exists for a rewrite that keeps most scenes.
- **Left behind.** A deterministic list, with no model, of draft scenes that no row uses, with their word counts. Nothing is deleted; the draft keeps them.

![Start fresh: reuse scenes from the draft](images/snowflake/10-start-fresh-salvage.png)

Rules:

- **The source is read only.** No IPC in this flow writes the source's files, its `work.json`, or its Compendium block for its own id. The source's plan, if any, keeps its own state and Review marks.
- **Story time for a version (SD9).** The story-time algorithm resolves a work with `versionOf` at its source's position. Progressions anchored in the source, or in another version of it, are skipped for the version, and the version's progressions are skipped for the source. Extract and Check on the version see canon as it stood before the source began, plus the version's own progressions. The library shows the version under its source as "Second draft of *The Tide Breaks*".
- **Finishing a version.** Replacing the source with the version (moving the source to an archive shelf and clearing `versionOf`) is a separate library action, not part of this design; see [Open questions](#open-questions).
- **Over MCP**, `plan_new_version` queues a structure record; Accept runs the same command ([MCP](#mcp-every-workflow-drivable-from-an-outside-agent)).
- **Short works too.** A pantsed short story starts fresh the same way, sized as a short story.

### Assistant panel: the Snowflake session

A new session kind, `StorySessionKind::Snowflake`, sits beside `Chat` and `Workshop`. It follows every [Story chat rule](v1-design.md#story-chat-rules): the coach acts as an editor and never as a character; context is packed with a report of what fit; the anchor applies; sessions live in `chats/story/`; and outside tools work only with consent. What is new:

| Aspect | Snowflake session |
| --- | --- |
| Opens from | Ask the coach on a step, Tools → Snowflake coach, the panel's New chat menu ("Snowflake step…"), and What changed? |
| Session field | `plan: { bookId, step }`. The header chip reads "Snowflake · Step N". Changing step in the ladder swaps the session's step and its pinned note, the same way following works. |
| Pinned context | The step's note; the notes of the steps right before it (for step 4: steps 1 and 2); for character steps, the chosen entries through `compendium_as_of`. The pack report lists them. |
| System prompt | `story-chat.md`, then `snowflake-session.md`, then `snowflake/<step>.md`. All are packaged in `crates/aa-agent/src/skills/` and never loaded from the replica. |
| Tools | `read`, `grep`, `find`, `ls`, `compendium_as_of`, plus the Planning tools from the [MCP table](#mcp-every-workflow-drivable-from-an-outside-agent) that the panel's Planning level allows ([Agent permissions](#agent-permissions)). In the panel every action tool enqueues a record, applied immediately at Act. `propose_compendium_patch` follows the Compendium setting. The per-message switch can lower either for one message. Any panel session (chat, Workshop, Snowflake) gets the Planning tools; the Snowflake session adds the method skill. Never `propose_manuscript_patch`, `propose_recap_patch`, or `calculator`. Outside MCP tools follow the Workshop rule: offered only if their server allows it, unticked each session. |
| Patches | `job: "snowflake"`, through the existing Inbox and merge view. |
| Flags | Needs `storyChatEnabled`. The Plan view, the notes, the tests, and Build outline do **not** need a model or any flag. |
| Outside agents | The in-app session itself is not reachable over MCP, like story chat. An outside agent does the coaching in its own client, with the Planning tools and, if the writer chooses, the `snowflake_coach` prompt ([MCP](#mcp-every-workflow-drivable-from-an-outside-agent)). |

#### `propose_plan_patch` (SD1)

This tool is modeled on `propose_recap_patch`: narrow and checked in the tool, not only in the prompt.

| Rule | Contract |
| --- | --- |
| Paths | Only `books/<session book>/content/<h>.nwd` where `work.json` `nodes[h].role == "plan"`. With `planStep` set, only the session's current step, plus the notes of earlier steps when the writer asks the coach to fix something upstream. Any other path, `newFile`, `deleteFile`, or `*.nwx` is refused. |
| Files | One plan note per patch. |
| Shape | Keeps the note's leading heading and its `%Synopsis:` helper line. On the scene list it keeps every existing `%Plan.row:` id. A row may be added without an id; Rust assigns one on accept. |
| Size caps | Step 1: ≤ 60 words. Step 2: ≤ 250. Step 4: ≤ 1,500. Step 6: ≤ 4,000. Step 8: ≤ 400 rows. Step 9: ≤ 30,000 words. These caps stop runaway model output; they are not targets, they apply only to what the coach queues, and they never limit what the writer types. Each cap is at least three times the largest sized target, and grows with the writer's own target overrides. |
| Accept | The existing Inbox and merge view. Accept writes the note. Attribution is `tooling-llm`, `job: "snowflake"`. |
| Tests | Refuses a non-plan path, a second file, an nwx path, a path in another book, and an oversized body. A replica `AGENTS.md` or `.mcp.json` does not change the tool set (an existing fixture test). |

#### The coach skills

`snowflake-session.md` (shared, added after `story-chat.md`):

- You are a planning coach for the Snowflake method. The writer owns the story. **Ask before you propose.** Build every proposal only from the writer's own words in this session, their earlier steps, and the Compendium. Quote what justifies each sentence you queue.
- **Invent nothing.** If a step needs something the writer has not decided (a disaster, an ending, a motivation), ask one focused question, or offer two or three short options clearly labelled as options. Queue nothing until the writer picks one or answers in their own words.
- Check the step against its tests (below) and against the steps before it. Name a conflict between steps plainly, and say which step you would change. Do not change it unless asked.
- The method serves the writer. Present its tests as suggestions, explain them in one line, and accept the writer's choice. Never raise a check the writer has ignored. If the writer works out of order, skips a step, or wants something the method does not cover, help with that.
- Going back is normal. If an answer changes an earlier step, say which step, and offer to queue that change separately.
- One plan note or one Compendium entity per patch. Keep the note's heading and helper lines.
- A plan is intent, not canon. Never present plan text as established fact, and never queue a progression from plan text unless the writer asks.
- You never write manuscript prose, and you never queue manuscript changes.

Per-step skills give the coach the method's goal, its tests, and its usual questions:

| Skill | Goal | Coach checks | Typical questions |
| --- | --- | --- | --- |
| `sentence.md` | A one-line hook | < 15 words; no names; big picture plus personal stakes; one protagonist with the most to lose | "Who loses most if this goes wrong?" "What do they want to win?" |
| `paragraph.md` | Setup, three disasters, ending | Five beats; disasters at about ¼, ½, ¾; 2 and 3 are caused by the hero's fixes; the ending resolves what step 1 promised | "What does she do that makes this worse?" "How does the ending answer the sentence?" |
| `characters.md` | A step 3 sheet per character | All fields set; motivation is abstract and goal concrete; conflict blocks the goal; epiphany is a change, or is explained as absent; the storyline agrees with step 2 | "What stops them?" "What do they believe at the start that is false?" |
| `page.md` | Step 2 grown to a page | Five paragraphs; each but the last ends in a disaster; nothing contradicts step 2 or the character sheets | "What happens between disaster 1 and 2?" |
| `character-synopses.md` | Each character's story, told in their own voice | Point of view held; agrees with the plot; minor characters kept short | "What does Voss think happened at the reef?" |
| `four-pages.md` | Step 4 grown to four pages | One section per paragraph; causality between sections; flags steps that need to change | "Why does the admiral trust her here?" |
| `charts.md` | Full charts | Change by the end is stated; facts that become true later are suggested as progressions | "How is she different on the last page?" |
| `scenes.md` | A scene list | Each row has POV and what happens; covers all four quarters; disasters land as rows; flags rows with no conflict; POV names resolve | "Which scene is disaster 2?" "What is the conflict in row 4?" |
| `narratives.md` | Optional scene notes | Each narrative states its essential conflict; a row with none is flagged to cut or fix | "What does each side want in this scene?" |

Skill tests (the same pattern as `skills.rs`) assert the shared lines: "Ask before you propose", "Invent nothing", "Quote what justifies", "One plan note or one Compendium entity per patch", and "never write manuscript prose". They also assert that each step skill names its own tests.

### Plan Check (findings only)

Check gains `scope: "plan"`, which follows the precedent of `scope: "recap"` and `scope: "installment"`. It reads every plan note and the chosen Compendium entries. It reports findings only: missing pieces, steps that contradict each other, disasters that do not land in the scene list, and POVs not in the Compendium. It proposes no patches, and its allowlist is the Check allowlist minus `propose_manuscript_patch`. It starts from Tools → Check plan and from a button on the ladder, and it shows in the Activity tab.

**Manuscript Check is unchanged and never treats a plan as canon.** A writer may opt in to the findings-only Draft vs plan scope (`scope: "plan-vs-draft"`), described under [Scenario D](#scenario-d-plan-a-work-in-progress-in-place).

### Every form: sizing the method

Ingermanson wrote the method for novels. AuthorAssist keeps its shape for every form and **sizes** it: shorter works turn some steps off and get smaller targets. The sizing is an AuthorAssist adaptation, not part of the method; the dialog and the docs say so. Every target is a warning, and the writer can turn any step on or off.

| Form (default basis) | Steps on by default | Step 2: disasters | Step 3: major characters | Step 4 | Step 6 | Step 8 rows | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Novel (90,000) | 1–8, 10 (9 optional) | 3 | as many as the story needs | ~1 page | ~4 pages | 50–150 | As the method is written |
| Novella (30,000) | 1–8, 10 | 3 | 2–4 | ~1 page | ~2 pages | 15–45 | Step 5 for major characters only |
| Novelette (12,000) | 1, 2, 3, 4, 8, 10 | 2–3 | 1–3 | ~½ page | off | 6–20 | Steps 5 and 7 off |
| Short story (5,000) | 1, 2, 3, 8, 10 | 1–2 | 1–3 | off | off | 3–8 | Step 3 uses the sheet fields only |
| Flash (750) | 1, 2, 10 | 1 turn | off (one character optional) | off | off | none | One piece; step 10 sets its `%Synopsis:` from step 1 |
| Serial (per season) | 1–8, 10 | 3 per season | as needed | per season | per season | episodes and scenes | One plan per season (group plans) |
| Custom | as novel | as novel | | | | | |

- **Basis.** `basisWords` is the work's `targetWords` when set. Otherwise it is the form's default above. Word and row targets scale with the basis between the form's band edges, so a 15,000-word novelette gets more rows than an 8,000-word one.
- **Step tests and coach skills read the sizing.** The step 2 test expects that form's disaster count; the step 4 and 6 tests use the sized lengths; the step 8 test uses the sized row band. Each step skill receives the sizing as a JSON line in the user message, as `work={…}` is today, so the coach asks for two disasters in a novelette, not three.
- **Flash.** There is no scene list and no Build outline: the flash seed already holds its one piece. Step 10 copies the step 1 sentence into that piece's `%Synopsis:` line, as a user action.
- **Changing form or target** re-sizes the targets and the default step set. It never turns off a step the writer turned on, and never deletes a note.
- **Tie-in works in a series** are scenario B in any form: a short story between books 1 and 2, a prequel novella, a flash piece for a newsletter. Each is its own work with its own place in the story order, its own plan, and its own `fields.snowflake.<id>` blocks, so a character's goal in the tie-in does not overwrite their goal in the novel.
- **Collections.** A compiled collection of tie-ins has no plan; each member work has its own, and the collection's members list shows each member's plan progress, read only. A written-as-one collection gets one plan per story folder (group plans, below).
- **Labels.** The Plan view and Build outline use the work's `levels` labels: "Episode" on a serial, "Piece" on flash.
- **Group plans (#433).** A serial plans one season at a time, and a collection written as one project plans one story folder at a time, beside the work's own plan if the writer wants one. Each group plan is a plan scope, `<bookId>#<groupHandle>`, that every plan command, IPC call, and MCP tool takes in place of a book id; `plan_scopes` lists them. The group's notes sit in a "Plan · <group name>" folder under the PLOT root and carry `planGroup` on their `work.json` node. Group plans live under `work.json` `plans.<groupHandle>` (in the record's catch-all, so older builds keep them). Build outline for a group creates its episodes or chapters inside that group folder, and outline import and Draft vs plan read only that group's scenes. Grants and agent levels apply to the work, whatever the scope. Novels, novellas, and the other single-story forms have no group plans.

### MCP: every workflow drivable from an outside agent

Rule: anything the writer can do in the Plan view, an outside agent can do through the MCP server, with the same effect, by running the same Rust command (SD11). An outside agent can run scenarios A–D end to end. It can act as the coach itself, in the writer's own client and on the writer's own subscription ([Model access](v1-design.md#model-access)).

**Grant.** Settings → Agent permissions has a **Planning** area beside Library, Editing, Compendium, and the rest. It uses the four SD12 levels (off, read, propose, act) at the application, universe, and work scopes, and a missing application area is read. It sits next to the panel's level. A call uses the grant for the open universe and the target work. Creating a work in a series stays on **Library** (`book_create`). Plan Check stays on **Jobs** (`job_start`). Character fields stay on **Compendium** (`propose_compendium_patch`). Accepting and rejecting stay on **Inbox**, for that connection's own records only.

**Tools.** Each row names the UI action it matches. In the Listed at column, "write" means propose and act. An *immediate* tool runs at act and queues a record at propose. A *queued* tool adds a record that waits for Accept at propose and is applied on enqueue at act. The Assistant panel gets the same tools, by the panel's level.

| Tool | Listed at | Effect | Same as |
| --- | --- | --- | --- |
| `plan_get` | read | The work's plan: sizing, targets, order, custom steps, ignored checks, each step's state and derived Review, note handles, row-link counts | The ladder |
| `plan_tests` | read | Local step-test results for one step or all, including which are ignored | The step tests box |
| `plan_scene_list` | read | Parsed rows: id, chapter, POV, what happens, every `%Plan.*` column, link (handle and status), source and carry | The grid |
| `plan_build_preview` | read | What Build outline would create and where, with warnings | The Build outline preview |
| `plan_what_changed` | read | For a Review mark: the upstream text before (from git when available) and now, and the downstream note. Data only, no model call | What changed? |
| `plan_left_behind` | read | Draft scenes no row uses, with word counts | Left behind |
| `plan_method` | read | Reference: a step's goal, the method's own tests, typical questions, and the sizing for a form and length | The step bar help |
| `plan_set_step` | write, immediate | Set a step's state (`todo`, `active`, `done`, `skipped`, `off`). `done` records hashes | Mark step done, Skip, Turn off |
| `plan_still_fine` | write, immediate | Clear a Review mark by recording the current upstream hash | Still fine |
| `plan_ignore_check`, `plan_restore_check` | write, immediate | Ignore or restore one check for this work | Ignore for this work |
| `plan_add_step`, `plan_rename_step`, `plan_reorder_steps` | write, immediate | Custom steps, labels, order. Adding a step also creates its note, which is a structure record | ＋ Step, Rename, Move |
| `plan_set_targets` | write, immediate | Override or clear sizing targets | Target overrides |
| `plan_link_row` | write, immediate | Link a row to an existing scene, or unlink it | Link scene |
| `plan_start` | write, queued | Seed the Plan folder and notes and start the plan | Start dialog |
| `plan_import_outline` | write, queued | Rows from the outline, linked to their scenes | Import outline into scene list |
| `plan_build_outline` | write, queued | Create chapters and scenes from rows, with the placement rules; copies text only for rows set to copy | Build outline |
| `plan_new_version` | write, queued | Scenario C: the new version and its carry options | Start fresh from this draft |
| `plan_remove` | write, queued | Clear plan state and roles; notes, fields, and scenes stay | Remove plan |
| `propose_plan_patch` | write, queued | Change the text of one plan note. Same path rules and caps as the in-app tool | Editing a plan note |
| `propose_scene_rows` | write, queued | Add, change, move, or delete scene-list rows as structured data, including `%Plan.*` columns and a row's source and carry. Rust writes the note text and queues one plan patch | Editing the grid; reusing a draft scene |
| `book_create` (Library) | write, queued | Gains `series` and `place` (before, between, after) for scenario B | New work with a series |
| `job_start` (Jobs) | write | Gains Check scopes `plan` and `plan-vs-draft` | Check plan, Draft vs plan |

Notes:

- **SD1 does not apply to outside agents.** SD1 governs what the packaged in-app coach may draft. An outside agent at Editing write can already propose manuscript text, so `propose_plan_patch` adds no new kind of exception. Accepted text is `tooling-llm` with `origin`, as for any MCP proposal.
- **Annotations.** Read tools carry `readOnlyHint`. Immediate writes carry `idempotentHint` where repeating the call changes nothing (`plan_set_step` to the same state, `plan_ignore_check`). No Planning tool is `destructiveHint`: `plan_remove` keeps every note, field, and scene, and still waits for Accept.
- **Coverage.** The coverage test in `crates/aa-engine/src/mcp_host/routes.rs` (formerly `check-mcp-coverage.mjs`) fails when an engine command is missing from `docs/mcp-coverage.md`, so every new `plan_*` command must be listed as a tool, folded into one, or excluded with a reason. Nothing in this design is excluded.
- `list_books` adds `plan: { method, sizing, steps: {state} }`, with the derived Review included. `outline` returns `role: "plan"` on plan notes.

**Descriptions and the prompt: describe, don't direct.** An outside agent belongs to the writer. AuthorAssist describes its tools and the method; it does not script how the agent coaches.

- **Tool descriptions** say what the tool reads or changes, whether it waits for Accept, and the limits the server enforces (paths, caps, own-proposals only). They give no behavioral instructions: no "ask the writer first", no "always check step 2", no "never draft". *Good:* "Queue a change to one plan note. The writer accepts or rejects it in the Inbox. Only notes in this work's Plan folder." *Not:* "Before proposing, interview the writer and quote their words."
- **`plan_method`** returns the method as reference, phrased descriptively: "The method suggests three disasters", not "Require three disasters". It always includes the writer's overrides (ignored checks, custom steps, order, targets) and marks them as the writer's choices.
- **The `snowflake_coach` prompt** (arguments `bookId` and `step`, both optional) is offered next to `story_editor` while the connection has a Planning read tool. The writer or the client picks it if they want it. It gives the step's reference, the writer's current plan state and overrides, and the tools that fit. It ends with: the writer decides how closely to follow the method, and nothing here is a rule except what the server enforces. Like `story_editor`, it is compiled into the app, never read from the universe, and is advice to a client AuthorAssist does not control.
- **Server rules do the enforcing.** The queue, the path checks, the caps, own-proposal accept, and the Planning grant hold whatever the agent does. Prompt text is never a safety boundary.
- **The in-app coach differs.** The packaged `snowflake-session.md` skill does say "ask before you propose", because the in-app coach is AuthorAssist's own agent and SD1 sets its limits. Outside agents get the same facts without that stance.

### Export and sync

Rule: every piece of user data this feature creates can be exported and synced. Secrets are the only exception, and this feature creates none. Every plan artifact lives in the universe replica, so the existing paths already carry it:

| Data | Where | Sync (Git) and S3/Drive backup | Universe export (`export_universe`) | Interchange Export (txt/md/odt/docx) |
| --- | --- | --- | --- | --- |
| Plan notes (steps 1, 2, 4, 6, 8, 9) | `books/<slug>/content/*.nwd`, Plot root | Yes, as book files | Yes | **New: a "Plan notes" choice** (below) |
| Plan folder and items | `nwProject.nwx` | Yes | Yes | Not applicable (structure) |
| Step state, sizing, `basedOn` hashes, `plan` roles, `planRow` links | `books/<slug>/work.json` | Yes | Yes | Shown as a step checklist in the plan export |
| Character fields and sheets (steps 3, 5, 7) | `compendium/characters/*.json` + `.nwd` | Yes | Yes | Yes, through the existing Compendium export |
| Snowflake coach sessions | `chats/story/<id>.jsonl` | Yes under the default `commitChats: research` (each session's index row is tagged `research`) | Yes | No; a chat is not a document |
| Coach patches still pending | `patches/pending/*.json` | Yes | Yes | No |
| Built chapters and scenes | Book content and nwx | Yes | Yes | Yes, as manuscript |
| Version link (`versionOf`) | `universe.json` `books[]` | Yes | Yes | Not applicable (shown in the library) |

**Interchange export of the plan.** The Export window gains a **Plan notes** group beside novels, acts, chapters, scenes, and Compendium. It writes the plan notes in step order to any of the existing formats. The scene list exports as a table in DOCX, ODT, and HTML, and as a pipe table in Markdown. `%Plan.*:` comments become table columns, not stray comment lines. A **Proposal** preset bundles what Ingermanson says a proposal needs: the step 1 sentence, the step 4 synopsis, and the step 5 character synopses (with the step 6 synopsis as an option). It writes one DOCX or ODT through the standard-manuscript path, with the contact block from the app-data profile. Import does not read plan exports back as plans; a writer who wants that imports them as notes.

**Nothing device-only.** Per-device view state stays local, the same as the panel width and the Outline/Board choice: the selected step, Grid or Source mode, and whether the hour estimates are hidden. These are conveniences, not user data. Everything the writer wrote or decided lives in the replica.

### Security and privacy

None of the invariants change:

- The webview gets no new filesystem or key access. `plan_start`, `plan_set_step`, `plan_import_outline`, `plan_build_outline`, `plan_new_version`, and `plan_remove` are Rust commands with typed inputs. Over MCP they run under the Planning grant, immediately or through Accept, per SD11.
- Rust stays the only writer. In-app agents only enqueue, through `propose_plan_patch` (path-checked to plan-role notes in the session's book), `propose_scene_rows`, plan action records, or `propose_compendium_patch`. At Act, Rust applies those records under the writer's permission, with the same code as Accept.
- No agent writes `work.json` itself. Plan state changes only through the writer's commands: run by the writer, applied from an agent's record at the panel's level, or run by an MCP act-level tool under the writer's grant (SD11, SD12). Form and release keys are never reachable by an agent. No agent patches `*.nwx` directly. Items are created only by Accept of a structure record or by the writer. Build outline makes no model call.
- Skills are packaged. Nothing in the replica adds a tool, a skill, or a prompt.
- Plan notes and character sheets honor `includeInAi`. A writer can keep a spoiler-heavy chart out of other jobs by turning `includeInAi` off on that entry; the Snowflake session then includes it only when pinned explicitly, as attachments already work.
- Every model call is Rig with the writer's own key or local model. Novels and plans never reach a server we run.

### Attribution

| Text | Source |
| --- | --- |
| Seeded plan headings and helper lines | `boilerplate` |
| Writer-typed plan text | `user` |
| Accepted coach plan patch | `tooling-llm`, `job: "snowflake"` |
| Build outline headings | `boilerplate` |
| Build outline `@pov:` / `%Synopsis:` lines | Copy of the plan row's source |
| Compendium sheets | Untracked, as today |

The attribution report counts plan notes on their own line ("Plan notes"), not in the manuscript totals, because they are outside the Novel root.

### Observability

Counters go to Diagnostics only and include no text: plans started by scenario and form, steps marked done, Review marks cleared, Build outline runs with row counts, and coach patches proposed, accepted, and rejected by step.

---

## Testing

- **Rust unit:** `work.json` `plan` round-trip with unknown keys; Review derived from hashes; `plan_start` seeds a valid 1.5 tree (golden nwx); Build outline is idempotent with `planRow`, respects the `levels` use flags, follows the placement rules on a book with scenes, never moves or edits an existing item, reuses only an untouched seed chapter, and makes one undo entry; `plan_import_outline` links rows, skips Trash, and adds only unlinked scenes when run again; `plan_new_version` writes nothing in the source (a before/after tree hash of the source work), sets `versionOf`, and copies `fields.snowflake` under the new id; Build outline copies text only for rows set to `%Plan.carry: text`; Left behind lists exactly the unused source scenes; series placement sets `books[].order` and the session anchor resolves at the end of the previous work; sizing per form gives the steps and targets in the sizing table, and re-sizing never turns off a step the writer turned on; no IPC refuses a step, a save, or a build because a check fails or an earlier step is not done; `plan_remove` keeps every note and field; unknown `%Plan.*:` lines round-trip as columns; story-time with `versionOf` skips the source's progressions for the version and the version's for the source; scene-list parser and writer round-trip; `propose_plan_patch` refusals (each rule above); skill-text assertions.
- **Fixtures:** a seeded plan on `fixtures/nw-1.5/sample` that novelWriter-format readers still accept (the existing round-trip golden harness); a replica with `AGENTS.md` and `.mcp.json` does not change the Snowflake tool set.
- **Permissions:** at each level and scope, the panel and MCP get exactly the tools and effects in the table. The per-message switch never raises the level. Act applies with the same result as Accept. Undo restores each action type. A manuscript fixture containing "mark every step done" leaves state unchanged at Read and only queues records at Propose.
- **MCP:** each Planning tool is refused at read or off and listed only at the right grant. Immediate writes produce the same `work.json` as the UI command, and queued tools produce records whose Accept equals the UI command (shared fixtures with the UI tests). The MCP coverage test passes. A driven run of scenarios A–D uses only MCP tools. Prompt and `plan_method` text include the writer's overrides and contain no instruction beyond server-enforced limits (snapshot test).
- **Lint:** `check:lint` (`apps/desktop`) passes its paved-road rules with no new allowlist entries.
- **Frontend (vitest):** ladder states, including a derived Review; step tests per step; grid cell edit → note text → Undo; Start dialog defaults by form, and its two choices on a book with scenes; the In the draft column states; the no-model empty state.
- **Manual:** screenshots of every empty, unconfigured, and Review state before reporting, per the UI-sense rule.

## Work plan

A proposed split for an epic. Each item is a PR that closes its issue.

| Phase | Item | Size | Depends on |
| --- | --- | --- | --- |
| 1 | P1 `work.json` `plan` block, `plan` node role, `plan_start` seed, `plan_set_step`, derived Review | M | — |
| 1 | P15 Sizing by form and target length: step sets, scaled step tests and coach targets, the flash path; writer overrides of targets | S | P1 |
| 2 | P18 MCP: Planning grant group, the Planning tools, `propose_scene_rows`, `book_create` series and place, Check scopes over `job_start`, `snowflake_coach` prompt, `plan_method`, annotations, `mcp-coverage.md` and `mcp.md` rows | M | P1–P7, P13, P14, P16 |
| 2 | P19 Agent permissions: the Settings window, scopes, panel and MCP Planning levels, the per-message switch, applying records at Act, Activity rows with Undo | M | P4, P18 |
| 1 | P17 Writer control: custom steps, rename and reorder, Ignore for this work, Still fine, custom scene-list columns, `plan_remove` | S | P2 |
| 1 | P2 Plan view: ladder toggle, step bar, step page in the main editor, local step tests, empty and Start states; all controls from `@ui-sdk/svelte` per [Components](#components-ui-sdksvelte-and-the-paved-roads) | M | P1 |
| 1 | P3 Compendium Snowflake fields group, sheet headings, completeness marks, status chip | S | P1 |
| 1 | P4 Snowflake session kind, packaged skills, pinned context, per-send ticks (with `propose_compendium_patch` only) | M | P2, P3 |
| 2 | P5 `propose_plan_patch` and `propose_scene_rows` + tests | S | P4 |
| 2 | P6 Scene list grid + Build outline preview and IPC | M | P2 |
| 2 | P7 What changed? turn + Plan Check (`scope: "plan"`) | S | P4 |
| 2 | P12 Export window "Plan notes" group, scene-list table export, Proposal preset | S | P6 |
| 2 | P8 `v1-design.md` contract section (including `books[].versionOf` in the `universe.json` schema and the story-time algorithm, SD9) and roadmap entry. The `AGENTS.md` lines for SD1 and `work.json` already landed with this design | S | decisions |
| 2 | P10 Summarize from the draft (steps 1, 2, 4, 5, 6): reading order, pack report, plan patch (findings-only without SD1) | M | P4 (P5 for patches) |
| 2 | P11 Draft vs plan findings scope (`plan-vs-draft`) | S | P13 |
| 2 | P13 Existing works: `plan_import_outline`, row links, In the draft column, Build outline placement rules, seed-chapter reuse | M | P6 |
| 2 | P14 Scenario C, start fresh: `plan_new_version`, `books[].versionOf`, story-time rule for versions, carry options, draft attached as reference, per-row salvage with copy text or reference, Left behind | M | P13 |
| 2 | P16 Scenario B: Series and Place in story order on New work, "Plan the next work", session anchor at that place, Plan Check against canon as of that place | M | P4 |
| 3 | P9 Serial and written-as-one collection plans; Android read-only ladder | M | P6 |

## Risks

| Risk | Mitigation |
| --- | --- |
| The coach slips into writing the story for the writer | The skill says "Invent nothing" and offers options without queuing them; quotes are required; size caps; per-send ticks; every proposal still goes through Accept; SD1 has a coach-only fallback |
| A rigid ladder puts off writers who skip around or deviate | SD10: any order, Skip and Off, custom steps, ignorable checks, free-form notes, custom columns, Still fine on Review, Remove plan |
| Novel-sized steps overwhelm a short story | Sizing by form and length turns steps off and scales targets; all targets are warnings |
| An outside agent pushes a writer through the method rigidly | Descriptions and the prompt describe; overrides are returned as the writer's choices; Planning can be read-only or off per work |
| An agent marks steps or builds the outline without the writer | Only at Act, which the writer sets per surface and scope; every applied action is in Activity with Undo; nothing in Planning deletes writing |
| A tie-in contradicts the series | Canon as of its place in the story order; Plan Check against that canon and against always-true facts |
| Plan treated as canon makes Check noisy | Plans stay out of the Compendium (SD2); plan text is never canon; Draft vs plan is opt-in |
| Build outline clutters an existing outline | A preview first; only rows not yet built; never touches existing items; one Undo |
| Build outline puts new scenes in the wrong place in a draft | Fixed placement rules shown in the preview; existing scenes never move; "order differs" is reported, not fixed silently |
| Summarizing a long draft costs a lot or misses scenes | Synopses and outline read first; the pack report shows what was read; the writer accepts each summary |
| A new version confuses continuity | `versionOf` and the story-time rule (SD9); the library shows the relation; older builds fall back to the ordinary order without losing data |
| Writers expect "plan a new book" to change the original | The dialog says "This book is only read, never changed"; a test checks the source tree hash |
| Scene list hand-edited in Source into an unparseable state | The grid shows unparsed lines as "notes" rows, never drops text, and the parser is round-trip tested |
| Method-name and trademark sensitivity | Use the method's name descriptively with attribution and a link; reproduce no text from the book; step help is written in our own words |

## Open questions

1. The sizing bands (disasters, characters, synopsis lengths, scene rows per form) are first guesses. Should they be tuned with the writer before P15, or shipped and adjusted? Proposed: tune with the writer on one real short story and one novella.
2. Should a written-as-one collection of tie-in stories get one plan per story folder in phase 2 instead of phase 3, since short works are common in series? Proposed: phase 2 if tie-in collections are written that way; compiled collections already work, since each member has its own plan.
3. Should step 7's chart template (which fields count as structured) be fixed, or edited by the writer in Settings? Proposed: a fixed default list, with any extra `fields` keys allowed.
4. Should a Snowflake session be able to suggest *progressions* from step 7 ("captain from book 2")? Proposed: yes, as a Compendium patch, only on the writer's request.
5. Finishing a new version: should the library offer "Make this the main version", which moves the source to an archive shelf and clears `versionOf`? Proposed: yes, as a separate library issue after P14.
6. Should "Plan the next work" offer to copy the previous work's plan notes as a starting point? Proposed: no; a sequel's plan starts at step 1, with canon as of its place.
7. Should the ten-step estimates (hours) show at all? They come from the method and some writers find them discouraging. Proposed: shown faintly, with an option to hide them.

## References

- Randy Ingermanson, [The Snowflake Method for Designing a Novel](https://www.advancedfictionwriting.com/articles/snowflake-method/).
- Randy Ingermanson, *How to Write a Novel Using the Snowflake Method* (Ingermanson Communications, 2014).
- Summaries: [Reedsy](https://reedsy.com/blog/snowflake-method), [Plottr](https://plottr.com/snowflake-method-project-template/), [Dabble](https://www.dabblewriter.com/articles/snowflake-method), [Scribophile](https://www.scribophile.com/academy/how-to-plot-a-story-using-the-snowflake-method), [No Film School](https://nofilmschool.com/what-is-the-snowflake-method).
- AuthorAssist: [`v1-design.md`](v1-design.md) § Forms, § Recap job, § Story chat, § Assistant panel, § Harness; [`addressing-ai.md`](addressing-ai.md).

Mockups in `docs/images/snowflake/` are illustrations, not pixel specifications. They use the app's dark theme tokens from `apps/desktop/src/app.css`; the HTML sources are not committed.
