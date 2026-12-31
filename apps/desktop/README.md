# AuthorAssist desktop

Tauri 2 + Svelte 5 shell. Spec: [`../../docs/v1-design.md`](../../docs/v1-design.md).

From the repo root:

```
npm install
npm run dev
```

That starts `tauri dev` (Vite on port 1420 plus the native window).

## Dev data is separate

A debug build (`npm run dev`, or any `target/debug/authorassist`) is a separate
install with the identifier `io.authorassist.desktop.dev`. It keeps its own
universes, settings, webview storage, logs, and keychain entries, and its
window title ends in "(dev)". The installed app (`io.authorassist.desktop`)
is never touched, so you can write with AuthorAssist and develop it on the
same machine. On Linux the dev folders are:

- `~/.config/io.authorassist.desktop.dev/` (settings, provider list, MCP connections)
- `~/.local/share/io.authorassist.desktop.dev/` (universes, webview storage)

A dev build starts empty. To try it on a real universe, copy one in through
the app's folder import, not by pointing it at the installed app's folders.
