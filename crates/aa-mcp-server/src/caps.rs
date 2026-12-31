//! Per-tool permission and the caps on what a connection may queue.
//!
//! Each tool is `none`, `read`, or `write`. The writer sets them one by one.
//! [`crate::host::mcp_host`] stamps `job: mcp` and `origin`, then [`enforce`]
//! refuses a record that would pass a cap. The embedder's enqueue closure
//! runs only after that check. Accept and reject run only for a pending
//! record this connection queued.

use std::collections::BTreeMap;

use aa_ipc::{widest, AgentLevel, GrantStore, JobName, PatchRecord, Surface};
use universe::PathJail;

pub const PROPOSE_COMPENDIUM: &str = "propose_compendium_patch";
pub const REPORT_FINDINGS: &str = "report_findings";
pub const PROPOSE_MANUSCRIPT: &str = "propose_manuscript_patch";
pub const ACCEPT_PROPOSAL: &str = "accept_proposal";
pub const REJECT_PROPOSAL: &str = "reject_proposal";

/// Categories that have a tool today. An empty category stays off the page.
pub const CATEGORY_ORDER: &[&str] = aa_ipc::GRANT_AREAS;

/// One category for each server tool. Order is `READ_TOOLS`, then the write tools.
pub const TOOL_CATEGORIES: &[(&str, &str)] = &[
    ("read", "Editing"),
    ("grep", "Editing"),
    ("find", "Editing"),
    ("ls", "Editing"),
    ("compendium_as_of", "Compendium"),
    ("compendium_list", "Compendium"),
    ("compendium_read", "Compendium"),
    ("compendium_image_abs", "Compendium"),
    ("compendium_resolve", "Compendium"),
    ("calculator", "Jobs"),
    ("list_books", "Library"),
    ("outline", "Library"),
    ("diag_snapshot", "Diagnostics"),
    ("universe_current", "Library"),
    ("universe_list_recents", "Library"),
    ("universe_open", "Library"),
    ("book_tree", "Library"),
    ("story_sources", "Library"),
    ("book_board", "Library"),
    ("book_list_tags", "Library"),
    ("holdings_tree", "Library"),
    ("holdings_departure", "Library"),
    ("orphans_list", "Library"),
    ("spell_lint", "Editing"),
    ("patch_list", "Inbox"),
    ("patch_preview", "Inbox"),
    ("chats_list_imported", "Jobs"),
    ("job_status", "Jobs"),
    ("universe_settings_get", "Metadata"),
    ("attribution_policy_get", "Attribution"),
    ("attribution_inspect", "Attribution"),
    ("interchange_preview", "Export"),
    ("sync_status", "Remotes"),
    ("github_status", "Remotes"),
    ("git_https_status", "Remotes"),
    ("s3_status", "Remotes"),
    ("s3_list", "Remotes"),
    ("drive_status", "Remotes"),
    ("drive_list", "Remotes"),
    ("sync_conflict_files", "Remotes"),
    ("plan_get", "Planning"),
    ("plan_scopes", "Planning"),
    ("plan_preview", "Planning"),
    ("plan_tests", "Planning"),
    ("plan_scene_list", "Planning"),
    ("plan_method", "Planning"),
    ("plan_build_preview", "Planning"),
    ("plan_what_changed", "Planning"),
    ("plan_row_links", "Planning"),
    ("plan_left_behind", "Planning"),
    ("plan_draft_outline", "Planning"),
    ("work_get", "Metadata"),
    ("work_status", "Metadata"),
    ("release_rows", "Metadata"),
    ("reading_order", "Metadata"),
    ("propose_compendium_patch", "Compendium"),
    ("compendium_set_image", "Compendium"),
    ("report_findings", "Jobs"),
    ("propose_manuscript_patch", "Editing"),
    ("accept_proposal", "Inbox"),
    ("reject_proposal", "Inbox"),
    ("book_create", "Library"),
    ("book_delete", "Library"),
    ("series_create", "Library"),
    ("series_rename", "Library"),
    ("series_remove", "Library"),
    ("series_place_book", "Library"),
    ("holdings_create_collection", "Library"),
    ("holdings_create_snippet", "Library"),
    ("holdings_set_aside", "Library"),
    ("holdings_move_to_book", "Library"),
    ("holdings_delete", "Library"),
    ("holdings_empty_trash", "Library"),
    ("holdings_book_from_collection", "Library"),
    ("orphan_delete", "Library"),
    ("orphan_restore", "Library"),
    ("item_create", "Editing"),
    ("item_split", "Editing"),
    ("item_move", "Editing"),
    ("item_rename", "Editing"),
    ("item_delete", "Editing"),
    ("item_empty_trash", "Editing"),
    ("spell_add_word", "Editing"),
    ("spell_remove_word", "Editing"),
    ("job_start", "Jobs"),
    ("job_abort", "Jobs"),
    ("universe_settings_set", "Metadata"),
    ("attribution_policy_set", "Attribution"),
    ("epub_export", "Publishing"),
    ("interchange_export", "Export"),
    ("attribution_export", "Export"),
    ("interchange_import", "Import"),
    ("sync_set_identity", "Remotes"),
    ("sync_set_remote", "Remotes"),
    ("sync_run", "Remotes"),
    ("sync_resolve_file", "Remotes"),
    ("sync_commit_merge", "Remotes"),
    ("sync_abort_merge", "Remotes"),
    ("github_create_private_repo", "Remotes"),
    ("s3_backup", "Remotes"),
    ("s3_restore", "Remotes"),
    ("drive_backup", "Remotes"),
    ("drive_restore", "Remotes"),
    ("plan_set_step", "Planning"),
    ("plan_still_fine", "Planning"),
    ("plan_ignore_check", "Planning"),
    ("plan_rename_step", "Planning"),
    ("plan_reorder_steps", "Planning"),
    ("plan_set_targets", "Planning"),
    ("plan_link_row", "Planning"),
    ("plan_set_cast", "Planning"),
    ("plan_edit_step", "Planning"),
    ("plan_set_shape", "Planning"),
    ("plan_start", "Planning"),
    ("plan_add_step", "Planning"),
    ("plan_import_outline", "Planning"),
    ("plan_build_outline", "Planning"),
    ("plan_unbuild", "Planning"),
    ("plan_flash_synopsis", "Planning"),
    ("plan_new_version", "Planning"),
    ("plan_remove", "Planning"),
    ("propose_plan_patch", "Planning"),
    ("propose_scene_rows", "Planning"),
];

