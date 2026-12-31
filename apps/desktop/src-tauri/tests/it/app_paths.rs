#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The engine resolves the same app folders as Tauri, so existing installs keep their
//! universes, settings, and keys (#555, `docs/v1-design.md` engine constraint 5).

#[test]
fn engine_folders_match_the_tauri_path_resolver() {
    use tauri::Manager;

    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().identifier = aa_engine::APP_ID.to_string();
    let app = tauri::test::mock_builder()
        .build(context)
        .expect("mock Tauri app");
    let tauri_paths = app.path();
    let engine = aa_engine::Paths::desktop(aa_engine::APP_ID);

    assert_eq!(
        engine.app_config_dir().unwrap(),
        tauri_paths.app_config_dir().unwrap()
    );
    assert_eq!(
        engine.app_data_dir().unwrap(),
        tauri_paths.app_data_dir().unwrap()
    );
    assert_eq!(
        engine.app_local_data_dir().unwrap(),
        tauri_paths.app_local_data_dir().unwrap()
    );
    assert_eq!(
        engine.app_log_dir().unwrap(),
        tauri_paths.app_log_dir().unwrap()
    );
}
