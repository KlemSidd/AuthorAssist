//! `cargo xtask layers` on small synthetic graphs shaped like `cargo metadata` output.

use serde_json::{json, Value};
use xtask::layers::{check, Graph, Rules, Violation};

/// A graph with workspace members `(name, dir)` under `/ws`, outside crates `externals`, and
/// edges `(from, to, kind)` where kind is `None` (normal), `Some("dev")` or `Some("build")`.
fn graph(
    members: &[(&str, &str)],
    externals: &[&str],
    edges: &[(&str, &str, Option<&str>)],
) -> Result<Graph, String> {
    let mut packages: Vec<Value> = members
        .iter()
        .map(|(name, dir)| json!({"id": name, "name": name, "manifest_path": format!("/ws/{dir}/Cargo.toml")}))
        .collect();
    packages.extend(
        externals
            .iter()
            .map(|name| json!({"id": name, "name": name, "manifest_path": format!("/registry/{name}/Cargo.toml")})),
    );
    let mut ids: Vec<&str> = members.iter().map(|(n, _)| *n).collect();
    ids.extend(externals);
    let nodes: Vec<Value> = ids
        .iter()
        .map(|id| {
            let deps: Vec<Value> = edges
                .iter()
                .filter(|(from, _, _)| from == id)
                .map(|(_, to, kind)| json!({"pkg": to, "dep_kinds": [{"kind": kind, "target": null}]}))
                .collect();
            json!({"id": id, "deps": deps})
        })
        .collect();
    let meta = json!({
        "workspace_root": "/ws",
        "workspace_members": members.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        "packages": packages,
        "resolve": {"nodes": nodes},
    });
    Graph::from_metadata(&meta)
}

/// Rules with no baseline, so tests state the app edges they allow.
fn rules() -> Rules {
    Rules {
        app_baseline: Vec::new(),
        ..Rules::default()
    }
}

const WS: &[(&str, &str)] = &[
    ("universe", "crates/universe"),
    ("aa-engine", "crates/aa-engine"),
    ("authorassist", "apps/desktop/src-tauri"),
];

#[test]
fn a_domain_crate_that_reaches_a_ui_crate_fails_with_the_path() -> Result<(), String> {
    // universe -> some-helper -> egui-winit: indirect, through a crates.io crate.
    let g = graph(
        WS,
        &["some-helper", "egui-winit"],
        &[
            ("universe", "some-helper", None),
            ("some-helper", "egui-winit", None),
            ("aa-engine", "universe", None),
            ("authorassist", "aa-engine", None),
        ],
    )?;
    let found = check(&g, &rules());
    assert!(found.iter().any(|v| matches!(v,
        Violation::DomainReachesUi { krate, ui, path }
            if krate == "universe" && ui == "egui-winit" && path.first().map(String::as_str) == Some("universe") && path.contains(&"some-helper".to_owned())
    )));
    // aa-engine reaches it through universe, and is reported too.
    assert!(found
        .iter()
        .any(|v| matches!(v, Violation::DomainReachesUi { krate, .. } if krate == "aa-engine")));
    Ok(())
}

#[test]
fn ui_dev_dependencies_and_app_ui_dependencies_pass() -> Result<(), String> {
    let g = graph(
        WS,
        &["egui_kittest", "tauri"],
        &[
            ("universe", "egui_kittest", Some("dev")),
            ("aa-engine", "universe", None),
            ("authorassist", "aa-engine", None),
            ("authorassist", "tauri", None),
        ],
    )?;
    assert_eq!(check(&g, &rules()), Vec::new());
    Ok(())
}

#[test]
fn an_app_that_skips_the_engine_fails_unless_the_baseline_allows_it() -> Result<(), String> {
    let edges = [
        ("authorassist", "universe", None),
        ("authorassist", "aa-engine", None),
    ];
    let g = graph(WS, &[], &edges)?;
    assert_eq!(
        check(&g, &rules()),
        vec![Violation::AppBypassesEngine {
            app: "authorassist".into(),
            krate: "universe".into()
        }]
    );

    let allowed = Rules {
        app_baseline: vec![("authorassist".into(), "universe".into())],
        ..Rules::default()
    };
    assert_eq!(check(&g, &allowed), Vec::new());
    Ok(())
}

#[test]
fn a_baseline_entry_the_app_no_longer_needs_fails() -> Result<(), String> {
    let g = graph(WS, &[], &[("authorassist", "aa-engine", None)])?;
    let stale = Rules {
        app_baseline: vec![("authorassist".into(), "universe".into())],
        ..Rules::default()
    };
    assert_eq!(
        check(&g, &stale),
        vec![Violation::StaleBaseline {
            app: "authorassist".into(),
            krate: "universe".into()
        }]
    );
    Ok(())
}
