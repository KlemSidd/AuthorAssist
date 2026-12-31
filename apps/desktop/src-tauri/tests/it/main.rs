//! All integration tests for this crate, as one binary. A file directly in
//! `tests/` is its own binary and links every dependency again. Put a new
//! test file in `tests/it/` and add it below.

mod app_data;
mod app_paths;
mod e2e_mock;
mod ipc_seam;
mod memory_budget;
mod shutdown_signal;
mod webview_boundary;