/// Write tools that change something at once. They need Act.
pub const IMMEDIATE_TOOLS: &[&str] = &[
    "accept_proposal",
    "reject_proposal",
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
];

/// Write tools that queue a record for the writer. They need Propose, and at
/// Act they still queue, except that a Planning or Compendium record is then
/// applied (SD12, docs/agent-grants-design.md).
pub const QUEUE_TOOLS: &[&str] = &[
    "propose_compendium_patch",
    "compendium_set_image",
    "report_findings",
    "propose_manuscript_patch",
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
];

/// The level a category must have before `tool` is listed or runs. A tool in no
/// list needs Act, so a forgotten one is refused rather than allowed.
pub fn tool_needs(tool: &str) -> AgentLevel {
    if crate::READ_TOOLS.contains(&tool) {
        AgentLevel::Read
    } else if QUEUE_TOOLS.contains(&tool) {
        AgentLevel::Propose
    } else {
        AgentLevel::Act
    }
}

/// Categories where the stored word `write` only ever queued a record.
const WRITE_QUEUES: &[&str] = &["Library", "Compendium", "Planning", "Diagnostics"];

/// The level behind a word in the old MCP policy file. `write` meant every write tool
/// in the category, so it is Act wherever one of them acts at once. `propose`
/// was always read as `write`.
pub fn level_from_policy(category: &str, word: &str) -> Option<AgentLevel> {
    match word {
        "off" => Some(AgentLevel::Off),
        "read" => Some(AgentLevel::Read),
        "write" | "propose" if WRITE_QUEUES.contains(&category) => Some(AgentLevel::Propose),
        "write" | "propose" | "act" => Some(AgentLevel::Act),
        _ => None,
    }
}

/// Permission the writer sets on one tool. Every tool starts at [`ToolPermission::None`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToolPermission {
    /// The tool is absent from `tools/list` and refused on call.
    #[default]
    None,
    /// A tool that only reads is listed and the call runs. A tool that queues,
    /// accepts, or rejects stays hidden, and the call is refused.
    Read,
    /// The tool is listed and its call may queue, accept, or reject.
    Write,
}

/// The writer's choice for each tool on one connection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolPermissions {
    tools: BTreeMap<String, ToolPermission>,
}

