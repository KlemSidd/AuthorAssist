# Security policy

AuthorAssist is alpha software. Only the latest commit on `main` and the latest release, once there is one, get security fixes.

## Reporting a vulnerability

Please do not open a public issue for a vulnerability. Use **Security → Report a vulnerability** on this repository, which opens a private report to the maintainer.

Say what an attacker can do, the steps to reproduce it, and the version or commit. Use made-up story text in the example, never a real manuscript or a real key.

One person maintains this project, so there is no guaranteed response time.

## What counts

Reports about these promises matter most:

- The webview has no filesystem access and never holds an API key.
- An agent, in the app or connected over MCP, cannot read outside the open universe, cannot run a shell, and cannot change anything beyond the level the writer set.
- Text inside a book, an imported file, or a tool's output cannot give an agent more permission.
- Keys and tokens never reach the universe folder, a Git remote, a snapshot, or a log.
- A Sync, restore, import, or export cannot write outside its own folder.
- The MCP server listens only when the writer turns it on, and only on this machine.

## What to expect as a user

- When you run a model job or chat, the text you attach goes to the model provider you chose. A local model keeps it on your machine or network.
- Keys are stored in the operating system's keychain. When no keychain is available, they are stored in a file in the app's private data folder.
