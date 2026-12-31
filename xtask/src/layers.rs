//! `cargo xtask layers`: the crate layering rules (#554, `docs/v1-design.md` § Engine-first
//! architecture).
//!
//! 1. A domain crate (a workspace member under `crates/`) never reaches a UI or windowing crate
//!    (Tauri, egui, eframe, winit, rfd, the webview), directly or through another dependency.
//!    Dev-dependencies are not counted: a test may drive a UI.
//! 2. An app crate (a workspace member under `apps/`) reaches disk, git, keys and the network only
//!    through `aa-engine`: it does not depend directly on an engine-only crate. The baseline of
//!    allowed exceptions is empty since #555 moved the desktop app onto `aa-engine`; an entry
//!    the app no longer needs fails too.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use serde_json::Value;

/// What the check enforces.
#[derive(Debug, Clone)]
pub struct Rules {
    /// Package names a domain crate must not reach.
    pub ui_exact: Vec<String>,
    /// Package-name prefixes a domain crate must not reach.
    pub ui_prefixes: Vec<String>,
    /// Workspace crates an app reaches only through `aa-engine`.
    pub engine_only: Vec<String>,
    /// `(app, crate)` direct edges allowed as exceptions. Empty since #555.
    pub app_baseline: Vec<(String, String)>,
}

/// Workspace crates that reach disk, git, keys, or the network. Apps use them through `aa-engine`.
const ENGINE_ONLY: &[&str] = &[
    "aa-agent",
    "aa-secrets",
    "attribution",
    "drive-backup",
    "git-sync",
    "github",
    "s3-backup",
    "universe",
];

/// The desktop app's allowed direct edges to engine-only crates. Empty since #555: the app
/// reaches them only through `aa-engine`. The check fails while a line is no longer needed.
const DESKTOP_BASELINE: &[&str] = &[];

impl Default for Rules {
    fn default() -> Self {
        let owned = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        Rules {
            ui_exact: owned(&[
                "eframe",
                "winit",
                "rfd",
                "wry",
                "tao",
                "webkit2gtk",
                "egui_kittest",
            ]),
            ui_prefixes: owned(&["tauri", "egui"]),
            engine_only: owned(ENGINE_ONLY),
            app_baseline: DESKTOP_BASELINE
                .iter()
                .map(|dep| ("authorassist".to_owned(), (*dep).to_owned()))
                .collect(),
        }
    }
}

impl Rules {
    fn is_ui(&self, name: &str) -> bool {
        self.ui_exact.iter().any(|n| n == name)
            || self
                .ui_prefixes
                .iter()
                .any(|p| name.starts_with(p.as_str()))
    }
}

/// Where a workspace member sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// `crates/`: engine and domain crates.
    Domain,
    /// `apps/`: shells over the engine.
    App,
    /// Anything else in the workspace (this crate).
    Tooling,
}

#[derive(Debug, Clone)]
struct Package {
    name: String,
    layer: Option<Layer>,
}

#[derive(Debug, Clone)]
struct Dep {
    id: String,
    /// A normal or build dependency, as opposed to dev-only.
    runtime: bool,
}

/// The resolved dependency graph from `cargo metadata --format-version 1`.
#[derive(Debug, Clone)]
pub struct Graph {
    packages: BTreeMap<String, Package>,
    deps: BTreeMap<String, Vec<Dep>>,
    members: Vec<String>,
}

impl Graph {
    /// Reads the graph from `cargo metadata` output. Members are placed in a layer by their
    /// manifest path relative to `workspace_root`.
    pub fn from_metadata(meta: &Value) -> Result<Graph, String> {
        let root = str_field(meta, "workspace_root")?;
        let root = root.trim_end_matches(['/', '\\']);
        let member_ids: Vec<String> = array_field(meta, "workspace_members")?
            .iter()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        let members: BTreeSet<&str> = member_ids.iter().map(String::as_str).collect();

        let mut packages = BTreeMap::new();
        for pkg in array_field(meta, "packages")? {
            let id = str_field(pkg, "id")?;
            let name = str_field(pkg, "name")?.to_owned();
            let layer = members.contains(id).then(|| {
                let manifest = str_field(pkg, "manifest_path")
                    .unwrap_or("")
                    .replace('\\', "/");
                let rel = manifest
                    .strip_prefix(&root.replace('\\', "/"))
                    .unwrap_or(&manifest)
                    .trim_start_matches('/');
                if rel.starts_with("crates/") {
                    Layer::Domain
                } else if rel.starts_with("apps/") {
                    Layer::App
                } else {
                    Layer::Tooling
                }
            });
            packages.insert(id.to_owned(), Package { name, layer });
        }

        let resolve = meta
            .get("resolve")
            .ok_or("cargo metadata has no `resolve` (was --no-deps passed?)")?;
        let mut deps = BTreeMap::new();
        for node in array_field(resolve, "nodes")? {
            let id = str_field(node, "id")?.to_owned();
            let mut list = Vec::new();
            for dep in array_field(node, "deps")? {
                let dep_id = str_field(dep, "pkg")?.to_owned();
                let kinds = dep
                    .get("dep_kinds")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                // An empty list is an older cargo; count it as a runtime edge.
                let runtime = kinds.is_empty()
                    || kinds
                        .iter()
                        .any(|k| k.get("kind").and_then(Value::as_str) != Some("dev"));
                list.push(Dep {
                    id: dep_id,
                    runtime,
                });
            }
            deps.insert(id, list);
        }
        Ok(Graph {
            packages,
            deps,
            members: member_ids,
        })
    }

