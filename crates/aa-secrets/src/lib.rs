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

//! Platform secret store.
//!
//! Desktop: OS keychain (`keyring`, service [`APP_ID`]) plus a 0600 JSON/blob
//! file under app data. Android: Android Keystore via JNI; **never** a
//! plaintext fallback file. Never the universe replica. The webview never
//! sees these blobs.

use std::fs;
use std::io;
use std::path::Path;

/// The installed app's identifier: Tauri bundle id, app-data folder name, and
/// keychain service.
pub const RELEASE_APP_ID: &str = "io.authorassist.desktop";

/// Debug builds' identifier. A writer who also develops AuthorAssist keeps
/// their universes, settings, and keys under [`RELEASE_APP_ID`]; a dev build
/// gets its own app-data folders and keychain entries and never opens those.
pub const DEV_APP_ID: &str = "io.authorassist.desktop.dev";

/// The identifier this build uses. Every crate in a build shares one profile,
/// so the app, its keychain entries, and the MCP bridge built with it agree.
/// Android keeps its package id in every build: its data is already
/// sandboxed per install.
pub const APP_ID: &str = if cfg!(all(debug_assertions, not(target_os = "android"))) {
    DEV_APP_ID
} else {
    RELEASE_APP_ID
};

#[cfg(all(not(target_os = "android"), feature = "no-os-keychain"))]
mod desktop {
    //! Test builds: the OS keychain is never read or written, so a test run
    //! cannot change the installed app's keys. The fallback file still works.
    use super::Result;

    pub fn put(_slot: &str, _blob: &str) -> Result<()> {
        Ok(())
    }

    pub fn get(_slot: &str) -> Result<Option<String>> {
        Ok(None)
    }

    pub fn delete(_slot: &str) -> Result<()> {
        Ok(())
    }
}

#[cfg(all(not(target_os = "android"), not(feature = "no-os-keychain")))]
mod desktop {
    use super::Result;

    const SERVICE: &str = super::APP_ID;

    pub fn put(slot: &str, blob: &str) -> Result<()> {
        if let Ok(entry) = keyring::Entry::new(SERVICE, slot) {
            let _ = entry.set_password(blob);
        }
        Ok(())
    }

    pub fn get(slot: &str) -> Result<Option<String>> {
        if let Ok(entry) = keyring::Entry::new(SERVICE, slot) {
            if let Ok(pw) = entry.get_password() {
                if !pw.is_empty() {
                    return Ok(Some(pw));
                }
            }
        }
        Ok(None)
    }

    pub fn delete(slot: &str) -> Result<()> {
        if let Ok(entry) = keyring::Entry::new(SERVICE, slot) {
            let _ = entry.delete_credential();
        }
        Ok(())
    }
}

#[cfg(all(target_os = "android", not(test)))]
#[path = "android_jni.rs"]
mod android_backend;

#[cfg(not(all(target_os = "android", not(test))))]
mod android_backend {
    use super::Result;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    thread_local! {
        static MEM: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
    }

    pub fn put(slot: &str, blob: &str) -> Result<()> {
        MEM.with(|m| {
            m.borrow_mut().insert(slot.to_string(), blob.to_string());
        });
        Ok(())
    }

    pub fn get(slot: &str) -> Result<Option<String>> {
        Ok(MEM.with(|m| m.borrow().get(slot).cloned()))
    }

    pub fn delete(slot: &str) -> Result<()> {
        MEM.with(|m| {
            m.borrow_mut().remove(slot);
        });
        Ok(())
    }

