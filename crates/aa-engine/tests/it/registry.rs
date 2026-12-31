//! The registry lists every command with a parameter schema and rejects bad calls.

use serde_json::json;

use crate::Harness;

#[test]
fn every_command_is_listed_with_its_parameters() {
    let registry = aa_engine::registry();
    assert!(registry.len() >= 200, "only {} commands", registry.len());
    let ids: Vec<&str> = registry.list().map(|c| c.id).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "command ids are unique");

    let write = registry.get("nwd_write").unwrap();
    let names: Vec<(&str, bool)> = write.params.iter().map(|p| (p.name, p.required)).collect();
    assert_eq!(
        names,
        vec![
            ("rel", true),
            ("contents", true),
            ("expectedHash", true),
            ("clearLock", false)
        ],
        "engine-supplied Engine and State parameters are not in the schema"
    );
    assert!(!write.background);
    assert!(registry.get("sync_run").unwrap().background);
    assert!(registry.get("spell_lint").unwrap().background);
    assert!(registry.get("interchange_export").unwrap().background);
    assert!(registry.get("epub_export").unwrap().background);
    // `async fn` commands run off the UI thread too.
    assert!(registry.get("settings_provider_test").unwrap().background);
    // `r#type` is sent as `type`.
    let compendium = registry.get("compendium_create").unwrap();
    assert!(compendium.params.iter().any(|p| p.name == "type"));

    for spec in registry.list() {
        for param in spec.params {
            assert!(
                param.name.chars().all(|c| c.is_ascii_alphanumeric()),
                "{}: {} is not a camelCase key",
                spec.id,
                param.name
            );
        }
    }
    let schema = serde_json::to_value(registry.get("universe_open").unwrap()).unwrap();
    assert_eq!(
        schema,
        json!({
            "id": "universe_open",
            "background": true,
            "params": [
                {"name": "id", "rustType": "String", "required": true},
                {"name": "clearLock", "rustType": "Option<bool>", "required": false}
            ]
        })
    );
}

#[test]
fn unknown_commands_and_bad_arguments_are_errors() {
    let h = Harness::new("registry");
    assert_eq!(h.fails("no_such_command", json!({})), "unknown-command");
    assert_eq!(h.fails("universe_create", json!({})), "invalid-args");
    assert_eq!(
        h.fails("universe_create", json!({"name": 7})),
        "invalid-args"
    );
    assert_eq!(h.fails("universe_current", json!(null)), "no-universe-open");
}

#[test]
fn links_go_to_the_host_and_only_external_https() {
    let h = Harness::new("links");
    // The headless host cannot open links; the engine refuses anything but outside https
    // before asking it.
    assert_eq!(
        h.fails("open_url", json!({"url": "http://example.com"})),
        "open-url"
    );
    assert_eq!(
        h.fails(
            "open_url",
            json!({"url": "https://github.com/login/device"})
        ),
        "open-url"
    );
}

#[test]
fn desktop_paths_are_the_identifier_under_the_platform_folders() {
    let paths = aa_engine::Paths::desktop(aa_engine::APP_ID);
    let config = paths.app_config_dir().unwrap();
    let data = paths.app_data_dir().unwrap();
    assert!(config.ends_with(aa_engine::APP_ID));
    assert!(data.ends_with(aa_engine::APP_ID));
    if cfg!(debug_assertions) {
        assert!(
            aa_engine::APP_ID.ends_with(".dev"),
            "a debug build never opens the installed app's folders"
        );
    }
}

#[test]
fn the_settings_file_stays_out_of_the_app_folders() {
    let h = Harness::new("settings-file");
    h.call(
        "contact_profile_set",
        json!({"profile": {"legalName": "Quill Tester"}}),
    );
    let inside = h.scratch.path().join("config/mine.json");
    let args = json!({"dest": inside, "contact": true});
    assert_eq!(h.fails("settings_file_export", args), "path");
    assert!(!inside.exists());
    let src = json!({"src": h.scratch.path().join("config/contact-profile.json")});
    assert_eq!(h.fails("settings_file_preview", src), "path");

    let dest = h.scratch.path().join("mine.json");
    let written = h.call(
        "settings_file_export",
        json!({"dest": dest, "contact": true}),
    );
    let preview = h.call("settings_file_preview", json!({"src": written}));
    assert_eq!(preview["changes"][0]["effect"], "same", "{preview}");
    let done = h.call(
        "settings_file_import",
        json!({"src": written, "hash": preview["hash"], "sections": ["contact"]}),
    );
    assert_eq!(done["applied"], json!([]));
}
