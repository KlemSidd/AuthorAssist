//! Agent permissions and Activity (docs/snowflake-design.md § Agent
//! permissions, SD12; docs/agent-grants-design.md).
//!
//! The panel's levels are its half of the grant store (`grants_store.rs`),
//! outside the replica, so nothing in a universe can raise one. At Act, Rust
//! applies an agent's Planning or Compendium record with the same code Accept
//! runs and lists it here with Undo. Undo restores only what that action
//! changed, and refuses when anything it would overwrite changed since.

use aa_engine_macros::command;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::host::{Engine, State};
use aa_ipc::{
    default_level, lowered_to_offered, offered, resolve, set_per_work, ActivityPage, AgentActivity,
    AgentAreas, AgentGrantsView, AgentLevel, AgentLevels, AttributionSource, CompendiumEntry,
    GrantStore, KeptNote, PatchKind, PatchRecord, Surface, SurfaceGrants, GRANT_AREAS,
};
use serde::{Deserialize, Serialize};
use universe::{CompendiumSnapshot, OpenUniverse, PlanSnapshot};

use crate::error::InvokeError;
use crate::grants_store;
use crate::state::AppState;

pub const PLANNING: &str = "Planning";
pub const COMPENDIUM: &str = "Compendium";
/// The areas a panel message carries a level for.
const MESSAGE_AREAS: [&str; 2] = [COMPENDIUM, PLANNING];
const ACTIVITY_DIR: &str = "agent-activity";
/// Rows kept per universe.
const ACTIVITY_MAX: usize = 100;

fn err(code: &str, message: impl Into<String>) -> InvokeError {
    InvokeError {
        code: code.into(),
        message: message.into(),
    }
}

fn config_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

/// One surface's levels as they apply. All off when the file is damaged, so
/// the writer can see that and choose again.
fn shown(surface: Surface, stored: &GrantStore) -> GrantStore {
    let mut store = grants_store::known_areas(surface, stored);
    for areas in std::iter::once(&mut store.application)
        .chain(store.universes.values_mut())
        .chain(store.books.values_mut())
    {
        for (area, level) in areas.iter_mut() {
            *level = lowered_to_offered(surface, area, *level);
        }
    }
    store
}

fn surface_view(loaded: &grants_store::Loaded, surface: Surface) -> SurfaceGrants {
    let offered = offers(surface);
    SurfaceGrants {
        grants: shown(surface, loaded.grants.store(surface)),
        defaults: offered
            .keys()
            .map(|area| (area.clone(), default_level(surface, area)))
            .collect(),
        universe_only: offered
            .keys()
            .filter(|area| !set_per_work(surface, area))
            .cloned()
            .collect(),
        offered,
        problem: loaded.problem(surface).map(str::to_string),
    }
}

/// The levels of every area the surface has.
fn offers(surface: Surface) -> BTreeMap<String, Vec<AgentLevel>> {
    GRANT_AREAS
        .iter()
        .map(|area| ((*area).to_string(), offered(surface, area).to_vec()))
        .filter(|(_, levels)| !levels.is_empty())
        .collect()
}

fn grants_view(dir: &Path) -> AgentGrantsView {
    let loaded = grants_store::load(dir);
    AgentGrantsView {
        areas: GRANT_AREAS.iter().map(|area| (*area).to_string()).collect(),
        panel: surface_view(&loaded, Surface::Panel),
        mcp: surface_view(&loaded, Surface::Mcp),
    }
}

fn valid_areas(surface: Surface, areas: &AgentAreas) -> Result<(), String> {
    for (area, level) in areas {
        let offers = offered(surface, area);
        if offers.is_empty() {
            return Err(format!("{area} has no agent level here"));
        }
        // Off is always allowed: a damaged file reads as off in every area,
        // and the page sends those levels back.
        if *level != AgentLevel::Off && !offers.contains(level) {
            return Err(format!("{area} does not offer that agent level"));
        }
    }
    Ok(())
}

