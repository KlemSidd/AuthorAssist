use std::collections::HashMap;
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct Object {
    pub etag: String,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum PutCond {
    Unconditional,
    IfNoneMatch,
    IfMatch(String),
}

pub trait ObjectStore {
    fn get(&self, key: &str) -> Result<Option<Object>>;
    fn put(&self, key: &str, body: &[u8], cond: PutCond) -> Result<String>;
    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>>;
}

pub fn etag_for(body: &[u8]) -> String {
    let digest = Sha256::digest(body);
    format!(
        "\"{}\"",
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

#[derive(Default)]
pub struct MemoryStore {
    inner: Mutex<HashMap<String, Object>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

fn guard(
    inner: &Mutex<HashMap<String, Object>>,
) -> std::sync::MutexGuard<'_, HashMap<String, Object>> {
    inner.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl ObjectStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<Object>> {
        Ok(guard(&self.inner).get(key).cloned())
    }

    fn put(&self, key: &str, body: &[u8], cond: PutCond) -> Result<String> {
        let mut g = guard(&self.inner);
        match &cond {
            PutCond::Unconditional => {}
            PutCond::IfNoneMatch => {
                if g.contains_key(key) {
                    return Err(Error::Precondition);
                }
            }
            PutCond::IfMatch(want) => {
                let Some(cur) = g.get(key) else {
                    return Err(Error::Precondition);
                };
                if &cur.etag != want {
                    return Err(Error::Precondition);
                }
            }
        }
        let etag = etag_for(body);
        g.insert(
            key.to_string(),
            Object {
                etag: etag.clone(),
                body: body.to_vec(),
            },
        );
        Ok(etag)
    }

    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>> {
        let g = guard(&self.inner);
        let mut keys: Vec<String> = g
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect();
        keys.sort();
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn if_none_match_and_if_match() {
        let s = MemoryStore::new();
        s.put("a", b"one", PutCond::IfNoneMatch).unwrap();
        assert!(s.put("a", b"two", PutCond::IfNoneMatch).is_err());
        let etag = s.get("a").unwrap().unwrap().etag;
        s.put("a", b"two", PutCond::IfMatch(etag)).unwrap();
        assert_eq!(s.get("a").unwrap().unwrap().body, b"two");
        assert!(s
            .put("a", b"x", PutCond::IfMatch("\"nope\"".into()))
            .is_err());
    }
}
