# MCP client config fixtures

One published example per subscription client, in the format that client reads
(#326). `snippets.test.ts` checks that each generated snippet has the same
shape. No test launches a client.

| File | Client | Source |
| --- | --- | --- |
| `claude-desktop.json` | Claude Desktop, `claude_desktop_config.json` | modelcontextprotocol.io, "Connect to local MCP servers" |
| `claude-code.txt` | Claude Code, `claude mcp add` | docs.anthropic.com, Claude Code "Connect Claude Code to tools via MCP" |
| `cursor.json` | Cursor, `~/.cursor/mcp.json` | docs.cursor.com, "Model Context Protocol" |
| `codex.toml` | Codex, `~/.codex/config.toml` | github.com/openai/codex, `docs/config.md` § mcp_servers |
| `gemini-cli.json` | Gemini CLI, `~/.gemini/settings.json` | github.com/google-gemini/gemini-cli, `docs/tools/mcp-server.md` |
| `grok-cli.toml` | Grok CLI (Grok Build), `~/.grok/config.toml` | docs.x.ai, Grok Build "MCP servers" |
