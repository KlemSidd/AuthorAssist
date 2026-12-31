/** Keep these names aligned with `aa-mcp-server` `READ_TOOLS` and `WRITE_TOOLS`. */
export const READ_TOOLS = [
  "read",
  "grep",
  "find",
  "ls",
  "compendium_as_of",
  "compendium_list",
  "compendium_read",
  "compendium_image_abs",
  "compendium_resolve",
  "calculator",
  "list_books",
  "outline",
  "diag_snapshot",
  "universe_current",
  "universe_list_recents",
  "universe_open",
  "book_tree",
  "story_sources",
  "book_board",
  "book_list_tags",
  "holdings_tree",
  "holdings_departure",
  "orphans_list",
  "spell_lint",
  "patch_list",
  "patch_preview",
  "chats_list_imported",
  "job_status",
  "universe_settings_get",
  "attribution_policy_get",
  "attribution_inspect",
  "interchange_preview",
  "sync_status",
  "github_status",
  "git_https_status",
  "s3_status",
  "s3_list",
  "drive_status",
  "drive_list",
  "sync_conflict_files",
  "plan_get",
  "plan_scopes",
  "plan_preview",
  "plan_tests",
  "plan_scene_list",
  "plan_method",
  "plan_build_preview",
  "plan_what_changed",
  "plan_row_links",
  "plan_left_behind",
  "plan_draft_outline",
  "work_get",
  "work_status",
  "release_rows",
  "reading_order",
] as const;

export const MUTATING_TOOLS = [
  "propose_compendium_patch",
  "compendium_set_image",
  "report_findings",
  "propose_manuscript_patch",
  "accept_proposal",
  "reject_proposal",
  "book_create",
  "book_delete",
  "series_create",
  "series_rename",
  "series_remove",
  "series_place_book",
  "holdings_create_collection",
  "holdings_create_snippet",
  "holdings_set_aside",
  "holdings_move_to_book",
  "holdings_delete",
  "holdings_empty_trash",
  "holdings_book_from_collection",
  "orphan_delete",
  "orphan_restore",
  "item_create",
  "item_split",
  "item_move",
  "item_rename",
  "item_delete",
  "item_empty_trash",
  "spell_add_word",
  "spell_remove_word",
  "job_start",
  "job_abort",
  "universe_settings_set",
  "attribution_policy_set",
  "epub_export",
  "interchange_export",
  "attribution_export",
  "interchange_import",
  "sync_set_identity",
  "sync_set_remote",
  "sync_run",
  "sync_resolve_file",
  "sync_commit_merge",
  "sync_abort_merge",
  "github_create_private_repo",
  "s3_backup",
  "s3_restore",
  "drive_backup",
  "drive_restore",
  "plan_set_step",
  "plan_still_fine",
  "plan_ignore_check",
  "plan_rename_step",
  "plan_reorder_steps",
  "plan_set_targets",
  "plan_link_row",
  "plan_set_cast",
  "plan_edit_step",
  "plan_set_shape",
  "plan_start",
  "plan_add_step",
  "plan_import_outline",
  "plan_build_outline",
  "plan_unbuild",
  "plan_flash_synopsis",
  "plan_new_version",
  "plan_remove",
  "propose_plan_patch",
  "propose_scene_rows",
] as const;

export const MCP_TOOLS = [...READ_TOOLS, ...MUTATING_TOOLS] as const;

export type McpToolName = (typeof MCP_TOOLS)[number];
export type ToolLevel = "none" | "read" | "write";

/** Categories that have a tool. Order matches `CATEGORY_ORDER` in aa-mcp-server. */
export const PAGE_CATEGORIES = [
  "Library",
  "Editing",
  "Compendium",
  "Inbox",
  "Jobs",
  "Metadata",
  "Publishing",
  "Export",
  "Import",
  "Remotes",
  "Planning",
  "Attribution",
  "Diagnostics",
] as const;

export type PageCategory = (typeof PAGE_CATEGORIES)[number];

