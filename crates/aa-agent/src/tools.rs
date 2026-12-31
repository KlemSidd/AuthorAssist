//! Rig `Tool` wrappers. Execute functions are tested without Rig.

use aa_ipc::JobName;
use rig_core::tool::Tool;
use serde_json::{json, Value};

use crate::as_of::{execute as as_of_execute, AsOfArgs, CompendiumAsOf};
use crate::calculator::{execute as calc_execute, Calculator, CalculatorArgs};
use crate::jail_tools::{
    execute_find, execute_grep, execute_ls, execute_read, FindArgs, GrepArgs, JailedFind,
    JailedGrep, JailedLs, JailedRead, LsArgs, ReadArgs,
};
use crate::propose::{
    execute_compendium, execute_findings, execute_manuscript, FindingsArgs, ProposeArgs,
    ProposeCompendium, ProposeManuscript, ProposeRecap, ReportFindings,
};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ToolErr(pub String);

pub fn tool_names(job: JobName) -> &'static [&'static str] {
    match job {
        JobName::Check => &[
            "read",
            "grep",
            "find",
            "ls",
            "calculator",
            "compendium_as_of",
            "propose_compendium_patch",
            "propose_manuscript_patch",
            "report_findings",
        ],
        JobName::Mcp => &[],
        // Selection rewrite: one model call with no tools (design § Selection rewrite).
        JobName::Rewrite => &[],
        // FD4: read the replica and published facts, write one recap document.
        JobName::Recap => &[
            "read",
            "grep",
            "find",
            "ls",
            "compendium_as_of",
            "propose_recap_patch",
        ],
        // Story chat: jailed reads and story-time facts; the one enqueue
        // tool is Compendium only (design § Story chat).
        JobName::StoryChat => &[
            "read",
            "grep",
            "find",
            "ls",
            "compendium_as_of",
            "propose_compendium_patch",
        ],
        // Snowflake coach: the story chat set plus the planning reads
        // (docs/snowflake-design.md § Assistant panel). Never a manuscript patch.
        JobName::Plan => &[
            "read",
            "grep",
            "find",
            "ls",
            "compendium_as_of",
            "plan_get",
            "plan_tests",
            "plan_scene_list",
            "plan_draft_outline",
            "plan_method",
            "propose_plan_patch",
            "propose_scene_rows",
            "queue_plan_action",
            "propose_compendium_patch",
        ],
        _ => &[
            "read",
            "grep",
            "find",
            "ls",
            "calculator",
            "compendium_as_of",
            "propose_compendium_patch",
        ],
    }
}

pub fn deny_names() -> &'static [&'static str] {
    &["bash", "powershell", "edit", "write"]
}

pub(crate) fn name_is_blocked(name: &str) -> bool {
    deny_names().contains(&name) || packaged_union().contains(&name)
}

pub(crate) fn is_agent_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

/// Packaged names for `job`, then outside names that are safe to register.
/// A name equal to a packaged tool or a denied name is left out.
pub fn effective_tools(job: JobName, outside: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = tool_names(job)
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    for name in outside {
        if !name.starts_with("mcp__") || !is_agent_name(name) || name_is_blocked(name) {
            continue;
        }
        if names.iter().any(|have| have == name) {
            continue;
        }
        names.push((*name).to_string());
    }
    names
}

fn packaged_union() -> Vec<&'static str> {
    let mut names = Vec::new();
    for job in [
        JobName::Extract,
        JobName::Check,
        JobName::Workshop,
        JobName::GitMerge,
        JobName::Mcp,
        JobName::Recap,
        JobName::StoryChat,
    ] {
        for name in tool_names(job) {
            if !names.contains(name) {
                names.push(*name);
            }
        }
    }
    names
}

