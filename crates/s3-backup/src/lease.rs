use aa_ipc::Lease;

use crate::error::{Error, Result};
use crate::keys::lease_key;
use crate::store::{ObjectStore, PutCond};

pub fn get_lease(store: &impl ObjectStore, prefix: &str) -> Result<Option<(Lease, String)>> {
    let Some(obj) = store.get(&lease_key(prefix))? else {
        return Ok(None);
    };
    let lease: Lease = serde_json::from_str(&String::from_utf8_lossy(&obj.body))
        .map_err(|e| Error::Json(e.to_string()))?;
    Ok(Some((lease, obj.etag)))
}

pub fn put_lease(
    store: &impl ObjectStore,
    prefix: &str,
    lease: &Lease,
    cond: PutCond,
) -> Result<String> {
    let mut text = serde_json::to_string_pretty(lease).map_err(|e| Error::Json(e.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    store.put(&lease_key(prefix), text.as_bytes(), cond)
}

/// Git remains the live editing lock. This S3 object only serializes backup/restore.
pub fn acquire(
    store: &impl ObjectStore,
    prefix: &str,
    ours: &Lease,
    our_id: &str,
    now: &str,
    steal: bool,
) -> Result<()> {
    let current = get_lease(store, prefix)?;
    if let Some((lease, _)) = &current {
        if !steal {
            let until = lease.until.trim();
            let held = !until.is_empty() && until > now && lease.device_id != our_id;
            if held {
                return Err(Error::LeaseHeld {
                    name: if lease.name.is_empty() {
                        lease.device_id.clone()
                    } else {
                        lease.name.clone()
                    },
                    until: lease.until.clone(),
                });
            }
        }
    }
    let cond = match &current {
        None => PutCond::IfNoneMatch,
        Some((_, etag)) => PutCond::IfMatch(etag.clone()),
    };
    put_lease(store, prefix, ours, cond)?;
    Ok(())
}

pub fn release(store: &impl ObjectStore, prefix: &str, our_id: &str, now: &str) -> Result<()> {
    let Some((lease, etag)) = get_lease(store, prefix)? else {
        return Ok(());
    };
    let until = lease.until.trim();
    let ours = !until.is_empty() && until > now && lease.device_id == our_id;
    if !ours {
        return Ok(());
    }
    let empty = Lease {
        schema_version: 1,
        device_id: String::new(),
        name: String::new(),
        until: String::new(),
    };
    let _ = put_lease(store, prefix, &empty, PutCond::IfMatch(etag));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemoryStore;

    fn ours(id: &str, until: &str) -> Lease {
        Lease {
            schema_version: 1,
            device_id: id.into(),
            name: "laptop".into(),
            until: until.into(),
        }
    }

    #[test]
    fn acquire_reject_steal() {
        let s = MemoryStore::new();
        acquire(
            &s,
            "p",
            &ours("a", "2026-09-10T18:00:00Z"),
            "a",
            "2026-09-10T12:00:00Z",
            false,
        )
        .unwrap();
        let err = acquire(
            &s,
            "p",
            &ours("b", "2026-09-10T18:00:00Z"),
            "b",
            "2026-09-10T12:00:00Z",
            false,
        )
        .unwrap_err();
        assert!(matches!(err, Error::LeaseHeld { .. }));
        acquire(
            &s,
            "p",
            &ours("b", "2026-09-10T20:00:00Z"),
            "b",
            "2026-09-10T12:00:00Z",
            true,
        )
        .unwrap();
        let (got, _) = get_lease(&s, "p").unwrap().unwrap();
        assert_eq!(got.device_id, "b");
        acquire(
            &s,
            "p",
            &ours("b", "2026-09-11T00:00:00Z"),
            "b",
            "2026-09-10T21:00:00Z",
            false,
        )
        .unwrap();
    }
}
