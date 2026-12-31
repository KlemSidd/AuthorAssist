//! What agents may do, in app-data `agent-grants.json`
//! (docs/agent-grants-design.md). It is not in the replica, so nothing in a
//! universe can raise a level. No other module reads or writes this file or
//! the two it replaced.
//!
//! These are security settings, so they fail closed: a file that cannot be
//! read turns its areas off instead of back to the defaults.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use aa_ipc::{offered, AgentAreas, AgentGrants, AgentLevel, GrantStore, Surface};

use crate::diag::Diag;

const FILE: &str = "agent-grants.json";
/// The files before #414. Read only when [`FILE`] is missing, never changed or
/// deleted. Remove after one release.
const OLD_PANEL: &str = "agent-permissions.json";
const OLD_MCP: &str = "mcp-policy.json";

/// The levels in force, and why a surface is off when its file is damaged.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub grants: AgentGrants,
    panel_problem: Option<String>,
    mcp_problem: Option<String>,
}

impl Loaded {
    pub fn problem(&self, surface: Surface) -> Option<&str> {
        match surface {
            Surface::Panel => self.panel_problem.as_deref(),
            Surface::Mcp => self.mcp_problem.as_deref(),
        }
    }

    /// Say in diagnostics why the surface is off.
    pub fn warn(&self, surface: Surface, diag: &Diag) {
        let Some(problem) = self.problem(surface) else {
            return;
        };
        let (event, what) = match surface {
            Surface::Panel => ("agent", "Assistant panel area"),
            Surface::Mcp => ("mcp", "MCP group"),
        };
        diag.warn(
            event,
            &format!("{problem}; every {what} is off until it is fixed"),
        );
    }
}

/// One lock around every read, change, and write. Two Settings pages save
/// different halves of the file, and the first read may write it.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

pub fn load(dir: &Path) -> Loaded {
    let _guard = lock();
    load_unlocked(dir)
}

/// Replace one surface's levels. The other surface keeps what is on disk.
pub fn save(dir: &Path, surface: Surface, mut store: GrantStore) -> Result<(), String> {
    let _guard = lock();
    let mut grants = load_unlocked(dir).grants;
    keep_unknown(surface, &mut store, grants.store(surface));
    *grants.store_mut(surface) = store;
    write(dir, &grants)
}

/// `store` without the areas this build has no levels for on `surface`.
pub fn known_areas(surface: Surface, store: &GrantStore) -> GrantStore {
    let mut out = store.clone();
    let known = |area: &String| !offered(surface, area).is_empty();
    out.application.retain(|area, _| known(area));
    for scopes in [&mut out.universes, &mut out.books] {
        for areas in scopes.values_mut() {
            areas.retain(|area, _| known(area));
        }
        scopes.retain(|_, areas| !areas.is_empty());
    }
    out
}

/// Carry over the areas the Settings page was never shown.
fn keep_unknown(surface: Surface, new: &mut GrantStore, old: &GrantStore) {
    let carry = |new: &mut AgentAreas, old: &AgentAreas| {
        for (area, level) in old {
            if offered(surface, area).is_empty() {
                new.entry(area.clone()).or_insert(*level);
            }
        }
    };
    carry(&mut new.application, &old.application);
    for (new, old) in [
        (&mut new.universes, &old.universes),
        (&mut new.books, &old.books),
    ] {
        for (scope, areas) in old {
            carry(new.entry(scope.clone()).or_default(), areas);
        }
        new.retain(|_, areas| !areas.is_empty());
    }
}

fn load_unlocked(dir: &Path) -> Loaded {
    match read(dir, FILE).and_then(|text| text.map(|text| parse(&text)).transpose()) {
        Ok(Some(grants)) => Loaded {
            grants,
            panel_problem: None,
            mcp_problem: None,
        },
        Ok(None) => from_old_files(dir),
        Err(problem) => Loaded {
            grants: AgentGrants::new(GrantStore::closed(), GrantStore::closed()),
            panel_problem: Some(problem.clone()),
            mcp_problem: Some(problem),
        },
    }
}

