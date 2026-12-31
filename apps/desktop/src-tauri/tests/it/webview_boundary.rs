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

//! The webview, window capabilities, and propose tools stay inside the
//! host boundary. The check lives in `apps/desktop/scripts/check-webview-boundary.mjs`
//! so `npm run check` and `cargo test` run the same script.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn webview_capability_and_work_json_boundaries_hold() {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/check-webview-boundary.mjs");
    let status = Command::new("node")
        .arg(&script)
        .status()
        .unwrap_or_else(|err| panic!("node is required for the webview boundary check ({err})"));
    assert!(status.success(), "webview boundary check failed");
}
