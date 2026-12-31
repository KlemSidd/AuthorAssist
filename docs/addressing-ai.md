# Book attribution

| Field | Value |
| --- | --- |
| **Status** | Normative for v1. Implements GitHub issue #14; code is issue #15. Amended by [Visibility](#visibility): an opt-in **Show sources** overlay in the editor, word totals by source, the share of each source still unchanged, and a sync rebase that keeps this device's sources for text a Get latest did not touch |
| **Product contract** | [`docs/v1-design.md`](v1-design.md) still wins on stack, replica, jobs, and FileFormatSpec 1.5 |
| **Scope** | Book `.nwd` **body** text only. Compendium is untracked |

This document is the implementation contract for book attribution. Do not implement against the earlier draft of this file.

The goal is an auditable, device-local history of how manuscript text entered AuthorAssist, so a writer can show the extent to which a book is their own work. It is **not** a cryptographic attestation, a watermark, or an AuthorAssist-hosted proof service.

---

## Locked decisions

1. **Track books, not the Compendium.** Compendium sheets may be typed, pasted, extracted, or generated as the writer wishes. They are a resource, not the manuscript.
2. **App-data, not the universe tree.** Attribution never lives next to `.nwd` files, never in `.authorassist/`, and never in Git remotes. Books remain valid FileFormatSpec 1.5 projects with no extra dialect.
3. **JSONL event log + rebuildable span map.** Not CRDT marks in the document, not a per-codepoint array on disk, not a sidecar inside `books/`.
4. **Granularity is spans of Unicode scalars** on the nwd **body** (recovery headers stripped). That is “each character” for lookup purposes. The log is coarser (coalesced edits).
5. **Attribute on Accept, not enqueue.** Rejected patches leave no manuscript spans. Findings (`kind: finding`) are not book text.
6. **`disablePaste` is per-universe, in app-data, default off** (paste allowed). Blocked pastes are logged without clipboard contents.
7. **The log is only as trustworthy as the person holding the device.** Product copy must say so. An external agent driving the UI can produce a 100% “user” log.
8. **No AuthorAssist data plane, no hosted attestation, no Draft/Expand.** V1 jobs stay Extract, Check, and Compendium-only Workshop. **Narrow exceptions:** the serial Recap job drafts one recap-role document through the patch queue; accepted text is `tooling-llm` with `job: "recap"`, exactly like other agent text (`v1-design.md` § Forms). [Selection rewrite](#selection-rewrite) replaces a span the writer selected when the writer applies it; that span is `tooling-llm` with `job: "rewrite"` (`v1-design.md` § Selection rewrite).

---

## What is tracked

| Surface | Tracked? |
| --- | --- |
| `books/<slug>/content/<handle>.nwd` **body** (the string `nwd_read` returns; `%%~` recovery lines stripped) | Yes |
| Recovery headers (`%%~name` / `%%~path` / `%%~kind`) rewritten on save | No — format machinery, not story text |
| `nwProject.nwx`, `ToC.txt`, book `meta/` | No |
| Compendium `.nwd` + overlay JSON | No |
| Chats, patch records, job traces | No (those already have their own logs) |
| Settings, feature flags, credentials | No |
| Merge-view **Accept** of a `kind: manuscript` patch | Yes — on apply |
| Merge-view **Reject**, or Accept of `kind: finding` / `kind: compendium` | No book spans. Compendium Accept may still create stub notes (below) |
| Stub notes upserted into a book when `generateStubNotes` is on | Yes — source `compendium` |
| Paste / drop into a **book** editor | Yes (`paste` or `blocked-paste`) |
| Paste into Compendium, chat, settings, or git URL fields | No |

Offsets are **Unicode scalar values** of the body. In Rust that is `chars()`. In JS, iterate code points (`for...of` / `codePointAt`), never `String.length` or `charCodeAt` (UTF-16). CodeMirror 6 positions are UTF-16; the editor converts before IPC. Do not use UTF-8 byte offsets.

Invariant of a span map: spans are sorted, non-overlapping, adjacent-coalesced when `source` and provenance match, and they cover `[0, body_scalar_len)` exactly. Empty file → empty `spans` array.

---

## Alternatives considered

### On-disk shape

| Option | Why not v1 |
| --- | --- |
| **CRDT / marks inside `.nwd`** | Pollutes FileFormatSpec 1.5; the local project and git diffs would see attribution as story text; would be pushed to the user’s remote. |
| **Per-file sidecar in the replica** (`content/<handle>.attr.json` or `.authorassist/attribution/`) | Either gets committed (attribution in Git, merge conflicts on every edit) or gitignored (lost on clone, still mixed into the 1.5 folder). Export of a book folder would have to special-case it. |
| **Per-codepoint tag array** | 100k–500k words ≈ 0.6–3M scalars. A byte-per-character map is several MB per book and is hostile to CodeMirror decorations. It also is not a history. |
| **Replay-only JSONL, no span map** | Percentages and “what is this paragraph?” require a full replay on every inspect. Fine for tiny logs, not for a novel written over months. |
| **JSONL + span map in app-data (chosen)** | Matches `patches/log.jsonl` and `logs/authorassist.log`. Outside the replica jail. Git Sync cannot leak it. Rebuildable: if a span file is missing but the log exists, #15 may replay; if both are missing, the file is `imported` on next observe. |

### Granularity

The draft said “each character.” V1 honors that as **addressability**, not as the on-disk row shape.

| Option | Cost at 500k words | Decision |
| --- | --- | --- |
| One stored tag per scalar | ~3M rows / multi-MB; editor paint is unusable | No |
| One log line per CodeMirror transaction | Keystroke-level JSONL, tens of millions of lines over a novel | Input to the coalescer only |
| Coalesced spans + debounced log events (chosen) | Typical novel: hundreds to low tens of thousands of spans after coalesce (a 100k-word paste is **one** span). Log grows with editing sessions, not with character count | Yes |

Editor performance budget for #15:

- Never add a decoration per character. The **Show sources** overlay ([Visibility](#visibility)) adds one mark decoration per span, only for spans that cross the visible ranges, and only while the writer has it on. It is off by default.
- Classify transactions in an `updateListener` / `transactionFilter`; batch IPC to Rust on a ~300–500 ms quiet window, on blur, and before save / job_start / sync_run.
- Span apply is splice-by-offset plus coalesce of neighbors. Target: well under 16 ms for a 10k-span map on desktop.
- JSONL is append-only. Rotate `log.jsonl` at 20 MB × 3, same idea as `logs/authorassist.log`. Span maps are the current state and are rewritten atomically (temp-then-replace).

---

## On-disk schema

### Location

Tauri `app.path().app_config_dir()` (same root as `settings.flags.json`, `device.json`, `llm-settings.json`, `logs/`).

```
{app_config_dir}/
  attribution/
    {universeId}/                 # universe.json `id`, not the folder name
      policy.json
      log.jsonl                   # append-only events
      log.jsonl.1                 # rotated, optional
      log.jsonl.2
      spans/
        {bookId}/
          {handle}.json           # current map for books/<slug>/content/<handle>.nwd
```

`universeId` is the stable `universe.json` `id`. Do not key by replica path (export/import and app-owned `universes/<id>/` would orphan the log).

`handle` is the 13-hex file handle. `bookId` is `universe.books[].id`.

Permissions: same as other app-data JSON (not world-readable by policy; on Unix 0600 is preferred, matching `git-https.json`). Not a secret in the keychain sense; `git-sync` `is_secret_path` does not need a new name because these files are not in the replica.

### Gitignore and the replica

Write **nothing** under the universe root for attribution in v1. The default universe `.gitignore` does not grow a new entry. `.authorassist/` stays rebuildable caches only.

If a future PR is tempted to cache spans in the replica: refuse. That would put attribution in Git or in export folders.

### `policy.json`

```json
{
  "schemaVersion": 1,
  "universeId": "01j7zaexample",
  "disablePaste": false,
  "updatedAt": "2026-09-10T12:00:00Z"
}
```

Missing file = defaults (`disablePaste: false`). CamelCase on disk, matching `settings.flags.json`.

A policy write always appends a `policy` event to `log.jsonl` (old value, new value, `deviceId`).

### Span map (`spans/{bookId}/{handle}.json`)

```json
{
  "schemaVersion": 1,
  "universeId": "01j7zaexample",
  "bookId": "the-wake",
  "path": "books/the-wake/content/a1b2c3d4e5f6a.nwd",
  "bodyHash": "sha256-hex of UTF-8 body",
  "scalarLen": 412,
  "updatedAt": "2026-09-10T12:00:00Z",
  "spans": [
    { "start": 0, "end": 10, "source": "boilerplate" },
    { "start": 10, "end": 180, "source": "user" },
    {
      "start": 180,
      "end": 412,
      "source": "tooling-llm",
      "patchId": "pat_01J7ZA",
      "job": "check",
      "checkedAgainstCompendium": true
    }
  ],
  "entered": [
    { "source": "boilerplate", "scalars": 10 },
    { "source": "user", "scalars": 190 },
    { "source": "tooling-llm", "scalars": 232 }
  ]
}
```

`entered` (optional, default empty; added by [Visibility](#visibility)) lists, per `source`, every scalar that **entered** this file under that source since the map's last reset. `apply_changes`, `accept_manuscript`, and `mark_whole` add the inserted lengths. Deletes do not subtract. A reset (`observe` with whole-file `imported`) sets `entered` to `{ "imported": scalarLen }`. A [sync rebase](#sync-rebase) adds only the incoming inserts to `imported`. An empty or missing list (a map written before this field existed) reads as the current counts (no history yet). `schemaVersion` stays 1: the field is additive and readers ignore unknown fields.

`bodyHash` is SHA-256 of the body bytes as `nwd_read` / `content_hash` already compute (UTF-8, Unix newlines, no `%%~` lines).

`source` enum (closed in v1):

| `source` | Meaning |
| --- | --- |
| `boilerplate` | App-generated template text (new-book / new-scene headings; see [Event types](#event-types)) |
| `user` | Typed, deleted, or edited in the book editor by a human-looking input event; merge-view edits that are **not** in the agent’s `proposedText` |
| `paste` | Clipboard or drop whose origin we cannot prove is this book editor |
| `tooling-software` | Deterministic app rewrite (heading sync on rename, find-and-replace if we ship it as a command, etc.) |
| `tooling-ai-ml` | Reserved for an automatic non-LLM rewrite. The local spelling checker only underlines; a suggestion the writer applies is `user` |
| `tooling-llm` | Body bytes that landed because a `kind: manuscript` patch was **Accepted** (Check is the v1 path; an outside MCP client is the other when `propose_manuscript_patch` and `accept_proposal` are **write**, tagged with `origin`) |
| `compendium` | Body inserted by stub-note upsert from a Compendium entry |
| `imported` | First observation, hash mismatch after Git/external change, or restore without a matching span file |

Optional provenance on a span (omit when unused): `patchId`, `job` (`extract` \| `check` \| `workshop` \| `git-merge` \| `mcp`), `sessionId`, `checkedAgainstCompendium` (boolean), `origin` (object, only when `job` is `mcp`: `{ kind: "mcp", connectionId, connectionLabel, clientName?, clientVersion? }`, copied from the accepted patch record). `origin` takes part in provenance equality, so text from two connections never coalesces into one span.

### Event (`log.jsonl` one object per line)

```json
{
  "schemaVersion": 1,
  "id": "att_01J7ZC",
  "ts": "2026-09-10T12:00:00.123Z",
  "universeId": "01j7zaexample",
  "deviceId": "dev_…",
  "op": "insert",
  "source": "user",
  "bookId": "the-wake",
  "path": "books/the-wake/content/a1b2c3d4e5f6a.nwd",
  "from": 10,
  "to": 10,
  "insertLen": 40,
  "deleteLen": 0,
  "bodyHashAfter": "sha256-hex",
  "patchId": null,
  "job": null,
  "sessionId": null,
  "checkedAgainstCompendium": false,
  "origin": null,
  "policy": null,
  "reason": null
}
```

| `op` | When |
| --- | --- |
| `create` | New `.nwd` body from `book_create` / `item_create` (boilerplate heading) |
| `observe` | First open, import, or hash mismatch; whole body becomes `imported` unless a matching span file exists |
| `insert` / `delete` / `replace` | Editor or tooling change |
| `undo` / `redo` | Inverts the last span mutation for that document; **not** reclassified as `user` insert of the restored text |
| `accept` | `patch_apply` of a manuscript file (and, separately, stub upsert — see Compendium) |
| `reject` | `patch_reject` of a manuscript record (no span change; audit only) |
| `policy` | `disablePaste` flipped |
| `blocked-paste` | Paste or drop refused because `disablePaste` is true |

**Never store scene text, clipboard text, or proposed patch text in this log.** Lengths, offsets, ids, and hashes only. That matches the existing observability rule: do not log full scene text at info.

`deviceId` is the id in app-data `device.json` (already used for `lease.json`).

`policy` is used only on `op: policy`, e.g. `{ "disablePaste": true }`.

`origin` is set only on `accept` / `reject` events of `job: "mcp"` records (see [Tooling — LLM](#tooling--llm)); otherwise `null`.

`reason` is a short machine token, not prose: `hash-mismatch`, `import`, `missing-map`, `external-watch`, `restore`, `sync-rebase`.

---

## Event types

### Boilerplate

Counts as `boilerplate` (and only this):

- New book seed documents from `nw-format` `create.rs`: the heading line plus the trailing blank line, e.g. `# Title\n\n`, `## Chapter\n\n`, `### Scene\n\n` (exact prefix depends on the item’s heading level).
- New FILE from `item_create` whose initial body is that same empty heading template.
- Not: recovery headers (unstored).
- Not: user-typed headings later.
- Not: stub-note bodies (`# Name\n\n@tag: …` is `compendium`).

If the user immediately types after the template, those scalars are `user`. If they delete the template and write a different heading, the new heading is `user`.

### User

CodeMirror user events such as `input.type`, `input.keyboard`, `delete.forward`, `delete.backward`, `delete.selection`, composition, and pointer-based edits that are not paste/drop.

Find/replace **inside the book editor** that the user confirms is `user` in v1 (it is a human edit). A dedicated app-wide rename command, if added, is `tooling-software`.

### Paste (external clipboard)

`input.paste` and text `input.drop` in a book editor.

**Same-editor move:** on copy/cut from a book editor, stash in memory `{ path, from, to, spans, textHash }`. On paste, if the clipboard payload still matches that stash, inherit the copied spans (cut also deletes at the source). That is not `paste`; it is a move of already-attributed text. If the stash misses or the bytes differ, classify as `paste`.

Do not try to detect “this clipboard came from the Compendium editor.” Intra-app copy from Compendium → book is `paste` unless we later add an explicit Insert-from-Compendium command (that command would be `compendium`).

### Tooling — software

Deterministic writes of book body that are not the editor caret and not an LLM patch:

- App rewrites the first heading in the `.nwd` body because the tree **rename** says so (only if #15 actually changes the body; nwx-only rename is untracked).
- Stub-note **create** is **not** this; it is `compendium`.
- Future non-ML tidy (strip extra blanks, forced Unix newlines in the body) — only if it changes scalars the user can see.

Autosave that only restores `%%~` headers does not emit an event.

### Tooling — AI/ML

Reserved enum value `tooling-ai-ml`. The editor's local spelling underlines do not emit it. A suggestion the writer applies is a `user` edit (`input`). An automatic rewrite, if one is ever added, would use `tooling-ai-ml` only when it is not an LLM.

### Tooling — LLM

The v1 path from a model into a book is:

1. Check (only) may `propose_manuscript_patch`.
2. The record sits in `patches/pending/`. **No attribution yet.**
3. User Accepts. `patch_apply` writes `resolvedText` (or `proposedText` if the merge view was untouched).
4. Rust attributes the **accepted manuscript body** (see [Accept / reject](#accept--reject-patches)).

Extract and Workshop cannot enqueue manuscript patches. If they ever did, the same Accept rule would apply; do not attribute at enqueue.

**Recap job** (narrow exception, [`v1-design.md` § Forms](v1-design.md#recap-job-narrow-exception-to-no-draftexpand)). `propose_recap_patch` queues one `kind: manuscript` record for one recap-role `.nwd`, with `job: "recap"`. The same Accept rule applies: nothing is attributed at enqueue; accepted text is `tooling-llm` with `job: "recap"`. `checkedAgainstCompendium` stays false for recap.

**Forms.** Every form keeps manuscript files at `books/<slug>/content/<handle>.nwd`, so span maps and events are unchanged. `books/<slug>/work.json` is metadata, not book body, and is untracked. A compiled collection reads member works in place and copies no text, so member attribution is untouched. Seeded preset documents are `boilerplate` like today's seeds.

`checkedAgainstCompendium: true` on the span/event when the accepted record’s `job` is `check` (Check’s whole purpose is comparison to the Compendium). This is a flag on LLM spans, not a second source. The source remains `tooling-llm`.

**Outside MCP clients** (decision D2 in [`v1-design.md` § MCP](v1-design.md#mcp-decisions)). `propose_manuscript_patch` set to **write** may queue `kind: manuscript` records with `job: "mcp"` and an `origin`. Nothing is attributed at enqueue. On Accept, whether the writer accepts in the inbox or that connection's `accept_proposal` is **write** and the client calls it, changed scalars are `tooling-llm` with `job: "mcp"`, `origin`, and `checkedAgainstCompendium: false`; the `accept` event carries the same `origin`. The desktop host records that attribution. The library test helper applies the record and does not attribute. The `source` enum stays closed; `origin` is what distinguishes outside agents from Check. `connectionLabel` is the name the writer gave the connection and is the trusted field; `clientName` / `clientVersion` are self-reported by the client and the inspect UI shows them as “reported as …”.

**Story chat paste** (decided by the writer, 2026-11-30; [`v1-design.md` § Story chat](v1-design.md#pasting-chat-text-into-a-book-writer)). Story chat answers are not manuscript text and no span is written for them. When the writer copies text out of the story chat pane (its Copy button or a selection) and pastes it into a book editor, the inserted scalars are `tooling-llm` with `job: "story-chat"` and the chat's `sessionId`, not `paste`. A paste matches when it is the copied text or a run of at least 12 characters of it, compared with whitespace squashed. The universe's Disable paste setting still blocks every clipboard paste, chat text included. Rust records `job` on an editor change only for this case and for [Selection rewrite](#selection-rewrite): a change that names a job on any source other than `tooling-llm`, or a job other than `story-chat` or `rewrite`, is stored without a job. A Compendium patch the chat queues (when the writer allowed it) follows the Accept rule with `job: "story-chat"`.

### Selection rewrite

Decided by the writer, 2026-12-02 ([`v1-design.md` § Selection rewrite](v1-design.md#selection-rewrite)). The writer selects prose, asks for a rewrite, previews it, and chooses Apply. Apply replaces the span in one editor transaction, and the inserted scalars are `tooling-llm` with `job: "rewrite"`, recorded with that editor change, not as `user` or `paste`. Nothing is attributed before Apply, and Discard records nothing. Undo removes the span and its attribution with it. A later copy of that span within the app keeps `tooling-llm`; a writer edit inside it afterwards is `user`. `checkedAgainstCompendium` is false. The attribution report labels it "Rewrite".

### Compendium-sourced inserts

See [Compendium → book](#compendium--book).

### Imported / first observation

When a book `.nwd` is first seen with no span file, or the span file’s `bodyHash` does not match disk:

- Replace the map with one `imported` span covering the whole body (or empty if the body is empty).
- Append `op: observe` with `reason` `import` | `missing-map` | `hash-mismatch` | `external-watch` | `restore`.

Do **not** label pre-AuthorAssist or Git-pulled text as `user`. That would claim authorship the app did not see.

---

## Disable paste

| Field | Value |
| --- | --- |
| **Where** | `attribution/<universeId>/policy.json` → `disablePaste` |
| **Not where** | `universe.json` (would Sync to remotes and leak a contest/policy choice into git); not `settings.flags.json` (that file is app-install: jobs / workshop / GitHub button) |
| **Default** | `false` (paste allowed) |
| **Scope** | Book source editors for that universe only |
| **Does not apply** | Compendium editor, chat, Settings fields, merge view (Accept/Reject hunks are not clipboard paste), native copy |

When `disablePaste` is true:

- Filter paste and text-drop in the book CodeMirror host. The document does not change.
- Append `op: blocked-paste` with `path`, `insertLen` (scalar length we **would** have inserted, if known), no text.
- Show a non-blocking editor hint: paste is off for this universe; change it in Settings → Attribution.

When the user toggles the setting, append `op: policy` and write `policy.json` under the same short `write_mu` as other app-data settings (this is not a replica mutation; do not take `run_mu`).

Enforcement is in the editor (webview). That is a user aid plus a log, not a security boundary: the admitted threat is already “someone driving the UI.” Rust still refuses to invent a `user` classification for `patch_apply`.

IPC for #15: `attribution_policy_get` / `attribution_policy_set` keyed by open universe id.

---

## Compendium → book

V1 features that write **book** `.nwd` body from Compendium data:

| Feature | Writes book live? | Attribution |
| --- | --- | --- |
| **Stub notes** (`generateStubNotes`) | Yes, after a successful Compendium **Accept** (and today also after in-app Compendium sheet save). Body is `# {name}\n\n@tag: {tag} \| {name}\n\n%Short: \n` | `source: compendium`, `op: accept` or `insert` with `reason` omitted; `path` is the stub `.nwd` |
| Extract | No (Compendium patches only) | None on books |
| Workshop | No (Compendium patches only) | None on books |
| Check manuscript patch | Not live; queue then Accept | `tooling-llm` (flag `checkedAgainstCompendium`) |
| Selection rewrite | Yes, when the writer chooses Apply in the editor | `tooling-llm`, `job: "rewrite"` |
| Check findings | No file write | None |
| User copy from Compendium editor, paste into a book | Clipboard | `paste` (or `blocked-paste`) |
| Import of a 1.5 book folder | Copies existing files | `observe` / `imported` |

There is no v1 “insert Compendium quote into the scene” command. Do not add one in #15.

Stub upsert that **skips** because a NOTE with that name already exists: no new event.

Workshop/Extract must not grow a book-write path in order to “have something to attribute.”

---

## Accept / reject patches

Record attribution when the user **Accepts**, never when the agent enqueues.

### `kind: manuscript`

On `patch_apply` for each file under `books/<slug>/content/*.nwd`:

Let `base` = body currently on disk (must still match `baseHash`, else stale — no apply, no attribution).  
Let `proposed` = record `proposedText` body (strip `%%~` if the agent included them).  
Let `resolved` = merge-view `resolvedText` if provided, else `proposed`.

Build the new span map from `resolved`:

1. Start from the existing map for `base` (or one `imported` span if missing).
2. Diff `base` → `resolved` as a list of delete/insert hunks (any standard Myers/similar is fine; this is **not** the UI `diff` field).
3. For each insert hunk in `resolved`:
   - If the inserted bytes are a subsequence of `proposed` at the corresponding region (practical v1: the insert equals the `proposed` hunk for that range, or `resolved == proposed` for the whole file), tag those scalars `tooling-llm` with `patchId`, `job`, `sessionId`, `checkedAgainstCompendium` as above.
   - Otherwise tag them `user` (the writer edited the merge view).
4. Deleted scalars drop out of the map. Unchanged regions keep prior sources.
5. Coalesce. Write the span file. Append one `op: accept` event per file with `insertLen` / `deleteLen` totals and `bodyHashAfter` of `resolved`.

`resolved == proposed` (Accept remaining / Accept all with no hunk edits) is the common path: every changed scalar is `tooling-llm`.

Whole-file replace (`newFile`, or the user replaced everything in the merge view): the new body is classified by the same rule; there is no remaining `base` span.

`deleteFile`: remove the span file; append `accept` with `deleteLen` = old length. (Manuscript deletes are rare and already user-confirmed.)

### `kind: compendium`

No book span updates **except** stub-note upserts that actually write a new book `.nwd`. Those writes are `compendium`, not `tooling-llm`, even if the Compendium sheet itself came from Extract.

### `kind: finding`

Ack only. No book spans. No attribution event required (the patch queue already logs accept in `patches/log.jsonl`).

### Reject

`patch_reject` of a manuscript record: optional `op: reject` with `patchId` and `path`s, no span changes. Skip `reject` events for compendium/finding if they add noise; they are not book text.

### Git conflict merge

Resolving a `.nwd` git conflict in the same merge UI is not an LLM patch. Hunks accepted from “theirs” become `imported` (text this device did not type). Hunks kept from “ours” keep existing local spans if `bodyHash` still matches ours; if the write is a mixed document, treat unchanged-ours ranges as prior sources and incoming-theirs inserts as `imported`. Do not mark git resolution as `user` or `tooling-llm`.

---

## Hash mismatch, Sync, and other devices

The span map is valid only while `bodyHash` matches the body.

| Event | Span map |
| --- | --- |
| Local editor edits, attributed through IPC | Update in place |
| `nwd_write` from the editor after flushed changes | `bodyHash` updates; should already match |
| Git Get latest / Sync merge changes a tracked `.nwd` | [Sync rebase](#sync-rebase) when the map matched the pre-merge body; otherwise `observe` + whole file `imported` |
| Watcher sees an external write | Same |
| Replica restore from S3/Drive **with** attribution sidecar | Restore span files + log; verify hashes; mismatch → `imported` |
| Replica restore **without** attribution sidecar | `observe` `reason: restore` |

#15 did not rebase spans across a merge; every changed file reset to `imported`, so a writer on two devices lost this device's sources for a whole scene after one remote edit. [Sync rebase](#sync-rebase) narrows that to the text the merge actually changed. Product copy still holds: the log covers editing done in AuthorAssist **on this device**. Git Sync of the novel does not move the log. Text typed on another device arrives here as `imported`.

### Sync rebase

After a Sync or Get latest that changes a tracked book `.nwd`, Rust rebases that file's span map instead of resetting it:

1. Before the merge writes the working tree, read the local body of each book `.nwd` that the incoming tree changes (git2 tree-to-tree diff of `HEAD` against the merge target, book content paths only). Read nothing else.
2. After the merge, for each of those files whose span map `bodyHash` equals the pre-merge local body: diff pre-merge → post-merge (the same character diff `accept_manuscript` uses). Unchanged ranges keep their spans. Inserted ranges are `imported`. Deleted ranges drop out.
3. Coalesce, write the map, add the inserts to `entered.imported`, and append one `observe` event with `reason: "sync-rebase"`, `insertLen`, `deleteLen`, and `bodyHashAfter`.
4. A file whose map did not match the pre-merge body (or has no map) resets to whole-file `imported` as before, `reason: "hash-mismatch"`.

This runs in the sync command under `run_mu`, after network I/O, with `write_mu` held only for the map writes (app-data, not the replica). It never classifies incoming text as `user` or `tooling-llm`. Git conflict resolution keeps its own rule ([Git conflict merge](#git-conflict-merge)). A file the watcher sees change outside a sync still resets to `imported`.

`deviceId` on every event makes a later concatenation of two devices’ logs possible. Do not merge JSONL automatically in v1.

---

## Backup

Git is canonical **Sync of the universe**, not of attribution.

When S3 / Drive snapshots land (issues #16 / #17):

- Snapshot the replica as already designed.
- **Also** include `{app_config_dir}/attribution/{universeId}/` as a **sibling** object in the archive (e.g. `attribution/` next to the universe root inside the zip/prefix), never inside `books/`.
- Restore-with-confirm restores that sibling if present.
- If the user restores only the 1.5 tree, attribution is absent and files observe as `imported`. That is correct, not a bug.

#15 may ship a **manual export** of `attribution/<universeId>/` (zip or folder copy) from the inspect UI so dogfood does not wait on S3/Drive.

---

## Privacy / threat / product copy

Use this meaning in Settings and in any inspect/export chrome. Do not soften it.

> The attribution log is a local record of how book text entered AuthorAssist on this device. It is not a certificate, watermark, or third-party audit. Anyone who can type in the editor — including another agent driving this UI — will be recorded as the user. Text an outside app queued through an MCP connection and you accepted is recorded as tool-written under the name you gave that connection. A reviewer should trust this log only as far as they trust the person who produced it.

Implications that stay in v1:

- No AuthorAssist-hosted attestation service.
- No model-provider watermark verification.
- No claim that disable-paste stops an automated driver (it only stops clipboard paste in our editor and logs the attempt).
- Logs do not include manuscript bytes; exporting the log does not export the novel. Exporting the novel does not export the log.

Webview has no filesystem and no keys (existing invariant). Attribution IPC is classified changes and policy, not a new FS API.

---

## Visibility

The log is only useful if the writer can see it. This section supersedes the #15 "no overlay" rule and the minimum inspect UI below.

### Names

Product copy never shows the `source` token. It shows:

| `source` | Label | Hover detail |
| --- | --- | --- |
| `user` | Written here | — |
| `paste` | Pasted | — |
| `boilerplate` | Template | — |
| `tooling-software` | App rewrite | — |
| `tooling-ai-ml` | Automatic (not AI chat) | — |
| `tooling-llm` | AI, accepted | `Check`, `Recap`, `Rewrite`, `Story chat`, or `From {connectionLabel} (MCP)` plus "reported as {clientName}" when present; "checked against the Compendium" when that flag is set; the patch id |
| `compendium` | From the Compendium | — |
| `imported` | Imported | "Came in by import, Git, or restore, or was here before this device saw it" |

### Show sources (editor overlay)

- A **Show sources** toggle on the editor toolbar. Off by default. Remembered per device in the webview (a convenience, like the appearance choice). Book editors only, never Compendium sheets.
- On: every span whose source is **not** `user` gets a tinted background (one color per source, a legend beside the toggle). `user` text stays unpainted, so what is not the writer's own stands out on the page. Hover shows the label and detail above.
- Built from the span map the editor already holds after `attribution_observe` / `attribution_apply`; no new IPC per keystroke. Typing inside a tinted span shows the new text as unpainted (`user`) as soon as the local map updates; the editor splices its local copy on each classified change so the overlay does not wait for the batched flush.
- Decorations cover only the visible ranges and rebuild when the map or viewport changes. Off means no decorations and no listener cost.
- A small bar in the status bar shows the open scene's share by source (word-weighted) whenever a book scene is open, overlay on or off.

### Words by source

Counts shown to the writer are **words**, not scalars. A counted word (FileFormatSpec 1.5 rules, `crates/nw-format` `count.rs`) belongs to the source of its first scalar. Rust computes this from the body and the span map; the sum over sources equals the file's word count.

### How much is unchanged

For each source, **unchanged** = surviving scalars ÷ `entered` scalars for that source. "Imported: 82% unchanged" means 18% of the imported text has since been rewritten or deleted. "AI, accepted: 40% unchanged" means the writer reworked most of what they accepted. Shown as a percentage only (deleted text is gone, so there is no word count for it). Hidden for a source with nothing entered.

### Attribution report

- Opened from **Tools → Attribution report** in the writing window (and from Settings → Attribution). A panel, not a window that leaves the book.
- One row per book, act, chapter, and scene, using outline names (never `.nwd` paths): total words, a stacked bar by source, and the unchanged share per source on hover.
- Rust command `attribution_report(bookId)`: per tracked file of that book, `{ handle, path, words: [{source, words}], scalars: [{source, scalars}], entered: [{source, scalars}], stale }`. `stale` means the body no longer matches the map; the file then counts as `imported` in the report (nothing is written). Rust reads each scene body itself (no `NwProject::open`, no body sent to the webview). The webview rolls rows up through the outline tree it already has. Refreshed on open, after save, and after Accept.
- The honesty paragraph from [Privacy / threat / product copy](#privacy--threat--product-copy) stays at the top, plus one line: "Get latest marks text from your other devices as Imported on this device."
- Recent events stay, with labels and outline names instead of tokens and paths. Export stays.
- When Show sources is on, outline rows for scenes, chapters, acts, and the book show a thin stacked bar from the same report.

## Inspect UI (minimum for #15, superseded by Visibility)

Not a polished “proof package,” enough to dogfood:

- Settings → Attribution (per open universe): `disablePaste` toggle; the honesty paragraph above; button to open the log viewer.
- Viewer: per book file, counts of scalars by `source` (percentages); recent events (op, source, path, lengths, time). No syntax-colored overlay in the editor.
- Export the universe’s `attribution/<id>/` directory.

Hidden when no universe is open. Not a menubar badge.

---

## Non-goals (v1)

- Tracking Compendium text, chats, nwx, or recovery headers.
- AuthorAssist-hosted proof, notarization, or “AI percentage” submitted to a third party.
- Draft / Expand jobs (except the narrow Recap job above), character RP, or any live agent write of `.nwd`.
- Spellcheck as a product feature; do not use attribution to reopen it.
- Per-character decorations, or an overlay that is on by default.
- CRDT, operational transform, or carrying `user` / `tooling-llm` sources across devices (text from another device is `imported` here; [sync rebase](#sync-rebase) only keeps this device's sources for text the merge did not change).
- Putting attribution in Git, in export folders, or in FileFormatSpec.
- Trusting the log against a hostile holder of the device.
- Blocking paste in Compendium or in the merge view.

---

## Implementation notes for #15 (not this spec PR)

Rust owns the files. The webview classifies editor transactions and calls IPC; it never writes `attribution/` itself.

Suggested crate layout: `crates/attribution` (schema types may live in `crates/aa-ipc` + `packages/schemas/`, matching patches). Jail: paths in events must be replica-relative `books/<slug>/content/<handle>.nwd`. Refuse anything else.

Editor:

- Book `EditorHost` only. Compendium hosts do not send attribution.
- `tr.isUserEvent("input.paste")` / `"input.drop"` → paste path (then policy).
- Programmatic `dispatch` from our code must set a userEvent or a transaction annotation so it is not mistaken for typing.
- `prepareSwitch` / save / `job_start` / `sync_run` flush pending attribution batches **before** disk write, under the same UI flush that already exists. Do not hold `run_mu` for log appends; app-data writes are not replica mutations. Replica `patch_apply` still takes short `write_mu`; append attribution in that same command after the book bytes hit disk.

Tests required by issue #15:

1. Typing updates spans to `user` and appends a coalesced log event.
2. Paste attributes `paste`; with `disablePaste` the body is unchanged and `blocked-paste` is logged (no clipboard bytes in the file).
3. Accept of a manuscript patch attributes changed scalars `tooling-llm`; merge-view edits in `resolvedText` are `user`.
4. New-scene / new-book heading is `boilerplate`.
5. Compendium sheet edits do not create book attribution; stub upsert (setting on) creates `compendium` spans on the stub `.nwd` only.
6. Nothing under the replica git tree (including `.authorassist/`) receives attribution files.
7. Hash mismatch resets to `imported`.

---

## Key decisions

| Decision | Rationale |
| --- | --- |
| App-data JSONL + span maps, keyed by `universe.json` id | Audit trail without contaminating 1.5 books or Git; same pattern as flags and diagnostic logs |
| Spans of Unicode scalars, not per-codepoint rows | Satisfies “each character” lookup at 100k–500k words without painting millions of marks |
| Attribute on Accept | Enqueue is a proposal; the manuscript does not change until the writer applies it |
| `imported` for unseen or Git-pulled bytes | Honest: the app did not watch that text being typed |
| `disablePaste` per universe in app-data | Authorship policy for a work; must not ride `universe.json` into remotes |
| Stub notes = `compendium`; Check Accept = `tooling-llm` | Distinguishes bible-sourced inserts from model-authored prose |
| Outside MCP Accept = `tooling-llm` + `origin` | Keeps the source enum closed while still naming which outside connection wrote the text (decision D2) |
| Opt-in Show sources overlay, `user` unpainted | Writers need to see where words came from on the page. One mark per visible span is cheap; off by default keeps the page clean |
| Words by first scalar; unchanged share from `entered` | Writers count words. Deleted text is gone, so "how much changed" is a share, kept per map without storing text |
| Sync rebase on Get latest | A one-line remote edit no longer erases this device's sources for a whole scene; incoming text is still honestly `imported` |
| Backup sidecar later, manual export in #15 | S3/Drive are issues #16/#17; dogfood cannot wait |
| Honest threat copy | The draft’s limitation is load-bearing; a fake “proof” would be worse than no log |

---

## Open questions

None that block #15 or Visibility. Out of v1 on purpose: carrying sources across devices, hosted attestation.

---

## PR Plan

### Visibility (after #15)

1. `docs: attribution visibility` — this amendment.
2. `feat: show sources in the editor` — toolbar toggle, overlay, hover, legend, status-bar share for the open scene. Webview only; uses the span map the editor already holds.
3. `feat: attribution report with words by source` — `entered` on span maps, word-by-source in Rust, `attribution_report`, the report panel, outline bars, labels in Settings.
4. `feat: keep this device's sources across Get latest` — [sync rebase](#sync-rebase) in the sync command.


This document is issue **#14** (docs only).

### PR 14 — this change

- **Title:** `docs: complete book-attribution spec`
- **Files:** `docs/addressing-ai.md` (normative), `docs/v1-roadmap.md` Track C, pointer in `docs/v1-design.md`
- **Dependencies:** none
- **Not in this PR:** editor instrumentation, paste blocking, log viewer, schemas-as-code

### PR 15 — implement (GitHub issue #15)

- **Title:** `feat: book attribution log and optional disable-paste`
- **Depends on:** this spec merged
- **Files / components:**
  - `packages/schemas/attribution-event.json`, `attribution-policy.json`, `attribution-spans.json` + serde twins in `crates/aa-ipc`
  - `crates/attribution` (log append, span splice/coalesce, hash-mismatch observe, rotate)
  - Tauri commands: policy get/set, apply classified changes, inspect summary, export
  - Book `EditorHost`: classify transactions, inherit same-editor copy, `transactionFilter` for disable-paste
  - `patch_apply` manuscript + stub upsert hooks
  - Settings → Attribution pane + inspect/export
- **Tests:** the list in [Implementation notes](#implementation-notes-for-15-not-this-spec-pr)
- **Split if the diff is too large:** 15a schema+store, 15b editor+paste policy, 15c Accept/stubs+inspect. Same issue; do not start a 15a until this spec is on `main`.

Do not merge #15 before #14. Do not start Draft/Expand, Compendium tracking, or an attestation service under #15.