    /// Workspace member names.
    pub fn members(&self) -> Vec<&str> {
        self.members
            .iter()
            .filter_map(|id| self.packages.get(id))
            .map(|p| p.name.as_str())
            .collect()
    }

    fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.packages.get(id).map_or(id, |p| p.name.as_str())
    }

    fn runtime_deps(&self, id: &str) -> impl Iterator<Item = &Dep> {
        self.deps
            .get(id)
            .into_iter()
            .flatten()
            .filter(|d| d.runtime)
    }
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// A domain crate reaches a UI crate; `path` runs from the domain crate to the UI crate.
    DomainReachesUi {
        krate: String,
        ui: String,
        path: Vec<String>,
    },
    /// An app depends directly on an engine-only crate.
    AppBypassesEngine { app: String, krate: String },
    /// A baseline entry the app no longer needs.
    StaleBaseline { app: String, krate: String },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::DomainReachesUi { krate, ui, path } => write!(
                f,
                "domain crate `{krate}` reaches UI crate `{ui}` ({}). Domain crates must not depend on UI, windowing or webview crates.",
                path.join(" -> ")
            ),
            Violation::AppBypassesEngine { app, krate } => write!(
                f,
                "app `{app}` depends directly on `{krate}`. Apps reach it only through `aa-engine`."
            ),
            Violation::StaleBaseline { app, krate } => write!(
                f,
                "app `{app}` no longer depends on `{krate}` directly: remove `{krate}` from the baseline in xtask/src/layers.rs."
            ),
        }
    }
}

/// Every violation of `rules` in `graph`, in a stable order.
pub fn check(graph: &Graph, rules: &Rules) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut members: Vec<(&str, &str, Layer)> = graph
        .members
        .iter()
        .filter_map(|id| {
            graph
                .packages
                .get(id)
                .and_then(|p| p.layer.map(|l| (id.as_str(), p.name.as_str(), l)))
        })
        .collect();
    members.sort_by(|a, b| a.1.cmp(b.1));

    for &(id, name, layer) in &members {
        if layer == Layer::Domain {
            out.extend(ui_reached(graph, rules, id, name));
        }
    }

    let mut used_baseline = BTreeSet::new();
    for &(id, app, layer) in &members {
        if layer != Layer::App {
            continue;
        }
        let direct: BTreeSet<&str> = graph.runtime_deps(id).map(|d| graph.name(&d.id)).collect();
        for krate in direct
            .iter()
            .filter(|k| rules.engine_only.iter().any(|e| e == *k))
        {
            let allowed = rules
                .app_baseline
                .iter()
                .any(|(a, k)| a == app && k == krate);
            if allowed {
                used_baseline.insert((app.to_owned(), (*krate).to_owned()));
            } else {
                out.push(Violation::AppBypassesEngine {
                    app: app.to_owned(),
                    krate: (*krate).to_owned(),
                });
            }
        }
    }
    for (app, krate) in &rules.app_baseline {
        if !used_baseline.contains(&(app.clone(), krate.clone())) {
            out.push(Violation::StaleBaseline {
                app: app.clone(),
                krate: krate.clone(),
            });
        }
    }
    out
}

/// The UI crates `start` reaches over runtime edges, each with its shortest path.
fn ui_reached(graph: &Graph, rules: &Rules, start: &str, start_name: &str) -> Vec<Violation> {
    let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
    let mut seen: BTreeSet<&str> = BTreeSet::from([start]);
    let mut queue = VecDeque::from([start]);
    let mut found = BTreeMap::new();
    while let Some(id) = queue.pop_front() {
        for dep in graph.runtime_deps(id) {
            let dep_id = dep.id.as_str();
            if !seen.insert(dep_id) {
                continue;
            }
            parent.insert(dep_id, id);
            let dep_name = graph.name(dep_id);
            if rules.is_ui(dep_name) {
                // Report the first UI crate on each path; what it pulls in adds nothing.
                found.entry(dep_name.to_owned()).or_insert(dep_id);
                continue;
            }
            queue.push_back(dep_id);
        }
    }
    found
        .into_iter()
        .map(|(ui, id)| {
            let mut path = vec![graph.name(id).to_owned()];
            let mut at = id;
            while let Some(&up) = parent.get(at) {
                path.push(graph.name(up).to_owned());
                at = up;
            }
            path.reverse();
            Violation::DomainReachesUi {
                krate: start_name.to_owned(),
                ui,
                path,
            }
        })
        .collect()
}

fn str_field<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("cargo metadata: missing string `{key}`"))
}

fn array_field<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>, String> {
    v.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("cargo metadata: missing array `{key}`"))
}
