# Spike: can gitoxide (gix) replace git2 for Sync?

Issue #341 (epic #331). Research only. No migration in this change.

Checked against **gix 0.91.0** (released 2026-11-22) and **gix-transport 0.63.0**, by reading the published crate sources. Compared with `crates/git-sync` on git2 0.21 / libgit2 1.9.

## Recommendation

**Stay on git2 for now. Migrate later**, once gix ships push over a transport that works on Android. Re-check on each gix minor release. The blocker list below is the checklist.

Two things block a migration today:

1. **gix has no push.** `gix::remote::Connection` offers `fetch` only. `gix::push` models the `push.default` config value and nothing more. gix-transport knows the `git-receive-pack` service name, but nothing in gix drives a push. Save to remote and the `lease.json` push-or-reject flow both need push.
2. **SSH in gix runs the system `ssh` program** (`gix-transport::client::blocking_io::ssh`, `ProgramKind::Ssh` = `ssh`/`ssh.exe`, plus PuTTY/plink/TortoisePlink variants). Android has no `ssh` binary, so Sync over SSH on Android (#335) would break. git2 with libssh2 runs SSH in-process on every platform.

## Answers

### 1. Feature coverage against `crates/git-sync`

| git-sync needs | gix 0.91 | Notes |
| --- | --- | --- |
| init / open | Yes | |
| status, dirty check | Yes (`status` feature) | |
| index add, commit, signature | Yes | |
| fetch over HTTPS | Yes | `blocking-http-transport-reqwest-rust-tls` keeps one rustls stack |
| fetch over SSH | Desktop only | Spawns the system `ssh` |
| fast-forward | Yes | Reference edits |
| 3-way merge with conflict detection | Yes (`merge` feature) | Tree and blob merge exist. We would need to rebuild our conflict list (stages 1/2/3) and the outline settle logic on its API. |
| checkout after merge | Yes (`worktree-mutation`) | |
| credential callbacks | Yes (`credentials`) | Different model from git2's callback. Our askpass and SSH key plan would be rewritten. |
| host-key check (fail closed) | Through OpenSSH | Delegated to `ssh` and `known_hosts`. No in-process callback like git2's `certificate_check`. |
| **push** (Save to remote, lease) | **No** | Blocker |
| abort merge | Partial | We would reset the index and worktree ourselves |

### 2. SSH

gix uses the system `ssh` (or PuTTY) program. On desktop that matches what our system-git fallback already does: the writer's agent, `~/.ssh/config`, and `known_hosts`. On Android there is no `ssh` binary. A pure-Rust SSH transport (russh, for example) plugged into gix-transport would be new code we own, and it would have to pass the same fail-closed host-key rules #335 added. Until gix or a maintained crate provides that, gix can't carry Android SSH.

### 3. Android build

gix itself is pure Rust, and with the reqwest + rustls HTTP transport it needs no OpenSSL. That would drop the vendored OpenSSL build (`openssl-src`) from the Android job, which is the slowest and most fragile part of that build today. But Android still needs SSH (#335), and gix has no in-process SSH. So OpenSSL can go away only when SSH has a pure-Rust path.

### 4. Build time and binary size

**Not measured in this spike.** Measuring it means building a throwaway gix-based git-sync for desktop and `aarch64-linux-android`. That is worth doing only once push exists, because without push the comparison is not like for like. What we can say from the dependency graphs: git2 compiles three C codebases (libgit2, libssh2, and on Android OpenSSL) through `cc`/`cmake`. gix is many small Rust crates. Compile time would likely shift from C to Rust rather than drop. Binary size is unknown.

### 5. Hybrid (gix for local operations, git2 or system git for transport)

**Not worth it.** We would ship both libraries, so the C codebases stay and nothing is removed from the audit surface. Two object and index implementations would also touch the same repository between fetch and push, which is exactly where Sync must never lose a chapter. A hybrid doubles the risk for little gain.

## When to revisit

Re-run this check on each gix minor release. Migrate when all of these hold:

- [ ] gix supports push (receive-pack) with per-ref rejection reporting, so the lease push-or-reject flow can tell a rejected `lease.json` update.
- [ ] gix, or a maintained crate it integrates with, offers an in-process SSH transport with a host-key callback, so Android SSH and fail-closed host keys keep working.
- [ ] Our merge tests pass on gix: `push_fetch_ff_and_conflict`, `outline_merge_keeps_added_scene_and_deleted_file`, and the lease tests.

## Proposed slices, once the blockers clear

1. Desktop HTTPS fetch and push on gix behind a feature flag, with git2 kept for SSH. Measure build time and binary size here.
2. Local operations (status, commit, merge, conflict list) on gix. Run the full git-sync test suite against both backends.
3. SSH on gix with the #335 host-key rules. Android last.
4. Remove git2, libgit2, libssh2, and the Android OpenSSL vendoring. Drop the `openssl-sys` wrapper rule from `deny.toml`.
