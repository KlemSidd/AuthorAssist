//! Pin hash shared with the desktop registry. Description bytes, then canonical
//! JSON of `inputSchema`. Object keys are sorted so a reorder does not move
//! the pin.

use serde_json::Value;
use sha2::{Digest, Sha256};

pub fn pin_hash(description: &str, input_schema: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(description.as_bytes());
    hasher.update(canonical_json(input_schema).as_bytes());
    hex_encode(hasher.finalize().as_slice())
}

/// Compact JSON with object keys sorted. This is the encoding [`pin_hash`] uses.
pub fn canonical_json(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    let encoded = serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string());
                    format!("{encoded}:{}", canonical_json(&map[key]))
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".to_string()),
    }
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        10..=15 => char::from(b'a' + (nibble - 10)),
        _ => '0',
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(hex_digit(byte >> 4));
        out.push(hex_digit(byte & 0xf));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pin_hash_ignores_key_order_and_tracks_the_description() {
        let left = json!({"b": 1, "a": {"d": true, "c": "x"}});
        let right = json!({"a": {"c": "x", "d": true}, "b": 1});
        assert_eq!(pin_hash("lookup", &left), pin_hash("lookup", &right));
        assert_ne!(pin_hash("lookup", &left), pin_hash("lookup again", &left));
        assert_eq!(pin_hash("lookup", &left).len(), 64);
    }
}
