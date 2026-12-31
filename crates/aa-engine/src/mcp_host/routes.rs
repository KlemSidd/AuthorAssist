//! Which MCP tools run an engine command through the registry.
//!
//! A tool listed here runs the same registry handler the window's invoke runs, with the
//! tool's arguments turned into the command's (`aa-mcp-server` checks them first) and the
//! connection's grant checked before the call. Every such tool has the command's name.
//!
//! `book_tree` is the one tool here whose JSON is not the command's: the command returns the
//! tree and the tool adds the book id and the form around it (`session.rs`).
//!
//! The other tools are classified in `docs/mcp-coverage.md`: a proposal that Accept applies
//! with the command's universe function, a read that leaves out what an outside agent may
//! not see (`includeInAi: false`, `chats/story/`, plan keys under Metadata), a Planning
//! action recorded as the agent's, or a tool with no command. The tests below hold that
//! file, this table, the registry, the server's tool lists, and the settings page together.

/// Tools that run the registry command of the same name.
pub(crate) const COMMAND_TOOLS: &[&str] = &[
    // Library
    "universe_list_recents",
    "universe_current",
    "book_tree",
    "book_board",
    "book_list_tags",
    "holdings_tree",
    "holdings_departure",
    "orphans_list",
    "spell_lint",
    "spell_add_word",
    "spell_remove_word",
    // Jobs
    "job_status",
    "job_start",
    "job_abort",
    // Metadata and attribution
    "universe_settings_get",
    "universe_settings_set",
    "attribution_policy_get",
    "attribution_policy_set",
    "attribution_inspect",
    // Planning reads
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
    // Publishing, export, and import
    "epub_export",
    "interchange_preview",
    "interchange_export",
    "attribution_export",
    "interchange_import",
    // Remotes
    "sync_status",
    "github_status",
    "git_https_status",
    "s3_status",
    "s3_list",
    "drive_status",
    "drive_list",
    "sync_conflict_files",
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
];

/// Whether MCP tool `tool` runs registry command `command`.
pub(crate) fn runs(tool: &str, command: &str) -> bool {
    tool == command && COMMAND_TOOLS.contains(&tool)
}

#[cfg(test)]
mod tests {
    //! These replace `check-mcp-coverage.mjs` and `check-async-commands.mjs`.

    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;

    use super::COMMAND_TOOLS;

    /// Slow commands (network, OAuth waits, whole-book builds, imports). The desktop runs
    /// any other command on the UI thread, so the window would stop answering while one
    /// works and the desktop would offer to force-stop the app.
    const MUST_BE_BACKGROUND: &[&str] = &[
        "universe_delete",
        "universe_export",
        "universe_open_folder",
        "sync_run",
        "github_sign_in_pat",
        "github_device_start",
        "github_device_poll",
        "github_create_private_repo",
        "epub_export",
        "interchange_import",
        "s3_backup",
        "s3_list",
        "s3_restore",
        "drive_connect",
        "drive_backup",
        "drive_list",
        "drive_restore",
        "drive_sign_out",
        "sync_commit_merge",
    ];

    const CATEGORIES: &[&str] = &[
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
        "Excluded",
    ];

    fn repo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn text(rel: &str) -> String {
        std::fs::read_to_string(repo().join(rel)).unwrap_or_else(|err| panic!("{rel}: {err}"))
    }

