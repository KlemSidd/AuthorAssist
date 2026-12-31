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

//! S3-compatible snapshot backup. Git remains canonical Sync.

mod archive;
mod error;
mod http;
mod keys;
mod lease;
mod snapshot;
mod store;

pub use archive::{extract_zip, write_zip, Manifest};
pub use error::{Error, Result};
pub use http::{S3Config, S3Http};
pub use keys::sanitize_prefix;
pub use lease::{acquire as acquire_lease, release as release_lease};
pub use snapshot::{
    backup, download, latest_snapshot, list_snapshots, list_universes, pack_zip, LatestPointer,
    SnapshotInfo, UniverseBackup, DEFAULT_ROOT,
};
pub use store::{MemoryStore, ObjectStore, PutCond};