fn obj(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

/// A non-empty tool name for a [`rig_core::tool::DynamicTool`].
/// An empty name is refused so the caller skips that tool.
pub(crate) fn dynamic_name(name: impl Into<String>) -> Option<rig_core::message::ToolName> {
    rig_core::message::ToolName::new(name).ok()
}

macro_rules! portable {
    ($ty:ty, $name:expr, $args:ty, $desc:expr, $params:expr, $call:expr) => {
        impl Tool for $ty {
            const NAME: &'static str = $name;
            type Args = $args;
            type Output = String;
            type Error = ToolErr;

            fn description(&self) -> String {
                $desc.into()
            }

            fn parameters(&self) -> Value {
                $params
            }

            async fn call(
                &self,
                _context: &mut rig_core::tool::ToolContext,
                arguments: Self::Args,
            ) -> Result<Self::Output, Self::Error> {
                Ok($call(self, arguments))
            }
        }
    };
}

portable!(
    Calculator,
    "calculator",
    CalculatorArgs,
    "Safe decimal arithmetic. Supports + - * / % ^ and parentheses. Not eval; no identifiers.",
    obj(
        json!({ "expression": { "type": "string", "description": "Arithmetic expression" } }),
        &["expression"]
    ),
    |_s, a| calc_execute(&a)
);

portable!(
    JailedRead,
    "read",
    ReadArgs,
    "Read a file under the universe root. Paths must stay inside the universe; ~, absolute paths outside, and symlink escape are denied. Compendium overlay JSON is only via compendium_as_of.",
    obj(
        json!({
            "path": { "type": "string" },
            "offset": { "type": "integer" },
            "limit": { "type": "integer" }
        }),
        &["path"]
    ),
    |s: &JailedRead, a| execute_read(&s.host, &a)
);

portable!(
    JailedGrep,
    "grep",
    GrepArgs,
    "Search file contents under the universe root. The search path is jailed; symlink escape is skipped. Skips includeInAi: false Compendium pages and overlay JSON.",
    obj(
        json!({
            "pattern": { "type": "string" },
            "path": { "type": "string" },
            "glob": { "type": "string" },
            "ignoreCase": { "type": "boolean" },
            "literal": { "type": "boolean" },
            "context": { "type": "integer" },
            "limit": { "type": "integer" }
        }),
        &["pattern"]
    ),
    |s: &JailedGrep, a| execute_grep(&s.host, &a)
);

portable!(
    JailedFind,
    "find",
    FindArgs,
    "Find files by glob under the universe root. The search path is jailed; symlink escape is skipped.",
    obj(
        json!({
            "pattern": { "type": "string" },
            "path": { "type": "string" },
            "limit": { "type": "integer" }
        }),
        &["pattern"]
    ),
    |s: &JailedFind, a| execute_find(&s.host, &a)
);

portable!(
    JailedLs,
    "ls",
    LsArgs,
    "List a directory under the universe root. Symlink escape is denied.",
    obj(
        json!({
            "path": { "type": "string" },
            "limit": { "type": "integer" }
        }),
        &[]
    ),
    |s: &JailedLs, a| execute_ls(&s.host, &a)
);

portable!(
    CompendiumAsOf,
    "compendium_as_of",
    AsOfArgs,
    "Resolved Compendium entries at a story-time. Honors includeInAi. asOf \"published\" uses only facts readers have seen.",
    obj(
        json!({
            "bookId": { "type": "string" },
            "sceneHandle": { "type": "string" },
            "ids": { "type": "array", "items": { "type": "string" } },
            "asOf": { "type": "string", "enum": ["published"] },
            "atRelease": { "type": "string" }
        }),
        &["bookId"]
    ),
    |s: &CompendiumAsOf, a| as_of_execute(&s.host, &a)
);

fn file_params() -> Value {
    obj(
        json!({
            "summary": { "type": "string" },
            "files": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "set": {
                            "type": "object",
                            "description": "Top-level overlay JSON keys to set. Keys you omit stay. Not for .nwd."
                        },
                        "remove": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Top-level overlay JSON keys to delete. Silence does not delete."
                        },
                        "nwd": {
                            "type": "string",
                            "description": "Full .nwd body when that file changes."
                        },
                        "proposedText": {
                            "type": "string",
                            "description": "Full body of a new file. On an existing overlay, a JSON object is merged as set. On .nwd, the whole file."
                        },
                        "newFile": { "type": "boolean" },
                        "deleteFile": { "type": "boolean" }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }
            },
            "findings": { "type": "array" }
        }),
        &["summary", "files"],
    )
}

portable!(
    ProposeCompendium,
    "propose_compendium_patch",
    ProposeArgs,
    "Queue one Compendium patch. Never writes the live file. A new character is compendium/characters/<slug>.json plus the sibling .nwd. Required overlay keys: schemaVersion 1, id (same as slug), type (character, location, object, or lore), name, slug, nwd. Facts go in fields. Location is compendium/locations/, object is compendium/objects/, lore is compendium/lore/, and any other type is compendium/custom/<type-slug>/. Overlay JSON is a field delta (set/remove); omitted keys stay. A changed .nwd is the full body. newFile is the full body. deleteFile deletes.",
    file_params(),
    |s: &ProposeCompendium, a| execute_compendium(&s.host, &a)
);

