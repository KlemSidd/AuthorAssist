import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import {
  BRIDGE_COMMAND,
  SNIPPET_CLIENTS,
  clientSnippets,
  emptyTools,
  permittedSummary,
  shellWord,
  type SnippetClient,
} from "./snippets";

function fixture(name: string): string {
  return readFileSync(resolve("src/lib/mcp/fixtures", name), "utf8");
}

type Entry = { command: unknown; args: unknown; env: unknown };

/** The one server entry in an `mcpServers` JSON config. */
function jsonEntry(text: string): Entry {
  const body = JSON.parse(text) as { mcpServers: Record<string, Entry> };
  const entries = Object.values(body.mcpServers);
  expect(entries).toHaveLength(1);
  return entries[0]!;
}

/**
 * Strict reader for the TOML these configs use: one `[mcp_servers.<name>]`
 * table with basic strings, an array of basic strings, and an inline table of
 * basic strings. Anything else fails the test.
 */
function tomlEntry(text: string): { name: string } & Entry {
  const lines = text.split("\n").filter((l) => l.trim() !== "" && !l.trim().startsWith("#"));
  const head = lines.shift() ?? "";
  const table = head.match(/^\[mcp_servers\.([A-Za-z0-9_-]+)\]$/);
  expect(table, head).not.toBeNull();
  const str = String.raw`"(?:[^"\\]|\\.)*"`;
  const key = String.raw`(?:[A-Za-z0-9_-]+|${str})`;
  const out: Record<string, unknown> = {};
  for (const line of lines) {
    const m = line.match(new RegExp(`^(${key})\\s*=\\s*(.+)$`));
    expect(m, line).not.toBeNull();
    const name = JSON.parse(m![1]!.startsWith('"') ? m![1]! : JSON.stringify(m![1]));
    const raw = m![2]!.trim();
    if (new RegExp(`^${str}$`).test(raw)) {
      out[name] = JSON.parse(raw);
    } else if (new RegExp(`^\\[\\s*(?:${str}\\s*(?:,\\s*${str}\\s*)*)?\\]$`).test(raw)) {
      out[name] = JSON.parse(raw);
    } else {
      const inline = raw.match(/^\{\s*(.*?)\s*\}$/);
      expect(inline, raw).not.toBeNull();
      const table: Record<string, string> = {};
      for (const pair of inline![1]!.split(/,(?=(?:[^"]*"[^"]*")*[^"]*$)/)) {
        const kv = pair.trim().match(new RegExp(`^(${key})\\s*=\\s*(${str})$`));
        expect(kv, pair).not.toBeNull();
        const k = kv![1]!.startsWith('"') ? JSON.parse(kv![1]!) : kv![1]!;
        table[k] = JSON.parse(kv![2]!);
      }
      out[name] = table;
    }
  }
  return { name: table![1]!, command: out.command, args: out.args, env: out.env };
}

/** Split a POSIX shell line into words (single and double quotes, no expansion). */
function shellWords(line: string): string[] {
  const words: string[] = [];
  let cur = "";
  let started = false;
  let quote: "'" | '"' | null = null;
  let escaped = false;
  for (const ch of line.trim()) {
    if (escaped) {
      cur += ch;
      escaped = false;
    } else if (!quote && ch === "\\") {
      escaped = true;
      started = true;
    } else if (quote) {
      if (ch === quote) {
        quote = null;
      } else {
        cur += ch;
      }
    } else if (ch === "'" || ch === '"') {
      quote = ch;
      started = true;
    } else if (/\s/.test(ch)) {
      if (started) {
        words.push(cur);
        cur = "";
        started = false;
      }
    } else {
      cur += ch;
      started = true;
    }
  }
  expect(quote).toBeNull();
  if (started) {
    words.push(cur);
  }
  return words;
}

/** `claude mcp add [--flag value]... <name> -- <command> [args...]` */
function claudeAdd(line: string) {
  const words = shellWords(line);
  expect(words.slice(0, 3)).toEqual(["claude", "mcp", "add"]);
  const flags: Record<string, string[]> = {};
  let i = 3;
  while (words[i]?.startsWith("--") && words[i] !== "--") {
    const flag = words[i]!;
    (flags[flag] ??= []).push(words[i + 1]!);
    i += 2;
  }
  const name = words[i]!;
  expect(words[i + 1]).toBe("--");
  return { flags, name, command: words[i + 2]!, args: words.slice(i + 3) };
}

function shapeOf(entry: Entry) {
  return {
    command: typeof entry.command,
    args: Array.isArray(entry.args) && entry.args.every((a) => typeof a === "string"),
    env:
      typeof entry.env === "object" &&
      entry.env !== null &&
      Object.values(entry.env).every((v) => typeof v === "string"),
  };
}

const token = `aamcp_${"ab".repeat(32)}`;

function parse(text: string) {
  return JSON.parse(text) as {
    mcpServers: {
      authorassist: {
        command: string;
        args: string[];
        env: { AUTHORASSIST_MCP_TOKEN: string };
      };
    };
  };
}

describe("MCP client snippets", () => {
  it("covers every subscription client in DD2", () => {
    expect(SNIPPET_CLIENTS.map((c) => c.id).sort()).toEqual(
      ["claude-code", "claude-desktop", "codex", "cursor", "gemini-cli", "grok-cli"].sort(),
    );
  });

  it("is valid JSON for Claude Desktop, Cursor, and Gemini CLI", () => {
    const snippets = clientSnippets(token);
    for (const id of ["claude-desktop", "cursor", "gemini-cli"] as const) {
      const text = snippets[id].text;
      const body = parse(text);
      expect(body.mcpServers.authorassist.command).toBe(BRIDGE_COMMAND);
      expect(body.mcpServers.authorassist.args).toEqual([]);
      expect(body.mcpServers.authorassist.env.AUTHORASSIST_MCP_TOKEN).toBe(token);
      expect(text.endsWith("\n")).toBe(true);
    }
  });

  const jsonClients: [SnippetClient, string][] = [
    ["claude-desktop", "claude-desktop.json"],
    ["cursor", "cursor.json"],
    ["gemini-cli", "gemini-cli.json"],
  ];
  for (const [id, file] of jsonClients) {
    it(`matches the published ${id} config format`, () => {
      const published = jsonEntry(fixture(file));
      const ours = jsonEntry(clientSnippets(token)[id].text);
      expect(shapeOf(ours)).toEqual(shapeOf(published));
      for (const key of Object.keys(ours)) {
        expect(Object.keys(published)).toContain(key);
      }
    });
  }

  const tomlClients: [SnippetClient, string][] = [
    ["codex", "codex.toml"],
    ["grok-cli", "grok-cli.toml"],
  ];
  for (const [id, file] of tomlClients) {
    it(`matches the published ${id} config format`, () => {
      const published = tomlEntry(fixture(file));
      const ours = tomlEntry(clientSnippets(token)[id].text);
      expect(shapeOf(ours)).toEqual(shapeOf(published));
      expect(ours.name).toBe("authorassist");
      expect(ours.command).toBe(BRIDGE_COMMAND);
      expect(ours.env).toEqual({ AUTHORASSIST_MCP_TOKEN: token });
    });
  }

  it("matches the published claude mcp add form", () => {
    const published = claudeAdd(fixture("claude-code.txt"));
    const ours = claudeAdd(clientSnippets(token)["claude-code"].text);
    for (const flag of Object.keys(ours.flags)) {
      expect(Object.keys(published.flags)).toContain(flag);
    }
    expect(ours.flags["--transport"]).toEqual(["stdio"]);
    expect(ours.flags["--env"]).toEqual([`AUTHORASSIST_MCP_TOKEN=${token}`]);
    expect(ours.name).toBe("authorassist");
    expect(ours.command).toBe(BRIDGE_COMMAND);
  });

  it("uses the command path it is given, quoted where a shell needs it", () => {
    const path = "/Applications/Author Assist.app/Contents/MacOS/authorassist-mcp";
    const snippets = clientSnippets(token, path);
    expect(parse(snippets.cursor.text).mcpServers.authorassist.command).toBe(path);
    expect(tomlEntry(snippets.codex.text).command).toBe(path);
    expect(claudeAdd(snippets["claude-code"].text).command).toBe(path);
    const windows = clientSnippets(token, "C:\\Program Files\\AuthorAssist\\authorassist-mcp.exe");
    expect(tomlEntry(windows["grok-cli"].text).command).toBe(
      "C:\\Program Files\\AuthorAssist\\authorassist-mcp.exe",
    );
  });

  it("single-quotes a shell word with a quote in it", () => {
    expect(shellWords(shellWord("it's here"))).toEqual(["it's here"]);
    expect(shellWord("plain-word")).toBe("plain-word");
  });

  it("summarizes only tools that are not none", () => {
    const tools = { ...emptyTools(), list_books: "read" as const, accept_proposal: "write" as const };
    expect(permittedSummary(tools)).toBe("list_books: read, accept_proposal: write");
    expect(permittedSummary(emptyTools())).toBe("No tools");
  });
});
