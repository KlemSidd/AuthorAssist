//! What agents may do, for the Assistant panel and for MCP connections
//! (docs/agent-grants-design.md): one level type, one schema, one resolver.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AgentLevel;
use AgentLevel::{Act, Off, Propose, Read};

/// Every area a level can be set for, in page order.
pub const GRANT_AREAS: &[&str] = &[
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
];

/// Levels by area at one scope.
pub type AgentAreas = BTreeMap<String, AgentLevel>;

/// One surface's levels (app-data `agent-grants.json`, never the replica).
/// A missing universe or work entry inherits; a missing application entry
/// takes [`default_level`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GrantStore {
    #[serde(default)]
    pub application: AgentAreas,
    #[serde(default)]
    pub universes: BTreeMap<String, AgentAreas>,
    /// Keyed `<universeId>/<bookId>`.
    #[serde(default)]
    pub books: BTreeMap<String, AgentAreas>,
}

/// One surface as Settings shows it. A page builds its choices from `offered`
/// and keeps no list of levels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceGrants {
    /// The saved levels, as they apply.
    pub grants: GrantStore,
    /// The levels each area has, lowest first. An area the surface has no
    /// tools for is missing.
    pub offered: BTreeMap<String, Vec<AgentLevel>>,
    /// Areas a level for one work would not change ([`set_per_work`]).
    pub universe_only: Vec<String>,
    /// The level of an area with nothing saved.
    pub defaults: AgentAreas,
    /// Why every area is off, when the settings file could not be read.
    pub problem: Option<String>,
}

/// Settings → Agent permissions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentGrantsView {
    /// Every area, in page order.
    pub areas: Vec<String>,
    pub panel: SurfaceGrants,
    pub mcp: SurfaceGrants,
}

/// `agent-grants.json`. Every field is required: a file without one of them
/// is damaged, and a damaged file turns areas off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentGrants {
    pub schema_version: u32,
    pub panel: GrantStore,
    pub mcp: GrantStore,
}

impl AgentGrants {
    pub const SCHEMA_VERSION: u32 = 1;

    pub fn new(panel: GrantStore, mcp: GrantStore) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            panel,
            mcp,
        }
    }

    pub fn store(&self, surface: Surface) -> &GrantStore {
        match surface {
            Surface::Panel => &self.panel,
            Surface::Mcp => &self.mcp,
        }
    }

    pub fn store_mut(&mut self, surface: Surface) -> &mut GrantStore {
        match surface {
            Surface::Panel => &mut self.panel,
            Surface::Mcp => &mut self.mcp,
        }
    }
}

/// Where the agent runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "AgentSurface")]
pub enum Surface {
    /// The Assistant panel in the app.
    Panel,
    /// A client connected through the MCP server.
    Mcp,
}

impl GrantStore {
    /// Every area explicitly off. Stands in for settings that cannot be read,
    /// so a damaged file never widens what the writer allowed.
    pub fn closed() -> Self {
        Self {
            application: GRANT_AREAS
                .iter()
                .map(|area| ((*area).to_string(), Off))
                .collect(),
            ..Self::default()
        }
    }

    /// Application levels above Read become Read. Overrides keep their level.
    pub fn cap_application_at_read(&mut self) {
        for level in self.application.values_mut() {
            *level = (*level).min(Read);
        }
    }
}

pub fn book_scope_key(universe_id: &str, book_id: &str) -> String {
    format!("{universe_id}/{book_id}")
}

/// The levels a surface has for an area. This is the only place that says
/// which exist. Empty means the surface has no such area.
pub fn offered(surface: Surface, area: &str) -> &'static [AgentLevel] {
    match (surface, area) {
        (_, "Planning") => &[Off, Read, Propose, Act],
        (Surface::Mcp, "Library") => &[Off, Read, Propose],
        (Surface::Mcp, "Editing" | "Compendium" | "Jobs") => &[Off, Read, Propose, Act],
        (
            Surface::Mcp,
            "Inbox" | "Metadata" | "Publishing" | "Export" | "Import" | "Remotes" | "Attribution",
        ) => &[Off, Read, Act],
        (Surface::Mcp, "Diagnostics") => &[Off, Read],
        (Surface::Panel, "Library" | "Editing") => &[Read],
        (Surface::Panel, "Compendium") => &[Read, Propose, Act],
        _ => &[],
    }
}

