//! Small time helpers shared by the WARP API client and the CLI.

use std::time::{SystemTime, UNIX_EPOCH};

/// Current Unix time in seconds.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Format a Unix timestamp as RFC 3339 UTC with millisecond precision,
/// e.g. `2026-12-23T09:00:00.000Z`. The Cloudflare WARP client sends its
/// `tos` timestamp in this format.
pub fn rfc3339_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let day_secs = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        year,
        month,
        day,
        day_secs / 3600,
        (day_secs % 3600) / 60,
        day_secs % 60
    )
}

/// Current time in the format expected by the WARP API.
pub fn rfc3339_now() -> String {
    rfc3339_from_unix(now_unix())
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_unix_epoch() {
        assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn formats_known_timestamp() {
        assert_eq!(rfc3339_from_unix(1_700_000_000), "2023-11-14T22:13:20.000Z");
        assert_eq!(rfc3339_from_unix(1_767_225_600), "2026-01-01T00:00:00.000Z");
        // Leap day.
        assert_eq!(rfc3339_from_unix(1_709_164_800), "2024-02-29T00:00:00.000Z");
    }

    #[test]
    fn now_is_reasonable() {
        // Later than 2024-01-01 and earlier than 2100.
        let now = now_unix();
        assert!(now > 1_704_067_200);
        assert!(now < 4_102_444_800);
    }
}