fn parse(text: &str) -> Result<AgentGrants, String> {
    let grants: AgentGrants = serde_json::from_str(text).map_err(|err| format!("{FILE}: {err}"))?;
    if grants.schema_version != AgentGrants::SCHEMA_VERSION {
        return Err(format!(
            "{FILE}: version {} is not one this build reads",
            grants.schema_version
        ));
    }
    // An override under a key nothing matches would silently not apply.
    crate::mcp_host::valid_scopes(&grants.mcp.universes, &grants.mcp.books)
        .map_err(|err| format!("{FILE}: {err}"))?;
    Ok(grants)
}

/// The levels from before #414. Each old file stands alone: a missing one gives
/// its surface the defaults, a damaged one turns its surface off.
fn from_old_files(dir: &Path) -> Loaded {
    let panel = read(dir, OLD_PANEL).and_then(|text| match text {
        Some(text) => serde_json::from_str(&text)
            .map(below_act)
            .map_err(|err| format!("{OLD_PANEL}: {err}")),
        None => Ok(GrantStore::default()),
    });
    let mcp = read(dir, OLD_MCP).and_then(|text| match text {
        Some(text) => {
            crate::mcp_host::grants_from_old_file(&text).map_err(|err| format!("{OLD_MCP}: {err}"))
        }
        None => Ok(GrantStore::default()),
    });
    let whole = panel.is_ok() && mcp.is_ok();
    let split = |read: Result<GrantStore, String>| match read {
        Ok(store) => (store, None),
        Err(problem) => (GrantStore::closed(), Some(problem)),
    };
    let (panel, panel_problem) = split(panel);
    let (mcp, mcp_problem) = split(mcp);
    let grants = AgentGrants::new(panel, mcp);
    // With a damaged file, nothing is written until the writer saves. A failed
    // write changes no answer: the next read starts from the old files again.
    if whole {
        let _ = write(dir, &grants);
    }
    Loaded {
        grants,
        panel_problem,
        mcp_problem,
    }
}

/// The old panel file had Act for Planning only, so no other area comes out of
/// it at Act.
fn below_act(mut store: GrantStore) -> GrantStore {
    for areas in std::iter::once(&mut store.application)
        .chain(store.universes.values_mut())
        .chain(store.books.values_mut())
    {
        for (area, level) in areas.iter_mut() {
            if area != crate::agent::PLANNING {
                *level = (*level).min(AgentLevel::Propose);
            }
        }
    }
    store
}

/// `None` when the file does not exist. Any other failure is a damaged file.
fn read(dir: &Path, name: &str) -> Result<Option<String>, String> {
    match fs::read_to_string(dir.join(name)) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("{name}: {err}")),
    }
}