/// Whether a level set for one work changes anything. Calls in the other areas
/// name no work, or only some of them do, so they use the universe's level. The
/// page must not offer a choice there: an Off that blocks nothing is a trap.
pub fn set_per_work(surface: Surface, area: &str) -> bool {
    !matches!(
        (surface, area),
        (
            Surface::Mcp,
            "Compendium" | "Jobs" | "Remotes" | "Attribution" | "Diagnostics"
        )
    )
}

/// The level when nothing is stored. The panel may queue plan and Compendium
/// changes, as its per-message ticks allowed before levels existed.
pub fn default_level(surface: Surface, area: &str) -> AgentLevel {
    match (surface, area) {
        (Surface::Panel, "Planning" | "Compendium") => Propose,
        _ => Read,
    }
}

/// A stored level as it applies: one that is not offered drops to the nearest
/// offered level below it, or to Off. Never raised.
pub fn lowered_to_offered(surface: Surface, area: &str, level: AgentLevel) -> AgentLevel {
    offered(surface, area)
        .iter()
        .copied()
        .filter(|offer| *offer <= level)
        .max()
        .unwrap_or(Off)
}

/// The application level, or the default.
fn application(store: &GrantStore, surface: Surface, area: &str) -> AgentLevel {
    store
        .application
        .get(area)
        .map(|level| lowered_to_offered(surface, area, *level))
        .unwrap_or_else(|| default_level(surface, area))
}

/// The level for one call: the book, then the universe, then the application,
/// then the default. An empty id is no id.
pub fn resolve(
    store: &GrantStore,
    surface: Surface,
    universe_id: Option<&str>,
    book_id: Option<&str>,
    area: &str,
) -> AgentLevel {
    let universe_id = universe_id.filter(|id| !id.is_empty());
    let book_id = book_id.filter(|id| !id.is_empty());
    let book = universe_id
        .zip(book_id)
        .and_then(|(universe, book)| store.books.get(&book_scope_key(universe, book)))
        .and_then(|areas| areas.get(area));
    let universe = universe_id
        .and_then(|universe| store.universes.get(universe))
        .and_then(|areas| areas.get(area));
    match book.or(universe) {
        Some(level) => lowered_to_offered(surface, area, *level),
        None => application(store, surface, area),
    }
}

