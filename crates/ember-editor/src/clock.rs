//! The wall clock as the Output panel stamps its lines (v0.4 D7.3):
//! `12:44:02`, in local time where the system says it (Unix), else UTC.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch, now.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// `secs` (since the epoch) as `HH:MM:SS` of the day, `offset` seconds
/// east of UTC.
pub fn hms(secs: i64, offset: i64) -> String {
    let day = (secs + offset).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, day % 3600 / 60, day % 60)
}

/// The local time's distance from UTC at `secs`, in seconds.
#[cfg(unix)]
pub fn local_offset(secs: i64) -> i64 {
    let t = secs as libc::time_t;
    // SAFETY: `localtime_r` writes only into `tm`, which we own, and
    // reads `t`; a zeroed `tm` is a valid value of the struct.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

#[cfg(not(unix))]
pub fn local_offset(_secs: i64) -> i64 {
    0
}

/// Now, as `HH:MM:SS` local time.
pub fn now_hms() -> String {
    let secs = now_secs();
    hms(secs, local_offset(secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_as_hours_minutes_seconds() {
        assert_eq!(hms(0, 0), "00:00:00");
        assert_eq!(hms(12 * 3600 + 44 * 60 + 2, 0), "12:44:02");
        assert_eq!(hms(23 * 3600, 2 * 3600), "01:00:00");
        assert_eq!(hms(3600, -2 * 3600), "23:00:00");
        assert_eq!(now_hms().len(), 8);
    }
}
