# MCP setup

AuthorAssist can answer an outside MCP client (Claude Desktop, Claude Code, Cursor, Codex, Gemini CLI, Grok CLI, or another client that runs a stdio server). The client does not open the book files. It launches `authorassist-mcp`, which connects to the app on this computer. One connection serves the whole app. After it connects, the client lists universes and opens one.

This is also how a subscription reaches a universe. AuthorAssist's own jobs use your API key or a local model. To use a Claude, ChatGPT, SuperGrok, Google AI, or Copilot subscription, run that vendor's own app (Claude Code, Claude Desktop, Codex, Gemini CLI, Grok CLI, …) with this connection. Your subscription stays in that app. AuthorAssist never asks for it.

The app has to be running, and **Listen for outside apps** turned on in Settings → MCP server. The client chooses the universe after it connects. Android does not listen.

## Loopback HTTP

Settings → MCP server can also listen on `127.0.0.1` when **Loopback HTTP** is on. That switch stays off until you turn it on, and it is shown only while the server is listening. The socket and `authorassist-mcp` remain the usual path.

The URL is `http://127.0.0.1:<port>/mcp`. The port defaults to 8756 and must be from 1024 through 65535. Each request sends `Authorization: Bearer` with the token from that connection. The token is shown with the URL when the connection is created, and again from that connection's row. There is no OAuth. The listener binds `127.0.0.1` only. A browser `Origin` other than `http://127.0.0.1:<port>` or `http://localhost:<port>` is refused.

## What the client can do

Settings → **Agent permissions** says what connections may do. Every connection shares the same settings. Each area has a level:

| Level | What a connection gets |
| --- | --- |
| **Off** | None of that area's tools |
| **Read** | The tools that read |
| **Propose** | Also the tools that queue a change for your Inbox |
| **Act** | Also the tools that change something at once |

The areas are Library, Manuscript (Editing in this file and in tool messages), Compendium, Inbox, Jobs, Metadata, Publishing, Export, Import, Sync and backup (Remotes), Planning, Attribution, and Diagnostics. Each one offers only the levels it has tools for. Changes to your text, and deletes, only ever queue: Act in Manuscript adds dictionary words, nothing more. At Act in Compendium, changes to pages apply at once. Each one is in the Assistant panel's Activity tab with Undo.

You can set the levels for every universe, for one universe, and for one work. A work wins over its universe, and a universe wins over every universe. An area you do not set uses the level above it. Compendium, Jobs, Sync and backup, Attribution, and Diagnostics are not about one work, so a connection's level there is set for the universe. **Read** is the starting point. **Set all to Read** lowers every area that is above Read and leaves an area that is Off alone. **Use the settings above** clears a universe or a work. If the settings file cannot be read, every area is Off until you choose again.

`tools/list` uses the widest level at any scope, so Propose on one work can list a tool that queues. A call uses the level for the open universe and the target book, and is refused when that level is too low.

Read tools, when their area is at Read or above: `read`, `grep`, `find`, `ls`, `compendium_as_of`, `compendium_list`, `compendium_read`, `compendium_image_abs`, `compendium_resolve`, `calculator`, `list_books`, `outline`, `diag_snapshot`, `universe_current`, `universe_list_recents`, `universe_open`, `book_tree`, `story_sources`, `book_board`, `book_list_tags`, `holdings_tree`, `holdings_departure`, `orphans_list`, `spell_lint`, `patch_list`, `patch_preview`, `chats_list_imported`, `job_status`. `compendium_list`, `compendium_read`, `compendium_image_abs`, and `compendium_resolve` omit a sheet whose `includeInAi` is false. `outline` is the scene list and reports the form as a novel. `book_tree` is the real tree and the form named in `work.json`. A missing `work.json` is a novel. `story_sources` lists what a book, act, chapter, scene, or Compendium entry contains, with words and bytes and no prose, so your client can read only what fits its context. It omits entries whose `includeInAi` is false. `diag_snapshot` returns process counters. It does not return log lines or secrets. `spell_lint` checks the text you send. That text is not logged. `universe_open` switches the open universe to an id from `universe_list_recents`. It does not take a path, create a universe, or clear a lock. It runs when Library is at Read.

`propose_compendium_patch` adds an inbox record at Propose. At Act the record applies at once and the reply starts with `Applied` instead of `Enqueued`. A record that deletes a page, or changes one with `includeInAi: false`, always waits. So does one that cannot be applied, and the reply says why.