    #[cfg(test)]
    pub fn wipe() {
        MEM.with(|m| m.borrow_mut().clear());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Desktop,
    Android,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("credential is empty")]
    Empty,
    #[error("do not store $KEYCHAIN; paste the real credential")]
    Placeholder,
    #[error("credential store: {0}")]
    Platform(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn platform() -> Platform {
    if cfg!(target_os = "android") {
        Platform::Android
    } else {
        Platform::Desktop
    }
}

pub fn save(slot: &str, blob: &str, fallback: &Path) -> Result<()> {
    save_on(platform(), slot, blob, fallback)
}

pub fn load(slot: &str, fallback: &Path) -> Result<Option<String>> {
    load_on(platform(), slot, fallback)
}

pub fn clear(slot: &str, fallback: &Path) -> Result<()> {
    clear_on(platform(), slot, fallback)
}

pub fn save_on(platform: Platform, slot: &str, blob: &str, fallback: &Path) -> Result<()> {
    let blob = blob.trim();
    if blob.is_empty() {
        return Err(Error::Empty);
    }
    if blob == "$KEYCHAIN" {
        return Err(Error::Placeholder);
    }
    keystore_put(platform, slot, blob)?;
    match platform {
        Platform::Desktop => write_0600(fallback, blob),
        Platform::Android => {
            drop_leftover(fallback);
            Ok(())
        }
    }
}

pub fn load_on(platform: Platform, slot: &str, fallback: &Path) -> Result<Option<String>> {
    if let Some(blob) = keystore_get(platform, slot)? {
        if platform == Platform::Android {
            drop_leftover(fallback);
        }
        return Ok(Some(blob));
    }
    let Some(blob) = read_fallback(fallback)? else {
        return Ok(None);
    };
    if platform == Platform::Android {
        // One-shot migrate of a pre-Keystore plaintext leftover, then delete it.
        let _ = keystore_put(platform, slot, &blob);
        drop_leftover(fallback);
    }
    Ok(Some(blob))
}

pub fn clear_on(platform: Platform, slot: &str, fallback: &Path) -> Result<()> {
    keystore_delete(platform, slot)?;
    drop_leftover(fallback);
    Ok(())
}

fn keystore_put(platform: Platform, slot: &str, blob: &str) -> Result<()> {
    match platform {
        Platform::Android => android_backend::put(slot, blob),
        Platform::Desktop => desktop_put(slot, blob),
    }
}

fn keystore_get(platform: Platform, slot: &str) -> Result<Option<String>> {
    match platform {
        Platform::Android => android_backend::get(slot),
        Platform::Desktop => desktop_get(slot),
    }
}

fn keystore_delete(platform: Platform, slot: &str) -> Result<()> {
    match platform {
        Platform::Android => android_backend::delete(slot),
        Platform::Desktop => desktop_delete(slot),
    }
}

fn desktop_put(slot: &str, blob: &str) -> Result<()> {
    #[cfg(target_os = "android")]
    {
        let _ = (slot, blob);
        Err(Error::Platform(
            "desktop keychain is not available on Android".into(),
        ))
    }
    #[cfg(not(target_os = "android"))]
    {
        desktop::put(slot, blob)
    }
}

fn desktop_get(slot: &str) -> Result<Option<String>> {
    #[cfg(target_os = "android")]
    {
        let _ = slot;
        Ok(None)
    }
    #[cfg(not(target_os = "android"))]
    {
        desktop::get(slot)
    }
}

fn desktop_delete(slot: &str) -> Result<()> {
    #[cfg(target_os = "android")]
    {
        let _ = slot;
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        desktop::delete(slot)
    }
}

fn write_0600(path: &Path, blob: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Created 0600 before any byte is written, then renamed into place.
    nw_format::atomic_write_private(path, blob.as_bytes())?;
    Ok(())
}

fn read_fallback(path: &Path) -> Result<Option<String>> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    let text = text.trim();
    if text.is_empty() || text == "$KEYCHAIN" {
        Ok(None)
    } else {
        Ok(Some(text.to_string()))
    }
}

fn drop_leftover(path: &Path) {
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-secrets-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn desktop_file_fallback_is_0600() {
        let dir = tmp();
        let path = dir.join("xai-api-key.json");
        let slot = format!("xai-api-key-desktop-{}", std::process::id());
        save_on(Platform::Desktop, &slot, "xai-test-key", &path).unwrap();
        assert_eq!(
            load_on(Platform::Desktop, &slot, &path).unwrap().as_deref(),
            Some("xai-test-key")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("xai-test-key"));
        clear_on(Platform::Desktop, &slot, &path).unwrap();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_does_not_write_plaintext_or_replica_file() {
        let dir = tmp();
        let replica = dir.join("universes").join("u1");
        fs::create_dir_all(replica.join("books")).unwrap();
        let fallback = replica.join("xai-api-key.json");
        let slot = format!("xai-api-key-android-{}", std::process::id());
        save_on(Platform::Android, &slot, "xai-android-secret", &fallback).unwrap();
        assert!(
            !fallback.exists(),
            "Android must not persist a plaintext secret file"
        );
        assert!(
            !replica.join("xai-api-key.json").exists(),
            "secret must not land in the replica tree"
        );
        let world = fs::read_dir(&replica)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                fs::read_to_string(e.path())
                    .map(|t| t.contains("xai-android-secret"))
                    .unwrap_or(false)
            });
        assert!(!world);
        assert_eq!(
            load_on(Platform::Android, &slot, &fallback)
                .unwrap()
                .as_deref(),
            Some("xai-android-secret")
        );
        clear_on(Platform::Android, &slot, &fallback).unwrap();
        assert!(load_on(Platform::Android, &slot, &fallback)
            .unwrap()
            .is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_migrates_then_deletes_leftover_plaintext() {
        let dir = tmp();
        let path = dir.join("github-token.json");
        fs::write(&path, "gho_leftover").unwrap();
        let slot = format!("github-token-mig-{}", std::process::id());
        let got = load_on(Platform::Android, &slot, &path).unwrap();
        assert_eq!(got.as_deref(), Some("gho_leftover"));
        assert!(
            !path.exists(),
            "leftover plaintext must be deleted after Keystore migrate"
        );
        assert_eq!(
            load_on(Platform::Android, &slot, &path).unwrap().as_deref(),
            Some("gho_leftover")
        );
        clear_on(Platform::Android, &slot, &path).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_missing_after_wipe_is_none_not_plaintext() {
        let dir = tmp();
        let path = dir.join("s3-keys.json");
        let slot = format!("s3-wipe-{}", std::process::id());
        save_on(Platform::Android, &slot, "s3cret", &path).unwrap();
        assert!(!path.exists());
        android_backend::wipe();
        assert!(
            load_on(Platform::Android, &slot, &path).unwrap().is_none(),
            "wiped Keystore must not hang or resurrect plaintext"
        );
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_id_is_the_bundle_identifier() {
        let conf = fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/desktop/src-tauri/tauri.conf.json"
        ))
        .unwrap();
        assert!(conf.contains(&format!("\"identifier\": \"{RELEASE_APP_ID}\"")));
    }

    #[test]
    fn debug_builds_never_use_the_installed_apps_data_or_keys() {
        assert_ne!(DEV_APP_ID, RELEASE_APP_ID);
        if cfg!(all(debug_assertions, not(target_os = "android"))) {
            assert_eq!(APP_ID, DEV_APP_ID);
        } else {
            assert_eq!(APP_ID, RELEASE_APP_ID);
        }
    }

    #[test]
    fn rejects_empty_and_keychain_placeholder() {
        let dir = tmp();
        let path = dir.join("x.json");
        assert!(matches!(
            save_on(Platform::Desktop, "slot", "", &path),
            Err(Error::Empty)
        ));
        assert!(matches!(
            save_on(Platform::Android, "slot", "$KEYCHAIN", &path),
            Err(Error::Placeholder)
        ));
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_jni_source_uses_keystore_helper() {
        let src = include_str!("android_jni.rs");
        assert!(src.contains("io/authorassist/desktop/SecretStore"));
        assert!(src.contains("AndroidKeyStore") || src.contains("SecretStore"));
        let kt = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/desktop/src-tauri/gen/android/app/src/main/java/io/authorassist/desktop/SecretStore.kt"
        ));
        assert!(kt.contains("AndroidKeyStore"));
        assert!(kt.contains("AES/GCM/NoPadding"));
        assert!(!kt.contains("MODE_WORLD_READABLE"));
    }
}
