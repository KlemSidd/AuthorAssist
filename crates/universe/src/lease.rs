//! Cross-device `lease.json` at the replica root (committed, not gitignored).
//!
//! Empty or expired `until` means no holder. Git acquire is write + commit +
//! push (caller). A rejected push means you do not hold the lock. TTL is 8
//! hours. Quit tries to release; if that push fails the TTL expires the lease.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{Lease, LeaseStatus};
use nw_format::atomic_write_str;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::json::lease_to_canonical_json;

pub const LEASE_FILE: &str = "lease.json";
pub const TTL_SECS: u64 = 8 * 60 * 60;

pub fn empty() -> Lease {
    Lease {
        schema_version: 1,
        device_id: String::new(),
        name: String::new(),
        until: String::new(),
    }
}

pub fn holder(device_id: String, name: String, now_unix: u64) -> Lease {
    Lease {
        schema_version: 1,
        device_id,
        name,
        until: rfc3339_from_unix(now_unix.saturating_add(TTL_SECS)),
    }
}

pub fn save(root: impl AsRef<Path>, lease: &Lease) -> Result<()> {
    let text = lease_to_canonical_json(lease)?;
    atomic_write_str(root.as_ref().join(LEASE_FILE), &text)?;
    Ok(())
}

pub fn save_empty(root: impl AsRef<Path>) -> Result<()> {
    save(root, &empty())
}

pub fn load(root: impl AsRef<Path>) -> Result<Lease> {
    parse(&fs::read_to_string(root.as_ref().join(LEASE_FILE))?)
}

