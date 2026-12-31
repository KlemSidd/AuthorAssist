//! Universe settings, work records, and attribution policy.
//!
//! These writes land immediately. They do not enqueue a proposal and they do
//! not open `nwProject.nwx`. Form, release state, and collection members stay
//! on `work.json` and are not written here.

use aa_ipc::{CommitChats, UniverseSettings};
use attribution::Store;
use serde::Deserialize;
use universe::OpenUniverse;

pub fn read_json(open: &OpenUniverse, tool: &str) -> Result<String, String> {
    match tool {
        "universe_settings_get" => json(&universe::effective_settings(&open.universe)),
        _ => Err(format!("{tool} is not available")),
    }
}

pub fn write_json(open: &mut OpenUniverse, tool: &str, args: &str) -> Result<String, String> {
    match tool {
        "universe_settings_set" => set_settings(open, args),
        _ => Err(format!("{tool} is not available")),
    }
}

pub fn attr_read(store: &Store, tool: &str) -> Result<String, String> {
    match tool {
        "attribution_policy_get" => json(&store.policy()),
        "attribution_inspect" => json(&store.inspect().map_err(|err| err.to_string())?),
        _ => Err(format!("{tool} is not available")),
    }
}

pub fn attr_write(store: &Store, tool: &str, args: &str) -> Result<String, String> {
    match tool {
        "attribution_policy_set" => {
            let body: PolicyWrite = parse(args)?;
            json(
                &store
                    .set_policy(body.disable_paste)
                    .map_err(|err| err.to_string())?,
            )
        }
        _ => Err(format!("{tool} is not available")),
    }
}

/// `universe_settings_set` arguments for the engine command: `{"settings": ...}` with only the
/// fields an outside client may set.
pub fn settings_args(args: &str) -> Result<serde_json::Value, String> {
    let settings = settings_write(args)?;
    Ok(serde_json::json!({ "settings": settings }))
}

/// `attribution_policy_set` arguments for the engine command.
pub fn policy_args(args: &str) -> Result<serde_json::Value, String> {
    let body: PolicyWrite = parse(args)?;
    Ok(serde_json::json!({ "disablePaste": body.disable_paste }))
}

fn set_settings(open: &mut OpenUniverse, args: &str) -> Result<String, String> {
    let saved =
        universe::set_settings(open, settings_write(args)?).map_err(|err| err.to_string())?;
    json(&saved)
}

fn settings_write(args: &str) -> Result<UniverseSettings, String> {
    let body: SettingsWrite = parse(args)?;
    if body.generate_stub_notes.is_none() && body.commit_chats.is_none() {
        return Err("name a universe setting".into());
    }
    let commit_chats = match body.commit_chats.as_deref() {
        Some("none") => Some(CommitChats::None),
        Some("research") => Some(CommitChats::Research),
        Some("all") => Some(CommitChats::All),
        Some(_) => return Err("commit chats must be none, research, or all".into()),
        None => None,
    };
    Ok(UniverseSettings {
        generate_stub_notes: body.generate_stub_notes,
        commit_chats,
        ..UniverseSettings::default()
    })
}

/// Work record, status, release rows, or reading order. Read only: nothing
/// here writes `work.json`, and `work_get` says the record is not editable.
pub fn work_read_json(open: &OpenUniverse, tool: &str, book_id: &str) -> Result<String, String> {
    match tool {
        "work_get" => {
            let mut info = universe::work_info(open, book_id).map_err(|err| err.to_string())?;
            info.editable = false;
            // The plan (aims, steps, season plans) is Planning data. It is read
            // through plan_get under the Planning grant, never through Metadata.
            info.work.plan = None;
            info.work.extra.remove("plans");
            json(&info)
        }
        "work_status" => {
            json(&universe::work_status(open, book_id).map_err(|err| err.to_string())?)
        }
        "release_rows" => {
            json(&universe::release_rows(open, book_id).map_err(|err| err.to_string())?)
        }
        "reading_order" => json(&universe::reading_order(open).map_err(|err| err.to_string())?),
        _ => Err(format!("{tool} is not available")),
    }
}

fn parse<T: for<'a> Deserialize<'a>>(args: &str) -> Result<T, String> {
    serde_json::from_str(args).map_err(|err| err.to_string())
}

fn json(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|err| err.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsWrite {
    #[serde(default)]
    generate_stub_notes: Option<bool>,
    #[serde(default)]
    commit_chats: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PolicyWrite {
    disable_paste: bool,
}
