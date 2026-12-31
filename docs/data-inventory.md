# Data inventory

| Field | Value |
| --- | --- |
| **Date** | 2026-12-08, confirmed 2026-12-23 |
| **Status** | Confirmed by the writer on 2026-12-23. |
| **Issue** | #413 |
| **Guard** | `apps/desktop/scripts/check-app-data.mjs` fails when the code names an app-data file, folder, keychain slot, or webview storage key that has no row here. |

This lists what AuthorAssist keeps outside the universe replica: app-data files and folders, keychain slots, and webview storage. The replica itself (`universe.json`, `compendium/`, `books/`, `chats/`, `patches/`) travels with Git Sync and with S3 and Drive snapshots. It is listed under "Not app-data".

"Sync today" and "Export today" say only what the code shows. S3 and Drive snapshots carry the exported replica plus the attribution store (`crates/s3-backup/src/archive.rs`, `write_zip`). Nothing else in app-data is in a snapshot or in Git.

## Classes

- **synced**: travels with Git Sync and with S3 and Drive snapshots.
- **exported**: a writer-facing export covers it, or will once the issue named in its row ships.
- **secret**: never leaves the device. API keys, tokens, SSH keys and passphrases, the MCP connection token.
- **device-local**: per-device state, a log, or a rebuildable cache. Deliberately not synced.

## App-data and device storage

