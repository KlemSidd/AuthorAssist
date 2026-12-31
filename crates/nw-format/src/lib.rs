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

//! FileFormatSpec 1.5 nwx/nwd reader/writer.
//!
//! `nwProject.nwx` is patched in place (slice-preserving). There is no
//! `nwx_write_tree` JSON replacement of the file.

mod atomic;
mod count;
mod create;
mod error;
mod handle;
mod lock;
mod merge;
mod nwd;
mod nwx;
mod project;
mod stamp;
mod toc;
mod xml_store;

pub use atomic::{atomic_write, atomic_write_private, atomic_write_str};
pub use count::{count_text, first_heading, heading_prefix, word_starts, TextCounts};
pub use create::{
    new_book, new_holdings, NewBook, NewBookFiles, NewHoldingsFiles, SeedLayout, SeedRole,
};
pub use error::{Error, Result};
pub use handle::{generate_handle, generate_project_id, is_handle};
pub use lock::ProjectLock;
pub use merge::{
    attach_unreachable_items, merge_outline, tree_reaches_root, OutlineMerge, OutlineStop,
};
pub use nwd::{one_line_name, scan_content, unix_newlines, NwdDocument, RecoveryHeader};
pub use nwx::{
    app_version, format_item_xml, recompute_content_totals, ContentTotals, ItemClass, ItemLayout,
    ItemMeta, ItemSpec, ItemType, NwxItem, NwxTree, ProjectMeta, FILE_REVISION, FILE_VERSION,
    HEX_VERSION,
};
pub use project::{stay_in_project, NwProject, CONTENT_DIR, LOCK_FILE, PROJECT_FILE, TOC_FILE};
pub use stamp::{format_timestamp, now_timestamp};
pub use toc::{format_toc, parse_toc, TocEntry};
pub use xml_store::{extract_balanced, extract_item, xml_escape};