impl ToolPermissions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn permit(mut self, tool: &str, permission: ToolPermission) -> Self {
        self.tools.insert(tool.to_string(), permission);
        self
    }

    /// Set every read tool to [`ToolPermission::Read`].
    pub fn permits_read_tools(self) -> Self {
        let mut permissions = self;
        for name in crate::READ_TOOLS {
            permissions = permissions.permit(name, ToolPermission::Read);
        }
        permissions
    }

    /// Set every propose, accept, and reject tool to [`ToolPermission::Write`].
    pub fn permits_write_tools(self) -> Self {
        let mut permissions = self;
        for name in crate::WRITE_TOOLS {
            permissions = permissions.permit(name, ToolPermission::Write);
        }
        permissions
    }

    pub fn get(&self, name: &str) -> ToolPermission {
        self.tools
            .get(name)
            .copied()
            .unwrap_or(ToolPermission::None)
    }

    /// A read tool the writer set to read or write, or a mutating tool set to
    /// write. A mutating tool at read stays hidden so the list matches the call.
    pub fn listed(&self, name: &str) -> bool {
        match self.get(name) {
            ToolPermission::Write => true,
            ToolPermission::Read => !is_write_tool(name),
            ToolPermission::None => false,
        }
    }

    /// `None` lets the router answer. A known tool at `none` or a mutating
    /// tool at `read` returns the message the caller should see.
    pub fn denial(&self, name: &str) -> Option<String> {
        if !is_server_tool(name) {
            return None;
        }
        match self.get(name) {
            ToolPermission::None => Some(format!("{name} is not permitted for this connection")),
            ToolPermission::Read if is_write_tool(name) => {
                Some(format!("{name} is set to read for this connection"))
            }
            ToolPermission::Read | ToolPermission::Write => None,
        }
    }
}

fn is_server_tool(name: &str) -> bool {
    crate::READ_TOOLS.contains(&name) || is_write_tool(name)
}

pub(crate) fn is_write_tool(name: &str) -> bool {
    crate::WRITE_TOOLS.contains(&name)
}

/// `none`, `read`, or `write`. Anything else is refused at connection save.
pub fn parse_tool_permission(value: &str) -> Option<ToolPermission> {
    match value {
        "none" => Some(ToolPermission::None),
        "read" => Some(ToolPermission::Read),
        "write" => Some(ToolPermission::Write),
        _ => None,
    }
}

pub fn tool_permission_name(permission: ToolPermission) -> &'static str {
    match permission {
        ToolPermission::None => "none",
        ToolPermission::Read => "read",
        ToolPermission::Write => "write",
    }
}

/// Read tools plus propose, accept, and reject. `bash`, `edit`, `write`, and
/// the generic patch names are not server tools.
pub fn known_tool(name: &str) -> bool {
    crate::READ_TOOLS.contains(&name) || is_write_tool(name)
}

/// Live list from the MCP grants. Connection tool maps are not a second grant.
pub fn permissions_from_grants(grants: &GrantStore) -> ToolPermissions {
    let mut permissions = ToolPermissions::new();
    for (name, category) in TOOL_CATEGORIES {
        let level = widest(grants, Surface::Mcp, category);
        let perm = if scope_allows(level, name) {
            if is_write_tool(name) {
                ToolPermission::Write
            } else {
                ToolPermission::Read
            }
        } else if level == AgentLevel::Read {
            // Hidden, and a call is told the tool is set to read.
            ToolPermission::Read
        } else {
            ToolPermission::None
        };
        permissions = permissions.permit(name, perm);
    }
    permissions
}

pub fn scope_allows(level: AgentLevel, tool: &str) -> bool {
    level >= tool_needs(tool)
}

pub fn scope_error(level: AgentLevel, tool: &str, place: &str) -> String {
    match level {
        AgentLevel::Read if is_write_tool(tool) => format!("{tool} is read only for {place}"),
        AgentLevel::Propose if tool_needs(tool) == AgentLevel::Act => {
            format!("{tool} acts at once, and {place} only allows proposals")
        }
        _ => format!("{tool} is not permitted for {place}"),
    }
}

/// Book id for a `books/<slug>/…` path. Other paths are universe-wide.
///
/// Normalizes lexically: backslashes become `/`, empty and `.` segments drop out.
/// A `..` segment returns `None`; callers that take client paths resolve them
/// through the jail first (`scope_for_path`), so `..` never reaches here.
pub fn book_id_for_path(universe: &aa_ipc::Universe, path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let segments: Vec<&str> = path
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect();
    if segments.contains(&"..") {
        return None;
    }
    let mut parts = segments.into_iter();
    if parts.next()? != "books" {
        return None;
    }
    let slug = parts.next()?;
    Some(
        universe
            .books
            .iter()
            .find(|book| book.id == slug || book.slug == slug)
            .map(|book| book.id.clone())
            .unwrap_or_else(|| slug.to_string()),
    )
}