| Name | Kind | Declared at | What it holds | Class | Sync today | Export today | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `settings.flags.json` | file | `crates/aa-engine/src/flags.rs` | Feature flags for this install: jobs, Workshop, the GitHub button, the MCP server and client, loopback HTTP and its port, Story chat. | device-local | no | no | confirmed 2026-12-23 |
| `plan-packs.json` | file | `crates/aa-engine/src/pack_versions.rs` | Planning pack versions the writer saved. | exported | no | settings file | confirmed 2026-12-23 |
| `agent-grants.json` | file | `crates/aa-engine/src/grants_store.rs` | What agents may do (Off / Read / Propose / Act) per area, for the Assistant panel and for MCP connections, with universe and book overrides. | device-local | no | no | confirmed 2026-12-23 |
| `agent-permissions.json` | file | `crates/aa-engine/src/grants_store.rs` | Old in-app agent levels. Read only when `agent-grants.json` is missing, never changed; remove after one release. | device-local | no | no | confirmed 2026-12-23 |
| `agent-activity` | dir | `crates/aa-engine/src/agent.rs` | Activity rows for agent actions. | device-local | no | no | confirmed 2026-12-23 |
| `mcp-connections.json` | file | `crates/aa-engine/src/mcp_host/mod.rs` | MCP connections and their token hashes (not the tokens). | device-local | no | no | confirmed 2026-12-23 |
| `secrets` | dir | `crates/aa-engine/src/mcp_host/mod.rs`, `mcp_client.rs` | Keychain fallback files: `mcp-conn-<id>` (the plaintext MCP connection token) and `mcp-srv-<id>-<name>` (outside-tool environment values). | secret | no | no | confirmed 2026-12-23 |
| `mcp-conn-<id>` | keychain slot | `crates/aa-engine/src/mcp_host/mod.rs` | An MCP connection token. | secret | no | no | confirmed 2026-12-23 |
| `mcp-srv-<id>-<name>` | keychain slot | `crates/aa-engine/src/mcp_client.rs` | An outside MCP tool's environment value. | secret | no | no | confirmed 2026-12-23 |
| `mcp-client-scratch` | dir | `crates/aa-engine/src/mcp_client.rs` | Scratch folder for an outside tool's run. Deleted when the run ends. | device-local | no | no | confirmed 2026-12-23 |
| `mcp-policy.json` | file | `crates/aa-engine/src/grants_store.rs` | Old MCP grants. Read only when `agent-grants.json` is missing, never changed; remove after one release. | device-local | no | no | confirmed 2026-12-23 |
| `mcp-servers.json` | file | `crates/aa-engine/src/mcp_client.rs` | Outside MCP tools the writer approved, pinned by hash. Paths are machine-specific. | device-local | no | no | confirmed 2026-12-23 |
| `mcp-endpoint.txt` | file | `crates/aa-engine/src/mcp_host/mod.rs`, `transport.rs` | The live MCP socket or pipe path, for clients. | device-local | no | no | confirmed 2026-12-23 |
| `mcp.sock` | file | `crates/aa-engine/src/mcp_host/mod.rs`, `transport.rs` | The MCP Unix socket while the server runs. | device-local | no | no | confirmed 2026-12-23 |
| `mcp-server.jsonl` | file | `crates/aa-engine/src/mcp_host/session.rs` | MCP server start and call log. | device-local | no | no | confirmed 2026-12-23 |
| `llm-providers.json` | file | `crates/aa-engine/src/llm.rs` | Saved model providers, without keys. | exported | no | settings file | confirmed 2026-12-23 |
| `llm-settings.json` | file | `crates/aa-engine/src/llm.rs` | Default provider and model choices. | exported | no | settings file | confirmed 2026-12-23 |
| `model-windows-reported.json` | file | `crates/aa-agent/src/model_limits.rs` | Context windows providers reported. A cache. | device-local | no | no | confirmed 2026-12-23 |
| `contact-profile.json` | file | `crates/universe/src/manuscript.rs` | Legal name, address, phone, and email for submissions. Never in the replica (FDD7). | exported | no | in the standard-manuscript export (DOCX, ODT); settings file, only when ticked | confirmed 2026-12-23 |
| `installment-exports.json` | file | `crates/aa-engine/src/commands.rs` | The last exported release number per universe and work. | device-local | no | no | confirmed 2026-12-23 |
| `recents.json` | file | `crates/aa-engine/src/commands.rs` | Recently opened universes on this machine. | device-local | no | no | confirmed 2026-12-23 |
| `device.json` | file | `crates/universe/src/lease.rs` | This device's id for the Sync lease. | device-local | no | no | confirmed 2026-12-23 |
| `authorassist.log` | file | `crates/aa-engine/src/diag.rs` | Diagnostics log. | device-local | no | no | confirmed 2026-12-23 |
| `stderr.log` | file | `crates/aa-agent/src/external.rs` | Error output of an outside MCP tool. | device-local | no | no | confirmed 2026-12-23 |
| `log.jsonl` | file | `crates/attribution/src/store.rs` | Attribution event log, under `attribution/<universe>/`. | exported | snapshots only | `attribution_export` | confirmed 2026-12-23 |
| `policy.json` | file | `crates/attribution/src/store.rs` | Attribution policy, under `attribution/<universe>/`. | exported | snapshots only | `attribution_export` | confirmed 2026-12-23 |
| `spans` | dir | `crates/attribution/src/store.rs` | Per-document span maps (who wrote which span), `attribution/<universe>/spans/<book>/<handle>.json`. | exported | snapshots only | `attribution_export` | confirmed 2026-12-23 |
| `sessions-staging` | dir | `crates/aa-engine/src/jobs.rs` | A job's transcript (`<job-id>.jsonl`) while it runs. Moved into the replica's `chats/` when the job ends. One that could not be moved is removed after 30 days. | device-local | no | no | confirmed 2026-12-23 |
| `universes` | dir | `crates/aa-engine/src/commands.rs` | The app-owned universe replicas themselves. | synced | Git Sync, snapshots | Export universe… (a folder); single works through File → Export | confirmed 2026-12-23 |
| `universe-staging` | dir | `crates/aa-engine/src/scratch.rs` | A universe while it downloads from its Git remote. Renamed into `universes/` when done; removed on failure, and leftovers from a crash are removed at the next Library load. | device-local | no | no | confirmed 2026-12-23 |
| `universe-staging.lock` | file | `crates/aa-engine/src/scratch.rs` | Empty. Locked while a download runs, so another copy of the app leaves it alone. | device-local | no | no | confirmed 2026-12-23 |
| `s3-backup.json` | file | `crates/aa-engine/src/s3.rs` | S3 bucket, region, and prefix. No keys. | exported | no | settings file | confirmed 2026-12-23 |
| `s3-keys.json` | file | `crates/aa-engine/src/s3.rs` | S3 keys when the keychain is unavailable. | secret | no | no | confirmed 2026-12-23 |
| `git-https.json` | file | `crates/aa-engine/src/git_creds.rs` | Git HTTPS credentials when the keychain is unavailable. | secret | no | no | confirmed 2026-12-23 |
| `git-ssh-key` | file | `crates/aa-engine/src/git_ssh.rs` | An imported SSH private key. | secret | no | no | confirmed 2026-12-23 |
| `git-ssh-passphrase.json` | file | `crates/aa-engine/src/git_ssh.rs` | The SSH key passphrase when the keychain is unavailable. | secret | no | no | confirmed 2026-12-23 |
| `ssh-known-hosts` | file | `crates/aa-engine/src/git_ssh.rs` | Host keys the app trusts for SSH remotes. | device-local | no | no | confirmed 2026-12-23 |
| `drive-token.json` | file | `crates/aa-engine/src/drive.rs` | Google Drive OAuth token when the keychain is unavailable. | secret | no | no | confirmed 2026-12-23 |
| `github-token.json` | file | `crates/github/src/lib.rs` | GitHub token when the keychain is unavailable. | secret | no | no | confirmed 2026-12-23 |
| `github-token` | keychain slot | `crates/github/src/lib.rs` | GitHub token. | secret | no | no | confirmed 2026-12-23 |
| `xai-api-key.json` | file | `crates/aa-engine/src/llm.rs` (`<slot>.json`) | A model API key when the keychain is unavailable. Other providers use `<provider>-api-key.json`. | secret | no | no | confirmed 2026-12-23 |
| `bedrock-access-key-id.json` | file | `crates/aa-engine/src/llm.rs` (also in the git secret scan) | Bedrock access key id fallback. | secret | no | no | confirmed 2026-12-23 |
| `bedrock-secret-access-key.json` | file | `crates/aa-engine/src/llm.rs` (also in the git secret scan) | Bedrock secret key fallback. | secret | no | no | confirmed 2026-12-23 |
| `bedrock-bearer.json` | file | `crates/aa-engine/src/llm.rs` (also in the git secret scan) | Bedrock bearer token fallback. | secret | no | no | confirmed 2026-12-23 |
| `git-https` | keychain slot | `crates/aa-engine/src/git_creds.rs` | Git HTTPS credentials. | secret | no | no | confirmed 2026-12-23 |
| `git-ssh-passphrase` | keychain slot | `crates/aa-engine/src/git_ssh.rs` | SSH key passphrase. | secret | no | no | confirmed 2026-12-23 |
| `google-drive` | keychain slot | `crates/aa-engine/src/drive.rs` | Google Drive OAuth token. | secret | no | no | confirmed 2026-12-23 |
| `s3-backup` | keychain slot | `crates/aa-engine/src/s3.rs` | S3 keys. | secret | no | no | confirmed 2026-12-23 |
| `aa-appearance` | storage key | `apps/desktop/src/lib/appearance.ts` | Light, dark, or system appearance. | device-local | no | no | confirmed 2026-12-23 |
| `aa.assistant.layout.v2` | storage key | `apps/desktop/src/lib/assistant/layout.ts` | Assistant panel layout and which chat follows which document. | device-local | no | no | confirmed 2026-12-23 |
| `aa.assistant.layout.v1` | storage key | `apps/desktop/src/lib/assistant/layout.ts` | The older layout, read once to migrate. | device-local | no | no | confirmed 2026-12-23 |
| `aa.editorLook` | storage key | `apps/desktop/src/lib/cm/formatted.ts` | Formatted or Source view. | device-local | no | no | confirmed 2026-12-23 |
| `aa.showSources` | storage key | `apps/desktop/src/lib/cm/sources.ts` | Whether attribution sources show in the editor. | device-local | no | no | confirmed 2026-12-23 |
| `aa.nav.mode` | storage key | `apps/desktop/src/lib/plan/steps.ts` | Plan view navigation mode. | device-local | no | no | confirmed 2026-12-23 |
| `aa.plan.hideHours` | storage key | `apps/desktop/src/lib/plan/steps.ts` | Whether the Plan view hides hour estimates. | device-local | no | no | confirmed 2026-12-23 |

