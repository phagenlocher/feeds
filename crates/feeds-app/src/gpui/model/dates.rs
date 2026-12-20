//! Pure helpers for formatting tree rows.

use chrono::{DateTime, Local, Utc};

/// Format a timestamp as `YYYY-MM-DD` in the local time zone.
pub(in crate::gpui) fn format_date(date: DateTime<Utc>) -> String {
    date.with_timezone(&Local).format("%Y-%m-%d").to_string()
}
