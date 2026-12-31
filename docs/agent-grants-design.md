# Agent grants: one model for the panel and MCP

| Field | Value |
| --- | --- |
| **Title** | Agent grants: one model for the panel and MCP |
| **Date** | 2026-12-08 |
| **Status** | Implemented. Approved by the writer on 2026-12-22 (#414). Part 1, one file and one resolver, is implemented (`crates/aa-ipc/src/grants.rs`, `crates/aa-engine/src/grants_store.rs`). So is part 2, the chat's message switches (`story_send`, `apps/desktop/src/lib/story/levels.ts`). Part 3, one Settings page for every area on both surfaces, is implemented too (`agent_grants_get` / `agent_grants_set`, `apps/desktop/src/lib/settings/AgentPermissionsPane.svelte`). Part 4, Compendium changes at Act with Undo, is implemented (`crates/universe/src/compendium_undo.rs`, `crates/aa-engine/src/agent.rs`). |
| **Builds on** | [`snowflake-design.md` § Agent permissions](snowflake-design.md#agent-permissions) (SD11, SD12), [`v1-design.md` § MCP](v1-design.md), issue #414 |

## Summary

Issue #414 asks for Off / Read / Propose / Act in every area, for the Assistant panel and for MCP connections, at application, universe, and work scope. Before it, two stores held two different level types with two resolvers. This design has one level type, `AgentLevel`, one schema, and one resolver for both surfaces. A test-only prototype showed the unified resolver reproduces today's MCP resolution exactly, scope by scope, and the panel's defaults. The main subtlety is that an MCP "write" group means Propose in some groups and Act in others. The writer approved AG1–AG7 and the answers below on 2026-12-22. Building it needs its own plan.

## Before this design

- **Assistant panel.** `agent-permissions.json` in app-data. Type `AgentPermissions` (`crates/aa-ipc/src/plan.rs`): `AgentLevel` (Off < Read < Propose < Act) by area at application, universe, and `<universeId>/<bookId>`. Only `Planning` is a valid area (`agent.rs` `valid()`). `panel_level` resolves book, then universe, then application, then a default: Propose for Planning, Read elsewhere. The per-message switch can lower a level, never raise it (`lowered`).
- **MCP connections.** `mcp-policy.json` in app-data. Type `PagePolicy` with `CategoryCap` (Off, Read, Write, Act) per group in `CATEGORY_ORDER` (Library, Editing, Compendium, Inbox, Jobs, Metadata, Publishing, Export, Import, Remotes, Planning, Attribution, Diagnostics). `effective_group` resolves book, then universe, then `app_group`. A missing application group is Read. `read_only` pulls an application Write or Act down to Read. `listed_group` takes the widest grant for `tools/list`. Act exists only for Planning. Since #482 a broken policy file fails closed.
- **The one bridge.** `planning_level` in `crates/aa-engine/src/mcp_host/mod.rs` maps the MCP Planning group to `AgentLevel`: Off→Off, Read→Read, Write→Propose, Act→Act.
- **Write means two things.** In Library, Compendium, and Planning, MCP write tools queue a record for Accept: Write behaves like Propose. In Inbox, Metadata, Publishing, Export, Import, Remotes, and Attribution, write tools change things at once: Write behaves like Act. Editing and Jobs are mixed. Editing's structure tools and `propose_manuscript_patch` queue, while `spell_add_word` / `spell_remove_word` apply at once. Jobs' `report_findings` queues, while `job_start` and `job_abort` run at once. Diagnostics has no write tools.

## Decisions

| # | Approved | Alternative | Why it matters |
| --- | --- | --- | --- |
| **AG1** | One level type, `AgentLevel` (Off / Read / Propose / Act), for both surfaces. `CategoryCap` goes away. | Keep `CategoryCap` for MCP and convert at the edge. | Two enums let the panel and MCP drift. One type makes "Propose" mean the same thing everywhere. |
| **AG2** | One schema (`GrantStore`: application, universes, books) used twice: one for the panel, one for MCP, in one file `agent-grants.json`. | Two files with one schema; or one shared setting for both surfaces. | #414 asks for one setting per surface. One file keeps them reviewed together; two files keep today's backups and diffs small. |
| **AG3** | MCP Write maps to **Propose** in Library, Compendium, Planning, and to **Act** in Inbox, Metadata, Publishing, Export, Import, Remotes, Attribution. In Editing and Jobs a stored Write becomes **Act**, so a writer who has the immediate tools (spell words, `job_start`, `job_abort`) keeps them. **Each tool** states the level it needs: Read for read tools, Propose for tools that queue, Act for tools that change something at once. Act in Editing never applies a manuscript patch, a delete, or a structure change; those only queue. The lists live beside `TOOL_CATEGORIES`. | Map every Write to Propose, which would change today's immediate MCP writes. | #414's defaults keep today's behavior. A wrong list would silently widen or narrow a grant. |
| **AG4** | Defaults reproduce today exactly: panel Planning and Compendium Propose, every other panel area Read (the panel can already queue Compendium changes when the writer ticks the box, and a per-message switch that only lowers could not reach Propose from Read); MCP missing group Read; `read_only` pulls an application grant above Read down to Read. | New defaults, such as panel Read everywhere. | A writer who never opens the window must see no change. The recorded table (§ Prototype) checks this. |
| **AG5** | The per-message switch stays panel-only and can only lower. | Per-call lowering for MCP. | MCP clients choose tools themselves; a per-call switch has no place in their UI. |
| **AG6** | Migration: on first run, read `agent-permissions.json` and `mcp-policy.json`, write `agent-grants.json`, and keep reading the old files for one release if the new one is missing. A file that fails to parse turns every group Off, as #482 does today. | A one-way conversion with no fallback. | Grants are security settings. A failed migration must fail closed and must not lose the writer's choices. |
| **AG7** | Areas are the MCP groups plus `Selection rewrite` and `Outside tools`. The panel shows only areas it has tools for. | Separate area lists per surface. | One list keeps the Settings window and the coverage guard in step. |

## Areas

The table holds the approved levels. "As today" means the MCP behavior in § Before this design.

| Area | Read tools | Propose actions | Act offered? | Undo at Act | Notes |
| --- | --- | --- | --- | --- | --- |
| Library | `list_books`, `outline`, `book_tree`, recents, Holdings reads | MCP queues `book_create`, `book_delete`, Holdings and orphan changes | no: deletes and creates stop at Propose | — | Today MCP Write = Propose. |
| Editing | `read`, `grep`, `find`, `ls`, manuscript reads | `propose_manuscript_patch`, item create / split / move / rename / delete / empty trash | no for the manuscript (stops at Propose); MCP spell words apply at once, as today | spell words: remove or add the word | Mixed group (AG3). |
| Compendium | Compendium reads, `compendium_as_of` | `propose_compendium_patch`, `compendium_set_image`; panel Workshop queues patches when allowed per send | yes, off by default | required: Undo restores the page | Deletes, pictures, and changes to a page with `includeInAi: false` always wait. Undo moves a stub note the change created to Trash, and keeps one the writer edited. |
| Inbox | `patch_list`, previews | — | MCP: accept or reject that connection's own records, as today; shown as Act | as for the accepted record | Never another connection's or a job's records. |
| Jobs | job status and transcripts | `report_findings` | MCP: `job_start` and `job_abort`, as today | none, as today | Mixed group (AG3). A started job's own results still queue. |
| Metadata | settings, work reads | — | MCP: as today; panel: Read only | none, as today | `work.json` form, release state, dates, and members stay user-only. |
| Publishing | — | — | MCP: as today; panel: Read only | none, as today | — |
| Export | `interchange_preview` | — | MCP: as today; panel: Read only | none, as today | — |
| Import | — | — | MCP: as today; panel: Read only | none, as today | — |
| Remotes | sync status, remote lists | — | MCP: as today; panel: Read only | none, as today | — |
| Planning | plan reads (SD12) | every Planning action queues a record | yes, today (SD12) | as in `snowflake-design.md` § Agent permissions | The first area with Act. |
| Attribution | attribution reads | — | MCP: as today; panel: Read only | none, as today | — |
| Diagnostics | `diag_snapshot` | — | — | — | Read only. |
| Selection rewrite | — | the model returns text; the writer applies it | no: the writer always applies it | the editor's own Undo | Today an agent never applies a rewrite. |
| Outside tools | — | — | today's per-server setting: per job or each call | none, as today | Workshop only by default. |

## Prototype

A test-only prototype showed that one resolver gives today's answers, scope by scope. It is replaced by the real resolver and a recorded table of what every MCP tool allowed before the change (`crates/aa-mcp-server/tests/fixtures/grant-answers.txt`). The prototype mapped a stored Write in Editing and Jobs to Propose, which would have stopped the immediate tools; AG3 now says Act.

## Contract changes this would need

Each needs the writer's approval.

- AGENTS.md: "MCP grants are application-wide, shared by every connection, with optional universe and book overrides. ... A read group lists read-capable tools and does not list mutating tools. A write group lists them. Off lists none." Becomes four levels (Off / Read / Propose / Act) per area, for both surfaces.
- AGENTS.md: "One patch queue. The agent never writes live `.nwd` / Compendium files; it enqueues patches. Accept/reject in CodeMirror merge view." At Act, Rust would apply a record with Accept's code, as Planning already does under SD12.
- AGENTS.md: "Its only enqueue tool is `propose_compendium_patch`, and only when the writer allows it per send." The per-send tick becomes the per-message level switch for every area.
- AGENTS.md: "`work.json` changes only through the writer's own commands." Its `plan` keys may also change through an agent action the Planning permission allows (SD11, SD12). "Form, release state, dates, and collection members stay user-only." Unchanged by this draft; listed because Metadata Act must not reach it.
- `v1-design.md` § MCP: "Grants are groups at the application, a universe, and a book. A write group can land a proposal in the patch inbox." Becomes levels per area.
- `docs/mcp.md` and `docs/mcp-coverage.md`: the Level column moves from off / read / write to the four levels; the coverage guard checks the AG3 lists.

## Answers

1. **Manuscript**: no Act. An agent stops at Propose.
2. **Deletes**: no Act for a book or universe. An agent stops at Propose.
3. **Compendium**: Act is offered, off by default, with Undo. Undo moves an unedited stub note to Trash and keeps an edited one.
4. **MCP "accept my own proposals"**: stays as it is, shown as Act on the Inbox. It still never touches another connection's or a job's records.
5. **Selection rewrite**: the writer always applies it.
6. **Outside tools**: each server keeps its per-job or each-call setting.
7. **Storage**: one file, `agent-grants.json` (AG2).
8. **Per-connection overrides**: later.
9. **Panel**: Metadata and Remotes (Sync and backup) are Read only for now. Publishing, Export, Import, and Attribution keep their default, Read (AG4).
