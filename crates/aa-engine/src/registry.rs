//! One command registry for every UI action (`docs/v1-design.md` § Engine-first architecture,
//! constraint 1): a string id, JSON parameters with a schema, listed at run time.
//!
//! A command is an engine function marked `#[command]` (see `aa-engine-macros`). Its JSON
//! parameter names are the camelCase forms of its Rust parameter names, the names the UI has
//! always sent. `Engine` and `State<..>` parameters come from the engine.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::Serialize;
pub use serde_json::Value;

use crate::error::InvokeError;
use crate::host::Engine;

/// One parameter of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    /// The JSON key.
    pub name: &'static str,
    /// The Rust type the value is read as, for example `Option<String>`.
    pub rust_type: &'static str,
    /// A missing key is an error. `Option` parameters are never required.
    pub required: bool,
}

/// One command.
#[derive(Clone, Copy)]
pub struct CommandSpec {
    pub id: &'static str,
    /// The host runs it away from the UI thread (Sync, sign-in, imports, model calls).
    pub background: bool,
    pub params: &'static [ParamSpec],
    pub run: fn(&Engine, Value) -> Result<Value, InvokeError>,
}

impl std::fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandSpec")
            .field("id", &self.id)
            .field("background", &self.background)
            .field("params", &self.params)
            .finish_non_exhaustive()
    }
}

/// A command's schema as JSON: `{"id", "background", "params": [{name, rustType, required}]}`.
impl Serialize for CommandSpec {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = s.serialize_struct("CommandSpec", 3)?;
        out.serialize_field("id", self.id)?;
        out.serialize_field("background", &self.background)?;
        out.serialize_field("params", self.params)?;
        out.end()
    }
}

/// Every command, by id.
#[derive(Debug, Clone)]
pub struct Registry {
    commands: BTreeMap<&'static str, CommandSpec>,
}

impl Registry {
    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.commands.get(id)
    }

    /// Commands in id order.
    pub fn list(&self) -> impl Iterator<Item = &CommandSpec> {
        self.commands.values()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Runs `id` with `args` (a JSON object, or null for none) on the calling thread.
    pub fn invoke(&self, engine: &Engine, id: &str, args: Value) -> Result<Value, InvokeError> {
        let spec = self.get(id).ok_or_else(|| InvokeError {
            code: "unknown-command".into(),
            message: format!("no command named {id}"),
        })?;
        (spec.run)(engine, args)
    }
}

/// Reads parameter `key` from the JSON arguments. A missing key reads as null, so an `Option`
/// parameter is `None`.
pub fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, InvokeError> {
    let value = args.get(key).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|err| InvokeError {
        code: "invalid-args".into(),
        message: format!("{key}: {err}"),
    })
}

pub fn to_json<T: Serialize>(value: &T) -> Result<Value, InvokeError> {
    serde_json::to_value(value).map_err(|err| InvokeError {
        code: "serialize".into(),
        message: err.to_string(),
    })
}

/// The registry, built once. The MCP host runs shared operations through it.
pub fn global() -> &'static Registry {
    static REGISTRY: std::sync::OnceLock<Registry> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(registry)
}

/// The registry. The desktop forwards every Tauri invoke here; the list is the only place a
/// command is registered.
pub fn registry() -> Registry {
    let mut commands = BTreeMap::new();
    for spec in all() {
        commands.insert(spec.id, spec);
    }
    Registry { commands }
}

