<img src="apps/desktop/src-tauri/icons/256x256.png" alt="AuthorAssist icon" width="96" height="96">

# AuthorAssist

A local-first desktop app for writing long fiction. Your books are plain text in novelWriter's 1.5 project format, a **Compendium** keeps your characters, places, and facts, and optional AI tools check continuity against it. AI never writes into your manuscript by itself.

> **Alpha.** There is no release yet, and the app has not been widely used. Keep a separate backup of anything you care about.

## What it does

- **Write:** an outline and editor for novels, novellas, short stories, serials, and collections.
- **Compendium:** characters, places, and lore, including how they change over story time.
- **Extract and Check:** jobs that propose Compendium entries from a scene and point out continuity problems. Each proposal waits for you to accept it.
- **Plan and chat:** guided planning methods, and an editor to talk to about the story.
- **Keep it yours:** sync through your own Git remote, or save snapshots to your own S3 storage or Google Drive. AuthorAssist has no server and no account.

The AI tools need your own API key (xAI, Anthropic, OpenAI, Google Gemini, OpenRouter, or Amazon Bedrock) or a local model. The text you attach goes to the provider you choose. The app also works with no model at all.

## Current limits

- Linux is the only desktop platform built in CI. Windows and macOS are planned and not tested. Android can be built from source.
- A build has no GitHub or Google sign-in unless you supply your own OAuth client ID (`AUTHORASSIST_GITHUB_CLIENT_ID`, `AUTHORASSIST_GOOGLE_CLIENT_ID`). For Git, you can use an access token or an SSH key instead.

## Build from source

You need stable Rust, Node 24 or newer (npm 11), and the [Tauri 2 system packages](https://v2.tauri.app/start/prerequisites/). On Debian or Ubuntu that includes `libwebkit2gtk-4.1-dev`.

```bash
npm install
npm run dev
```

Run the tests with `npm test` and `cargo test --workspace`. A full build is heavy: run one cargo command at a time, and set `CARGO_BUILD_JOBS=2` on a desktop machine.

## Documentation

- [`docs/v1-design.md`](docs/v1-design.md): the design
- [`docs/v1-roadmap.md`](docs/v1-roadmap.md): what shipped and what is open
- [`docs/mcp.md`](docs/mcp.md): connecting an outside AI client
- [`docs/release.md`](docs/release.md): building packages
- [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`SECURITY.md`](SECURITY.md)

## Development notes

`npm run dev` opens the native window. **New universe** creates an app-owned replica under the platform data directory. Recents open by replica id. **File → Export…** writes Markdown, plain text, HTML, OpenDocument, Word, Word for typesetting, IDML, Pandoc Markdown, a standard manuscript, or a reading-copy EPUB. **File → Import…** places Markdown, plain text, OpenDocument, or Word into the local 1.5 project. AuthorAssist does not typeset: lay out print and retail editions in a typesetting app. The live project is never the interchange path.

On Linux, if you launch from a **snap VS Code** terminal, GTK env vars would otherwise point the WebKit window at snap’s glibc (`__libc_pthread_init` / `GLIBC_PRIVATE`). The `tauri` script strips those before `cargo run`. Do not `npm audit fix --force` for that crash.

**CSP:** Production webview policy lives in `apps/desktop/src-tauri/tauri.conf.json`. `connect-src` is `ipc:` and `http://ipc.localhost` only — LLM, git, S3, and Drive traffic stay in Rust. Do not add `https:` or `http:` wildcards. `npm run tauri dev` loads Vite at `http://localhost:1420`; that HTML is served by Vite, so the production CSP meta tag is **not** injected in dev. GitHub device-flow links open in the OS browser (`open_url`), not in the writing webview.

**Android (phones + Chrome OS):** Play Store / sideload APK is the Chrome OS path (not Crostini). Replica lives under app files. Git Sync uses `git2` over HTTPS or SSH (an imported key and the app's own known-hosts list). There is no system `git` on Android. Phone layout is companion-grade (outline stacked above the editor under 720px).

```bash
# Once: Android SDK + NDK, JAVA_HOME, ANDROID_HOME, NDK_HOME
# rustup target add aarch64-linux-android
# Put NDK llvm bin on PATH; openssl-src needs aarch64-linux-android-ranlib
# (symlink llvm-ranlib) and matching ar/strip.
cd apps/desktop
CI=true npx tauri android init --skip-targets-install   # already in the tree
CI=true npx tauri android build --apk --target aarch64
```

`CI` must be the string `true` (`CI=1` is rejected by clap). GitHub Actions runs clippy with `--target aarch64-linux-android` (NDK only, not a full APK). Credentials stay in app-private storage (never the universe replica).

**Lease:** With a Git remote, Sync / Save to remote acquire `lease.json` (write + commit + push). A held unexpired lease from another device is refused until **Steal lock**. Switching universe tries to release and push; a crash or title-bar quit does not wait on that push — the 8-hour TTL expires the lease. Empty or expired `until` means no holder.

## License

MIT, for the AuthorAssist source. What you write with it is yours.