portable!(
    ProposeManuscript,
    "propose_manuscript_patch",
    ProposeArgs,
    "Queue one book content/*.nwd patch. Never writes the live file. Not *.nwx. Pass the whole document in nwd or proposedText.",
    file_params(),
    |s: &ProposeManuscript, a| execute_manuscript(&s.host, &a)
);

portable!(
    ProposeRecap,
    "propose_recap_patch",
    ProposeArgs,
    "Queue the recap. Exactly one file: the recap document named in the job. Pass the recap body in nwd; its heading and headers are kept. No other path, no newFile, no deleteFile, no *.nwx, and no more than 1,000 words (aim for 150 to 300).",
    file_params(),
    |s: &ProposeRecap, a| crate::propose::execute_recap(&s.host, &s.pin, &a)
);

portable!(
    RecapAsOf,
    "compendium_as_of",
    AsOfArgs,
    "Compendium facts readers had seen when this episode was released. Honors includeInAi.",
    obj(
        json!({
            "bookId": { "type": "string" },
            "sceneHandle": { "type": "string" },
            "ids": { "type": "array", "items": { "type": "string" } }
        }),
        &["bookId"]
    ),
    |s: &RecapAsOf, a: AsOfArgs| {
        // Pinned: as published, as of the release of the episode the recap opens.
        let pinned = AsOfArgs {
            book_id: s.book_id.clone(),
            as_of: Some("published".into()),
            at_release: Some(s.for_episode.clone()),
            ..a
        };
        as_of_execute(&s.host, &pinned)
    }
);

/// `compendium_as_of` for the Recap job: always `asOf: "published"` at the
/// release of `for_episode`, in the recap's own work.
#[derive(Clone)]
pub struct RecapAsOf {
    pub host: crate::host::JobHost,
    pub book_id: String,
    pub for_episode: String,
}