export const TOOL_CATEGORIES: Record<McpToolName, PageCategory> = {
  read: "Editing",
  grep: "Editing",
  find: "Editing",
  ls: "Editing",
  compendium_as_of: "Compendium",
  compendium_list: "Compendium",
  compendium_read: "Compendium",
  compendium_image_abs: "Compendium",
  compendium_resolve: "Compendium",
  calculator: "Jobs",
  list_books: "Library",
  outline: "Library",
  diag_snapshot: "Diagnostics",
  universe_current: "Library",
  universe_list_recents: "Library",
  universe_open: "Library",
  book_tree: "Library",
  story_sources: "Library",
  book_board: "Library",
  book_list_tags: "Library",
  holdings_tree: "Library",
  holdings_departure: "Library",
  orphans_list: "Library",
  spell_lint: "Editing",
  patch_list: "Inbox",
  patch_preview: "Inbox",
  chats_list_imported: "Jobs",
  job_status: "Jobs",
  universe_settings_get: "Metadata",
  attribution_policy_get: "Attribution",
  attribution_inspect: "Attribution",
  interchange_preview: "Export",
  sync_status: "Remotes",
  github_status: "Remotes",
  git_https_status: "Remotes",
  s3_status: "Remotes",
  s3_list: "Remotes",
  drive_status: "Remotes",
  drive_list: "Remotes",
  sync_conflict_files: "Remotes",
  plan_get: "Planning",
  plan_scopes: "Planning",
  plan_preview: "Planning",
  plan_tests: "Planning",
  plan_scene_list: "Planning",
  plan_method: "Planning",
  plan_build_preview: "Planning",
  plan_what_changed: "Planning",
  plan_row_links: "Planning",
  plan_left_behind: "Planning",
  plan_draft_outline: "Planning",
  work_get: "Metadata",
  work_status: "Metadata",
  release_rows: "Metadata",
  reading_order: "Metadata",
  propose_compendium_patch: "Compendium",
  compendium_set_image: "Compendium",
  report_findings: "Jobs",
  propose_manuscript_patch: "Editing",
  accept_proposal: "Inbox",
  reject_proposal: "Inbox",
  book_create: "Library",
  book_delete: "Library",
  series_create: "Library",
  series_rename: "Library",
  series_remove: "Library",
  series_place_book: "Library",
  holdings_create_collection: "Library",
  holdings_create_snippet: "Library",
  holdings_set_aside: "Library",
  holdings_move_to_book: "Library",
  holdings_delete: "Library",
  holdings_empty_trash: "Library",
  holdings_book_from_collection: "Library",
  orphan_delete: "Library",
  orphan_restore: "Library",
  item_create: "Editing",
  item_split: "Editing",
  item_move: "Editing",
  item_rename: "Editing",
  item_delete: "Editing",
  item_empty_trash: "Editing",
  spell_add_word: "Editing",
  spell_remove_word: "Editing",
  job_start: "Jobs",
  job_abort: "Jobs",
  universe_settings_set: "Metadata",
  attribution_policy_set: "Attribution",
  epub_export: "Publishing",
  interchange_export: "Export",
  attribution_export: "Export",
  interchange_import: "Import",
  sync_set_identity: "Remotes",
  sync_set_remote: "Remotes",
  sync_run: "Remotes",
  sync_resolve_file: "Remotes",
  sync_commit_merge: "Remotes",
  sync_abort_merge: "Remotes",
  github_create_private_repo: "Remotes",
  s3_backup: "Remotes",
  s3_restore: "Remotes",
  drive_backup: "Remotes",
  drive_restore: "Remotes",
  plan_set_step: "Planning",
  plan_still_fine: "Planning",
  plan_ignore_check: "Planning",
  plan_rename_step: "Planning",
  plan_reorder_steps: "Planning",
  plan_set_targets: "Planning",
  plan_link_row: "Planning",
  plan_set_cast: "Planning",
  plan_edit_step: "Planning",
  plan_set_shape: "Planning",
  plan_start: "Planning",
  plan_add_step: "Planning",
  plan_import_outline: "Planning",
  plan_build_outline: "Planning",
  plan_unbuild: "Planning",
  plan_flash_synopsis: "Planning",
  plan_new_version: "Planning",
  plan_remove: "Planning",
  propose_plan_patch: "Planning",
  propose_scene_rows: "Planning",
};

