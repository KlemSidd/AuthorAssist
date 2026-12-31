//! All integration tests for this crate, as one binary. A file directly in
//! `tests/` is its own binary and links every dependency again. Put a new
//! test file in `tests/it/` and add it below.

mod book_scope;
mod compendium_surface;
mod exchange_surface;
mod host_gate;
mod jobs_surface;
mod library_surface;
mod metadata_surface;
mod planning_surface;
mod propose_grants;
mod publish_surface;
mod read_surface;
mod remote_surface;
mod story_surface;