/// Every command. `apps/desktop/scripts/check-ipc-seam.mjs` and `check-e2e-mock.mjs` read this
/// list.
fn all() -> Vec<CommandSpec> {
    aa_engine_macros::command_list![
        crate::commands::universe_open,
        crate::commands::work_get,
        crate::commands::work_set,
        crate::commands::work_status,
        crate::plan::plan_get,
        crate::plan::plan_scopes,
        crate::plan::plan_edit_step,
        crate::plan::plan_set_shape,
        crate::plan::plan_preview,
        crate::plan::plan_start,
        crate::plan::plan_set_step,
        crate::plan::plan_set_targets,
        crate::plan::plan_add_step,
        crate::plan::plan_rename_step,
        crate::plan::plan_reorder_steps,
        crate::plan::plan_ignore_check,
        crate::plan::plan_still_fine,
        crate::plan::plan_remove,
        crate::plan::plan_set_cast,
        crate::plan::plan_tests,
        crate::plan::plan_scene_list,
        crate::plan::plan_method,
        crate::plan::plan_build_preview,
        crate::plan::plan_build_outline,
        crate::plan::plan_unbuild,
        crate::plan::plan_set_scene_rows,
        crate::plan::plan_what_changed,
        crate::plan::plan_import_outline,
        crate::plan::plan_row_links,
        crate::plan::plan_link_row,
        crate::plan::plan_new_version,
        crate::plan::plan_left_behind,
        crate::plan::plan_draft_outline,
        crate::plan::plan_flash_synopsis,
        crate::commands::contact_profile_get,
        crate::commands::contact_profile_set,
        crate::settings_file::settings_file_summary,
        crate::settings_file::settings_file_export,
        crate::settings_file::settings_file_preview,
        crate::settings_file::settings_file_import,
        crate::commands::manuscript_export,
        crate::commands::installment_export,
        crate::commands::installment_last,
        crate::commands::release_set,
        crate::commands::release_reorder,
        crate::commands::publication_set,
        crate::commands::release_rows,
        crate::commands::reading_order,
        crate::commands::story_points,
        crate::commands::recap_create,
        crate::commands::universe_create,
        crate::commands::universe_open_remote,
        crate::commands::universe_open_folder,
        crate::commands::universe_export,
        crate::commands::interchange_export,
        crate::commands::interchange_preview,
        crate::commands::interchange_import,
        crate::commands::open_url,
        crate::commands::universe_close,
        crate::commands::universe_current,
        crate::commands::universe_follow,
        crate::commands::universe_list_recents,
        crate::commands::universe_clear_lock,
        crate::commands::universe_rename,
        crate::commands::universe_delete,
        crate::commands::epub_export,
        crate::commands::book_list_docs,
        crate::commands::nwd_read,
        crate::commands::nwd_write,
        crate::commands::book_clear_lock,
        crate::commands::book_create,
        crate::commands::book_delete,
        crate::commands::book_rename,
        crate::commands::series_create,
        crate::commands::series_rename,
        crate::commands::series_remove,
        crate::commands::series_place_book,
        crate::commands::book_tree,
        crate::commands::book_board,
        crate::commands::item_create,
        crate::commands::item_split,
        crate::commands::item_move,
        crate::commands::item_rename,
        crate::commands::item_delete,
        crate::commands::item_empty_trash,
        crate::commands::holdings_tree,
        crate::commands::holdings_create_collection,
        crate::commands::holdings_create_snippet,
        crate::commands::holdings_departure,
        crate::commands::holdings_set_aside,
        crate::commands::holdings_move_to_book,
        crate::commands::holdings_delete,
        crate::commands::holdings_empty_trash,
        crate::commands::holdings_book_from_collection,
        crate::commands::book_list_tags,
        crate::commands::book_get_index,
        crate::commands::replica_grep,
        crate::commands::compendium_list,
        crate::commands::compendium_read,
        crate::commands::compendium_set_image,
        crate::commands::compendium_image_abs,
        crate::commands::compendium_create,
        crate::commands::compendium_write,
        crate::commands::compendium_write_text,
        crate::commands::compendium_restore,
        crate::commands::compendium_delete,
        crate::commands::compendium_as_of,
        crate::commands::compendium_resolve,
        crate::commands::patch_list,
        crate::commands::patch_preview,
        crate::commands::patch_enqueue,
        crate::commands::patch_apply,
        crate::commands::patch_apply_remaining,
        crate::commands::patch_reject,
        crate::commands::sync_status,
        crate::commands::sync_set_identity,
        crate::commands::sync_set_remote,
        crate::commands::sync_run,
        crate::commands::sync_conflict_files,
        crate::commands::sync_resolve_file,
        crate::commands::sync_commit_merge,
        crate::commands::sync_abort_merge,
        crate::commands::github_status,
        crate::commands::git_https_status,
        crate::commands::git_https_set,
        crate::commands::git_https_clear,
        crate::commands::git_ssh_status,
        crate::commands::git_ssh_set_key,
        crate::commands::git_ssh_clear,
        crate::commands::git_ssh_pending_host,
        crate::commands::git_ssh_trust_host,
        crate::commands::git_ssh_forget_host,
        crate::commands::github_sign_in_pat,
        crate::commands::github_sign_out,
        crate::commands::github_device_start,
        crate::commands::github_device_poll,
        crate::commands::github_create_private_repo,
        crate::commands::settings_provider_status,
        crate::commands::settings_provider_set,
        crate::commands::settings_provider_clear_key,
        crate::commands::settings_provider_test,
        crate::commands::settings_providers_list,
        crate::commands::settings_provider_save,
        crate::commands::settings_provider_make_default,
        crate::commands::settings_provider_remove,
        crate::commands::settings_flags_get,
        crate::commands::settings_flags_set,
        crate::mcp_host::mcp_connections_list,
        crate::mcp_host::mcp_connection_create,
        crate::mcp_host::mcp_connection_reveal,
        crate::mcp_host::mcp_connection_update,
        crate::mcp_host::mcp_connection_revoke,
        crate::agent::agent_grants_get,
        crate::agent::agent_grants_set,
        crate::agent::agent_levels,
        crate::agent::agent_activity_list,
        crate::agent::agent_activity_undo,
        crate::pack_versions::plan_pack_versions,
        crate::pack_versions::plan_pack_save_default,
        crate::pack_versions::plan_pack_reset,
        crate::commands::universe_settings_get,
        crate::commands::universe_settings_set,
        crate::commands::spell_lint,
        crate::commands::spell_add_word,
        crate::commands::spell_remove_word,
        crate::attr::attribution_policy_get,
        crate::attr::attribution_policy_set,
        crate::attr::attribution_apply,
        crate::attr::attribution_blocked_paste,
        crate::attr::attribution_inspect,
        crate::attr::attribution_report,
        crate::attr::attribution_export,
        crate::attr::attribution_observe,
        crate::s3::s3_status,
        crate::s3::s3_set,
        crate::s3::s3_clear_keys,
        crate::s3::s3_backup,
        crate::s3::s3_list,
        crate::s3::s3_restore,
        crate::s3::s3_list_universes,
        crate::s3::s3_open_universe,
        crate::drive::drive_status,
        crate::drive::drive_connect,
        crate::drive::drive_sign_out,
        crate::drive::drive_backup,
        crate::drive::drive_list,
        crate::drive::drive_restore,
        crate::drive::drive_list_universes,
        crate::drive::drive_open_universe,
        crate::jobs::chats_list_imported,
        crate::jobs::job_status,
        crate::jobs::job_start,
        crate::jobs::job_abort,
        crate::jobs::job_tool_approve,
        crate::jobs::outside_servers_list,
        crate::jobs::outside_server_preview,
        crate::jobs::outside_server_save,
        crate::jobs::outside_server_replace,
        crate::jobs::outside_server_probe,
        crate::jobs::outside_server_approve,
        crate::jobs::outside_server_remove,
        crate::jobs::outside_tools_list,
        crate::story::story_sessions_list,
        crate::story::story_session_create,
        crate::story::story_session_set_plan,
        crate::story::story_session_load,
        crate::story::story_session_set_context,
        crate::story::story_session_rename,
        crate::story::story_session_delete,
        crate::story::story_sources,
        crate::story::story_model_window,
        crate::story::story_preview,
        crate::story::story_send,
        crate::story::story_abort,
        crate::story::story_outside_tools,
        crate::story::story_session_set_model,
        crate::story::story_set_window,
        crate::rewrite::rewrite_selection,
        crate::rewrite::rewrite_abort,
        crate::commands::orphans_list,
        crate::commands::orphan_delete,
        crate::commands::orphan_restore,
        crate::commands::diag_snapshot,
    ]
}
