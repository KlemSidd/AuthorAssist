//! Job status, imported chats, and a read-only inbox.
//!
//! Starting a job uses the packaged tool list for that job. A connection's
//! grants are not added. Recap still has only `propose_recap_patch`.

use aa_ipc::{JobSpec, JobStatus};
use universe::OpenUniverse;

pub fn guard_packaged(spec: &JobSpec) -> Result<(), String> {
    let names = aa_agent::tool_names(aa_agent::job_name(spec));
    for denied in aa_agent::deny_names() {
        if names.contains(denied) {
            return Err(format!("a job must not run {denied}"));
        }
    }
    if matches!(spec, JobSpec::Recap { .. }) {
        let proposes: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| name.starts_with("propose_"))
            .collect();
        if proposes != ["propose_recap_patch"] {
            return Err("Recap drafts only its one recap document".into());
        }
    }
    Ok(())
}

pub fn read_json(open: &OpenUniverse, tool: &str, id: &str) -> Result<String, String> {
    let value = match tool {
        "chats_list_imported" => serde_json::to_value(
            universe::list_imported_chats(open).map_err(|err| err.to_string())?,
        )
        .map_err(|err| err.to_string())?,
        "patch_list" => {
            let mut patches = universe::list_patches(open).map_err(|err| err.to_string())?;
            for patch in &mut patches {
                hide_patch_text(open, patch);
            }
            serde_json::to_value(patches).map_err(|err| err.to_string())?
        }
        "patch_preview" => {
            let mut preview = universe::preview_patch(open, id).map_err(|err| err.to_string())?;
            hide_preview_text(open, &mut preview);
            serde_json::to_value(preview).map_err(|err| err.to_string())?
        }
        _ => return Err(format!("{tool} is not available")),
    };
    serde_json::to_string(&value).map_err(|err| err.to_string())
}

fn page_hidden(open: &OpenUniverse, path: &str) -> bool {
    let posix = path.replace('\\', "/");
    if !posix.starts_with("compendium/") {
        return false;
    }
    let Ok(sheets) = universe::list_compendium(open) else {
        return false;
    };
    sheets.iter().any(|sheet| {
        if sheet.include_in_ai {
            return false;
        }
        posix.ends_with(&format!("/{}.json", sheet.slug))
            || posix.ends_with(&format!("/{}.nwd", sheet.slug))
            || posix == sheet.nwd
    })
}

fn hide_patch_text(open: &OpenUniverse, patch: &mut aa_ipc::PatchRecord) {
    for file in &mut patch.files {
        if page_hidden(open, &file.path) {
            file.proposed_text.clear();
            file.diff = None;
        }
    }
}

fn hide_preview_text(open: &OpenUniverse, preview: &mut aa_ipc::PatchPreview) {
    hide_patch_text(open, &mut preview.record);
    for original in &mut preview.originals {
        if page_hidden(open, &original.path) {
            original.text.clear();
        }
    }
}

pub fn idle_status() -> Result<String, String> {
    serde_json::to_string(&JobStatus {
        running: false,
        syncing: false,
        id: None,
        frozen: Vec::new(),
    })
    .map_err(|err| err.to_string())
}
