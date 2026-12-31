use std::collections::HashSet;

/// 13 lowercase hex chars; 52-bit project handle. Case sensitive.
pub fn is_handle(value: &str) -> bool {
    value.len() == 13
        && value
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// 52-bit CSPRNG handle, unique against `existing`.
pub fn generate_handle(existing: &HashSet<String>) -> crate::error::Result<String> {
    for _ in 0..64 {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes)
            .map_err(|e| crate::error::Error::Xml(format!("getrandom failed: {e}")))?;
        let bits = u64::from_le_bytes(bytes) & ((1u64 << 52) - 1);
        let handle = format!("{bits:013x}");
        if is_handle(&handle) && !existing.contains(&handle) {
            return Ok(handle);
        }
    }
    Err(crate::error::Error::Xml("handle collision".into()))
}

/// UUID v4 for `project/@id`.
pub fn generate_project_id() -> crate::error::Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b)
        .map_err(|e| crate::error::Error::Xml(format!("getrandom failed: {e}")))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_thirteen_hex() {
        assert!(is_handle("a1b2c3d4e5f6a"));
        assert!(is_handle("bbbbbbbbbbbbb"));
        assert!(!is_handle("A1b2c3d4e5f6a"));
        assert!(!is_handle("short"));
        assert!(!is_handle("a1b2c3d4e5f6ag"));
        assert!(!is_handle("zzzzzzzzzzzzz"));
    }

    #[test]
    fn generated_handles_are_unique_hex() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..32 {
            let h = generate_handle(&seen).unwrap();
            assert!(is_handle(&h));
            assert!(seen.insert(h));
        }
    }

    #[test]
    fn project_id_looks_like_uuid() {
        let id = generate_project_id().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(id.chars().filter(|c| *c == '-').count(), 4);
    }
}
