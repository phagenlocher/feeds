//! Pure helpers for formatting tree rows.

use chrono::{DateTime, Local, Utc};

/// Format a timestamp as `YYYY-MM-DD` in the local time zone.
pub fn format_date(date: Option<DateTime<Utc>>) -> String {
    date.map_or_else(String::new, |date| {
        date.with_timezone(&Local).format("%Y-%m-%d").to_string()
    })
}