/// Save one surface's levels as sent. The other surface is not touched.
pub fn save(dir: &Path, surface: Surface, store: &GrantStore) -> Result<(), String> {
    std::iter::once(&store.application)
        .chain(store.universes.values())
        .chain(store.books.values())
        .try_for_each(|areas| valid_areas(surface, areas))?;
    crate::mcp_host::valid_scopes(&store.universes, &store.books)?;
    // An area left out takes its default. Refuse that where it would raise a
    // level the writer never touched.
    let before = shown(surface, grants_store::load(dir).grants.store(surface));
    for (area, level) in &before.application {
        if *level < default_level(surface, area) && !store.application.contains_key(area) {
            return Err(format!("{area} is missing"));
        }
    }
    grants_store::save(dir, surface, store.clone())
}

/// The panel's level for one work: the work, then the universe, then the
/// application, then the default.
pub fn panel_level(dir: &Path, universe_id: &str, book_id: Option<&str>, area: &str) -> AgentLevel {
    let loaded = grants_store::load(dir);
    resolve(
        &loaded.grants.panel,
        Surface::Panel,
        Some(universe_id),
        book_id,
        area,
    )
}

/// Lower a level by a per-message choice. Never raises it.
pub fn lowered(configured: AgentLevel, requested: Option<AgentLevel>) -> AgentLevel {
    match requested {
        Some(r) if r < configured => r,
        _ => configured,
    }
}

/// A message may only name areas its switches cover, so a level is never
/// accepted and then ignored.
pub fn check_message_areas(levels: &AgentAreas) -> Result<(), String> {
    match levels
        .keys()
        .find(|area| !MESSAGE_AREAS.contains(&area.as_str()))
    {
        Some(area) => Err(format!("{area} has no message level")),
        None => Ok(()),
    }
}

/// The work a Planning record acts on, or `None` for any other record.
pub fn planning_book(open: &OpenUniverse, rec: &PatchRecord) -> Option<String> {
    match rec.kind {
        PatchKind::Structure => rec.structure.as_ref()?.plan_book().map(str::to_string),
        PatchKind::Manuscript => {
            let plan = !rec.files.is_empty()
                && rec.files.iter().all(|f| {
                    !f.new_file && !f.delete_file && universe::is_plan_note(open, &f.path)
                });
            if !plan {
                return None;
            }
            let path = rec.files.first()?.path.replace('\\', "/");
            let slug = path.strip_prefix("books/")?.split('/').next()?;
            open.universe
                .books
                .iter()
                .find(|b| b.slug == slug || b.id == slug)
                .map(|b| b.id.clone())
        }
        _ => None,
    }
}

/// Why a Compendium record waits even at Act.
pub const ALWAYS_WAITS: &str =
    "a change like this always waits for the writer, as every delete does";