These tools only add an inbox record, at Propose or Act: `compendium_set_image`, `report_findings`, `propose_manuscript_patch`, `book_create`, `book_delete`, `holdings_create_collection`, `holdings_create_snippet`, `holdings_set_aside`, `holdings_move_to_book`, `holdings_delete`, `holdings_empty_trash`, `holdings_book_from_collection`, `orphan_delete`, `orphan_restore`, `item_create`, `item_split`, `item_move`, `item_rename`, `item_delete`, `item_empty_trash`. A structure tool waits for Accept. Accept runs the same change the app command would run. The live command stays in the app.

At Act in Inbox, `accept_proposal` applies that connection's own proposals. `reject_proposal` drops them. Other connections' proposals, and patches from Extract, Check, and Workshop, stay on your Accept and Reject.

`spell_add_word` and `spell_remove_word` change the personal dictionary immediately, at Act in Editing. They do not add an inbox record.

`job_start` and `job_abort` run only at Act in Jobs. `job_start` starts Extract, Check, Workshop, or Recap with that job's packaged tools. A connection grant does not add `bash`, `edit`, or `write`. Recap still drafts only its one recap document. `patch_preview` does not accept the proposal.

`universe_settings_get`, `attribution_policy_get`, and `attribution_inspect` read at Read or above. `universe_settings_set` and `attribution_policy_set` write immediately, at Act. They do not add an inbox record and they do not change `nwProject.nwx`. Marking a paste stays in the app.

