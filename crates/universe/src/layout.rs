//! Create the universe directory tree.

use std::fs;
use std::path::Path;

use nw_format::atomic_write_str;

use crate::error::Result;
use crate::gitignore::GITIGNORE;

pub const COMPENDIUM_FOLDERS: &[&str] = &[
    "compendium/characters",
    "compendium/locations",
    "compendium/objects",
    "compendium/lore",
    "compendium/custom",
];

pub fn create_dirs(root: impl AsRef<Path>) -> Result<()> {
    let root = root.as_ref();
    for rel in [
        "compendium",
        "books",
        "chats",
        "chats/imported",
        "chats/scratch",
        "patches",
        "patches/pending",
        "patches/accepted",
        "patches/rejected",
        ".authorassist",
    ]
    .into_iter()
    .chain(COMPENDIUM_FOLDERS.iter().copied())
    {
        fs::create_dir_all(root.join(rel))?;
    }
    for rel in [
        "books/.gitkeep",
        "compendium/characters/.gitkeep",
        "compendium/locations/.gitkeep",
        "compendium/objects/.gitkeep",
        "compendium/lore/.gitkeep",
        "compendium/custom/.gitkeep",
        "chats/imported/.gitkeep",
        "patches/pending/.gitkeep",
        "patches/accepted/.gitkeep",
        "patches/rejected/.gitkeep",
    ] {
        let p = root.join(rel);
        if !p.exists() {
            atomic_write_str(p, "\n")?;
        }
    }
    let log = root.join("patches/log.jsonl");
    if !log.exists() {
        atomic_write_str(log, "")?;
    }
    Ok(())
}

pub fn write_gitignore(root: impl AsRef<Path>) -> Result<()> {
    atomic_write_str(root.as_ref().join(".gitignore"), GITIGNORE)?;
    Ok(())
}

/// Older universes ignored every `meta/` and `cache/` folder, including a book
/// whose slug is `cache` or `meta`. Narrow those two lines in place.
pub fn upgrade_gitignore(root: impl AsRef<Path>) -> Result<()> {
    let path = root.as_ref().join(".gitignore");
    let Ok(text) = fs::read_to_string(&path) else {
        return write_gitignore(root);
    };
    let upgraded = text
        .replace("**/meta/\n", "books/*/meta/\n")
        .replace("**/cache/\n", "books/*/cache/\n");
    if upgraded != text {
        atomic_write_str(path, &upgraded)?;
    }
    Ok(())
}