/// Whether the page `rel` belongs to is one the writer hid from AI
/// (`includeInAi: false`). An entry that cannot be read counts as hidden.
fn hidden_page(open: &OpenUniverse, rel: &str) -> bool {
    let stem = rel.rsplit_once('.').map_or(rel, |(stem, _)| stem);
    let Ok(path) = open.jail.resolve(format!("{stem}.json")) else {
        return true;
    };
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<CompendiumEntry>(&text)
            .map_or(true, |entry| entry.include_in_ai == Some(false)),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// The area whose Act applies `rec`, and the work it is about. `None` means the
/// record always waits for Accept: manuscript text, a delete, an outline or
/// image change, a finding, or a page hidden from AI. An agent that could
/// change a hidden page could also unhide it and then read it. An area is here only when Undo covers it.
pub fn act_area(open: &OpenUniverse, rec: &PatchRecord) -> Option<(&'static str, Option<String>)> {
    if let Some(book) = planning_book(open, rec) {
        return Some((PLANNING, Some(book)));
    }
    let pages = rec.kind == PatchKind::Compendium
        && !rec.files.is_empty()
        && rec.files.iter().all(|f| {
            !f.delete_file
                && f.path.starts_with("compendium/")
                && (f.path.ends_with(".json") || f.path.ends_with(".nwd"))
                && !hidden_page(open, &f.path)
        });
    pages.then_some((COMPENDIUM, None))
}

/// What Undo puts back. Rows from before #414 have `before` and `after` only.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Change {
    Compendium {
        compendium: CompendiumSnapshot,
    },
    Planning {
        before: Box<PlanSnapshot>,
        after: Box<PlanSnapshot>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    row: AgentActivity,
    #[serde(flatten)]
    change: Change,
}

impl Entry {
    fn new(
        open: &OpenUniverse,
        area: &str,
        actor: &Actor,
        summary: &str,
        change: Change,
    ) -> Result<Self, String> {
        Ok(Self {
            row: AgentActivity {
                id: universe::new_ulid().map_err(|e| e.to_string())?,
                at: universe::now_rfc3339(),
                universe_id: open.universe.id.clone(),
                area: area.to_string(),
                book_id: match &change {
                    Change::Planning { before, .. } => Some(before.book_id.clone()),
                    Change::Compendium { .. } => None,
                },
                pages: Vec::new(),
                surface: actor.surface.to_string(),
                who: actor.who.clone(),
                summary: summary.chars().take(200).collect(),
                patch_id: None,
                undone: false,
                kept_notes: Vec::new(),
            },
            change,
        })
    }

    fn planning(
        open: &OpenUniverse,
        book_id: &str,
        actor: &Actor,
        summary: &str,
    ) -> Result<Self, String> {
        let before = Box::new(universe::plan_snapshot(open, book_id).map_err(|e| e.to_string())?);
        let after = before.clone();
        let change = Change::Planning { before, after };
        Self::new(open, PLANNING, actor, summary, change)
    }

    /// Take the state after a Planning action.
    fn finish_plan(&mut self, open: &OpenUniverse) {
        if let Change::Planning { before, after } = &mut self.change {
            if let Ok(now) = universe::plan_snapshot_after(open, before) {
                **after = now;
            }
        }
    }

    fn changed(&self) -> bool {
        match &self.change {
            Change::Planning { before, after } => universe::plan_snapshot_changed(before, after),
            Change::Compendium { .. } => true,
        }
    }
}

/// The pages a record changes, by the name each one has after it.
fn pages_of(open: &OpenUniverse, rec: &PatchRecord) -> Vec<ActivityPage> {
    let mut pages: BTreeMap<String, ActivityPage> = BTreeMap::new();
    for file in &rec.files {
        let stem = file
            .path
            .rsplit_once('.')
            .map_or(file.path.as_str(), |(stem, _)| stem);
        if pages.contains_key(stem) {
            continue;
        }
        let json = format!("{stem}.json");
        let queued = rec.files.iter().find(|f| f.path == json);
        let text = match queued {
            Some(f) => Some(f.proposed_text.clone()),
            None => open
                .jail
                .resolve(&json)
                .ok()
                .and_then(|path| fs::read_to_string(path).ok()),
        };
        let entry = text.and_then(|text| serde_json::from_str::<CompendiumEntry>(&text).ok());
        let slug = stem.rsplit('/').next().unwrap_or(stem).to_string();
        let (id, name) = entry.map_or_else(|| (slug.clone(), slug.clone()), |e| (e.id, e.name));
        let created = queued.unwrap_or(file).new_file;
        pages.insert(stem.to_string(), ActivityPage { id, name, created });
    }
    pages.into_values().collect()
}

fn activity_path(dir: &Path, universe_id: &str) -> Result<PathBuf, String> {
    if universe_id.is_empty()
        || universe_id.contains(['/', '\\'])
        || universe_id.contains("..")
        || universe_id.chars().any(char::is_control)
    {
        return Err("universe id is not valid".into());
    }
    Ok(dir.join(ACTIVITY_DIR).join(format!("{universe_id}.json")))
}

/// Drop a deleted universe's Activity log. Missing is fine.
pub fn forget_activity(dir: &Path, universe_id: &str) {
    if let Ok(path) = activity_path(dir, universe_id) {
        let _ = fs::remove_file(path.with_extension("damaged"));
        let _ = fs::remove_file(path);
    }
}

/// The rows, oldest first. A missing file has none. One that does not parse is
/// moved aside, so the next save does not write over it.
fn load_entries(dir: &Path, universe_id: &str) -> Result<Vec<Entry>, String> {
    let path = activity_path(dir, universe_id)?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    match serde_json::from_str(&text) {
        Ok(entries) => Ok(entries),
        Err(_) => {
            fs::rename(&path, path.with_extension("damaged")).map_err(|e| e.to_string())?;
            Ok(Vec::new())
        }
    }
}

fn save_entries(dir: &Path, universe_id: &str, entries: &[Entry]) -> Result<(), String> {
    let path = activity_path(dir, universe_id)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let skip = entries.len().saturating_sub(ACTIVITY_MAX);
    let kept: Vec<&Entry> = entries.iter().skip(skip).collect();
    let text = serde_json::to_string(&kept).map_err(|e| e.to_string())?;
    nw_format::atomic_write_private(path, text.as_bytes()).map_err(|e| e.to_string())
}

/// Who asked and through what, for an Activity row.
#[derive(Debug, Clone)]
pub struct Actor {
    /// `panel` or `mcp`.
    pub surface: &'static str,
    pub who: String,
}

/// Run one change with its row already in the log, so a change that cannot be
/// logged never happens and one that lands always has Undo. `run` fills in what
/// is known only afterward. A failed or empty change leaves no row.
fn logged<T>(
    dir: &Path,
    open: &mut OpenUniverse,
    mut entry: Entry,
    run: impl FnOnce(&mut OpenUniverse, &mut Entry) -> Result<T, String>,
) -> Result<T, String> {
    let universe_id = open.universe.id.clone();
    let not_logged = |e| format!("the change could not be listed in Activity ({e})");
    let old = load_entries(dir, &universe_id).map_err(not_logged)?;
    let with = |entry: &Entry| {
        let mut entries = old.clone();
        entries.push(entry.clone());
        entries
    };
    save_entries(dir, &universe_id, &with(&entry)).map_err(not_logged)?;
    let out = run(open, &mut entry);
    // The change has landed or failed by now, so a failed write here changes
    // neither. The row saved above then stays.
    let _ = if out.is_ok() && entry.changed() {
        save_entries(dir, &universe_id, &with(&entry))
    } else {
        save_entries(dir, &universe_id, &old)
    };
    out
}

/// Apply a record at Act with Accept's code and log it. The caller holds
/// `write_mu` and has checked the level for [`act_area`]. On an error nothing
/// was applied and the record still waits.
pub fn act_on_record(
    app: Option<&Engine>,
    dir: &Path,
    own_writes: &crate::watch::OwnWrites,
    open: &mut OpenUniverse,
    id: &str,
    actor: &Actor,
) -> Result<(), String> {
    let rec = universe::preview_patch(open, id)
        .map_err(|e| e.to_string())?
        .record;
    let summary = rec.summary.as_deref();
    let mut entry = match act_area(open, &rec) {
        Some((PLANNING, Some(book))) => {
            Entry::planning(open, &book, actor, summary.unwrap_or("Planning change"))?
        }
        Some((COMPENDIUM, _)) => {
            let compendium =
                universe::compendium_snapshot(open, &rec).map_err(|e| e.to_string())?;
            let change = Change::Compendium { compendium };
            let summary = summary.unwrap_or("Compendium change");
            Entry::new(open, COMPENDIUM, actor, summary, change)?
        }
        _ => return Err(ALWAYS_WAITS.into()),
    };
    entry.row.pages = pages_of(open, &rec);
    entry.row.patch_id = Some(id.to_string());
    logged(dir, open, entry, |open, entry| {
        let out = universe::apply_patch_detailed(open, id, None).map_err(|e| e.to_string())?;
        if let Change::Compendium { compendium } = &mut entry.change {
            compendium.notes = universe::compendium_created_notes(open, &out.stub_rels);
        }
        crate::attr::finish_apply(app, own_writes, open, &out);
        entry.finish_plan(open);
        if let (Some(app), false) = (app, out.stub_rels.is_empty()) {
            let _ = app.emit("work:changed", "");
        }
        Ok(())
    })?;
    if let Some(app) = app {
        let _ = app.emit("agent:activity", ());
    }
    Ok(())
}

/// Run an immediate plan-state change at Act and log it. Only the desktop
/// MCP host runs immediate tools; Android has no listener.
#[cfg(not(target_os = "android"))]
pub fn act_immediate<T>(
    app: Option<&Engine>,
    dir: &Path,
    open: &mut OpenUniverse,
    book_id: &str,
    actor: &Actor,
    summary: &str,
    f: impl FnOnce(&mut OpenUniverse) -> Result<T, String>,
) -> Result<T, String> {
    let entry = Entry::planning(open, book_id, actor, summary)?;
    let out = logged(dir, open, entry, |open, entry| {
        let out = f(open)?;
        entry.finish_plan(open);
        Ok(out)
    })?;
    if let Some(app) = app {
        let _ = app.emit("agent:activity", ());
    }
    Ok(out)
}

/// Both surfaces at every scope (Settings → Agent permissions).
#[command]
pub fn agent_grants_get(
    app: Engine,
    state: State<AppState>,
) -> Result<AgentGrantsView, InvokeError> {
    let dir = config_dir(&app)?;
    let loaded = grants_store::load(&dir);
    loaded.warn(Surface::Panel, &state.diag);
    loaded.warn(Surface::Mcp, &state.diag);
    Ok(grants_view(&dir))
}

/// Replace one surface's levels. Connected clients see the change at once.
#[command]
pub fn agent_grants_set(
    app: Engine,
    state: State<AppState>,
    surface: Surface,
    store: GrantStore,
) -> Result<AgentGrantsView, InvokeError> {
    let dir = config_dir(&app)?;
    save(&dir, surface, &store).map_err(|e| err("agent-permissions", e))?;
    if surface == Surface::Mcp {
        crate::mcp_host::republish(&state, &dir);
    }
    let _ = app.emit("agent:permissions", ());
    Ok(grants_view(&dir))
}

/// The levels in force for one work in the open universe.
#[command]
pub fn agent_levels(
    app: Engine,
    state: State<AppState>,
    book_id: Option<String>,
) -> Result<AgentLevels, InvokeError> {
    let dir = config_dir(&app)?;
    let universe_id = {
        let guard = state.open.lock().map_err(|e| err("lock", e.to_string()))?;
        guard
            .as_ref()
            .map(|o| o.universe.id.clone())
            .unwrap_or_default()
    };
    let areas = GRANT_AREAS
        .iter()
        .filter(|area| !offered(Surface::Panel, area).is_empty())
        .map(|area| {
            let level = panel_level(&dir, &universe_id, book_id.as_deref(), area);
            ((*area).to_string(), level)
        })
        .collect();
    Ok(AgentLevels {
        areas,
        panel: panel_level(&dir, &universe_id, book_id.as_deref(), PLANNING),
        mcp: crate::mcp_host::planning_level(&dir, &universe_id, book_id.as_deref()),
    })
}

/// Activity rows for the open universe, newest first.
#[command]
pub fn agent_activity_list(
    app: Engine,
    state: State<AppState>,
) -> Result<Vec<AgentActivity>, InvokeError> {
    let dir = config_dir(&app)?;
    let guard = state.open.lock().map_err(|e| err("lock", e.to_string()))?;
    let Some(open) = guard.as_ref() else {
        return Ok(Vec::new());
    };
    let mut rows: Vec<AgentActivity> = load_entries(&dir, &open.universe.id)
        .map_err(|e| err("agent-activity", e))?
        .into_iter()
        .map(|e| e.row)
        .collect();
    rows.reverse();
    Ok(rows)
}

/// Undo one applied action. Refuses, changing nothing, when what it would
/// put back has changed since.
#[command]
pub fn agent_activity_undo(
    app: Engine,
    state: State<AppState>,
    id: String,
) -> Result<AgentActivity, InvokeError> {
    let dir = config_dir(&app)?;
    let _write = state.lock_window_write()?;
    let mut guard = state.open.lock().map_err(|e| err("lock", e.to_string()))?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let universe_id = open.universe.id.clone();
    let mut entries = load_entries(&dir, &universe_id).map_err(|e| err("agent-activity", e))?;
    let entry = entries
        .iter_mut()
        .find(|e| e.row.id == id)
        .ok_or_else(|| err("agent-activity", "That action is no longer listed."))?;
    if entry.row.undone {
        return Err(err("agent-activity", "That action was already undone."));
    }
    match &entry.change {
        Change::Planning { before, after } => {
            if cfg!(target_os = "android") {
                return Err(err("read-only", "The plan is read-only on Android."));
            }
            undo_plan(&app, &state, open, before, after)?;
        }
        Change::Compendium { compendium } => {
            let done = universe::compendium_undo(open, compendium)?;
            crate::watch::note_paths(&state.own_writes, &done.touched);
            crate::watch::emit_replaced(&app, &done.touched);
            entry.row.kept_notes = done
                .kept
                .into_iter()
                .map(|note| KeptNote {
                    book_id: note.book_id,
                    name: note.name,
                })
                .collect();
        }
    }
    entry.row.undone = true;
    let row = entry.row.clone();
    save_entries(&dir, &universe_id, &entries).map_err(|e| err("agent-activity", e))?;
    let _ = app.emit("work:changed", row.book_id.clone().unwrap_or_default());
    let _ = app.emit("universe:changed", ());
    let _ = app.emit("agent:activity", ());
    Ok(row)
}

fn undo_plan(
    app: &Engine,
    state: &AppState,
    open: &mut OpenUniverse,
    before: &PlanSnapshot,
    after: &PlanSnapshot,
) -> Result<(), InvokeError> {
    let restored = universe::plan_undo(open, before, after)?;
    for (rel, old, was) in &restored {
        state.own_writes.note(rel);
        if let (Ok(store), Ok(file)) = (
            crate::attr::store(app, open),
            crate::attr::file_ref(open, rel),
        ) {
            let _ = store.rebase(&file, was, old);
        } else {
            crate::attr::mark_rels(
                app,
                open,
                std::slice::from_ref(rel),
                AttributionSource::User,
                aa_ipc::AttributionOp::Create,
            );
        }
    }
    crate::watch::emit_replaced(app, restored.iter().map(|(rel, _, _)| rel.as_str()));
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_message_switch_lowers_and_never_raises() {
        use AgentLevel::*;
        assert_eq!(lowered(Propose, Some(Act)), Propose);
        assert_eq!(lowered(Propose, Some(Read)), Read);
        assert_eq!(lowered(Act, Some(Propose)), Propose);
        assert_eq!(lowered(Read, None), Read);
        assert_eq!(lowered(Off, Some(Act)), Off);
    }

    #[test]
    fn panel_levels_inherit_work_then_universe_then_application() {
        let dir = std::env::temp_dir().join(format!(
            "aa-agent-perms-{}-{}",
            std::process::id(),
            universe::new_ulid().unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            panel_level(&dir, "u1", Some("b1"), PLANNING),
            AgentLevel::Propose
        );
        let mut perms = GrantStore::default();
        perms.application.insert(PLANNING.into(), AgentLevel::Read);
        perms.universes.insert(
            "u1".into(),
            [(PLANNING.to_string(), AgentLevel::Act)].into(),
        );
        perms.books.insert(
            "u1/b2".into(),
            [(PLANNING.to_string(), AgentLevel::Off)].into(),
        );
        save(&dir, Surface::Panel, &perms).unwrap();
        assert_eq!(panel_level(&dir, "u0", None, PLANNING), AgentLevel::Read);
        assert_eq!(
            panel_level(&dir, "u1", Some("b1"), PLANNING),
            AgentLevel::Act
        );
        assert_eq!(
            panel_level(&dir, "u1", Some("b2"), PLANNING),
            AgentLevel::Off
        );
        let mut bad = GrantStore::default();
        bad.application.insert("Editing".into(), AgentLevel::Act);
        assert!(save(&dir, Surface::Panel, &bad).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let id = universe::new_ulid().unwrap();
            let dir = std::env::temp_dir().join(format!("aa-agent-{}-{id}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn side(view: &AgentGrantsView, surface: Surface) -> &SurfaceGrants {
        match surface {
            Surface::Panel => &view.panel,
            Surface::Mcp => &view.mcp,
        }
    }

    const SURFACES: [Surface; 2] = [Surface::Panel, Surface::Mcp];

    /// What the page does: change one area and send the rest back.
    #[test]
    fn a_damaged_file_is_repaired_one_area_at_a_time_on_both_surfaces() {
        for surface in SURFACES {
            for (area, levels) in offers(surface) {
                let level = *levels.iter().find(|l| **l != AgentLevel::Off).unwrap();
                let dir = Dir::new();
                fs::write(dir.0.join("agent-grants.json"), "{").unwrap();
                let view = grants_view(&dir.0);
                for surface in SURFACES {
                    let side = side(&view, surface);
                    assert!(side.problem.is_some());
                    for area in side.offered.keys() {
                        assert_eq!(side.grants.application[area], AgentLevel::Off);
                    }
                }
                let mut store = side(&view, surface).grants.clone();
                store.application.insert(area.clone(), level);
                save(&dir.0, surface, &store).unwrap();

                let view = grants_view(&dir.0);
                for other in SURFACES {
                    let side = side(&view, other);
                    assert_eq!(side.problem, None);
                    for (name, got) in &side.grants.application {
                        let chosen = other == surface && *name == area;
                        let want = if chosen { level } else { AgentLevel::Off };
                        assert_eq!(*got, want, "{other:?} {name} after {surface:?} {area}");
                    }
                }
            }
        }
    }

    /// Every level an area offers is saved and shown as chosen, at every
    /// scope, and leaves the other surface alone (#414).
    #[test]
    fn a_saved_level_is_the_one_shown() {
        let dir = Dir::new();
        for surface in SURFACES {
            for (area, levels) in offers(surface) {
                for level in levels {
                    let areas = AgentAreas::from([(area.clone(), level)]);
                    let store = GrantStore {
                        application: areas.clone(),
                        universes: [("u1".to_string(), areas.clone())].into(),
                        books: [("u1/b1".to_string(), areas)].into(),
                    };
                    let before = grants_view(&dir.0);
                    // Keep what is stored: leaving an area out may not raise it.
                    let mut sent = side(&before, surface).grants.clone();
                    sent.application.extend(store.application);
                    sent.universes = store.universes;
                    sent.books = store.books;
                    save(&dir.0, surface, &sent).unwrap();
                    let after = grants_view(&dir.0);
                    assert_eq!(side(&after, surface).grants, sent);
                    for other in SURFACES.into_iter().filter(|s| *s != surface) {
                        assert_eq!(side(&after, other), side(&before, other));
                    }
                }
            }
        }
    }

    #[test]
    fn a_level_or_area_that_is_not_offered_is_refused() {
        use AgentLevel::*;
        let dir = Dir::new();
        for (surface, area, level) in [
            (Surface::Mcp, "Library", Act),
            (Surface::Mcp, "Inbox", Propose),
            (Surface::Mcp, "Diagnostics", Act),
            (Surface::Panel, "Editing", Propose),
            (Surface::Panel, "Library", Propose),
            (Surface::Panel, "Remotes", Read),
            (Surface::Mcp, "FutureArea", Read),
        ] {
            let areas = AgentAreas::from([(area.to_string(), level)]);
            for store in [
                GrantStore {
                    application: areas.clone(),
                    ..GrantStore::default()
                },
                GrantStore {
                    universes: [("u1".to_string(), areas.clone())].into(),
                    ..GrantStore::default()
                },
                GrantStore {
                    books: [("u1/b1".to_string(), areas.clone())].into(),
                    ..GrantStore::default()
                },
            ] {
                let err = save(&dir.0, surface, &store).unwrap_err();
                assert!(err.contains(area), "{err}");
            }
        }
        let store = GrantStore {
            books: [("b1".to_string(), AgentAreas::new())].into(),
            ..GrantStore::default()
        };
        assert!(save(&dir.0, Surface::Mcp, &store).is_err());
        assert_eq!(grants_view(&dir.0).mcp.grants, GrantStore::default());
    }

    #[test]
    fn leaving_out_an_area_never_raises_it() {
        let dir = Dir::new();
        for (surface, area) in [(Surface::Mcp, "Inbox"), (Surface::Panel, PLANNING)] {
            let store = GrantStore {
                application: [(area.to_string(), AgentLevel::Off)].into(),
                ..GrantStore::default()
            };
            save(&dir.0, surface, &store).unwrap();
            let err = save(&dir.0, surface, &GrantStore::default()).unwrap_err();
            assert_eq!(err, format!("{area} is missing"));
            assert_eq!(side(&grants_view(&dir.0), surface).grants, store);
        }
    }

    /// The browser tests' mock must offer what the page is offered for real.
    #[test]
    fn the_e2e_mock_offers_the_same_levels() {
        let mock =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/e2e/mock-tauri.js");
        let mock = fs::read_to_string(mock).unwrap();
        for (name, surface) in [("panel", Surface::Panel), ("mcp", Surface::Mcp)] {
            let offered = serde_json::to_string(&offers(surface)).unwrap();
            let line = format!("{name}: {offered},");
            assert!(
                mock.contains(&line),
                "mock-tauri.js agentOffered needs\n{line}"
            );
        }
    }

    /// Written by the version before Compendium rows existed. A file that did
    /// not load would erase the writer's Undo history.
    const PLANNING_ONLY: &str = include_str!("../tests/fixtures/agent-activity-planning-only.json");

    #[test]
    fn an_activity_file_from_before_compendium_rows_loads_whole() {
        let dir = Dir::new();
        let path = activity_path(&dir.0, "u1").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, PLANNING_ONLY).unwrap();
        let old: Vec<serde_json::Value> = serde_json::from_str(PLANNING_ONLY).unwrap();
        let entries = load_entries(&dir.0, "u1").unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(old.len(), 3);
        // Saved again, nothing Undo needs is lost.
        save_entries(&dir.0, "u1", &entries).unwrap();
        let new: Vec<serde_json::Value> =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        for ((old, new), entry) in old.iter().zip(&new).zip(&entries) {
            assert!(matches!(entry.change, Change::Planning { .. }));
            assert!(entry.changed());
            assert_eq!(entry.row.area, PLANNING);
            assert_eq!(entry.row.book_id.as_deref(), Some("wake"));
            assert_eq!(new["before"], old["before"]);
            assert_eq!(new["after"], old["after"]);
            for (key, value) in old["row"].as_object().unwrap() {
                assert_eq!(&new["row"][key], value, "{key}");
            }
        }
    }

    #[test]
    fn a_damaged_activity_file_is_moved_aside_not_written_over() {
        let dir = Dir::new();
        let path = activity_path(&dir.0, "u1").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[{").unwrap();
        assert!(load_entries(&dir.0, "u1").unwrap().is_empty());
        let aside = path.with_extension("damaged");
        assert_eq!(fs::read_to_string(&aside).unwrap(), "[{");
        forget_activity(&dir.0, "u1");
        assert!(!aside.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_activity_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new();
        save_entries(&dir.0, "u1", &[]).unwrap();
        let path = activity_path(&dir.0, "u1").unwrap();
        let mode = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_fresh_install_has_no_area_at_act() {
        let dir = Dir::new();
        for surface in SURFACES {
            for area in offers(surface).keys() {
                assert!(default_level(surface, area) < AgentLevel::Act);
            }
            let view = grants_view(&dir.0);
            let side = side(&view, surface);
            assert!(side.offered[COMPENDIUM].contains(&AgentLevel::Act));
            assert!(side.grants.application.get(COMPENDIUM) < Some(&AgentLevel::Act));
        }
        assert!(panel_level(&dir.0, "u1", None, COMPENDIUM) < AgentLevel::Act);
    }
}