`epub_export` writes immediately, at Act in Publishing. It writes a reading-copy EPUB to a folder outside the universe and holds the write lock the way the app command does. It has no ISBN and no cover. `language` is an export option; the book does not store it. AuthorAssist does not typeset (#562).

`interchange_preview` reads at Read or above in Export. `interchange_export` and `attribution_export` write immediately, at Act. They write Markdown, plain text, HTML, OpenDocument, Word, Word for typesetting (`word-styled`, books and items only), IDML (`idml`, books and items only, with an optional `page` of `widthIn` and `heightIn`; 6 × 9 in when left out), Pandoc Markdown (`pandoc`, one work's books or items, with optional `language` and `subtitle`), or the attribution log outside the universe. They do not write a PDF or an EPUB and they do not take an ISBN. They do not hold the write lock. `interchange_import` writes immediately, at Act in Import. It places a document with the same placement as File → Import and holds the write lock for that call.

`sync_status`, `github_status`, `git_https_status`, `s3_status`, `s3_list`, `drive_status`, `drive_list`, and `sync_conflict_files` read at Read or above in Remotes. They return git status, whether GitHub, HTTPS, S3, and Drive are configured, snapshot names, and conflict paths. They do not return a token, a password, or a key. `sync_set_identity`, `sync_set_remote`, `sync_run`, `sync_resolve_file`, `sync_commit_merge`, `sync_abort_merge`, `github_create_private_repo`, `s3_backup`, `s3_restore`, `drive_backup`, and `drive_restore` write immediately, at Act. The write lock covers only the local change and is released before fetch, push, or a snapshot upload. A sync holds the run lock. A chapter conflict is resolved one file at a time. A file that is not text is resolved by keeping `ours` or `theirs`. Sign-in, device flow, and storing a token or a key stay in the app.

**Planning** ([Snowflake planning](snowflake-design.md#mcp-every-workflow-drivable-from-an-outside-agent)). `plan_get`, `plan_scopes`, `plan_preview`, `plan_tests`, `plan_scene_list`, `plan_method`, `plan_build_preview`, `plan_what_changed`, `plan_row_links`, `plan_left_behind`, and `plan_draft_outline` read when Planning is at Read or above. They return a work's plan, step checks, scene-list rows, the method's reference with your own choices, previews, and the draft outline, never prose. `plan_set_step`, `plan_still_fine`, `plan_ignore_check`, `plan_rename_step`, `plan_reorder_steps`, `plan_set_targets`, `plan_link_row`, `plan_set_cast`, `plan_edit_step` (a step's aim and the checks the writer picked), and `plan_set_shape` (a shape preset marked on the scene list) change the plan state in `work.json` through the same functions as the Plan view: immediately at Act, as a queued record at Propose. `plan_start`, `plan_add_step`, `plan_import_outline`, `plan_build_outline`, `plan_unbuild`, `plan_flash_synopsis`, `plan_new_version`, and `plan_remove` add a structure record that waits for Accept at propose and applies on enqueue at act; either way it runs the app's command and attributes text the same way. `propose_plan_patch` and `propose_scene_rows` queue plan-note text for your Inbox, only for notes in that work's Plan folder. No Planning tool writes form, release state, dates, or collection members. `book_create` (Library) takes an optional series shelf and story-order place, and `job_start` (Jobs) takes the Check scopes `plan` and `plan-vs-draft`. At Propose ([Agent permissions](snowflake-design.md#agent-permissions)) every Planning action, state changes included, queues a record for your Accept. At Act the plan-state tools write immediately, queued records apply as soon as they are queued, and each action appears in the Assistant panel's Activity tab with **Undo**. Undo refuses, changing nothing, when what it would put back has changed since.

**Prompts.** While the connection has at least one read tool, the server offers `story_editor` (arguments `bookId` and `item`, both optional). It asks your client to answer as an editor, not as a character, not to draft or rewrite your prose, and to use `story_sources` and the read tools within its own context. It is compiled into AuthorAssist and never read from the universe. A prompt is advice to a client AuthorAssist does not control; the inbox still governs anything it queues. The in-app story chat itself is not reachable over MCP. While the connection has a Planning read tool, it also offers `plan_coach` (arguments `bookId` and `step`), which describes whatever method the work uses, including a ladder of your own and the aims you wrote for its steps ([writing methods](writing-methods.md) WM3), and `snowflake_coach` (arguments `bookId` and `step`, both optional): reference for the method, your plan's state and your own choices (order, custom steps, steps turned off, ignored checks, target overrides), and the tools that fit. It describes rather than directs and ends by saying you decide how closely to follow the method.

The bridge does not read the universe. It reads one app-config file, `mcp-endpoint.txt`, sends the token, and copies bytes.

## Create a connection

1. Settings → MCP server.
2. Turn on **Listen for outside apps**.
3. Every area starts at Read. To let the client propose or make changes, raise an area in Settings → Agent permissions. A universe or a work can be more open or more closed than the rest.
4. Name the connection and create it. Copy the snippet. **Show configuration** on that connection opens the same snippet again.

The pane has a tab for each client. Each tab gives the snippet in the format that client reads. The token appears only in that text.

| Client | Where it reads the config | Format |
| --- | --- | --- |
| Claude Desktop | `claude_desktop_config.json`: Settings → Developer → Edit Config. macOS `~/Library/Application Support/Claude/`, Windows `%APPDATA%\Claude\` | JSON `mcpServers` |
| Claude Code | `claude mcp add --scope user` writes `~/.claude.json` | terminal command |
| Cursor | `~/.cursor/mcp.json` (or `.cursor/mcp.json` in one project) | JSON `mcpServers` |
| Codex | `~/.codex/config.toml` | TOML `[mcp_servers.authorassist]` |
| Gemini CLI | `~/.gemini/settings.json` (or `.gemini/settings.json` in one project) | JSON `mcpServers` |
| Grok CLI (Grok Build) | `~/.grok/config.toml` | TOML `[mcp_servers.authorassist]` |

Claude Desktop, Cursor, and Gemini CLI take the same JSON. Merge the `authorassist` entry into the file's `mcpServers` object:

```json
{
  "mcpServers": {
    "authorassist": {
      "command": "authorassist-mcp",
      "args": [],
      "env": {
        "AUTHORASSIST_MCP_TOKEN": "aamcp_…"
      }
    }
  }
}
```

Codex and Grok CLI take TOML:

```toml
[mcp_servers.authorassist]
command = "authorassist-mcp"
args = []
env = { AUTHORASSIST_MCP_TOKEN = "aamcp_…" }
```

Claude Code takes a command:

```sh
claude mcp add --transport stdio --scope user --env AUTHORASSIST_MCP_TOKEN=aamcp_… authorassist -- authorassist-mcp
```

When the bridge binary is installed beside the app, `command` is that path. Otherwise it is the name `authorassist-mcp`, which has to be on the client's `PATH`. Restart a desktop client after you change its file.

`apps/desktop/src/lib/mcp/fixtures/` holds one published example per client. A unit test checks each snippet against it. No test launches a client.

If the app is not running, or the server is off, the bridge exits with: `Open AuthorAssist and the universe first`. A closed universe is not a bridge error. After the client connects, it calls `universe_list_recents`, then `universe_open`.

## Revoke

Settings → MCP server → Revoke. That token stops working and the row disappears. Create a new connection when you want a new token.

## Where the binary comes from

Desktop bundles for Linux, Windows, and macOS include `authorassist-mcp`. The app never starts it. Android builds do not include it. The binary is not code-signed; signing is still an open question and is not required for dogfood builds.

A bundle build stages the binary, then compiles with the sidecar config:

```sh
scripts/stage-mcp-bridge.sh
npm run tauri -w authorassist-desktop -- build --config src-tauri/tauri.mcp.conf.json
```

`scripts/stage-mcp-bridge.sh` builds the release bin and copies it to `apps/desktop/src-tauri/binaries/authorassist-mcp-<target-triple>`. Run it on each OS you ship. `cargo build -p aa-mcp-bridge --release` writes `target/release/authorassist-mcp` for a PATH install without a bundle.
