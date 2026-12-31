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

//! The UI command list has to match `generate_handler!`.
//! The check itself lives in `apps/desktop/scripts/check-ipc-seam.mjs`
//! so `npm run check` and `cargo test` run the same script.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn ui_commands_are_registered() {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/check-ipc-seam.mjs");
    let status = Command::new("node")
        .arg(&script)
        .status()
        .unwrap_or_else(|err| panic!("node is required for the IPC seam check ({err})"));
    assert!(status.success(), "IPC seam check failed");
}
