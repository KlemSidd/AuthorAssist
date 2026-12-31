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

//! App-data book attribution (JSONL + span maps). Never writes the universe tree.

mod diff;
mod error;
mod spans;
mod store;

pub use diff::{llm_meta_for, LlmMeta};
pub use error::{Error, Result};
pub use spans::scalar_len;
pub use store::{body_hash, nwd_body, parse_book_nwd_rel, words_by_source, FileRef, Store};
