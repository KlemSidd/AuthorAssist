# MCP coverage

Tracked by #311. Settings shipped in #302. Library and editing structure shipped in #303. Compendium shipped in #304. Jobs and the inbox shipped in #305. Metadata shipped in #306. Publishing shipped in #308. Typesetting (#307) and print left the app in #562. Export and import shipped in #309. Remotes shipped in #310. The command rows still marked gap are the rest.

The desktop MCP server exposes this app to an outside client. The client lists universes and opens one after it connects.
Every engine command (`crates/aa-engine`, which the desktop invokes through Tauri) is covered, folded into a tool, still a gap, or excluded (UI-only).
A covered tool listed in `crates/aa-engine/src/mcp_host/routes.rs` runs the registry command of the same name: the handler the window runs (#556). Other covered tools queue a proposal whose Accept runs the command's universe function, read the same data with what an outside agent may not see left out, or record a Planning action as the agent's.
`cargo test -p aa-engine --lib mcp_host::routes` fails when a registry command is missing from this file, when a tool here differs from the server or the settings page, when a Level is not the one the tool needs, or when a routed tool's row is not covered by that tool.

## Grants

Settings → MCP server turns the listener on and holds the connections. Settings → Agent permissions sets the levels ([design](agent-grants-design.md)).

- **Listen** turns the desktop listener on or off. It stays off until the writer turns it on. Android does not listen.
- Grants are shared by every connection. They live in app-data `agent-grants.json`. A connection is a label and a token.
- Each area has a level: **Off**, **Read**, **Propose**, or **Act**. The areas are Library, Editing, Compendium, Inbox, Jobs, Metadata, Publishing, Export, Import, Remotes, Planning, Attribution, and Diagnostics. The page calls Editing "Manuscript" and Remotes "Sync and backup". An area offers only the levels it has tools for (`offered` in `crates/aa-ipc/src/grants.rs`).
- Off lists nothing. Read lists read tools. Propose adds tools that queue a record. Act adds tools that change something at once. Manuscript changes and deletes only queue, at every level. At Act in Planning and Compendium, a record the connection queues is applied at once and listed in Activity with Undo. The Level column below is the lowest level that lists the tool (`tool_needs` in `crates/aa-mcp-server/src/caps.rs`).
- The same areas can be set for every universe, for one universe, and for one work. The most specific setting wins, and an area that is not set uses the one above it. A missing area is Read, and so is a missing file. A damaged file is Off for every area until the writer chooses again. A universe or a work may be more open than the settings above it.
- `tools/list` uses the widest level at any scope. A call uses the open universe and the target book.
- `accept_proposal` and `reject_proposal` apply only to proposals that connection queued.
- Manuscript prose is queued. Compendium pages are queued, and applied at once at Act unless the record deletes a page or changes one with `includeInAi: false`. The live `nwd_write`, `compendium_write`, `compendium_write_text`, `compendium_restore`, `compendium_create`, and `compendium_delete` commands stay off the server.
- Structure changes enqueue a proposal. Accept runs the same universe function as the command. The live command stays off the server.
- Secrets, sign-in, and the connection list stay off the server. Status tools return flags and labels, never key material.
- `includeInAi: false` stays hidden.
- `propose_recap_patch` stays inside the Recap job. It is not its own server tool.
- `work.json` stays off every `propose_*` tool. Planning writes only its `plan` keys, through the same commands as the Plan view. Form, release state, dates, and members stay user-only.

## Categories

| Category | Read | Propose and Act |
| --- | --- | --- |
| Library | What is open, the book tree, holdings, orphans | Propose: create and delete books, series shelves, and holdings, after accept |
| Editing | Files, search, scene list | Propose: queue a manuscript patch, and structure changes after accept. Act: dictionary words |
| Compendium | Sheets, story-time facts, portraits | Propose: queue a sheet patch, and a portrait after accept. Act: sheet patches applied on enqueue, each in Activity with Undo; deletes, portraits, and pages hidden from AI still wait |
| Inbox | List and preview proposals | Act: accept or reject this connection's own proposals |
| Jobs | Status, imported chats | Propose: queue findings. Act: start or abort Extract, Check, Workshop, or Recap |
| Metadata | Universe settings, the work record | Act: stub notes, commit policy |
| Publishing | | Act: reading-copy EPUB |
| Export | Preview an interchange file | Act: Markdown, plain text, HTML, OpenDocument, Word, standard manuscript, attribution log |
| Import | | Act: place a document as a book, chapters, a scene, or sheets |
| Remotes | Status and snapshot names | Act: remote, sync, merge, backup, restore. One writer. No tokens |
| Planning | The plan, step checks, scene list, method reference, previews, what changed | Propose: every action queues. Act: plan state immediately, records applied on enqueue, each in Activity with Undo |
| Attribution | Policy and spans | Act: policy |
| Diagnostics | Counters | |

Publishing and Export stay separate categories. The reading-copy EPUB is Publishing. AuthorAssist does not typeset; typesetting-ready exports for outside tools are Word for typesetting (`interchange_export` with `word-styled`, #563), IDML (`idml`, #564), and Pandoc Markdown (`pandoc`, #566).

## Tools on the server today

These one hundred twenty-three are the whole server, plus two packaged prompts compiled into the app: `story_editor`, listed while the connection has a read tool, and `snowflake_coach`, listed while it has a Planning read tool. AuthorAssist does not typeset (#562). `epub_export` writes a reading-copy EPUB outside the universe; its `language` is an export option and is not stored. Export tools write a copy or the attribution log outside the universe. They do not write a PDF or an EPUB and they do not take an ISBN. Import places a document with the same placement as File → Import. Remote tools report git status, GitHub, HTTPS, S3, and Drive. They do not return a token, a password, or a key. Sync releases the write lock before network I/O. A chapter conflict is resolved one file at a time. `outline` lists scene slots and always reports the form as a novel. `book_tree` is the real tree and the form from `work.json`. `story_sources` reports the sources a book, act, chapter, scene, or Compendium entry covers, with words and bytes of model-visible prose and no prose; it omits `includeInAi: false` entries. A missing `work.json` is a novel. `list_books` is the roster. `diag_snapshot` returns process counters and no log lines. Structure tools only enqueue. `spell_add_word` and `spell_remove_word` write the personal dictionary. Form, release state, and collection members stay on `work.json` until their own grant.

| Tool | Category | Level |
| --- | --- | --- |
| `read` | Editing | Read |
| `grep` | Editing | Read |
| `find` | Editing | Read |
| `ls` | Editing | Read |
| `compendium_as_of` | Compendium | Read |
| `compendium_list` | Compendium | Read |
| `compendium_read` | Compendium | Read |
| `compendium_image_abs` | Compendium | Read |
| `compendium_resolve` | Compendium | Read |
| `calculator` | Jobs | Read |
| `list_books` | Library | Read |
| `outline` | Library | Read |
| `diag_snapshot` | Diagnostics | Read |
| `universe_current` | Library | Read |
| `universe_list_recents` | Library | Read |
| `universe_open` | Library | Read |
| `book_tree` | Library | Read |
| `story_sources` | Library | Read |
| `book_board` | Library | Read |
| `book_list_tags` | Library | Read |
| `holdings_tree` | Library | Read |
| `holdings_departure` | Library | Read |
| `orphans_list` | Library | Read |
| `spell_lint` | Editing | Read |
| `patch_list` | Inbox | Read |
| `patch_preview` | Inbox | Read |
| `chats_list_imported` | Jobs | Read |
| `job_status` | Jobs | Read |
| `universe_settings_get` | Metadata | Read |
| `attribution_policy_get` | Attribution | Read |
| `attribution_inspect` | Attribution | Read |
| `interchange_preview` | Export | Read |
| `sync_status` | Remotes | Read |
| `github_status` | Remotes | Read |
| `git_https_status` | Remotes | Read |
| `s3_status` | Remotes | Read |
| `s3_list` | Remotes | Read |
| `drive_status` | Remotes | Read |
| `drive_list` | Remotes | Read |
| `sync_conflict_files` | Remotes | Read |
| `propose_compendium_patch` | Compendium | Propose |
| `compendium_set_image` | Compendium | Propose |
| `report_findings` | Jobs | Propose |
| `propose_manuscript_patch` | Editing | Propose |
| `accept_proposal` | Inbox | Act |
| `reject_proposal` | Inbox | Act |
| `book_create` | Library | Propose |
| `book_delete` | Library | Propose |
| `series_create` | Library | Propose |
| `series_rename` | Library | Propose |
| `series_remove` | Library | Propose |
| `series_place_book` | Library | Propose |
| `holdings_create_collection` | Library | Propose |
| `holdings_create_snippet` | Library | Propose |
| `holdings_set_aside` | Library | Propose |
| `holdings_move_to_book` | Library | Propose |
| `holdings_delete` | Library | Propose |
| `holdings_empty_trash` | Library | Propose |
| `holdings_book_from_collection` | Library | Propose |
| `orphan_delete` | Library | Propose |
| `orphan_restore` | Library | Propose |
| `item_create` | Editing | Propose |
| `item_split` | Editing | Propose |
| `item_move` | Editing | Propose |
| `item_rename` | Editing | Propose |
| `item_delete` | Editing | Propose |
| `item_empty_trash` | Editing | Propose |
| `spell_add_word` | Editing | Act |
| `spell_remove_word` | Editing | Act |
| `job_start` | Jobs | Act |
| `job_abort` | Jobs | Act |
| `universe_settings_set` | Metadata | Act |
| `attribution_policy_set` | Attribution | Act |
| `epub_export` | Publishing | Act |
| `interchange_export` | Export | Act |
| `attribution_export` | Export | Act |
| `interchange_import` | Import | Act |
| `sync_set_identity` | Remotes | Act |
| `sync_set_remote` | Remotes | Act |
| `sync_run` | Remotes | Act |
| `sync_resolve_file` | Remotes | Act |
| `sync_commit_merge` | Remotes | Act |
| `sync_abort_merge` | Remotes | Act |
| `github_create_private_repo` | Remotes | Act |
| `s3_backup` | Remotes | Act |
| `s3_restore` | Remotes | Act |
| `drive_backup` | Remotes | Act |
| `drive_restore` | Remotes | Act |
| `plan_get` | Planning | Read |
| `plan_scopes` | Planning | Read |
| `plan_preview` | Planning | Read |
| `plan_tests` | Planning | Read |
| `plan_scene_list` | Planning | Read |
| `plan_method` | Planning | Read |
| `plan_build_preview` | Planning | Read |
| `plan_what_changed` | Planning | Read |
| `plan_row_links` | Planning | Read |
| `plan_left_behind` | Planning | Read |
| `plan_draft_outline` | Planning | Read |
| `work_get` | Metadata | Read |
| `work_status` | Metadata | Read |
| `release_rows` | Metadata | Read |
| `reading_order` | Metadata | Read |
| `plan_set_step` | Planning | Propose |
| `plan_still_fine` | Planning | Propose |
| `plan_ignore_check` | Planning | Propose |
| `plan_rename_step` | Planning | Propose |
| `plan_reorder_steps` | Planning | Propose |
| `plan_set_targets` | Planning | Propose |
| `plan_link_row` | Planning | Propose |
| `plan_set_cast` | Planning | Propose |
| `plan_edit_step` | Planning | Propose |
| `plan_set_shape` | Planning | Propose |
| `plan_start` | Planning | Propose |
| `plan_add_step` | Planning | Propose |
| `plan_import_outline` | Planning | Propose |
| `plan_build_outline` | Planning | Propose |
| `plan_unbuild` | Planning | Propose |
| `plan_flash_synopsis` | Planning | Propose |
| `plan_new_version` | Planning | Propose |
| `plan_remove` | Planning | Propose |
| `propose_plan_patch` | Planning | Propose |
| `propose_scene_rows` | Planning | Propose |

## Commands

`folded` means an existing tool already does that work. `excluded` means the command must not grow a tool. `gap` means the category issue still has to add one. Level is what the tool needs; for a gap, what its tool would need. An excluded command has none.

| Command | Category | Level | Status | Tool | Note |
| --- | --- | --- | --- | --- | --- |
| `universe_list_recents` | Library | Read | covered | universe_list_recents | Recents live in app-data. |
| `universe_current` | Library | Read | covered | universe_current | The open universe record. list_books is only the roster. |
| `universe_open` | Library | Read | covered | universe_open | Opens a universe already in this app. The id comes from universe_list_recents. |
| `universe_create` | Library | Propose | gap |  | Creates an app-owned replica. |
| `universe_open_remote` | Library | Propose | gap |  | Adds a universe from its Git remote. Like universe_create, it acts outside the open universe. |
| `universe_open_folder` | Library | Propose | gap |  | Adds a universe from an exported folder. Like universe_open_remote, it acts outside the open universe. |
| `universe_export` | Export | Act | gap |  | Copies a whole universe to a folder. Attribution records are left out. |
| `s3_list_universes` | Library | Read | gap |  | Lists the universes backed up in the writer's bucket. Only the Library's Open existing universe form needs it. |
| `drive_list_universes` | Library | Read | gap |  | The same for Google Drive. |
| `s3_open_universe` | Library | Propose | gap |  | Adds a universe from an S3 snapshot. Like universe_open_remote, it acts outside the open universe. |
| `drive_open_universe` | Library | Propose | gap |  | Adds a universe from a Drive snapshot. |
| `universe_close` | Library | Propose | gap |  | Closes the universe the server is serving. |
| `universe_clear_lock` | Library | Propose | gap |  | Clears a stale universe lock. |
| `universe_rename` | Library | Propose | gap |  | Renames a universe by id. Like universe_create, it acts outside the open universe, where the queue lives. |
| `universe_delete` | Library | Propose | gap |  | Deletes a closed universe's local replica after the writer types its name. Remotes stay. |
| `universe_follow` | Library | none | excluded |  | The window confirms it reloaded after an MCP switch. Only the window can say that. |
| `book_clear_lock` | Library | Propose | gap |  | Clears a stale book lock. |
| `book_list_docs` | Library | Read | gap |  | Document list. outline is scene slots only. |
| `book_tree` | Library | Read | covered | book_tree | Acts, chapters, and scenes, plus the form. Runs the registry command and adds the book id and form from `work.json` around its tree. outline stays the scene list. |
| `story_sources` | Library | Read | covered | story_sources | Sources and sizes an attachment covers. No prose. Hidden entries omitted. |
| `book_board` | Library | Read | covered | book_board | Board view of the book. |
| `book_get_index` | Library | Read | gap |  | Story order. outline is a narrower view. |
| `book_list_tags` | Library | Read | covered | book_list_tags | Tags in the open book. |
| `holdings_tree` | Library | Read | covered | holdings_tree | Collections and snippets outside a book. |
| `orphans_list` | Library | Read | covered | orphans_list | Files in the replica the project does not list. |
| `book_create` | Library | Propose | covered | book_create | Queues a proposal, with an optional series shelf and story-order place. Accept creates the book. |
| `book_delete` | Library | Propose | covered | book_delete | Queues a proposal. Accept deletes the book. |
| `book_rename` | Library | Propose | folded | item_rename | Renaming the Novel root renames the book. |
| `series_create` | Library | Propose | covered | series_create | Queues a proposal. Accept adds an empty shelf. |
| `series_rename` | Library | Propose | covered | series_rename | Queues a proposal. Accept renames the shelf. |
| `series_remove` | Library | Propose | covered | series_remove | Queues a proposal. Accept drops the shelf; its books stay. |
| `series_place_book` | Library | Propose | covered | series_place_book | Queues a proposal. Accept puts the book on a shelf, moves it, or takes it off. Story order stays. |
| `holdings_create_collection` | Library | Propose | covered | holdings_create_collection | Queues a proposal. Accept creates the collection. |
| `holdings_create_snippet` | Library | Propose | covered | holdings_create_snippet | Queues a proposal. Accept creates the snippet. |
| `holdings_departure` | Library | Read | covered | holdings_departure | Preview of facts that would move. It does not change the project. |
| `holdings_set_aside` | Library | Propose | covered | holdings_set_aside | Queues a proposal. Accept moves the scene into Holdings. |
| `holdings_move_to_book` | Library | Propose | covered | holdings_move_to_book | Queues a proposal. Accept moves the holding into a book. |
| `holdings_delete` | Library | Propose | covered | holdings_delete | Queues a proposal. Accept deletes the holding. |
| `holdings_empty_trash` | Library | Propose | covered | holdings_empty_trash | Queues a proposal. Accept empties Holdings trash. |
| `holdings_book_from_collection` | Library | Propose | covered | holdings_book_from_collection | Queues a proposal. Accept makes the book. |
| `orphan_delete` | Library | Propose | covered | orphan_delete | Queues a proposal. Accept deletes the orphan file. |
| `orphan_restore` | Library | Propose | covered | orphan_restore | Queues a proposal. Accept puts the orphan back in the tree. |
| `nwd_read` | Editing | Read | folded | read | Jailed read. includeInAi still applies under compendium/. |
| `replica_grep` | Editing | Read | folded | grep | Same jail and caps as the grep tool. |
| `nwd_write` | Editing | none | excluded |  | Live scene write. The MCP ability is propose_manuscript_patch. |
| `item_create` | Editing | Propose | covered | item_create | Queues a proposal. Accept creates the item. |
| `item_split` | Editing | Propose | covered | item_split | Queues a proposal. Accept splits the item. |
| `item_move` | Editing | Propose | covered | item_move | Queues a proposal. Accept moves the item. |
| `item_rename` | Editing | Propose | covered | item_rename | Queues a proposal. Accept renames the item. |
| `item_delete` | Editing | Propose | covered | item_delete | Queues a proposal. Accept deletes the item. |
| `item_empty_trash` | Editing | Propose | covered | item_empty_trash | Queues a proposal. Accept empties the book trash. |
| `spell_lint` | Editing | Read | covered | spell_lint | Spellcheck is present in the app. It is not a v1 gate. |
| `spell_add_word` | Editing | Act | covered | spell_add_word | Personal dictionary. Writes universe.json. Does not enqueue. |
| `spell_remove_word` | Editing | Act | covered | spell_remove_word | Personal dictionary. Writes universe.json. Does not enqueue. |
| `compendium_list` | Compendium | Read | covered | compendium_list | Visible sheets only. includeInAi false is omitted. |
| `compendium_read` | Compendium | Read | covered | compendium_read | Overlay and prose. includeInAi false stays hidden. |
| `compendium_image_abs` | Compendium | Read | covered | compendium_image_abs | Replica-relative portrait path. Null when there is none. |
| `compendium_as_of` | Compendium | Read | covered | compendium_as_of | Resolved facts. Hides includeInAi false. |
| `compendium_resolve` | Compendium | Read | covered | compendium_resolve | One visible sheet at a book, plus the portrait path. |
| `compendium_set_image` | Compendium | Propose | covered | compendium_set_image | Queues a proposal. Accept copies the portrait. |
| `compendium_create` | Compendium | none | excluded |  | Live create. The MCP ability is propose_compendium_patch. |
| `compendium_write` | Compendium | none | excluded |  | Live save of a sheet's fields. The MCP ability is propose_compendium_patch. |
| `compendium_write_text` | Compendium | none | excluded |  | Live save of a sheet's page text. The MCP ability is propose_compendium_patch. |
| `compendium_restore` | Compendium | none | excluded |  | Recreates a page deleted while the writer had it open. The MCP ability is propose_compendium_patch. |
| `compendium_delete` | Compendium | none | excluded |  | Live delete. The MCP ability is propose_compendium_patch with deleteFile. |
| `patch_list` | Inbox | Read | covered | patch_list | Every pending record, including in-app jobs. |
| `patch_preview` | Inbox | Read | covered | patch_preview | Read a proposal. Does not apply it. |
| `patch_enqueue` | Inbox | none | excluded |  | Bypasses propose_* and origin. |
| `patch_apply` | Inbox | none | excluded |  | Writer Accept for any record. accept_proposal is only this connection. |
| `patch_apply_remaining` | Inbox | none | excluded |  | Writer Accept for the rest of the queue. |
| `patch_reject` | Inbox | none | excluded |  | Writer Reject for any record. reject_proposal is only this connection. |
| `chats_list_imported` | Jobs | Read | covered | chats_list_imported | Chats Extract can read. |
| `job_status` | Jobs | Read | covered | job_status | Running job and frozen paths. No log lines. |
| `job_start` | Jobs | Act | covered | job_start | Extract, Check (including the plan and plan-vs-draft scopes), Workshop, and Recap. Packaged tools only. Recap stays one recap document. |
| `job_abort` | Jobs | Act | covered | job_abort | Abort the running job. |
| `outside_tools_list` | Jobs | none | excluded |  | Client registry for Workshop. Not a server tool. |
| `story_outside_tools` | Jobs | none | excluded |  | Client registry for story chat. Not a server tool. |
| `story_sessions_list` | Jobs | none | excluded |  | In-app story chat. An outside agent holds its own conversation in its own client. |
| `story_session_set_plan` | Jobs | none | excluded |  | In-app Snowflake coach session step. An outside client coaches in its own conversation. |
| `story_session_create` | Jobs | none | excluded |  | In-app story chat session. Not reachable through MCP. |
| `story_session_load` | Jobs | none | excluded |  | In-app story chat session. Past answers are not a source for outside agents. |
| `story_session_set_context` | Jobs | none | excluded |  | In-app story chat attachments. |
| `story_session_set_model` | Jobs | none | excluded |  | In-app story chat provider, model, and answer reserve (design § In-panel configuration). |
| `story_set_window` | Excluded | none | excluded |  | Writes a context window override in app-data provider settings. |
| `story_session_rename` | Jobs | none | excluded |  | In-app story chat title. |
| `story_session_delete` | Jobs | none | excluded |  | In-app story chat. |
| `story_model_window` | Jobs | none | excluded |  | The in-app model's context window. An outside client knows its own. |
| `story_preview` | Jobs | none | excluded |  | In-app pack report. An outside client packs its own context. |
| `story_send` | Jobs | none | excluded |  | In-app story chat turn on the writer's API key or local model. Not `job_start`. |
| `rewrite_selection` | Jobs | none | excluded |  | In-app Selection rewrite on the writer's model; the editor applies the result (design § Selection rewrite). An outside client edits through `propose_manuscript_patch`. |
| `rewrite_abort` | Jobs | none | excluded |  | Stops the in-app Selection rewrite. |
| `story_abort` | Jobs | none | excluded |  | Stops the in-app story chat turn. |
| `universe_settings_get` | Metadata | Read | covered | universe_settings_get | Stub notes and which chats a sync commits. |
| `universe_settings_set` | Metadata | Act | covered | universe_settings_set | Those two fields. Not a secret and not the spell list. |
| `work_get` | Metadata | Read | covered | work_get | Form, labels, roles, and release data from `work.json`. |
| `work_status` | Metadata | Read | covered | work_status | Counted words, length category, and published through. |
| `recap_create` | Library | Propose | gap |  | New recap document under an episode. Live project create, so it needs an accept step. |
| `story_points` | Compendium | Read | gap |  | Group, unit, and scene starts a progression can apply from. |
| `release_rows` | Metadata | Read | covered | release_rows | Episodes in release order with state and dates. |
| `reading_order` | Metadata | Read | covered | reading_order | Works in story order and release order. |
| `release_set` | Metadata | Act | gap |  | Release state of an episode. Writes `work.json`. Records only; posts nothing. |
| `release_reorder` | Metadata | Act | gap |  | Release order of episodes. Writes `work.json`, never the outline. |
| `publication_set` | Metadata | Act | gap |  | Work-level release position. Writes `work.json`. |
| `work_set` | Metadata | Act | gap |  | Writes `work.json`. Its own grant, never a `propose_*` tool. |
| `plan_scopes` | Planning | Read | covered | plan_scopes | The work's own plan and one per season or story folder. |
| `plan_get` | Planning | Read | covered | plan_get | The plan with derived Review marks. |
| `plan_preview` | Planning | Read | covered | plan_preview | Sizing defaults a new plan would start with. |
| `plan_start` | Planning | Propose | covered | plan_start | Queues a structure record. Accept seeds the Plan folder and notes. |
| `plan_set_step` | Planning | Propose | covered | plan_set_step | One step's state. Immediate: the same function as the Plan view. |
| `plan_set_targets` | Planning | Propose | covered | plan_set_targets | Target overrides. Immediate. |
| `plan_add_step` | Planning | Propose | covered | plan_add_step | Queues a structure record: the step and its note. |
| `plan_rename_step` | Planning | Propose | covered | plan_rename_step | A step's label. Immediate. |
| `plan_reorder_steps` | Planning | Propose | covered | plan_reorder_steps | The step order. Immediate. |
| `plan_ignore_check` | Planning | Propose | covered | plan_ignore_check | Ignore or restore one check. Immediate. |
| `plan_still_fine` | Planning | Propose | covered | plan_still_fine | Clears a Review mark. Immediate. |
| `plan_set_cast` | Planning | Propose | covered | plan_set_cast | The character-step cast. Immediate. |
| `plan_set_shape` | Planning | Propose | covered | plan_set_shape | The shape preset marked on the scene list. Immediate at act, queued at propose. |
| `plan_edit_step` | Planning | Propose | covered | plan_edit_step | A step's aim and the checks the writer picked from the closed list. Immediate at act, queued at propose. |
| `plan_tests` | Planning | Read | covered | plan_tests | Local checks for one step. |
| `plan_scene_list` | Planning | Read | covered | plan_scene_list | The scene-list rows. |
| `plan_method` | Planning | Read | covered | plan_method | The method's reference for a step, with the writer's choices. |
| `plan_build_preview` | Planning | Read | covered | plan_build_preview | What Build outline would create. Writes nothing. |
| `plan_build_outline` | Planning | Propose | covered | plan_build_outline | Queues a structure record. Accept builds chapters and scenes with the same attribution as the command. |
| `plan_unbuild` | Planning | Propose | covered | plan_unbuild | Queues a structure record. Accept moves what a build created to Trash. |
| `plan_flash_synopsis` | Planning | Propose | covered | plan_flash_synopsis | Queues a structure record. Accept copies the step 1 sentence into the synopsis line. |
| `plan_set_scene_rows` | Planning | Propose | folded | propose_scene_rows | The grid's edits. Over MCP the same change is a queued scene-rows proposal. |
| `plan_what_changed` | Planning | Read | covered | plan_what_changed | Upstream text then and now, from git history. Data only. |
| `plan_import_outline` | Planning | Propose | covered | plan_import_outline | Queues a structure record. Accept adds rows linked to scenes. |
| `plan_row_links` | Planning | Read | covered | plan_row_links | How each row relates to the draft. |
| `plan_link_row` | Planning | Propose | covered | plan_link_row | Link or unlink a row and a scene. Immediate. |
| `plan_new_version` | Planning | Propose | covered | plan_new_version | Queues a structure record. Accept creates the new version; the source is only read. |
| `plan_left_behind` | Planning | Read | covered | plan_left_behind | First-draft scenes no row reuses. |
| `plan_draft_outline` | Planning | Read | covered | plan_draft_outline | A work's scenes with POV and synopsis lines, no prose. |
| `plan_remove` | Planning | Propose | covered | plan_remove | Queues a structure record. Accept drops plan state and keeps every note. |
| `epub_export` | Publishing | Act | covered | epub_export | Reading-copy EPUB. No ISBN and no cover. The language is an export option and is not stored. |
| `interchange_export` | Export | Act | covered | interchange_export | Markdown, plain text, HTML, OpenDocument, Word, Word for typesetting (`word-styled`), IDML (`idml`, optional `page` size), or Pandoc Markdown (`pandoc`, optional `language` and `subtitle`). |
| `installment_export` | Export | Act | gap |  | One file per episode in release order. Never into the replica. |
| `installment_last` | Export | Read | gap |  | Last exported release number, kept in app-data. |
| `manuscript_export` | Export | Act | gap |  | One work in standard manuscript format (DOCX or ODT). |
| `interchange_preview` | Export | Read | covered | interchange_preview | Preview of an interchange file. |
| `attribution_export` | Export | Act | covered | attribution_export | Attribution log for book text. |
| `interchange_import` | Import | Act | covered | interchange_import | Place a document as a book, chapters, a scene, or Compendium sheets. |
| `sync_status` | Remotes | Read | covered | sync_status | Git status. No credentials. |
| `github_status` | Remotes | Read | covered | github_status | Signed-in flag and login. No token. |
| `git_https_status` | Remotes | Read | covered | git_https_status | Whether HTTPS credentials exist. No password. |
| `s3_status` | Remotes | Read | covered | s3_status | Whether a bucket is configured. No keys. |
| `s3_list` | Remotes | Read | covered | s3_list | Snapshot names. |
| `drive_status` | Remotes | Read | covered | drive_status | Whether Drive is connected. No token. |
| `drive_list` | Remotes | Read | covered | drive_list | Snapshot names. |
| `sync_set_identity` | Remotes | Act | covered | sync_set_identity | Git author name and email. |
| `sync_set_remote` | Remotes | Act | covered | sync_set_remote | Remote URL. |
| `sync_run` | Remotes | Act | covered | sync_run | Get latest or save to remote. One writer. Lease stays in Rust. |
| `sync_conflict_files` | Remotes | Read | covered | sync_conflict_files | Files in a merge. |
| `sync_resolve_file` | Remotes | Act | covered | sync_resolve_file | Write the resolved text, or keep ours or theirs for a file that is not text. Never last-write-wins a chapter. |
| `sync_commit_merge` | Remotes | Act | covered | sync_commit_merge | Finish a merge. |
| `sync_abort_merge` | Remotes | Act | covered | sync_abort_merge | Abort a merge. |
| `github_create_private_repo` | Remotes | Act | covered | github_create_private_repo | Creates the repo after the writer has signed in inside the app. |
| `s3_backup` | Remotes | Act | covered | s3_backup | Snapshot to the configured bucket. |
| `s3_restore` | Remotes | Act | covered | s3_restore | Restore a snapshot. |
| `drive_backup` | Remotes | Act | covered | drive_backup | Snapshot to Drive. |
| `drive_restore` | Remotes | Act | covered | drive_restore | Restore a Drive snapshot. |
| `attribution_policy_get` | Attribution | Read | covered | attribution_policy_get | How book text is marked. |
| `attribution_inspect` | Attribution | Read | covered | attribution_inspect | Span counts and recent events. Not the keystrokes. |
| `attribution_report` | Attribution | Read | gap |  | Words by source per scene for the report panel. |
| `attribution_policy_set` | Attribution | Act | covered | attribution_policy_set | Policy. Not the keystrokes themselves. |
| `diag_snapshot` | Diagnostics | Read | covered | `diag_snapshot` | Counters only. The tool returns metrics and omits log lines. |
| `contact_profile_get` | Excluded | none | excluded |  | Legal name, address, phone, and email for manuscripts. App-data only, off the server. |
| `contact_profile_set` | Excluded | none | excluded |  | Personal contact details are never a tool. |
| `settings_file_summary` | Excluded | none | excluded |  | Settings → Settings file. The writer's own settings, not universe data. |
| `settings_file_export` | Excluded | none | excluded |  | Can hold contact details. The writer exports settings in the app. |
| `settings_file_preview` | Excluded | none | excluded |  | Shows this device's settings beside a file's. |
| `settings_file_import` | Excluded | none | excluded |  | Changes model providers and the backup address. A connection must not. |
| `github_sign_in_pat` | Excluded | none | excluded |  | Personal access token. Sign-in stays in the app. |
| `github_sign_out` | Excluded | none | excluded |  | Drops the GitHub token. |
| `github_device_start` | Excluded | none | excluded |  | Device flow. Opens a browser and holds a session secret. |
| `github_device_poll` | Excluded | none | excluded |  | Device flow secret. |
| `git_https_set` | Excluded | none | excluded |  | HTTPS password. |
| `git_https_clear` | Excluded | none | excluded |  | Clears the HTTPS password. |
| `git_ssh_status` | Excluded | none | excluded |  | SSH key flags and trusted host fingerprints. Host trust stays in the app. |
| `git_ssh_set_key` | Excluded | none | excluded |  | Imports an SSH private key and passphrase. |
| `git_ssh_clear` | Excluded | none | excluded |  | Removes the SSH key and passphrase. |
| `git_ssh_pending_host` | Excluded | none | excluded |  | Host key waiting for the writer to confirm. |
| `git_ssh_trust_host` | Excluded | none | excluded |  | Trusting a host key is the writer's decision, never a tool. |
| `git_ssh_forget_host` | Excluded | none | excluded |  | Changes which SSH hosts Sync trusts. |
| `settings_provider_set` | Excluded | none | excluded |  | Can store an API key. |
| `settings_provider_clear_key` | Excluded | none | excluded |  | Clears an API key. |
| `settings_provider_test` | Excluded | none | excluded |  | Sends a request with the writer's API key. |
| `settings_providers_list` | Excluded | none | excluded |  | Saved provider list for Settings and the Assistant panel. |
| `settings_provider_save` | Excluded | none | excluded |  | Can store an API key. |
| `settings_provider_make_default` | Excluded | none | excluded |  | Changes which saved provider spends the writer's key. |
| `settings_provider_remove` | Excluded | none | excluded |  | Deletes keychain entries. |
| `s3_set` | Excluded | none | excluded |  | Can store access and secret keys. Bucket prefs need a separate tool. |
| `s3_clear_keys` | Excluded | none | excluded |  | Clears S3 keys. |
| `drive_connect` | Excluded | none | excluded |  | OAuth. The token stays in the app. |
| `drive_sign_out` | Excluded | none | excluded |  | Drops the Drive token. |
| `settings_flags_get` | Excluded | none | excluded |  | Includes the MCP listener flag. |
| `settings_flags_set` | Excluded | none | excluded |  | Could turn the listener on or widen grants. |
| `settings_provider_status` | Excluded | none | excluded |  | Reports which provider is selected. Key material must stay out. Left off the server until a redacted status exists. |
| `mcp_connections_list` | Excluded | none | excluded |  | A connection must not list or edit connections. |
| `mcp_connection_create` | Excluded | none | excluded |  | Would mint a token. |
| `mcp_connection_reveal` | Excluded | none | excluded |  | Would reveal a token. |
| `mcp_connection_update` | Excluded | none | excluded |  | Would change grants. |
| `mcp_connection_revoke` | Excluded | none | excluded |  | Would revoke a token. |
| `outside_servers_list` | Excluded | none | excluded |  | Settings lists outside servers. A connection must not. Env values stay out. |
| `outside_server_preview` | Excluded | none | excluded |  | Settings shows the command before save. A connection must not. |
| `outside_server_save` | Excluded | none | excluded |  | Settings saves a server after confirmation. A connection must not. |
| `outside_server_replace` | Excluded | none | excluded |  | Settings replaces a server. A connection must not. |
| `outside_server_probe` | Excluded | none | excluded |  | Settings runs the server to list its tools. A connection must not. |
| `outside_server_approve` | Excluded | none | excluded |  | Settings pins the tools the writer approved. A connection must not. |
| `plan_pack_versions` | Excluded | none | excluded |  | Settings → Writing methods. Your saved versions of packs are app-data, not plan data (WM19). |
| `plan_pack_save_default` | Excluded | none | excluded |  | Saving a pack default is the writer's own action; agents get no tool that saves or resets defaults (WM19). |
| `plan_pack_reset` | Excluded | none | excluded |  | Resetting a pack to shipped is the writer's own action, with a warning (WM19). |
| `agent_grants_get` | Excluded | none | excluded |  | What agents may do, for the panel and for connections. A connection must not read its own limits. |
| `agent_grants_set` | Excluded | none | excluded |  | A connection must not change its own limits. |
| `agent_levels` | Excluded | none | excluded |  | The panel switch's levels. Settings chrome. |
| `agent_activity_list` | Excluded | none | excluded |  | The writer's review of agent actions in the Assistant panel. |
| `agent_activity_undo` | Excluded | none | excluded |  | Undo of an agent action is the writer's. An agent queues its own change instead. |
| `outside_server_remove` | Excluded | none | excluded |  | Settings removes a server. A connection must not. |
| `job_tool_approve` | Excluded | none | excluded |  | Workshop Allow or Deny for one outside call. A connection must not approve a call. |
| `open_url` | Excluded | none | excluded |  | Opens the OS browser. |
| `attribution_apply` | Excluded | none | excluded |  | Marks a paste in the open editor. Session chrome. |
| `attribution_blocked_paste` | Excluded | none | excluded |  | Session chrome. |
| `attribution_observe` | Excluded | none | excluded |  | Keystroke observation for the open editor. |

## Counts

216 commands. 109 covered, 4 folded, 20 gap, 83 excluded