/// The widest level at any scope, so `tools/list` shows a tool that one
/// universe or book allows.
pub fn widest(store: &GrantStore, surface: Surface, area: &str) -> AgentLevel {
    store
        .universes
        .values()
        .chain(store.books.values())
        .filter_map(|areas| areas.get(area))
        .map(|level| lowered_to_offered(surface, area, *level))
        .fold(application(store, surface, area), AgentLevel::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn areas(pairs: &[(&str, AgentLevel)]) -> AgentAreas {
        pairs.iter().map(|(a, l)| ((*a).to_string(), *l)).collect()
    }

    #[test]
    fn the_book_wins_then_the_universe_then_the_application() {
        for surface in [Surface::Panel, Surface::Mcp] {
            let store = GrantStore {
                application: areas(&[("Planning", Act)]),
                universes: [("u1".into(), areas(&[("Planning", Propose)]))].into(),
                books: [("u1/wake".into(), areas(&[("Planning", Off)]))].into(),
            };
            let at = |u, b| resolve(&store, surface, u, b, "Planning");
            assert_eq!(at(None, None), Act);
            assert_eq!(at(Some("u1"), None), Propose);
            assert_eq!(at(Some("u1"), Some("wake")), Off);
            assert_eq!(at(Some("u1"), Some("other")), Propose);
            assert_eq!(at(Some("u2"), Some("wake")), Act);
            assert_eq!(at(None, Some("wake")), Act);
        }
    }

    #[test]
    fn an_empty_id_is_no_id() {
        let store = GrantStore {
            application: areas(&[("Planning", Read)]),
            universes: [("".into(), areas(&[("Planning", Act)]))].into(),
            books: [
                ("u1/".into(), areas(&[("Planning", Act)])),
                ("/wake".into(), areas(&[("Planning", Act)])),
            ]
            .into(),
        };
        let at = |u, b| resolve(&store, Surface::Mcp, Some(u), Some(b), "Planning");
        assert_eq!(at("", ""), Read);
        assert_eq!(at("u1", ""), Read);
        assert_eq!(at("", "wake"), Read);
    }

    #[test]
    fn widest_looks_at_every_scope() {
        let mut store = GrantStore {
            application: areas(&[("Editing", Off)]),
            ..GrantStore::default()
        };
        assert_eq!(widest(&store, Surface::Mcp, "Editing"), Off);
        assert_eq!(widest(&store, Surface::Mcp, "Library"), Read);
        store
            .universes
            .insert("u1".into(), areas(&[("Editing", Propose)]));
        assert_eq!(widest(&store, Surface::Mcp, "Editing"), Propose);
        store
            .books
            .insert("u2/b".into(), areas(&[("Editing", Act), ("Library", Act)]));
        assert_eq!(widest(&store, Surface::Mcp, "Editing"), Act);
        // Lowered before it is compared.
        assert_eq!(widest(&store, Surface::Mcp, "Library"), Propose);
    }

    #[test]
    fn defaults_are_what_each_surface_does_today() {
        let store = GrantStore::default();
        for area in GRANT_AREAS {
            let panel = resolve(&store, Surface::Panel, None, None, area);
            let queues = ["Planning", "Compendium"].contains(area);
            assert_eq!(panel, if queues { Propose } else { Read }, "{area}");
            assert_eq!(resolve(&store, Surface::Mcp, None, None, area), Read);
            // A default is a level the surface has.
            assert!(offered(Surface::Mcp, area).contains(&Read), "{area}");
            let panel_offers = offered(Surface::Panel, area);
            assert!(panel_offers.is_empty() || panel_offers.contains(&panel));
        }
    }

    #[test]
    fn a_level_that_is_not_offered_is_lowered_and_never_raised() {
        for surface in [Surface::Panel, Surface::Mcp] {
            for area in GRANT_AREAS.iter().chain(&["FutureArea"]) {
                for level in [Off, Read, Propose, Act] {
                    let got = lowered_to_offered(surface, area, level);
                    assert!(got <= level, "{surface:?} {area} {level:?}");
                    let offers = offered(surface, area);
                    assert!(got == Off || offers.contains(&got));
                    if offers.contains(&level) {
                        assert_eq!(got, level);
                    }
                }
            }
        }
        let low = |area, level| lowered_to_offered(Surface::Mcp, area, level);
        assert_eq!(low("Inbox", Propose), Read);
        assert_eq!(low("Library", Act), Propose);
        assert_eq!(low("Compendium", Act), Act);
        assert_eq!(low("Diagnostics", Act), Read);
        assert_eq!(lowered_to_offered(Surface::Panel, "Library", Off), Off);
        assert_eq!(lowered_to_offered(Surface::Panel, "Editing", Act), Read);
    }

    #[test]
    fn closed_is_off_for_every_area_on_both_surfaces() {
        let store = GrantStore::closed();
        for surface in [Surface::Panel, Surface::Mcp] {
            for area in GRANT_AREAS {
                assert_eq!(resolve(&store, surface, Some("u"), Some("b"), area), Off);
                assert_eq!(widest(&store, surface, area), Off);
            }
        }
    }

    #[test]
    fn a_file_without_a_surface_is_refused() {
        let whole = r#"{"schemaVersion":1,"panel":{},"mcp":{}}"#;
        assert!(serde_json::from_str::<AgentGrants>(whole).is_ok());
        for part in [
            r#"{"schemaVersion":1,"panel":{}}"#,
            r#"{"schemaVersion":1,"mcp":{}}"#,
            r#"{"panel":{},"mcp":{}}"#,
        ] {
            assert!(serde_json::from_str::<AgentGrants>(part).is_err(), "{part}");
        }
    }
}
