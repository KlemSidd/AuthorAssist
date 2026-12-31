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

//! Manuscript memory ratchet.
//! The check itself lives in `apps/desktop/scripts/check-memory-budget.mjs`
//! so `npm run check` and `cargo test` run the same script. It is part of
//! the existing test job, not a separate CI job.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn manuscript_memory_budget_holds() {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/check-memory-budget.mjs");
    let status = Command::new("node")
        .arg(&script)
        .status()
        .unwrap_or_else(|err| panic!("node is required for the memory budget check ({err})"));
    assert!(status.success(), "memory budget check failed");
}