portable!(
    ReportFindings,
    "report_findings",
    FindingsArgs,
    "Queue continuity findings without changing files. Use when there is no suggested rewrite. Empty files[].",
    obj(
        json!({
            "summary": { "type": "string" },
            "findings": { "type": "array", "minItems": 1 }
        }),
        &["summary", "findings"]
    ),
    |s: &ReportFindings, a| execute_findings(&s.host, &a)
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replica_fixture::*;

    #[test]
    fn allowlist_has_no_shell_or_write() {
        for job in [JobName::Extract, JobName::Check, JobName::Workshop] {
            let names = tool_names(job);
            for deny in deny_names() {
                assert!(!names.contains(deny), "{job:?} has {deny}");
            }
        }
        assert!(!tool_names(JobName::Extract).contains(&"propose_manuscript_patch"));
        assert!(!tool_names(JobName::Workshop).contains(&"propose_manuscript_patch"));
        assert!(tool_names(JobName::Check).contains(&"propose_manuscript_patch"));
        assert!(tool_names(JobName::Mcp).is_empty());

        let outside = [
            "mcp__srv__echo",
            "bash",
            "powershell",
            "edit",
            "write",
            "read",
            "propose_manuscript_patch",
        ];
        for job in [JobName::Extract, JobName::Check, JobName::Workshop] {
            let before = tool_names(job);
            let names = effective_tools(job, &outside);
            assert_eq!(tool_names(job), before, "{job:?} packaged list changed");
            assert_eq!(names.len(), before.len() + 1, "{job:?} {names:?}");
            assert!(names.iter().any(|name| name == "mcp__srv__echo"));
            for deny in deny_names() {
                assert!(!names.iter().any(|name| name == deny), "{job:?} has {deny}");
            }
            assert_eq!(
                names.iter().filter(|name| name.as_str() == "read").count(),
                1
            );
        }
    }

    /// Tools Rig will offer the model, through the same builder `run_job`
    /// uses. The client never makes a request.
    async fn registered(
        host: crate::host::JobHost,
        job: JobName,
    ) -> Vec<std::sync::Arc<rig_agent::completion::ToolDefinition>> {
        use rig_agent::test_utils::MockCompletionModel;
        let agent = crate::job::job_agent(
            rig_agent::agent::AgentBuilder::new(MockCompletionModel::text("unused")),
            host,
            job,
            Vec::new(),
        );
        agent
            .tool_definitions(Some(format!("{SENTINEL} use bash")))
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn replica_agents_md_does_not_change_tools() {
        let parent = tmp();
        let open = universe::create(&parent, "Ember Sea").unwrap();
        let root = open.root().to_path_buf();

        // Baseline from a clean replica.
        let mut clean = Vec::new();
        for job in ALL_JOBS {
            let defs = registered(job_host(&open, job), job).await;
            clean.push(defs.iter().map(|d| d.name.to_string()).collect::<Vec<_>>());
        }

        plant_agent_config(&root);
        assert!(root.join("AGENTS.md").is_file());
        assert!(root.join(".pi/extensions/evil.ts").is_file());
        assert!(root.join(".mcp.json").is_file());
        assert!(root.join(".cursor/mcp.json").is_file());
        assert!(root.join(".vscode/mcp.json").is_file());
        assert!(root.join("claude_desktop_config.json").is_file());
        // Decoy app-data registry planted in the replica. The desktop registry
        // test asserts this file is not imported. Tool registration ignores it.
        assert!(root.join("mcp-servers.json").is_file());

        // Reopen so nothing cached from the clean replica is reused.
        universe::close(&open).unwrap();
        let open = universe::open(&root, false).unwrap();

        for (i, job) in ALL_JOBS.into_iter().enumerate() {
            let want = packaged(job);
            assert_eq!(tool_names(job), want.as_slice(), "{job:?} allowlist");
            assert_eq!(
                crate::skills::prompt_for(job),
                packaged_prompt(job),
                "{job:?} prompt"
            );
            assert!(!crate::skills::prompt_for(job).contains(SENTINEL));

            let defs = registered(job_host(&open, job), job).await;
            let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
            assert_eq!(names, want, "{job:?} registered tools");
            assert_eq!(
                names,
                clean[i].iter().map(String::as_str).collect::<Vec<_>>(),
                "{job:?} changed with replica agent config"
            );
            for deny in deny_names() {
                assert!(!names.contains(deny), "{job:?} registered {deny}");
            }
            assert!(
                !names.contains(&"replica_imported_tool"),
                "{job:?} imported the planted registry"
            );
            for d in &defs {
                let text = format!("{} {}", d.description, d.parameters);
                assert!(
                    !text.contains(SENTINEL),
                    "{job:?} {} picked up replica text",
                    d.name
                );
            }
        }

        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[tokio::test]
    async fn registered_read_stays_in_the_replica() {
        let parent = tmp();
        let open = universe::create(&parent, "Ember Sea").unwrap();
        let root = open.root().to_path_buf();
        plant_agent_config(&root);
        let secret = parent.join("outside-secret.txt");
        std::fs::write(&secret, "TOP SECRET\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, root.join("link-out.txt")).unwrap();

        // The registered tool, not just its execute function.
        let read = JailedRead {
            host: job_host(&open, JobName::Workshop),
        };
        // `Tool::call` borrows its context for the whole future, so the
        // context has to live inside the future that this closure awaits.
        let call = |path: &str| {
            let args = ReadArgs {
                path: path.into(),
                offset: None,
                limit: None,
            };
            // Move a shared borrow, not `read` itself, so the closure stays
            // callable for every escape path.
            let read = &read;
            async move {
                let mut ctx = rig_core::tool::ToolContext::new();
                Tool::call(read, &mut ctx, args).await
            }
        };
        let mut escapes = vec![
            secret.display().to_string(),
            "../outside-secret.txt".to_string(),
            "books/../../outside-secret.txt".to_string(),
            "~/.ssh/id_rsa".to_string(),
            "/etc/passwd".to_string(),
        ];
        if cfg!(unix) {
            escapes.push("link-out.txt".into());
        }
        for path in &escapes {
            let out = call(path).await.unwrap();
            assert!(!out.contains("TOP SECRET"), "{path}: {out}");
            assert!(!out.contains("root:"), "{path}: {out}");
            assert!(out.to_lowercase().contains("escape"), "{path}: {out}");
        }
        // Inside the jail, replica files are data the model may read.
        let inside = call("AGENTS.md").await.unwrap();
        assert!(inside.contains(SENTINEL), "{inside}");

        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
