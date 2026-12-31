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

//! Google Drive snapshot backup. Git remains canonical Sync. Not Docs.

mod api;
mod error;
mod oauth;
mod pkce;
mod token;

pub use api::{
    download_zip, ensure_access, ensure_folder, group_universes, list_all_zips, list_zips,
    parse_snapshot_id, snapshot_name, upload_zip, DriveFile, DriveUniverse,
};
pub use error::{Error, Result};
pub use oauth::{client_id, exchange_code, start_auth, wait_for_code};
pub use pkce::{auth_url, challenge_s256, code_from_query, random_verifier};
pub use token::{DriveToken, FileTokenStore};
