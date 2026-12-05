use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::VaultError;

use super::storage_error;

pub(crate) fn utc_timestamp(database: &Connection, time: SystemTime) -> Result<String, VaultError> {
    let nanoseconds = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    };
    let seconds = i64::try_from(nanoseconds.div_euclid(1_000_000_000)).map_err(storage_error)?;
    let fraction = nanoseconds.rem_euclid(1_000_000_000);
    let date: String = database
        .query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%S', ?1, 'unixepoch')",
            [seconds],
            |row| row.get(0),
        )
        .map_err(storage_error)?;
    if date.len() != 19 {
        return Err(storage_error(io::Error::other(
            "host clock outside UTC timestamp range",
        )));
    }
    Ok(format!("{date}.{fraction:09}Z"))
}

// Planner timestamps are validated UTC strings. Compare every fractional digit,
// including when the stored offset spelling or precision differs from the clock's.
fn utc_parts(timestamp: &str) -> (&str, &str, &str) {
    let fraction = timestamp[19..]
        .strip_prefix('.')
        .and_then(|value| value.split(['Z', 'z', '+', '-']).next())
        .unwrap_or_default()
        .trim_end_matches('0');
    (&timestamp[..10], &timestamp[11..19], fraction)
}

pub(crate) fn compare_utc(left: &str, right: &str) -> std::cmp::Ordering {
    utc_parts(left).cmp(&utc_parts(right))
}
