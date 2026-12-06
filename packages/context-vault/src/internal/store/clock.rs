use std::{env, time::SystemTime};

use rusqlite::{Connection, params};

use super::vault_error;
use crate::{VaultError, VaultErrorKind, dispatch::arguments::is_utc_timestamp};

/// A canonical UTC instant without the trailing Z, so text ordering works
/// across whole seconds and fractional seconds of any precision.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct UtcInstant(String);

impl UtcInstant {
    pub(super) fn parse(timestamp: &str) -> Option<Self> {
        if !is_utc_timestamp(timestamp) {
            return None;
        }
        let utc = timestamp
            .strip_suffix(['Z', 'z'])
            .or_else(|| timestamp.strip_suffix("+00:00"))?;
        let (seconds, fraction) = utc.split_once('.').unwrap_or((utc, ""));
        Some(Self::from_parts(seconds.to_ascii_uppercase(), fraction))
    }

    pub(super) fn now(tx: &Connection) -> Result<Self, VaultError> {
        match env::var("CV_TEST_NOW") {
            Ok(now) => Self::parse(&now).ok_or_else(|| {
                vault_error(
                    VaultErrorKind::Other,
                    "CV_TEST_NOW must be an RFC 3339 UTC instant",
                )
            }),
            Err(env::VarError::NotPresent) => {
                let now = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_err(|error| vault_error(VaultErrorKind::Other, error))?;
                let unix_seconds = i64::try_from(now.as_secs())
                    .map_err(|error| vault_error(VaultErrorKind::Other, error))?;
                let seconds = tx.query_row(
                    "SELECT strftime('%Y-%m-%dT%H:%M:%S', ?1, 'unixepoch')",
                    [unix_seconds],
                    |row| row.get(0),
                )?;
                Ok(Self::from_parts(
                    seconds,
                    &format!("{:09}", now.subsec_nanos()),
                ))
            }
            Err(error) => Err(vault_error(VaultErrorKind::Other, error)),
        }
    }

    pub(super) fn after_seconds(&self, tx: &Connection, seconds: i64) -> Result<Self, VaultError> {
        let (whole, fraction) = self.0.split_once('.').unwrap_or((&self.0, ""));
        // SQLite accepts seconds 00 through 59. In a positive lease starting
        // during a leap second, the first elapsed second reaches the next minute.
        let adjusted;
        let whole = if let Some(minute) = whole.strip_suffix(":60") {
            adjusted = format!("{minute}:59");
            &adjusted
        } else {
            whole
        };
        let expires = tx.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%S', ?1, ?2)",
            params![whole, format!("{seconds} seconds")],
            |row| row.get(0),
        )?;
        Ok(Self::from_parts(expires, fraction))
    }

    fn from_parts(mut whole: String, fraction: &str) -> Self {
        let fraction = fraction.trim_end_matches('0');
        if !fraction.is_empty() {
            whole.push('.');
            whole.push_str(fraction);
        }
        Self(whole)
    }

    pub(super) fn sort_key(&self) -> &str {
        &self.0
    }

    pub(super) fn timestamp(&self) -> String {
        format!("{}Z", self.0)
    }
}
