//! What was used and what it cost, over time (decision 0037): the journal adds it up.

use axiom_proto::{ErrorCode, UsageBy, UsageSum, WireError};
use jiff::{Timestamp, civil::Date, tz::TimeZone};

use crate::store::Store;

/// Where nobody says how far from UTC their day begins, it is this computer's.
pub async fn sum(
    store: &Store,
    from: u64,
    to: u64,
    by: UsageBy,
    offset: Option<i32>,
) -> Result<UsageSum, WireError> {
    let offset = offset.unwrap_or_else(|| {
        let zone = TimeZone::system();
        zone.to_offset(at(to).unwrap_or_else(Timestamp::now)).seconds() / 60
    });
    store
        .used(from, to, by, offset)
        .await
        .map_err(|e| WireError { code: ErrorCode::Internal, message: e.to_string() })
}

fn at(ms: u64) -> Option<Timestamp> {
    Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()
}

/// When a day (`2026-12-22`) begins on this computer, milliseconds.
pub fn day(text: &str) -> Option<u64> {
    let day: Date = text.parse().ok()?;
    let at = TimeZone::system().to_timestamp(day.at(0, 0, 0, 0)).ok()?;
    u64::try_from(at.as_millisecond()).ok()
}

/// When the day began on this computer that was so many days before `now`.
pub fn days_before(now: u64, days: i64) -> Option<u64> {
    let today = TimeZone::system().to_datetime(at(now)?).date();
    let day = today.checked_sub(jiff::Span::new().try_days(days).ok()?).ok()?;
    self::day(&day.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_begins_at_midnight() {
        let now = 1_797_940_800_000;
        let begun = days_before(now, 0).unwrap();
        assert!(begun <= now && now - begun < 25 * 3_600_000);
        assert!(days_before(now, 7).unwrap() < begun);
        assert_eq!(day("2026-13-01"), None);
        assert_eq!(day("yesterday"), None);
    }
}