Keychain entries use the service `aa_secrets::APP_ID`, one entry per slot. Model API key slots are named in `crates/aa-engine/src/llm.rs` at run time; the GitHub slot is in `crates/github`. The guard cannot see names built at run time.

## Not app-data

The guard finds these names in code, but they are not app-data the writer owns on this device.

| Name | Why |
| --- | --- |
| `universe.json` | Replica file. Synced with the universe. |
| `work.json` | Replica file under `books/<slug>/`. Synced with the universe. |
| `lease.json` | The Sync lease, in the replica and in the writer's S3 bucket. |
| `authorassist-merge.json` | Written under the replica's `.git/` while a merge conflict is open, so Abort merge can keep later saves. Removed when the merge finishes or is aborted. Never synced. |
| `latest.json` | Pointer object in the writer's S3 bucket. |
| `manifest.json` | Inside a snapshot zip. |
| `.authorassist` | Replica folder for the instance lock and rebuildable indexes. Never synced. |
| `chats/story` | Replica folder for Story chat sessions. Synced, hidden from the read tools. |
| `content` | Book folder inside a 1.5 project. |
| `publish` | Replica folder that typesetting used for themes, per-book marks, and covers. Opening a universe deletes it (#562); older copies stay in the writer's Git history and snapshots. |
| `settings.memory.json` | App-data file that held the typesetting memory limit. Startup deletes it with the `typeset-pages` cache (#562). |
| `auth.json` | A name the secret scan refuses to commit. Not a file AuthorAssist writes. |
| `models.json` | A name the secret scan refuses to commit; also a test-helper fixture name. |
| `claude_desktop_config.json` | Another app's config. The MCP client refuses to load it from the replica. |

## Decisions

The writer confirmed every class on 2026-12-23. The reasons for what stays on one device are in [`v1-design.md` § App data vs universe data](v1-design.md#app-data-vs-universe-data).

Fixed:

- #675: Export universe… copies a whole universe to a folder, and Open existing universe… opens one.
- #676: Export can include a book's notes, after its manuscript.
- #677: job transcripts leave `sessions-staging` once they are in the universe.
- #678: Settings → Settings file carries planning methods, model providers and defaults, S3 bucket details, and, when ticked, the contact profile. It holds no keys.

Left as they are:

- `agent-grants.json` and the two older files, `ssh-known-hosts`, and `installment-exports.json` stay on this device.
- Attribution is in S3 and Drive snapshots and in `attribution_export`. It stays out of Git and export folders.
- `commitChats` applies to Git Sync only. S3 and Drive snapshots always include chats, because a backup should be complete. Settings says so.

## Not covered by the guard

- Names built at run time with `format!` or `join` of variables (for example `<provider>-api-key.json`, `secrets/mcp-conn-<id>`, `sessions-staging/<job-id>.jsonl`, attribution `spans/`). These rows are kept by hand.
- Files whose names have no `.json`, `.jsonl`, `.txt`, `.log`, or `.sock` extension and are not `_DIR` constants (`git-ssh-key` and `ssh-known-hosts` are listed by hand).
- Rust code inside a `#[cfg(test)]` (or `#[cfg(all(test, …))]`) module.
- Keychain slots declared outside `apps/desktop/src-tauri/src`, such as those in `crates/aa-secrets` and `crates/github`.
- Webview storage set without a `*_KEY` constant, and IndexedDB.
