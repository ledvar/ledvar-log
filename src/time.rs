//! Timestamps and calendar math — RFC3339 UTC formatting and epoch/civil-date conversion, with no
//! date-library dependency (Howard Hinnant's civil-date algorithms).

/// Current time as epoch-millis (`0` if the clock is somehow before the Unix epoch).
pub(crate) fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Format epoch-millis as RFC3339 UTC with millisecond precision (no date dependency).
pub(crate) fn rfc3339_utc_millis(epoch_ms: i64) -> String {
    let tod = epoch_ms.div_euclid(1000).rem_euclid(86_400);
    let millis = epoch_ms.rem_euclid(1000);
    let (year, month, day) = civil_from_epoch(epoch_ms);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60,
    )
}

/// Whole days since the Unix epoch for an epoch-millis instant.
pub(crate) fn epoch_days(epoch_ms: i64) -> i64 {
    epoch_ms.div_euclid(1000).div_euclid(86_400)
}

/// Civil (Y, M, D) from epoch-millis — Howard Hinnant's civil-from-days.
pub(crate) fn civil_from_epoch(epoch_ms: i64) -> (i64, u32, u32) {
    let z = epoch_days(epoch_ms) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Epoch-days for a civil date — Hinnant's days_from_civil (inverse of [`civil_from_epoch`]).
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let (m, d) = (m as i64, d as i64);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_formats_known_instants() {
        assert_eq!(rfc3339_utc_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(rfc3339_utc_millis(1_780_968_225_678), "2026-06-09T01:23:45.678Z");
    }

    #[test]
    fn rfc3339_handles_leap_day_and_pre_epoch() {
        // Leap day is a real calendar edge the hand-rolled math must get right.
        let leap = days_from_civil(2024, 2, 29) * 86_400_000;
        assert_eq!(rfc3339_utc_millis(leap), "2024-02-29T00:00:00.000Z");
        // One millisecond before the epoch — exercises the negative div_euclid/rem_euclid handling.
        assert_eq!(rfc3339_utc_millis(-1), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn civil_and_days_round_trip() {
        // days_from_civil and civil_from_epoch must be exact inverses across leap days,
        // century boundaries, and pre-epoch dates.
        for (y, m, d) in [
            (1970, 1, 1),
            (2000, 2, 29),
            (2024, 2, 29),
            (2026, 6, 9),
            (1969, 12, 31),
            (1600, 1, 1),
        ] {
            let days = days_from_civil(y, m, d);
            assert_eq!(
                (y, m, d),
                civil_from_epoch(days * 86_400_000),
                "round-trip {y}-{m:02}-{d:02}"
            );
        }
    }

    #[test]
    fn extreme_timestamps_do_not_overflow_or_panic() {
        // Overflow-check builds (debug/test) panic on bad arithmetic — prove the formatting/calendar
        // math survives the whole i64 range a clock could ever hand `now_ms`.
        for ts in [i64::MIN, i64::MAX, i64::MIN + 1, i64::MAX - 1, -1, 0] {
            assert!(rfc3339_utc_millis(ts).ends_with('Z'), "ts={ts}");
            let _ = civil_from_epoch(ts);
        }
        // days_from_civil only ever sees a 4-digit year (parsed from a dated filename); check its bounds.
        let _ = days_from_civil(0, 1, 1);
        let _ = days_from_civil(9999, 12, 31);
    }
}
