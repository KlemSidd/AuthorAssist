//! ULID-shaped universe ids (26 Crockford characters).

use crate::error::{Error, Result};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn crockford_char(idx: usize) -> char {
    match CROCKFORD.get(idx).copied() {
        Some(byte) => char::from(byte),
        None => '0',
    }
}

pub fn new_ulid() -> Result<String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| Error::Rng(e.to_string()))?
        .as_millis() as u64;
    let mut entropy = [0u8; 10];
    getrandom::fill(&mut entropy).map_err(|e| Error::Rng(e.to_string()))?;
    Ok(encode_ulid(ms, &entropy))
}

fn encode_ulid(ms: u64, entropy: &[u8; 10]) -> String {
    let mut data = [0u8; 16];
    data[0] = ((ms >> 40) & 0xff) as u8;
    data[1] = ((ms >> 32) & 0xff) as u8;
    data[2] = ((ms >> 24) & 0xff) as u8;
    data[3] = ((ms >> 16) & 0xff) as u8;
    data[4] = ((ms >> 8) & 0xff) as u8;
    data[5] = (ms & 0xff) as u8;
    data[6..].copy_from_slice(entropy);

    let mut out = String::with_capacity(26);
    // 128 bits → 26 groups of 5 bits (last group padded).
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for byte in data {
        acc = (acc << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((acc >> bits) & 0x1f) as usize;
            out.push(crockford_char(idx));
        }
    }
    if bits > 0 {
        let idx = ((acc << (5 - bits)) & 0x1f) as usize;
        out.push(crockford_char(idx));
    }
    out
}

/// Folder name under the app-owned `universes/` directory. Create uses a ULID.
/// Import reuses `universe.json` `id` so a second import of the same world
/// lands on the existing replica instead of a fork.
pub fn replica_folder_name(id: &str) -> Result<&str> {
    if id.is_empty() || id.len() > 64 {
        return Err(Error::InvalidReplicaId);
    }
    if id == "." || id == ".." {
        return Err(Error::InvalidReplicaId);
    }
    if id
        .bytes()
        .any(|b| b == b'/' || b == b'\\' || b == b'\0' || b == b':')
    {
        return Err(Error::InvalidReplicaId);
    }
    if id.starts_with('.') {
        return Err(Error::InvalidReplicaId);
    }
    Ok(id)
}

pub fn slugify(name: &str) -> Result<String> {
    let mut out = String::new();
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if matches!(c, ' ' | '_' | '-' | '.') && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        && out
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    {
        return Ok(out);
    }
    // A title with visible text still needs a folder name that is safe on
    // every platform. Two different titles get two different names.
    if name.chars().any(|c| !c.is_whitespace()) {
        return Ok(fallback_slug(name));
    }
    Err(Error::InvalidName)
}

fn fallback_slug(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(name.trim().as_bytes());
    let mut hex = String::from("n-");
    for byte in hash.iter().take(6) {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulid_is_26_crockford() {
        let id = new_ulid().unwrap();
        assert_eq!(id.len(), 26);
        assert!(id.bytes().all(|b| CROCKFORD.contains(&b)));
    }

    #[test]
    fn slug_from_title() {
        assert_eq!(slugify("Ember Sea").unwrap(), "ember-sea");
        assert_eq!(slugify("01-the-wake").unwrap(), "01-the-wake");
        assert!(slugify("   ").is_err());
        let stars = slugify("***").unwrap();
        let cyrillic = slugify("Война и мир").unwrap();
        let japanese = slugify("東京").unwrap();
        assert_ne!(cyrillic, japanese);
        assert_ne!(stars, cyrillic);
        for slug in [stars, cyrillic, japanese] {
            assert!(slug
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')));
        }
    }

    #[test]
    fn replica_folder_rejects_traversal() {
        assert!(replica_folder_name("../etc").is_err());
        assert!(replica_folder_name("a/b").is_err());
        assert!(replica_folder_name("a\\b").is_err());
        assert!(replica_folder_name(".").is_err());
        assert!(replica_folder_name("..").is_err());
        assert!(replica_folder_name(".hidden").is_err());
        assert!(replica_folder_name("").is_err());
        let id = new_ulid().unwrap();
        assert_eq!(replica_folder_name(&id).unwrap(), id.as_str());
    }
}
