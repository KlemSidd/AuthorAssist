# AuthorAssist status

> Issue and pull request numbers in these documents and in code comments come from the project's private tracker, used before 2026-12-31. They do not match the numbers in this repository.

| Field | Value |
| --- | --- |
| **Date** | 2026-12-17 |
| **Status** | V1 tree has landed. This note is the map. It is not a second product contract. |
| **Product contract** | [`docs/v1-design.md`](v1-design.md) |
| **Attribution** | [`docs/addressing-ai.md`](addressing-ai.md) — implemented |

Locked facts in `v1-design.md` still win. The PR plan at the bottom of that document was the greenfield sequence. It is in this tree. Do not re-implement it.

The desktop app is a FileFormatSpec **1.5** editor with an app-owned universe replica, a Compendium, one patch queue, Git Sync (including `lease.json`), a GitHub private-repo button, and Extract / Check / Workshop on in-process Rig (`crates/aa-agent`). S3 and Drive snapshots, book attribution, and an Android target are in the tree. The webview does not hold filesystem access or API keys.

## Next

The review follow-ups #63–#71 are closed and are history, not the queue. The MCP (#151), Forms (#153), Story chat (#177), print and ebook (#208), model access (#327), and dependency health (#331, closed by the Tauri 2.13 upgrade #336 on 2026-12-14) epics have shipped, and so has the engine-first epic (#553): `aa-engine` and one command bus (#554–#556), and typesetting replaced by exports (#562–#566). The pure-Rust UI (#557–#561) is deferred, not the build queue. Open work:

| | Issue | Note |
| --- | --- | --- |
| Release | #349 | Signed apt/dnf repositories and attestations. Waits until the repo is public. |

#348, #115, and #116 closed on 2026-12-02. The agent permission model #414 shipped, and the data audit #413 finished on 2026-12-23 ([`data-inventory.md`](data-inventory.md)).

The GitHub issue list is the live queue; this table is a snapshot. Draft, Expand (except the narrow serial Recap job in § Forms, Selection rewrite of a selected span, and Snowflake plan-note text), character role-play, format 2.0, and an AuthorAssist cloud stay out.

Spelling is a local dictionary check in the manuscript and Compendium editors. It is not an LLM job and it does not leave the machine. V1 left it out; it is in the tree now. Comment lines and `@` metadata are skipped. Compendium names, aliases, and tags are known words. A personal word list and the English dialect live on `universe.json` and travel with Sync. A suggestion the writer applies is a `user` edit.

Outline conflicts in `nwProject.nwx` merge by item handle. Scenes added on either side are kept. A reorder is applied only when that parent's set of handles agrees. A scene removed on one side leaves its `.nwd` on disk for restore or delete. An edit against a delete, or two different reorders of the same scenes, still opens the XML merge view.

## Snowflake planning

Contract: [`docs/snowflake-design.md`](snowflake-design.md). Epic #415. A guided Snowflake workflow for every form, in four scenarios (new, new in a series, start fresh from a draft, plan in place). The writer stays in charge (SD10), agents act only as the writer allows (SD12), and every action is drivable over MCP (SD11). SD1 and the `work.json` rule change were approved on 2026-12-03.

**Shipped 2026-12-04.** All four waves are on `main` (PRs #435–#451) and the epic is closed. Group plans (one per serial season or written-as-one story) use plan scopes, `<bookId>#<groupHandle>`. The follow-ups are done: the export audit #413, and the app-wide agent permission model #414, which extends Planning's Off/Read/Propose/Act to the other areas.

| Wave | Items (dependency order) |
| --- | --- |
| 1 | #416 plan state and seeding → #417 sizing by form → #418 Plan view → #419 writer control; #420 Compendium fields |
| 2 | #421 Snowflake session and skills → #422 plan proposals → #423 grid and Build outline; #424 What changed? and Plan Check |
| 3 | #425 scenario D → #426 Summarize, #427 Draft vs plan, #428 scenario C; #429 scenario B; #430 export |
| 4 | #431 MCP Planning tools → #432 agent permissions; #433 serials, collections, Android |

## Writing methods

Contract: [`docs/writing-methods.md`](writing-methods.md), decisions WM1–WM22 approved 2026-12-04. More planning methods as packs on the one plan: Revision map, Misbelief, Discovery, and Shape, after a refactor that makes Snowflake pack #1. Accepted plan text from any method is `job: "plan"`. Issues follow the design's [Work plan](writing-methods.md#work-plan) (M1–M9).

**Shipped 2026-12-04** (epic #454, PRs #464–#472). Methods: Snowflake, Revision, Misbelief, Discovery, Shape, and your own ladder. Shape presets can sit on any method's scene list. A writer's saved version of a pack lives in Settings → Writing methods (app-data). Sizing for the new packs is an estimate, to be tuned with the writer (WM17).

## MCP

Contract: [`v1-design.md` § MCP](v1-design.md#mcp). Both directions are desktop only and behind flags that are off by default. **Server first, then client.** Decisions D1–D4 are the writer’s; DD1–DD10 are defaults the writer may revisit.

| Track | Items (dependency order) |
| --- | --- |
| Server | A1 patch origin → A2 read-only server crate → A3 group grants (application, universe, book) + caps → A4 desktop host → A5 Settings → MCP server → A6 stdio bridge; A7 loopback HTTP is optional |
| Client | B1 Settings-only server registry → B2 agent outside-tool adapter → B3 job wiring → B4 Settings → Outside tools; B5 confirm each call is a per-server setting and the default stays per job |
| Both | Make `replica_agents_md_does_not_change_tools` a real replica fixture test (small; land early) |

## Story chat

Contract: [`v1-design.md` § Story chat](v1-design.md#story-chat). Epic #177, shipped as one PR. An editor conversation over attached story context, packed to the model's window with a report of what fit. In-app on Rig with the writer's key or local model; a subscription user holds it in their own client through `story_sources` and the `story_editor` prompt. Sessions in `chats/story/`, hidden from the read tools. The chat may queue Compendium patches only when the writer allows it. Its scene-or-chapter flow, #116, closed on 2026-12-02.

## Forms

Contract: [`v1-design.md` § Forms](v1-design.md#forms). Short stories, novelettes, novellas, flash fiction, compiled and written-as-one collections, and serials. Decisions FD1–FD5 belong to the writer. FDD6–FDD13 are defaults the writer may revisit. A work with no `books/<slug>/work.json` is a novel and does not change. Tracking epic: #153.

| Wave | Items (dependency order) |
| --- | --- |
| 1 | F1 (#154): keep unknown `books[]` keys. Independent. |
| 2 | F2 (#155): `work.json` model, story-time resolves by handle, release-order resolver. **Lands before MCP #140.** |
| 3 | F3 (#156) presets, F4 (#157) level labels, F5 (#158) length and targets, F13 (#159) Holdings, F9 (#160) standard manuscript format |
| 4 | F6 (#161) serial release state and release order, F12 (#162) form-aware EPUB and interior |
| 5 | F7 (#163) continuity (recap role, `asOf: published`), F10 (#164) per-installment export, F11 (#165) compiled collections |
| 6 | F8 (#166) agent work context and Check scopes, then F14 (#167) the Recap job (the narrow exception to "No Draft/Expand") |