    /// A level as the coverage map writes it.
    fn level_name(level: aa_ipc::AgentLevel) -> &'static str {
        use aa_ipc::AgentLevel::*;
        match level {
            Off => "Off",
            Read => "Read",
            Propose => "Propose",
            Act => "Act",
        }
    }

    fn registry_ids() -> BTreeSet<&'static str> {
        crate::registry::global()
            .list()
            .map(|spec| spec.id)
            .collect()
    }

    /// The rows of the first Markdown table after `heading`, as trimmed cells with
    /// backticks removed.
    fn table_after(body: &str, heading: &str) -> Vec<Vec<String>> {
        let start = body
            .find(heading)
            .unwrap_or_else(|| panic!("docs/mcp-coverage.md is missing {heading}"));
        let mut rows = Vec::new();
        let mut seen_header = false;
        for line in body[start..].lines() {
            if !line.starts_with('|') {
                if seen_header && !rows.is_empty() {
                    break;
                }
                continue;
            }
            if line.contains("---") {
                seen_header = true;
                continue;
            }
            if !seen_header {
                continue;
            }
            let cells: Vec<String> = line
                .split('|')
                .skip(1)
                .collect::<Vec<_>>()
                .split_last()
                .map(|(_, cells)| cells.to_vec())
                .unwrap_or_default()
                .into_iter()
                .map(|cell| cell.trim().trim_matches('`').to_string())
                .collect();
            rows.push(cells);
        }
        rows
    }

    /// The quoted strings of `export const <name> = [ ... ] as const` in snippets.ts.
    fn ts_list(source: &str, name: &str) -> Vec<String> {
        let start = source
            .find(&format!("export const {name} = ["))
            .unwrap_or_else(|| panic!("snippets.ts is missing {name}"));
        let rest = &source[start..];
        let end = rest.find("] as const").expect("list end");
        quoted(&rest[..end])
    }

    fn quoted(block: &str) -> Vec<String> {
        block
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn command_tools_are_registry_commands_and_server_tools() {
        let ids = registry_ids();
        let tools: BTreeSet<&str> = aa_mcp_server::READ_TOOLS
            .iter()
            .chain(aa_mcp_server::WRITE_TOOLS)
            .copied()
            .collect();
        let mut seen = BTreeSet::new();
        for tool in COMMAND_TOOLS {
            assert!(seen.insert(tool), "{tool} is listed twice");
            assert!(ids.contains(tool), "{tool} is not a registry command");
            assert!(tools.contains(tool), "{tool} is not an MCP tool");
            assert!(super::runs(tool, tool));
        }
        assert!(!super::runs("sync_run", "sync_status"));
        assert!(!super::runs("nwd_write", "nwd_write"));
    }

    #[test]
    fn slow_commands_run_in_the_background() {
        let registry = crate::registry::global();
        for id in MUST_BE_BACKGROUND {
            let spec = registry
                .get(id)
                .unwrap_or_else(|| panic!("{id} is not a command; update MUST_BE_BACKGROUND"));
            assert!(
                spec.background,
                "{id} must be #[command(background)] or async: any other command runs on the UI thread"
            );
        }
    }

    /// Every registry command is an MCP tool, folded into one, a gap, or UI-only with a
    /// reason. The tools listed there match the server, its categories, and the settings page.
    #[test]
    fn coverage_map_matches_the_registry_and_the_server() {
        let map = text("docs/mcp-coverage.md");
        let snippets = text("apps/desktop/src/lib/mcp/snippets.ts");
        let mut errors: Vec<String> = Vec::new();

        // Tools.
        let mut map_reads = Vec::new();
        let mut map_writes = Vec::new();
        let mut map_tools: BTreeMap<String, String> = BTreeMap::new();
        for row in table_after(&map, "## Tools on the server today") {
            let [name, category, listed, ..] = row.as_slice() else {
                errors.push(format!("short tool row {row:?}"));
                continue;
            };
            if name.is_empty() || map_tools.contains_key(name) {
                errors.push(format!("tool row {name:?} is missing or repeated"));
                continue;
            }
            map_tools.insert(name.clone(), category.clone());
            if !CATEGORIES.contains(&category.as_str()) || category == "Excluded" {
                errors.push(format!("tool {name} has category {category:?}"));
            }
            let needs = level_name(aa_mcp_server::tool_needs(name));
            if listed != needs {
                errors.push(format!(
                    "tool {name} needs {needs}, and the map says {listed:?}"
                ));
            }
            if listed == "Read" {
                map_reads.push(name.clone());
            } else {
                map_writes.push(name.clone());
            }
        }
        let reads: Vec<String> = aa_mcp_server::READ_TOOLS
            .iter()
            .map(|t| t.to_string())
            .collect();
        let writes: Vec<String> = aa_mcp_server::WRITE_TOOLS
            .iter()
            .map(|t| t.to_string())
            .collect();
        for tool in &reads {
            if writes.contains(tool) {
                errors.push(format!("{tool} is listed as both read and write"));
            }
        }
        if reads != map_reads {
            errors.push(format!(
                "READ_TOOLS differ from the coverage map\n  code: {reads:?}\n  map:  {map_reads:?}"
            ));
        }
        if writes != map_writes {
            errors.push(format!(
                "WRITE_TOOLS differ from the coverage map\n  code: {writes:?}\n  map:  {map_writes:?}"
            ));
        }
        if reads != ts_list(&snippets, "READ_TOOLS") {
            errors.push("settings READ_TOOLS differ from the server".into());
        }
        if writes != ts_list(&snippets, "MUTATING_TOOLS") {
            errors.push("settings MUTATING_TOOLS differ from the server".into());
        }

        // Categories.
        let pairs: Vec<(String, String)> = aa_mcp_server::TOOL_CATEGORIES
            .iter()
            .map(|(tool, category)| (tool.to_string(), category.to_string()))
            .collect();
        let pair_tools: Vec<String> = pairs.iter().map(|(tool, _)| tool.clone()).collect();
        let all_tools: Vec<String> = reads.iter().chain(&writes).cloned().collect();
        if pair_tools != all_tools {
            errors.push("TOOL_CATEGORIES differ from the server tools".into());
        }
        let order: Vec<String> = aa_mcp_server::CATEGORY_ORDER
            .iter()
            .map(|c| c.to_string())
            .collect();
        for (tool, category) in &pairs {
            if map_tools.get(tool) != Some(category) {
                errors.push(format!(
                    "tool {tool} category is {category:?} in code and {:?} in the map",
                    map_tools.get(tool)
                ));
            }
            if !order.contains(category) {
                errors.push(format!(
                    "tool {tool} category {category} is not in CATEGORY_ORDER"
                ));
            }
        }
        let used: BTreeSet<&String> = pairs.iter().map(|(_, category)| category).collect();
        let ordered: BTreeSet<&String> = order.iter().collect();
        if used != ordered {
            errors.push("CATEGORY_ORDER differs from the categories that have tools".into());
        }
        if order != ts_list(&snippets, "PAGE_CATEGORIES") {
            errors.push("PAGE_CATEGORIES differ from CATEGORY_ORDER".into());
        }
        let ts_pairs: Vec<String> = {
            let start = snippets
                .find("export const TOOL_CATEGORIES")
                .expect("snippets.ts TOOL_CATEGORIES");
            let rest = &snippets[start..];
            let body = &rest[rest.find('{').expect("{") + 1..rest.find("\n};").expect("};")];
            body.lines()
                .filter_map(|line| {
                    let (key, value) = line.trim().split_once(':')?;
                    let value = value.trim().trim_end_matches(',').trim_matches('"');
                    Some(format!("{}:{value}", key.trim()))
                })
                .collect()
        };
        let code_pairs: Vec<String> = pairs.iter().map(|(t, c)| format!("{t}:{c}")).collect();
        if code_pairs != ts_pairs {
            errors.push("settings TOOL_CATEGORIES differ from the server".into());
        }

        // Commands.
        let mut commands: BTreeMap<String, (String, String)> = BTreeMap::new();
        for row in table_after(&map, "## Commands") {
            let [command, category, level, status, tool, note, ..] = row.as_slice() else {
                errors.push(format!("short command row {row:?}"));
                continue;
            };
            if command.is_empty() {
                errors.push("a command row has an empty name".into());
                continue;
            }
            if commands
                .insert(command.clone(), (status.clone(), tool.clone()))
                .is_some()
            {
                errors.push(format!("{command} is listed twice"));
            }
            if !CATEGORIES.contains(&category.as_str()) {
                errors.push(format!("{command} has category {category:?}"));
            }
            if !["covered", "folded", "gap", "excluded"].contains(&status.as_str()) {
                errors.push(format!("{command} has status {status:?}"));
            }
            if !["Read", "Propose", "Act", "none"].contains(&level.as_str()) {
                errors.push(format!("{command} has level {level:?}"));
            }
            if map_tools.contains_key(tool) {
                let needs = level_name(aa_mcp_server::tool_needs(tool));
                if level != needs {
                    errors.push(format!(
                        "{command} runs through {tool}, which needs {needs}, and the map says {level:?}"
                    ));
                }
            }
            if note.is_empty() {
                errors.push(format!("{command} needs a note saying why"));
            }
            match status.as_str() {
                "gap" | "excluded" if !tool.is_empty() => {
                    errors.push(format!("{command} is {status} and must not name a tool"));
                }
                "covered" | "folded" if !map_tools.contains_key(tool) => {
                    errors.push(format!("{command} is {status} and must name a server tool"));
                }
                _ => {}
            }
            if (status == "excluded") != (level == "none") {
                errors.push(format!("{command} is {status} and has level {level}"));
            }
            if category == "Excluded" && status != "excluded" {
                errors.push(format!("{command} is Excluded, so its status is excluded"));
            }
        }
        let ids = registry_ids();
        for id in &ids {
            if !commands.contains_key(*id) {
                errors.push(format!(
                    "{id} is a registry command and is missing from docs/mcp-coverage.md"
                ));
            }
        }
        for command in commands.keys() {
            if !ids.contains(command.as_str()) {
                errors.push(format!(
                    "{command} is in docs/mcp-coverage.md and is not a registry command"
                ));
            }
        }
        for tool in COMMAND_TOOLS {
            match commands.get(*tool) {
                Some((status, mapped)) if status == "covered" && mapped == tool => {}
                other => errors.push(format!(
                    "{tool} runs its registry command, so its row is covered by {tool}; it is {other:?}"
                )),
            }
        }

        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }
}
