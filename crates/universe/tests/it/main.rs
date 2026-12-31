//! All integration tests for this crate, as one binary. A file directly in
//! `tests/` is its own binary and links every dependency again. Put a new
//! test file in `tests/it/` and add it below.

mod collection_member;
mod compendium_import;
mod forms_fixture;
mod heading_one;
mod import_newlines;
mod import_order;
mod lock_lifecycle;
mod non_latin_names;
mod restore_symlink;
mod serial_perf;
mod typeset_idml;
mod typeset_pandoc;
mod typeset_word;
mod universe_fixture;
mod xml_controls;
