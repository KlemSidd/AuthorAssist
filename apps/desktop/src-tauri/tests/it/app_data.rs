#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

//! Every app-data file the code names has a row in docs/data-inventory.md.
//! The check itself lives in `apps/desktop/scripts/check-app-data.mjs`
//! so `npm run check` and `cargo test` run the same script.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn every_app_data_file_is_inventoried() {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/check-app-data.mjs");
    let status = Command::new("node")
        .arg(&script)
        .status()
        .unwrap_or_else(|err| panic!("node is required for the app data check ({err})"));
    assert!(status.success(), "app data check failed");
}
