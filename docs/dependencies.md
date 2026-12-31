# Dependency policy

How to choose, configure, and keep Rust crates and npm packages in AuthorAssist. Humans and agents follow it. `deny.toml` (cargo-deny) and `.github/dependabot.yml` enforce parts of it. This page is the rule those tools back up (#340, epic #331).

## Before adding a dependency

1. **Prefer what we already have.** Use the standard library or a dependency already in `Cargo.lock` / `package-lock.json` before adding a new one.
2. **Prefer an organization over one person.** Crates owned by an organization or foundation (rust-lang, tokio-rs, gtk-rs, HarfBuzz, Google fontations, AWS, Bytecode Alliance) beat a crate with a single maintainer. Every crate that went unmaintained in 2026 (rustybuzz, ttf-parser, bincode, paste, pin-utils, unic-\*, proc-macro-error) had one maintainer.
3. **Check that it is alive.** A release in the last 12 months and more than one maintainer with publish rights.
4. **Check the license.** It must be compatible with distributing AuthorAssist under MIT. The allow-list is `[licenses]` in `deny.toml`. GPL and AGPL fail CI. An exception goes in `deny.toml` with a reason.
5. **Prefer safe Rust over C bindings.** When a C library can't be avoided (libgit2, libssh2), say why in the pull request.
6. **crates.io only.** A git dependency fails CI unless it is listed in `[sources] allow-git` with a reason.

## Git dependencies: storytold/craft-libs format crates

Approved 2026-12-12 (#554). Rule 6 above has one exception: egui-free format crates from [storytold/craft-libs](https://github.com/storytold/craft-libs), for the typesetting exports (`craft-idml` for IDML, #564; `craft-designcraft-format` was for a DesignCraft document export, #565, which was closed) and the craft-libs crates they depend on.

- Every craft-libs crate uses one `rev`, a commit merged on craft-libs `main`. Moving the `rev` is its own pull request.
- Only crates that do not depend on egui, eframe, winit, or wgpu. A craft-libs UI crate brings in the storytold egui fork for the whole workspace, which is the deferred UI decision (#553), not this exception.
- Each crate's licence must be on `deny.toml`'s allow-list (craft-libs crates are MIT OR Apache-2.0).
- The pull request that adds the first one adds `https://github.com/storytold/craft-libs` to `[sources] allow-git` in `deny.toml`, with a comment that points here.

## Features

- Use `default-features = false` and list only the features we use, for every crate with heavy defaults: the AWS SDK, reqwest, rmcp, rig, image, git2.
- Depend on sub-crates, not umbrella crates. `aa-agent` uses `rig-core`, `rig-agent`, and `rig-bedrock`, not `rig`. The umbrella wrote its optional vector stores (lancedb, arrow, datafusion, fastembed) into `Cargo.lock`.
- Our two biggest audit problems came from defaults: the AWS SDK's legacy `rustls` feature pulled in hyper 0.14 / rustls 0.21 (#275), and the `rig` umbrella's vector stores (#333).
- HTTP clients use rustls. `openssl` and `native-tls` are banned in `deny.toml`. `openssl-sys` is allowed only under git2 / libgit2-sys (host libssl on Linux and macOS, vendored on Android).

## Version requirements

- **Caret by default** (`"1.8"` means `^1.8`).
- **Tilde only with a comment** that says why, next to the line. Example: rmcp is `~3.12.0` because its minors have broken the API before (#147).
- `Cargo.lock` and `package-lock.json` are committed. CI builds with `--locked` and `npm ci`.

## When an advisory lands

CI runs `node scripts/cargo-deny.mjs` and `node scripts/npm-audit.mjs` on every pull request, and `.github/workflows/audit.yml` runs them weekly on main. A failed weekly run opens an issue.

1. **Upgrade if you can.** Prefer the patched version, a feature change that drops the crate, or a maintained replacement.
2. **Otherwise add an expiring ignore** in `.cargo/audit-ignores.json` (Rust) or `npm-audit-ignores.json` (npm): the advisory id, an expiry date (at most six months out), and a reason that names the blocker, for example the upstream release it waits on. An expired ignore fails CI. Never add an `ignore` list to `deny.toml`. The script refuses it because it has no expiry.
3. **Read the advisory's "alternatives" section.** When we own the dependency, file a follow-up issue to move.
4. **Unmaintained** advisories are warnings, not failures. Still add an ignore with an expiry once you know the blocker, so the warning means something new.

## npm install scripts

npm 11 blocks dependency install scripts unless `allowScripts` in `package.json` approves them. Approve one package at a time, pinned to the reviewed version: `npm install-scripts approve <pkg>`. Never use `--all`. Today no package is approved. When a bump brings an install script, npm warns until someone reviews it and approves that version.

## Security invariants a dependency must not break

These come from `AGENTS.md`:

- The webview has no filesystem and no API keys. A frontend package must not add network or filesystem access to the webview.
- No dependency loads plugins, skills, extensions, prompt files, or MCP server config from the universe tree.
- The universe tree never adds a tool. Keys never enter the universe tree or a remote.
- Sync stays on the writer's own remotes. No dependency may phone home with manuscript data.

## Updates

Dependabot opens weekly pull requests for cargo, npm, GitHub Actions, and CI's Rust toolchain (`scripts/toolchain/rust-toolchain.toml`). Patch and minor updates are grouped per ecosystem. Majors come one per pull request. Coupled packages stay together: Tauri crates, AWS crates, rmcp, and rig. Dependabot can't group across ecosystems, so a Tauri crate bump and its `@tauri-apps/*` npm bump arrive as two pull requests. Merge them together. Nothing auto-merges.

Every third-party GitHub Action is pinned to a full commit SHA with the version in a trailing comment. Dependabot updates the SHA and the comment together.

## Pull request checklist

Add this line to any pull request that adds or changes a dependency:

- [ ] New dependency? Followed `docs/dependencies.md`.
