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

//! The Playwright IPC mock has to match `generate_handler!`.
//! The check itself lives in `apps/desktop/scripts/check-e2e-mock.mjs`
//! so `npm run check` and `cargo test` run the same script.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn e2e_mock_matches_the_handler() {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/check-e2e-mock.mjs");
    let status = Command::new("node")
        .arg(&script)
        .status()
        .unwrap_or_else(|err| panic!("node is required for the e2e mock check ({err})"));
    assert!(status.success(), "e2e mock check failed");
}