export const TOOL_LABELS: Record<McpToolName, string> = {
  read: "Read a file",
  grep: "Search text",
  find: "Find files",
  ls: "List a directory",
  compendium_as_of: "Compendium as of a story time",
  compendium_list: "List sheets",
  compendium_read: "Read a sheet",
  compendium_image_abs: "Portrait path",
  compendium_resolve: "Sheet at a book",
  calculator: "Calculator",
  list_books: "List books",
  outline: "Outline",
  diag_snapshot: "Diagnostics",
  universe_current: "Open universe",
  universe_list_recents: "Recent universes",
  universe_open: "Switch universe",
  book_tree: "Book tree",
  story_sources: "Story sources and sizes",
  book_board: "Book board",
  book_list_tags: "Book tags",
  holdings_tree: "Holdings",
  holdings_departure: "Holdings departure",
  orphans_list: "Orphans",
  spell_lint: "Spellcheck",
  patch_list: "List proposals",
  patch_preview: "Preview a proposal",
  chats_list_imported: "Imported chats",
  job_status: "Job status",
  universe_settings_get: "Universe settings",
  attribution_policy_get: "Attribution policy",
  attribution_inspect: "Attribution spans",
  interchange_preview: "Preview an interchange file",
  sync_status: "Git status",
  github_status: "GitHub sign-in",
  git_https_status: "HTTPS credentials",
  s3_status: "S3 bucket",
  s3_list: "S3 snapshots",
  drive_status: "Drive connection",
  drive_list: "Drive snapshots",
  sync_conflict_files: "Conflict files",
  plan_get: "Plan and Review marks",
  plan_scopes: "Plan scopes",
  plan_preview: "Plan start preview",
  plan_tests: "Step checks",
  plan_scene_list: "Scene-list rows",
  plan_method: "Method reference",
  plan_build_preview: "Build outline preview",
  plan_what_changed: "What changed",
  plan_row_links: "Row links",
  plan_left_behind: "Left-behind scenes",
  plan_draft_outline: "Draft outline",
  work_get: "Work record",
  work_status: "Work status",
  release_rows: "Release order",
  reading_order: "Reading order",
  propose_compendium_patch: "Queue a Compendium patch",
  compendium_set_image: "Queue a portrait",
  report_findings: "Queue findings",
  propose_manuscript_patch: "Queue a manuscript patch",
  accept_proposal: "Accept this connection's proposal",
  reject_proposal: "Reject this connection's proposal",
  book_create: "Queue a new book",
  book_delete: "Queue deleting a book",
  series_create: "Queue a new series",
  series_rename: "Queue renaming a series",
  series_remove: "Queue removing a series",
  series_place_book: "Queue placing a book on a series",
  holdings_create_collection: "Queue a Holdings collection",
  holdings_create_snippet: "Queue a Holdings snippet",
  holdings_set_aside: "Queue set aside",
  holdings_move_to_book: "Queue move to a book",
  holdings_delete: "Queue deleting a holding",
  holdings_empty_trash: "Queue emptying Holdings trash",
  holdings_book_from_collection: "Queue a book from a collection",
  orphan_delete: "Queue deleting an orphan",
  orphan_restore: "Queue restoring an orphan",
  item_create: "Queue a new item",
  item_split: "Queue a split",
  item_move: "Queue a move",
  item_rename: "Queue a rename",
  item_delete: "Queue deleting an item",
  item_empty_trash: "Queue emptying trash",
  spell_add_word: "Add a dictionary word",
  spell_remove_word: "Remove a dictionary word",
  job_start: "Start a job",
  job_abort: "Abort the job",
  universe_settings_set: "Set universe settings",
  attribution_policy_set: "Set attribution policy",
  epub_export: "Export the reading copy",
  interchange_export: "Export a copy",
  attribution_export: "Export the attribution log",
  interchange_import: "Import a document",
  sync_set_identity: "Git author",
  sync_set_remote: "Remote URL",
  sync_run: "Sync",
  sync_resolve_file: "Resolve one file",
  sync_commit_merge: "Finish the merge",
  sync_abort_merge: "Abort the merge",
  github_create_private_repo: "Private GitHub repo",
  s3_backup: "S3 snapshot",
  s3_restore: "Restore an S3 snapshot",
  drive_backup: "Drive snapshot",
  drive_restore: "Restore a Drive snapshot",
  plan_set_step: "Set a step's state",
  plan_still_fine: "Clear a Review mark",
  plan_ignore_check: "Ignore or restore a check",
  plan_rename_step: "Rename a step",
  plan_reorder_steps: "Reorder steps",
  plan_set_targets: "Set plan targets",
  plan_link_row: "Link a row to a scene",
  plan_set_cast: "Set the plan cast",
  plan_edit_step: "Set a step's aim and checks",
  plan_set_shape: "Set the shape preset",
  plan_start: "Queue a plan start",
  plan_add_step: "Queue a new step",
  plan_import_outline: "Queue an outline import",
  plan_build_outline: "Queue Build outline",
  plan_unbuild: "Queue Undo build",
  plan_flash_synopsis: "Queue a flash synopsis",
  plan_new_version: "Queue a new version",
  plan_remove: "Queue Remove plan",
  propose_plan_patch: "Queue a plan-note change",
  propose_scene_rows: "Queue scene-list rows",
};

/** Command name until the stdio bridge is bundled beside the app. */
export const BRIDGE_COMMAND = "authorassist-mcp";

export function emptyTools(): Record<McpToolName, ToolLevel> {
  return Object.fromEntries(MCP_TOOLS.map((name) => [name, "none"])) as Record<
    McpToolName,
    ToolLevel
  >;
}