fn write(dir: &Path, grants: &AgentGrants) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let text = serde_json::to_string_pretty(grants).map_err(|err| err.to_string())? + "\n";
    nw_format::atomic_write_private(dir.join(FILE), text.as_bytes()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use aa_ipc::{resolve, GRANT_AREAS};
    use aa_mcp_server::{permissions_from_grants, IMMEDIATE_TOOLS, QUEUE_TOOLS};
    use AgentLevel::{Act, Off, Propose, Read};

    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let id = universe::new_ulid().unwrap();
            let dir = std::env::temp_dir().join(format!("aa-grants-{}-{id}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// A folder with these old files, and no `agent-grants.json`.
        fn old(panel: Option<&str>, mcp: Option<&str>) -> Self {
            let dir = Self::new();
            for (name, text) in [(OLD_PANEL, panel), (OLD_MCP, mcp)] {
                if let Some(text) = text {
                    fs::write(dir.0.join(name), text).unwrap();
                }
            }
            dir
        }

        fn text(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.0.join(name)).ok()
        }

        fn at(&self, surface: Surface, book: Option<&str>, area: &str) -> AgentLevel {
            let loaded = load(&self.0);
            resolve(
                loaded.grants.store(surface),
                surface,
                Some("u1"),
                book,
                area,
            )
        }

        fn panel(&self, area: &str) -> AgentLevel {
            self.at(Surface::Panel, None, area)
        }

        fn mcp(&self, area: &str) -> AgentLevel {
            self.at(Surface::Mcp, None, area)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const PANEL_ACT: &str = r#"{"application":{"Planning":"act"},"universes":{},"books":{}}"#;
    const PANEL_OFF: &str = r#"{"application":{"Planning":"off"}}"#;
    const MCP_WRITE: &str = r#"{"readOnly":false,"categories":{"Library":"write","Editing":"write","Compendium":"write","Inbox":"write","Jobs":"write","Metadata":"write","Remotes":"off","Planning":"act","Diagnostics":"write"}}"#;

    fn planning(level: AgentLevel) -> GrantStore {
        GrantStore {
            application: [("Planning".to_string(), level)].into(),
            ..GrantStore::default()
        }
    }

    #[test]
    fn neither_file_gives_the_defaults_and_writes_them() {
        let dir = Dir::old(None, None);
        assert_eq!(dir.panel("Planning"), Propose);
        assert_eq!(dir.panel("Editing"), Read);
        for area in GRANT_AREAS {
            assert_eq!(dir.mcp(area), Read, "{area}");
        }
        assert!(dir.text(FILE).is_some());
        assert!(dir.text(OLD_PANEL).is_none() && dir.text(OLD_MCP).is_none());
    }

    #[test]
    fn the_panel_file_alone_leaves_mcp_at_its_defaults() {
        let dir = Dir::old(Some(PANEL_OFF), None);
        assert_eq!(dir.panel("Planning"), Off);
        assert_eq!(dir.mcp("Planning"), Read);
        assert!(dir.text(FILE).is_some());
    }

    #[test]
    fn the_mcp_file_alone_leaves_the_panel_at_its_defaults() {
        let dir = Dir::old(None, Some(MCP_WRITE));
        assert_eq!(dir.panel("Planning"), Propose);
        for (area, want) in [
            ("Library", Propose),
            ("Compendium", Propose),
            ("Editing", Act),
            ("Jobs", Act),
            ("Inbox", Act),
            ("Metadata", Act),
            ("Planning", Act),
            ("Remotes", Off),
            // A group the file does not name, and one with no write tool.
            ("Export", Read),
            ("Diagnostics", Read),
        ] {
            assert_eq!(dir.mcp(area), want, "{area}");
        }
    }

    #[test]
    fn both_files_are_joined_and_kept() {
        let dir = Dir::old(Some(PANEL_ACT), Some(MCP_WRITE));
        assert_eq!(dir.panel("Planning"), Act);
        assert_eq!(dir.mcp("Remotes"), Off);
        save(&dir.0, Surface::Panel, planning(Read)).unwrap();
        save(&dir.0, Surface::Mcp, planning(Off)).unwrap();
        assert_eq!(dir.text(OLD_PANEL).as_deref(), Some(PANEL_ACT));
        assert_eq!(dir.text(OLD_MCP).as_deref(), Some(MCP_WRITE));
        // The new file wins from here on.
        assert_eq!(dir.panel("Planning"), Read);
        assert_eq!(dir.mcp("Planning"), Off);
    }

    /// Compendium at Act is only ever the writer's own choice (#414).
    #[test]
    fn no_old_setting_becomes_compendium_act() {
        let all = |word: &str| {
            GRANT_AREAS
                .iter()
                .map(|area| format!(r#""{area}":"{word}""#))
                .collect::<Vec<_>>()
                .join(",")
        };
        let panel = format!(r#"{{"application":{{{}}}}}"#, all("act"));
        let mcp = format!(
            r#"{{"readOnly":false,"categories":{{{0}}},"universes":{{"u1":{{{0}}}}},"books":{{"u1/b1":{{{0}}}}}}}"#,
            all("write")
        );
        for dir in [Dir::old(None, None), Dir::old(Some(&panel), Some(&mcp))] {
            for book in [None, Some("b1")] {
                assert!(dir.at(Surface::Panel, book, "Compendium") < Act);
                assert!(dir.at(Surface::Mcp, book, "Compendium") < Act);
            }
        }
    }

    #[test]
    fn a_damaged_old_file_turns_only_its_surface_off() {
        let dir = Dir::old(Some("{"), Some(MCP_WRITE));
        assert_eq!(dir.panel("Planning"), Off);
        assert_eq!(dir.panel("Compendium"), Off);
        assert_eq!(dir.mcp("Inbox"), Act);
        let loaded = load(&dir.0);
        assert!(loaded.problem(Surface::Panel).unwrap().contains(OLD_PANEL));
        assert!(loaded.problem(Surface::Mcp).is_none());
        // Nothing is written until the writer saves.
        assert!(dir.text(FILE).is_none());

        let dir = Dir::old(Some(PANEL_ACT), Some("not json"));
        assert_eq!(dir.panel("Planning"), Act);
        for area in GRANT_AREAS {
            assert_eq!(dir.mcp(area), Off, "{area}");
        }
        assert!(dir.text(FILE).is_none());
        save(&dir.0, Surface::Panel, planning(Propose)).unwrap();
        assert_eq!(dir.panel("Planning"), Propose);
        // The damaged half is now stored as off, not as the defaults.
        assert_eq!(dir.mcp("Library"), Off);
        assert_eq!(dir.text(OLD_MCP).as_deref(), Some("not json"));
    }

    #[test]
    fn read_only_caps_the_application_and_leaves_overrides() {
        let dir = Dir::old(
            None,
            Some(
                r#"{"readOnly":true,"categories":{"Editing":"write","Planning":"act","Inbox":"off"},"universes":{"u1":{"Editing":"write"}},"books":{"u1/b1":{"Planning":"act"}}}"#,
            ),
        );
        let loaded = load(&dir.0);
        let elsewhere = |area| resolve(&loaded.grants.mcp, Surface::Mcp, Some("u2"), None, area);
        assert_eq!(elsewhere("Editing"), Read);
        assert_eq!(elsewhere("Planning"), Read);
        assert_eq!(elsewhere("Inbox"), Off);
        assert_eq!(dir.mcp("Editing"), Act);
        assert_eq!(dir.at(Surface::Mcp, Some("b1"), "Planning"), Act);
        assert!(!dir.text(FILE).unwrap().contains("readOnly"));
    }

    #[test]
    fn an_unknown_group_in_the_old_mcp_file_is_ignored() {
        let dir = Dir::old(
            None,
            Some(r#"{"readOnly":false,"categories":{"Editing":"off","FutureArea":"later"}}"#),
        );
        assert_eq!(dir.mcp("Editing"), Off);
        assert_eq!(dir.mcp("Library"), Read);
        assert!(load(&dir.0).problem(Surface::Mcp).is_none());
    }

    #[test]
    fn a_hand_edited_level_is_never_wider_than_before() {
        // The old MCP reader refused act outside Planning, and still does.
        let dir = Dir::old(
            Some(r#"{"application":{"Editing":"act","Compendium":"act","Planning":"read"}}"#),
            Some(r#"{"readOnly":false,"categories":{"Editing":"act"}}"#),
        );
        assert_eq!(dir.mcp("Editing"), Off);
        assert_eq!(dir.mcp("Library"), Off);
        assert_eq!(dir.panel("Editing"), Read);
        assert_eq!(dir.panel("Compendium"), Propose);
        assert_eq!(dir.panel("Planning"), Read);

        let dir = Dir::new();
        fs::write(
            dir.0.join(FILE),
            r#"{"schemaVersion":1,"panel":{"application":{"Library":"act"}},"mcp":{"application":{"Library":"act","Inbox":"propose"}}}"#,
        )
        .unwrap();
        assert_eq!(dir.panel("Library"), Read);
        assert_eq!(dir.mcp("Library"), Propose);
        assert_eq!(dir.mcp("Inbox"), Read);
    }

    #[test]
    fn a_damaged_or_newer_file_turns_everything_off() {
        for text in [
            "",
            "{",
            r#"{"schemaVersion":2,"panel":{},"mcp":{}}"#,
            r#"{"schemaVersion":1,"panel":{}}"#,
            r#"{"schemaVersion":1,"panel":{},"mcp":{"application":{"Editing":"all"}}}"#,
            r#"{"schemaVersion":1,"panel":{},"mcp":{"books":{"b1":{"Editing":"off"}}}}"#,
        ] {
            // Wider old files must not come back when the new one is damaged.
            let dir = Dir::old(Some(PANEL_ACT), Some(MCP_WRITE));
            fs::write(dir.0.join(FILE), text).unwrap();
            for area in GRANT_AREAS {
                assert_eq!(dir.panel(area), Off, "{area}: {text}");
                assert_eq!(dir.mcp(area), Off, "{area}: {text}");
            }
            let loaded = load(&dir.0);
            let listed = permissions_from_grants(&loaded.grants.mcp);
            for tool in QUEUE_TOOLS.iter().chain(IMMEDIATE_TOOLS) {
                assert!(!listed.listed(tool), "{tool}: {text}");
            }
            assert_eq!(dir.text(FILE).as_deref(), Some(text), "a read changed it");

            let diag = Diag::new();
            loaded.warn(Surface::Panel, &diag);
            loaded.warn(Surface::Mcp, &diag);
            let lines = diag.snapshot().lines;
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert!(lines.iter().all(|line| line.contains(FILE)), "{lines:?}");

            // A save repairs its own half. The other stays off.
            save(&dir.0, Surface::Mcp, GrantStore::default()).unwrap();
            assert_eq!(dir.mcp("Library"), Read);
            assert_eq!(dir.panel("Planning"), Off);
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_damaged_not_missing() {
        let dir = Dir::old(Some(PANEL_ACT), None);
        fs::create_dir(dir.0.join(FILE)).unwrap();
        assert_eq!(dir.panel("Planning"), Off);
        assert_eq!(dir.mcp("Library"), Off);
    }

    #[test]
    fn an_unknown_area_is_ignored_and_kept() {
        let dir = Dir::new();
        fs::write(
            dir.0.join(FILE),
            r#"{"schemaVersion":1,"panel":{},"mcp":{"application":{"FutureArea":"act","Editing":"off"},"universes":{"u1":{"FutureArea":"off"}}}}"#,
        )
        .unwrap();
        assert_eq!(dir.mcp("Editing"), Off);
        let shown = known_areas(Surface::Mcp, &load(&dir.0).grants.mcp);
        assert_eq!(shown.application.len(), 1);
        assert!(shown.universes.is_empty());
        save(&dir.0, Surface::Mcp, planning(Read)).unwrap();
        let mcp = load(&dir.0).grants.mcp;
        assert_eq!(mcp.application.get("FutureArea"), Some(&Act));
        assert_eq!(mcp.application.get("Editing"), None);
        assert_eq!(mcp.universes["u1"].get("FutureArea"), Some(&Off));
    }

    #[test]
    fn two_threads_saving_different_surfaces_keep_both_changes() {
        let dir = Dir::new();
        // Each save must find the other surface's newest level, every round.
        for round in 0..50 {
            let level = [Off, Read, Propose, Act][round % 4];
            let start = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                for surface in [Surface::Panel, Surface::Mcp] {
                    let (dir, start) = (&dir.0, &start);
                    scope.spawn(move || {
                        start.wait();
                        save(dir, surface, planning(level)).unwrap();
                    });
                }
            });
            assert_eq!(dir.panel("Planning"), level);
            assert_eq!(dir.mcp("Planning"), level);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new();
        load(&dir.0);
        let mode = fs::metadata(dir.0.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
