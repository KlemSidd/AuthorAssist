//! FileFormatSpec 1.5 `timeStamp` format: `YYYY-MM-DD HH:MM:SS` (space, not `T`).

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_timestamp(secs)
}

pub fn format_timestamp(unix_secs: u64) -> String {
    let (y, mo, d, hh, mm, ss) = civil_utc(unix_secs as i64);
    format!("{y:04}-{mo:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
}

/// Unix time → UTC civil date (Howard Hinnant).
fn civil_utc(unix: i64) -> (i32, u32, u32, u32, u32, u32) {
    let z = unix.div_euclid(86_400);
    let rem = unix.rem_euclid(86_400) as u32;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i32 + era as i32 * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hh, mm, ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00:00");
    }

    #[test]
    fn known_utc() {
        // 2023-11-14 22:13:20 UTC
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13:20");
    }

    #[test]
    fn spec_example_shape() {
        let s = format_timestamp(1_667_666_811);
        assert_eq!(s.chars().nth(10), Some(' '));
        assert!(!s.contains('T'));
        assert_eq!(s.len(), 19);
    }
}