pub fn tool_category(name: &str) -> Option<&'static str> {
    TOOL_CATEGORIES
        .iter()
        .find(|(tool, _)| *tool == name)
        .map(|(_, category)| *category)
}

/// The pending record `id` belongs to `connection_id`. A missing record and a
/// record from another job or connection are refused before the embedder runs.
pub(crate) fn owned_pending(jail: &PathJail, id: &str, connection_id: &str) -> Result<(), String> {
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(format!("pending proposal {id} was not found"));
    }
    let path = jail
        .resolve(format!("patches/pending/{id}.json"))
        .map_err(|err| err.to_string())?;
    if !path.is_file() {
        return Err(format!("pending proposal {id} was not found"));
    }
    let text = std::fs::read_to_string(&path).map_err(|err| err.to_string())?;
    let rec: PatchRecord = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    let owns = rec.job == JobName::Mcp
        && rec
            .origin
            .as_ref()
            .is_some_and(|origin| origin.connection_id == connection_id);
    if !owns {
        return Err(format!("pending proposal {id} is not from this connection"));
    }
    Ok(())
}

/// Abuse caps for one connection. Pending records are counted in
/// `patches/pending` by `origin.connection_id`. The size cap is the stored
/// `proposedText` of one file, after an overlay merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpLimits {
    pub pending: u32,
    pub proposed_text_bytes: usize,
}

impl Default for McpLimits {
    fn default() -> Self {
        Self {
            pending: 50,
            proposed_text_bytes: 1024 * 1024,
        }
    }
}

pub(crate) fn enforce(
    jail: &PathJail,
    rec: &PatchRecord,
    limits: &McpLimits,
) -> Result<(), String> {
    for file in &rec.files {
        if file.proposed_text.len() > limits.proposed_text_bytes {
            return Err(format!(
                "proposedText exceeds {} bytes: {}",
                limits.proposed_text_bytes, file.path
            ));
        }
    }
    let connection_id = rec
        .origin
        .as_ref()
        .map(|origin| origin.connection_id.as_str())
        .unwrap_or("");
    let pending = pending_for_connection(jail, connection_id)?;
    if pending >= limits.pending {
        return Err(format!(
            "pending MCP patch cap reached for this connection ({})",
            limits.pending
        ));
    }
    Ok(())
}