export function toolsFromConnection(stored: Record<string, string>): Record<McpToolName, ToolLevel> {
  const tools = emptyTools();
  for (const name of MCP_TOOLS) {
    const level = stored[name];
    if (level === "read" || level === "write" || level === "none") {
      tools[name] = level;
    }
  }
  return tools;
}

export function permittedSummary(stored: Record<string, string>): string {
  const parts = MCP_TOOLS.filter((name) => stored[name] === "read" || stored[name] === "write").map(
    (name) => `${name}: ${stored[name]}`,
  );
  return parts.length > 0 ? parts.join(", ") : "No tools";
}

/**
 * Clients a writer's subscription reaches a universe through (design § Model
 * access, MCP DD2). Each gets its config in the format that client reads.
 */
export type SnippetClient =
  | "claude-desktop"
  | "claude-code"
  | "cursor"
  | "codex"
  | "gemini-cli"
  | "grok-cli";

export type ClientSnippet = {
  id: SnippetClient;
  label: string;
  /** `json` and `toml` are file contents; `command` runs in a terminal. */
  kind: "json" | "toml" | "command";
  /** Where the client reads it, in one line. */
  where: string;
  text: string;
};

export const SNIPPET_CLIENTS: readonly { id: SnippetClient; label: string; kind: ClientSnippet["kind"]; where: string }[] = [
  {
    id: "claude-desktop",
    label: "Claude Desktop",
    kind: "json",
    where:
      "Paste into claude_desktop_config.json (Settings → Developer → Edit Config). Restart Claude Desktop.",
  },
  {
    id: "claude-code",
    label: "Claude Code",
    kind: "command",
    where: "Run this in a terminal. It adds the server for your user in every project.",
  },
  {
    id: "cursor",
    label: "Cursor",
    kind: "json",
    where: "Paste into ~/.cursor/mcp.json.",
  },
  {
    id: "codex",
    label: "Codex",
    kind: "toml",
    where: "Add to ~/.codex/config.toml.",
  },
  {
    id: "gemini-cli",
    label: "Gemini CLI",
    kind: "json",
    where: "Merge into ~/.gemini/settings.json.",
  },
  {
    id: "grok-cli",
    label: "Grok CLI",
    kind: "toml",
    where: "Add to ~/.grok/config.toml.",
  },
];

/** The server name every client stores the entry under. */
export const SERVER_NAME = "authorassist";
export const TOKEN_ENV = "AUTHORASSIST_MCP_TOKEN";

function serverJson(token: string, command: string) {
  return {
    mcpServers: {
      [SERVER_NAME]: {
        command,
        args: [] as string[],
        env: { [TOKEN_ENV]: token },
      },
    },
  };
}

/** TOML basic string. JSON string escapes are a subset TOML accepts. */
function tomlString(value: string): string {
  return JSON.stringify(value);
}

function serverToml(token: string, command: string): string {
  return [
    `[mcp_servers.${SERVER_NAME}]`,
    `command = ${tomlString(command)}`,
    "args = []",
    `env = { ${TOKEN_ENV} = ${tomlString(token)} }`,
    "",
  ].join("\n");
}

/** POSIX shell word. Plain words stay bare; anything else is single-quoted. */
export function shellWord(value: string): string {
  if (/^[A-Za-z0-9_./:=@%+-]+$/.test(value)) {
    return value;
  }
  return `'${value.replaceAll("'", `'\\''`)}'`;
}

function claudeCodeCommand(token: string, command: string): string {
  return `${[
    "claude",
    "mcp",
    "add",
    "--transport",
    "stdio",
    "--scope",
    "user",
    "--env",
    `${TOKEN_ENV}=${token}`,
    SERVER_NAME,
    "--",
    command,
  ]
    .map(shellWord)
    .join(" ")}\n`;
}

/** Config for every client. The token appears only in this text. */
export function clientSnippets(
  token: string,
  command = BRIDGE_COMMAND,
): Record<SnippetClient, ClientSnippet> {
  const json = `${JSON.stringify(serverJson(token, command), null, 2)}\n`;
  const toml = serverToml(token, command);
  const text: Record<SnippetClient, string> = {
    "claude-desktop": json,
    "claude-code": claudeCodeCommand(token, command),
    cursor: json,
    codex: toml,
    "gemini-cli": json,
    "grok-cli": toml,
  };
  return Object.fromEntries(
    SNIPPET_CLIENTS.map((c) => [c.id, { ...c, text: text[c.id] }]),
  ) as Record<SnippetClient, ClientSnippet>;
}
