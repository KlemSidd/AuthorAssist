//! The writer's saved version of each shipped planning pack
//! (docs/writing-methods.md § A shipped pack and the writer's version,
//! WM19). Kept in app-data `plan-packs.json`, never in the universe, so a
//! synced or imported universe cannot change a writer's defaults. Saving
//! and resetting are the writer's own commands; agents get neither.

use aa_engine_macros::command;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::host::{Engine, State};
use aa_ipc::{PackUserVersion, PackVersionInfo, PatchRecord, PlanStart, StructureOp};
use serde::{Deserialize, Serialize};

use crate::error::InvokeError;
use crate::state::AppState;

const FILE: &str = "plan-packs.json";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    #[serde(default)]
    versions: BTreeMap<String, PackUserVersion>,
}

fn err(message: impl Into<String>) -> InvokeError {
    InvokeError {
        code: "plan-packs".into(),
        message: message.into(),
    }
}

fn config_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

fn read(dir: &Path) -> Store {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write(dir: &Path, store: &Store) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    fs::write(dir.join(FILE), text + "\n").map_err(|e| e.to_string())
}

/// The saved versions, carried onto newer shipped packs first. A version
/// whose pack this build does not ship stays as stored.
fn load(dir: &Path) -> Store {
    let mut store = read(dir);
    let mut changed = false;
    for user in store.versions.values_mut() {
        if universe::plan_pack(&user.based_on).id == user.based_on {
            changed |= universe::plan_pack_migrate(user);
        }
    }
    if changed {
        let _ = write(dir, &store);
    }
    store
}

/// The writer's saved version of a method, if any.
pub fn user_version(dir: &Path, method: &str) -> Option<PackUserVersion> {
    load(dir).versions.remove(method)
}

/// Every saved version, by method id, for the settings file.
pub(crate) fn all(dir: &Path) -> BTreeMap<String, PackUserVersion> {
    load(dir).versions
}

/// Add or replace saved versions the settings file brought, already checked.
pub(crate) fn put_all(
    dir: &Path,
    versions: BTreeMap<String, PackUserVersion>,
) -> Result<(), String> {
    let mut store = load(dir);
    store.versions.extend(versions);
    write(dir, &store)
}

/// Fill a plan start with the writer's saved version, unless they asked for
/// the pack as shipped. Whatever overlay came in is replaced: it is taken
/// only from app-data, never from an agent or the universe.
pub fn fill(dir: &Path, spec: &mut PlanStart) {
    spec.overlay = None;
    spec.user_version = None;
    if spec.shipped {
        return;
    }
    let method = spec
        .method
        .clone()
        .unwrap_or_else(|| aa_ipc::PLAN_METHOD_SNOWFLAKE.to_string());
    if let Some(user) = user_version(dir, &method) {
        spec.overlay = Some(user.overlay);
        spec.user_version = Some(user.saved_at);
    }
}

/// [`fill`] for a queued plan start (an agent's record, in-app or MCP).
pub fn fill_record(dir: &Path, rec: &mut PatchRecord) {
    if let Some(StructureOp::PlanStart { spec }) = rec.structure.as_mut() {
        fill(dir, spec);
    }
}

fn info(store: &Store, pack: &universe::PlanPack) -> PackVersionInfo {
    PackVersionInfo {
        pack: universe::plan_pack_info(pack),
        user: store.versions.get(pack.id).cloned(),
    }
}

/// Each shipped pack and the writer's version of it (Settings → Writing
/// methods).
#[command]
pub fn plan_pack_versions(app: Engine) -> Result<Vec<PackVersionInfo>, InvokeError> {
    let store = load(&config_dir(&app)?);
    Ok(universe::PLAN_PACKS
        .iter()
        .map(|p| info(&store, p))
        .collect())
}

/// Save this work's ladder as the writer's default for new plans with its
/// method. The open work is unchanged; plans already started keep theirs.
#[command]
pub fn plan_pack_save_default(
    app: Engine,
    state: State<AppState>,
    book_id: String,
) -> Result<PackVersionInfo, InvokeError> {
    let dir = config_dir(&app)?;
    let plan = {
        let guard = state.open.lock().map_err(|e| err(e.to_string()))?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        universe::plan_status(open, &book_id)?
            .plan
            .ok_or_else(|| err("This work has no plan to save."))?
    };
    let pack = universe::plan_pack(&plan.method);
    if pack.id != plan.method {
        return Err(err(
            "Only a shipped method can have a saved version. Your own ladder is already yours.",
        ));
    }
    let mut store = load(&dir);
    store.versions.insert(
        pack.id.to_string(),
        PackUserVersion {
            based_on: pack.id.to_string(),
            based_on_version: pack.version,
            saved_at: universe::now_rfc3339(),
            overlay: universe::plan_pack_overlay_of(&plan),
            notices: Vec::new(),
        },
    );
    write(&dir, &store).map_err(err)?;
    Ok(info(&store, pack))
}

/// Forget the writer's version of a pack. New plans use the pack as this
/// build ships it. Plans already started, and their notes, are untouched.
#[command]
pub fn plan_pack_reset(app: Engine, pack_id: String) -> Result<PackVersionInfo, InvokeError> {
    let dir = config_dir(&app)?;
    let mut store = load(&dir);
    store.versions.remove(&pack_id);
    write(&dir, &store).map_err(err)?;
    let pack = universe::plan_pack(&pack_id);
    Ok(info(&store, pack))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn tmp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aa-plan-packs-{}-{}",
            std::process::id(),
            universe::new_ulid().unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fill_takes_the_overlay_only_from_app_data() {
        let dir = tmp();
        let mut spec = PlanStart {
            book_id: "b".into(),
            overlay: Some(aa_ipc::PackOverlay {
                ignored_checks: vec!["planted-by-an-agent".into()],
                ..Default::default()
            }),
            ..PlanStart::default()
        };
        fill(&dir, &mut spec);
        assert!(spec.overlay.is_none(), "an incoming overlay is dropped");

        let mut store = Store::default();
        store.versions.insert(
            "snowflake".into(),
            PackUserVersion {
                based_on: "snowflake".into(),
                based_on_version: 1,
                saved_at: "2026-12-04T00:00:00Z".into(),
                overlay: aa_ipc::PackOverlay {
                    labels: [("sentence".to_string(), "Logline".to_string())].into(),
                    ..Default::default()
                },
                notices: Vec::new(),
            },
        );
        write(&dir, &store).unwrap();
        let mut spec = PlanStart {
            book_id: "b".into(),
            ..PlanStart::default()
        };
        fill(&dir, &mut spec);
        assert_eq!(
            spec.overlay
                .unwrap()
                .labels
                .get("sentence")
                .map(String::as_str),
            Some("Logline")
        );
        let mut shipped = PlanStart {
            book_id: "b".into(),
            shipped: true,
            ..PlanStart::default()
        };
        fill(&dir, &mut shipped);
        assert!(shipped.overlay.is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