fn pending_for_connection(jail: &PathJail, connection_id: &str) -> Result<u32, String> {
    let dir = jail
        .resolve("patches/pending")
        .map_err(|err| err.to_string())?;
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut count = 0u32;
    for entry in std::fs::read_dir(&dir).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(rec) = serde_json::from_str::<PatchRecord>(&text) else {
            continue;
        };
        if rec.job == JobName::Mcp
            && rec
                .origin
                .as_ref()
                .is_some_and(|origin| origin.connection_id == connection_id)
        {
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use aa_ipc::{offered, resolve};

    use super::*;

    #[test]
    fn defaults_match_the_design() {
        let limits = McpLimits::default();
        assert_eq!(limits.pending, 50);
        assert_eq!(limits.proposed_text_bytes, 1024 * 1024);
        let unset = ToolPermissions::new();
        assert_eq!(unset.get("read"), ToolPermission::None);
        assert!(!unset.listed("read"));
        assert!(unset.denial("read").unwrap().contains("not permitted"));
        assert!(unset.denial("bash").is_none());

        let reads = ToolPermissions::new().permits_read_tools();
        assert!(reads.listed("read"));
        assert!(reads.denial("grep").is_none());
        assert!(reads
            .denial(PROPOSE_COMPENDIUM)
            .unwrap()
            .contains("not permitted"));
        assert!(!reads.listed(ACCEPT_PROPOSAL));

        let manuscript = ToolPermissions::new().permit(PROPOSE_MANUSCRIPT, ToolPermission::Read);
        assert!(!manuscript.listed(PROPOSE_MANUSCRIPT));
        assert!(manuscript
            .denial(PROPOSE_MANUSCRIPT)
            .unwrap()
            .contains("set to read"));

        let write = ToolPermissions::new()
            .permits_read_tools()
            .permits_write_tools()
            .permit("read", ToolPermission::Write);
        assert!(write.denial("read").is_none());
        assert!(write.denial(ACCEPT_PROPOSAL).is_none());
        assert!(write.denial(REJECT_PROPOSAL).is_none());
        assert!(write.denial("bash").is_none());
        assert!(known_tool("read") && known_tool(PROPOSE_COMPENDIUM));
        assert!(!known_tool("bash") && !known_tool("reject") && !known_tool("patch_apply"));
        assert_eq!(parse_tool_permission("write"), Some(ToolPermission::Write));
        assert!(parse_tool_permission("execute").is_none());
    }

    /// What the old policy file said, through the migration's word mapping.
    fn groups(pairs: &[(&str, &str)]) -> BTreeMap<String, AgentLevel> {
        pairs
            .iter()
            .map(|(category, word)| {
                let level = level_from_policy(category, word).expect("level");
                ((*category).to_string(), level)
            })
            .collect()
    }

    #[test]
    fn missing_groups_are_read_and_groups_only_tighten() {
        let open = permissions_from_grants(&GrantStore::default());
        assert!(open.listed("list_books"));
        assert!(open.listed("diag_snapshot"));
        assert!(!open.listed(ACCEPT_PROPOSAL));

        let mixed = GrantStore {
            application: groups(&[("Inbox", "off"), ("Editing", "read")]),
            ..GrantStore::default()
        };
        assert_eq!(
            resolve(&mixed, Surface::Mcp, None, None, "Inbox"),
            AgentLevel::Off
        );
        let listed = permissions_from_grants(&mixed);
        assert!(!listed.listed(REJECT_PROPOSAL));
        assert!(!listed.listed(PROPOSE_MANUSCRIPT));
        assert!(listed.listed("read"));
        assert!(level_from_policy("Editing", "execute").is_none());
    }

    /// A write tool in neither list, or in both, has no clear level.
    #[test]
    fn every_write_tool_says_whether_it_queues_or_acts() {
        for tool in crate::WRITE_TOOLS {
            let lists = usize::from(QUEUE_TOOLS.contains(tool))
                + usize::from(IMMEDIATE_TOOLS.contains(tool));
            assert_eq!(lists, 1, "add {tool} to QUEUE_TOOLS or IMMEDIATE_TOOLS");
        }
        for tool in QUEUE_TOOLS.iter().chain(IMMEDIATE_TOOLS) {
            assert!(is_write_tool(tool), "{tool} is not a write tool");
        }
        assert_eq!(tool_needs("no_such_tool"), AgentLevel::Act);
        for (tool, category) in TOOL_CATEGORIES {
            assert!(
                offered(Surface::Mcp, category).contains(&tool_needs(tool)),
                "{category} does not offer the level {tool} needs"
            );
        }
    }

    #[test]
    fn write_becomes_act_only_where_a_tool_acts_at_once() {
        for category in CATEGORY_ORDER {
            let acts = TOOL_CATEGORIES
                .iter()
                .any(|(tool, c)| c == category && IMMEDIATE_TOOLS.contains(tool));
            let want = if acts {
                AgentLevel::Act
            } else {
                AgentLevel::Propose
            };
            for word in ["write", "propose"] {
                assert_eq!(level_from_policy(category, word), Some(want), "{category}");
            }
        }
    }

    #[test]
    fn refusals_name_the_reason() {
        let at = |level, tool| scope_error(level, tool, "book wake");
        assert_eq!(
            at(AgentLevel::Off, "read"),
            "read is not permitted for book wake"
        );
        assert_eq!(
            at(AgentLevel::Off, "job_start"),
            "job_start is not permitted for book wake"
        );
        assert_eq!(
            at(AgentLevel::Read, "job_start"),
            "job_start is read only for book wake"
        );
        assert_eq!(
            at(AgentLevel::Propose, "job_start"),
            "job_start acts at once, and book wake only allows proposals"
        );

        // At Propose a mixed group lists what queues and hides what acts.
        let jobs = GrantStore {
            application: BTreeMap::from([("Jobs".to_string(), AgentLevel::Propose)]),
            ..GrantStore::default()
        };
        let listed = permissions_from_grants(&jobs);
        assert!(listed.listed(REPORT_FINDINGS));
        assert!(!listed.listed("job_start"));
        assert!(listed
            .denial("job_start")
            .unwrap()
            .contains("not permitted"));
    }

    #[test]
    fn book_id_for_path_normalizes_spellings() {
        let universe: aa_ipc::Universe = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1, "id": "u1", "name": "U", "books": []
        }))
        .expect("universe");
        let id = |p: &str| book_id_for_path(&universe, p);
        assert_eq!(id("books/wake/a.nwd").as_deref(), Some("wake"));
        assert_eq!(id("./books/wake/a.nwd").as_deref(), Some("wake"));
        assert_eq!(id("books//wake/a.nwd").as_deref(), Some("wake"));
        assert_eq!(id("books\\wake\\a.nwd").as_deref(), Some("wake"));
        assert_eq!(id("compendium/../books/wake/a.nwd"), None);
        assert_eq!(id("books/"), None);
        assert_eq!(id("compendium/x.md"), None);
    }

    #[test]
    fn book_wins_and_a_write_override_is_listed() {
        let grants = GrantStore::default();
        assert!(!permissions_from_grants(&grants).listed("accept_proposal"));
        assert!(permissions_from_grants(&grants).listed("list_books"));

        let grants = GrantStore {
            books: BTreeMap::from([("u1/wake".to_string(), groups(&[("Editing", "write")]))]),
            ..GrantStore::default()
        };
        let editing = |universe, book| {
            let level = resolve(&grants, Surface::Mcp, Some(universe), book, "Editing");
            scope_allows(level, PROPOSE_MANUSCRIPT)
        };
        assert!(editing("u1", Some("wake")));
        assert!(!editing("u1", Some("other")));
        assert!(!editing("u2", None));
        assert!(permissions_from_grants(&grants).listed("propose_manuscript_patch"));
        assert!(!scope_allows(AgentLevel::Read, "propose_manuscript_patch"));
        assert!(scope_allows(AgentLevel::Read, "read"));
    }

    /// Every answer the grants give, one line for each tool, scope, and
    /// `readOnly` value (#414). A cell is `L` or `-` for listed, then `y` or
    /// `n` for a call with nothing open, in the universe, in the book, and in
    /// another universe. The fixture was written by the code before the shared
    /// grant store. Never edit it: a difference is a permission that changed.
    #[test]
    fn grants_answer_as_they_did_before_the_shared_store() {
        let mut out = String::new();
        for (tool, category) in TOOL_CATEGORIES {
            let mut levels = vec!["off", "read", "write"];
            if *category == "Planning" {
                levels.push("act");
            }
            for scope in [
                "application",
                "universe",
                "book",
                "universe-over-write",
                "book-over-write",
            ] {
                for read_only in [false, true] {
                    out.push_str(&format!("{tool} {scope} readOnly={read_only}"));
                    for level in &levels {
                        out.push_str(&format!(
                            " {level}:{}",
                            answers(tool, category, scope, read_only, level)
                        ));
                    }
                    out.push('\n');
                }
            }
        }
        let want = include_str!("../tests/fixtures/grant-answers.txt");
        for (got, want) in out.lines().zip(want.lines()) {
            assert_eq!(got, want);
        }
        assert_eq!(out.lines().count(), want.lines().count());
    }

    /// One fixture cell: `level` stored for `category` at `scope`.
    fn answers(tool: &str, category: &str, scope: &str, read_only: bool, level: &str) -> String {
        let group = |level: &str| groups(&[(category, level)]);
        let mut grants = GrantStore::default();
        if scope.ends_with("-over-write") {
            grants.application = group("write");
        }
        match scope.trim_end_matches("-over-write") {
            "application" => grants.application = group(level),
            "universe" => {
                grants.universes.insert("u1".into(), group(level));
            }
            _ => {
                grants.books.insert("u1/wake".into(), group(level));
            }
        }
        if read_only {
            grants.cap_application_at_read();
        }
        let permissions = permissions_from_grants(&grants);
        // The router lists and refuses by the same map.
        assert_eq!(permissions.listed(tool), permissions.denial(tool).is_none());
        let mut cell = String::from(if permissions.listed(tool) { "L" } else { "-" });
        for (universe, book) in [
            (None, None),
            (Some("u1"), None),
            (Some("u1"), Some("wake")),
            (Some("u2"), Some("wake")),
        ] {
            let level = resolve(&grants, Surface::Mcp, universe, book, category);
            cell.push(if scope_allows(level, tool) { 'y' } else { 'n' });
        }
        cell
    }
}