pub fn load_optional(root: impl AsRef<Path>) -> Result<Option<Lease>> {
    match fs::read_to_string(root.as_ref().join(LEASE_FILE)) {
        Ok(text) => Ok(Some(parse(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn parse(text: &str) -> Result<Lease> {
    let lease: Lease = serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))?;
    if lease.schema_version != 1 {
        return Err(Error::UnsupportedSchema(lease.schema_version));
    }
    Ok(lease)
}

pub fn is_held(lease: &Lease, now_rfc3339: &str) -> bool {
    let Some(until) = parse_rfc3339(lease.until.trim()) else {
        return false;
    };
    let Some(now) = parse_rfc3339(now_rfc3339.trim()) else {
        return false;
    };
    until > now
}

/// Parse an RFC3339 timestamp to Unix seconds. Anything else is not a time.
fn parse_rfc3339(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('T')?;
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: i64 = date.next()?.parse().ok()?;
    let day: i64 = date.next()?.parse().ok()?;
    if date.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (time, offset) = if let Some(time) = rest.strip_suffix('Z') {
        (time, 0)
    } else {
        let at = rest.rfind(['+', '-'])?;
        let (time, zone) = rest.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let zone = zone.get(1..)?;
        let (zh, zm) = zone.split_once(':')?;
        let hours: i64 = zh.parse().ok()?;
        let mins: i64 = zm.parse().ok()?;
        (time, sign * (hours * 3600 + mins * 60))
    };
    let time = time.split('.').next()?;
    let mut parts = time.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60 + second - offset)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn held_by_other(lease: &Lease, our_id: &str, now_rfc3339: &str) -> bool {
    is_held(lease, now_rfc3339) && !lease.device_id.is_empty() && lease.device_id != our_id
}

pub fn held_by_us(lease: &Lease, our_id: &str, now_rfc3339: &str) -> bool {
    is_held(lease, now_rfc3339) && lease.device_id == our_id
}

/// Refuse if another device holds an unexpired lease, unless `steal`.
pub fn check_acquire(
    remote: Option<&Lease>,
    our_id: &str,
    now_rfc3339: &str,
    steal: bool,
) -> Result<()> {
    let Some(lease) = remote else {
        return Ok(());
    };
    if steal || !held_by_other(lease, our_id, now_rfc3339) {
        return Ok(());
    }
    Err(Error::LeaseHeld {
        name: if lease.name.is_empty() {
            lease.device_id.clone()
        } else {
            lease.name.clone()
        },
        until: lease.until.clone(),
    })
}

pub fn status_for(lease: &Lease, our_id: &str, now_rfc3339: &str) -> Option<LeaseStatus> {
    if !is_held(lease, now_rfc3339) {
        return None;
    }
    Some(LeaseStatus {
        ours: lease.device_id == our_id,
        name: if lease.name.is_empty() {
            lease.device_id.clone()
        } else {
            lease.name.clone()
        },
        until: lease.until.clone(),
    })
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn rfc3339_from_unix(secs: u64) -> String {
    let stamp = nw_format::format_timestamp(secs);
    format!("{}T{}Z", &stamp[..10], &stamp[11..])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceFile {
    id: String,
    name: String,
}

/// Stable device id in app-data (not the replica / remotes).
pub fn load_or_create_device(app_config_dir: impl AsRef<Path>) -> Result<(String, String)> {
    let path: PathBuf = app_config_dir.as_ref().join("device.json");
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(file) = serde_json::from_str::<DeviceFile>(&text) {
            if !file.id.trim().is_empty() {
                let name = if file.name.trim().is_empty() {
                    crate::lock::hostname()
                } else {
                    file.name
                };
                return Ok((file.id, name));
            }
        }
    }
    let id = crate::id::new_ulid()?;
    let name = crate::lock::hostname();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = DeviceFile {
        id: id.clone(),
        name: name.clone(),
    };
    let mut text = serde_json::to_string_pretty(&file).map_err(|e| Error::Json(e.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    atomic_write_str(&path, &text)?;
    Ok((id, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_until_does_not_hold_the_lease() {
        let now = "2026-12-25T12:00:00Z";
        for until in ["never", "zzzz"] {
            let lease = Lease {
                schema_version: 1,
                device_id: "other".into(),
                name: "pixel".into(),
                until: until.into(),
            };
            let acquire = check_acquire(Some(&lease), "me", now, false);
            assert!(
                !matches!(acquire, Err(Error::LeaseHeld { .. })),
                "until={until:?} must not hold the lease forever: {acquire:?}"
            );
        }
    }

    #[test]
    fn empty_or_expired_until_is_free() {
        let now = "2026-09-04T18:00:00Z";
        let free = empty();
        assert!(!is_held(&free, now));
        assert!(!held_by_other(&free, "us", now));
        let expired = Lease {
            schema_version: 1,
            device_id: "other".into(),
            name: "pixel-9".into(),
            until: "2026-09-04T17:00:00Z".into(),
        };
        assert!(!is_held(&expired, now));
        check_acquire(Some(&expired), "us", now, false).unwrap();
    }

    #[test]
    fn unexpired_other_holder_is_refused_until_steal() {
        let now = "2026-09-04T18:00:00Z";
        let held = Lease {
            schema_version: 1,
            device_id: "other".into(),
            name: "pixel-9".into(),
            until: "2026-09-04T20:00:00Z".into(),
        };
        let err = check_acquire(Some(&held), "us", now, false).unwrap_err();
        assert!(matches!(err, Error::LeaseHeld { ref name, .. } if name == "pixel-9"));
        check_acquire(Some(&held), "us", now, true).unwrap();
        check_acquire(Some(&held), "other", now, false).unwrap();
    }

    #[test]
    fn holder_sets_ttl() {
        let lease = holder("dev".into(), "desk".into(), 1_000_000);
        assert_eq!(lease.until, rfc3339_from_unix(1_000_000 + TTL_SECS));
        assert!(is_held(&lease, &rfc3339_from_unix(1_000_000)));
        assert!(!is_held(
            &lease,
            &rfc3339_from_unix(1_000_000 + TTL_SECS + 1)
        ));
    }

    #[test]
    fn save_round_trip_canonical() {
        let dir = std::env::temp_dir().join(format!("aa-lease-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let lease = holder("01ABC".into(), "desk".into(), 1_700_000_000);
        save(&dir, &lease).unwrap();
        let text = fs::read_to_string(dir.join(LEASE_FILE)).unwrap();
        assert!(text.starts_with("{\n  \"schemaVersion\": 1,\n  \"deviceId\":"));
        assert!(text.ends_with('\n'));
        let got = load(&dir).unwrap();
        assert_eq!(got.device_id, "01ABC");
        let _ = fs::remove_dir_all(&dir);
    }
}
