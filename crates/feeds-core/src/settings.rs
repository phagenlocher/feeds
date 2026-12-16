//! Persistent application settings, stored in the database.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};

use crate::tags::TagColors;

/// Default application font size, in CSS pixels.
pub const DEFAULT_FONT_SIZE: i32 = 14;
/// Minimum application font size, in CSS pixels.
pub const MIN_FONT_SIZE: i32 = 6;

/// Default scheduled-update interval, in minutes.
pub const DEFAULT_UPDATE_INTERVAL_MINUTES: i64 = 60;
/// Minimum scheduled-update interval, in minutes.
pub const MIN_UPDATE_INTERVAL_MINUTES: i64 = 1;

/// Key of the font size in the `app_settings` table.
pub const SETTING_FONT_SIZE: &str = "font_size";
/// Key of the update interval in the `app_settings` table.
pub const SETTING_UPDATE_INTERVAL: &str = "update_interval_minutes";

/// Application settings, as stored in the database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Application font size in CSS pixels.
    #[serde(default = "default_font_size")]
    pub font_size: i32,
    /// Automatic update interval in minutes.
    #[serde(default = "default_update_interval_minutes")]
    pub update_interval_minutes: i64,
    /// Tag name to `#rrggbb` color mapping.
    #[serde(default)]
    pub tag_colors: TagColors,
}

fn default_font_size() -> i32 {
    DEFAULT_FONT_SIZE
}

fn default_update_interval_minutes() -> i64 {
    DEFAULT_UPDATE_INTERVAL_MINUTES
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            update_interval_minutes: DEFAULT_UPDATE_INTERVAL_MINUTES,
            tag_colors: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Build settings from their stored parts.
    pub fn new(font_size: i32, update_interval_minutes: i64, tag_colors: TagColors) -> Self {
        Self {
            font_size,
            update_interval_minutes,
            tag_colors,
        }
    }

    /// Return the settings with the font size and update interval clamped to
    /// usable values.
    ///
    /// A font size below [`MIN_FONT_SIZE`] is not usable and falls back to
    /// [`DEFAULT_FONT_SIZE`]. An update interval below
    /// [`MIN_UPDATE_INTERVAL_MINUTES`] falls back to
    /// [`DEFAULT_UPDATE_INTERVAL_MINUTES`].
    #[must_use]
    pub fn normalized(&self) -> Self {
        let mut settings = self.clone();
        if settings.font_size < MIN_FONT_SIZE {
            settings.font_size = DEFAULT_FONT_SIZE;
        }
        settings.update_interval_minutes =
            normalize_update_interval(settings.update_interval_minutes);
        settings
    }
}

/// Fall back to the default interval when `minutes` is below the minimum.
#[must_use]
pub fn normalize_update_interval(minutes: i64) -> i64 {
    if minutes < MIN_UPDATE_INTERVAL_MINUTES {
        DEFAULT_UPDATE_INTERVAL_MINUTES
    } else {
        minutes
    }
}

/// Parse a stored update interval, falling back to the default when missing,
/// invalid, or below the minimum.
#[must_use]
pub fn parse_update_interval(raw: Option<&str>) -> i64 {
    let minutes = raw
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(DEFAULT_UPDATE_INTERVAL_MINUTES);
    normalize_update_interval(minutes)
}

/// Duration for a normalized update interval, guarding against values that
/// cannot be represented as a chrono duration.
#[must_use]
pub fn update_interval_duration(minutes: i64) -> ChronoDuration {
    ChronoDuration::try_minutes(minutes)
        .unwrap_or_else(|| ChronoDuration::minutes(DEFAULT_UPDATE_INTERVAL_MINUTES))
}

/// The next scheduled update time, `minutes` after `now`.
#[must_use]
pub fn next_update_time(now: DateTime<Utc>, minutes: i64) -> DateTime<Utc> {
    now.checked_add_signed(update_interval_duration(minutes))
        .unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(
            settings.update_interval_minutes,
            DEFAULT_UPDATE_INTERVAL_MINUTES
        );
        assert!(settings.tag_colors.is_empty());
    }

    #[test]
    fn new_keeps_the_given_values() {
        let mut colors = TagColors::new();
        colors.insert("rust".into(), "#ff0000".into());
        let settings = Settings::new(15, 30, colors);
        assert_eq!(settings.font_size, 15);
        assert_eq!(settings.update_interval_minutes, 30);
        assert_eq!(
            settings.tag_colors.get("rust").map(String::as_str),
            Some("#ff0000")
        );
    }

    #[test]
    fn a_too_small_font_size_falls_back_to_the_default() {
        let settings = Settings::new(2, 30, TagColors::new()).normalized();
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
    }

    #[test]
    fn a_usable_font_size_is_kept() {
        let settings = Settings::new(MIN_FONT_SIZE, 30, TagColors::new()).normalized();
        assert_eq!(settings.font_size, MIN_FONT_SIZE);
    }

    #[test]
    fn a_too_small_update_interval_falls_back_to_the_default() {
        let settings = Settings::new(
            DEFAULT_FONT_SIZE,
            MIN_UPDATE_INTERVAL_MINUTES - 1,
            TagColors::new(),
        )
        .normalized();
        assert_eq!(
            settings.update_interval_minutes,
            DEFAULT_UPDATE_INTERVAL_MINUTES
        );
    }

    #[test]
    fn a_usable_update_interval_is_kept() {
        let settings = Settings::new(
            DEFAULT_FONT_SIZE,
            MIN_UPDATE_INTERVAL_MINUTES,
            TagColors::new(),
        )
        .normalized();
        assert_eq!(
            settings.update_interval_minutes,
            MIN_UPDATE_INTERVAL_MINUTES
        );
    }

    #[test]
    fn stored_update_intervals_fall_back_to_the_default() {
        assert_eq!(parse_update_interval(None), DEFAULT_UPDATE_INTERVAL_MINUTES);
        assert_eq!(
            parse_update_interval(Some("nope")),
            DEFAULT_UPDATE_INTERVAL_MINUTES
        );
        assert_eq!(
            parse_update_interval(Some("0")),
            DEFAULT_UPDATE_INTERVAL_MINUTES
        );
        assert_eq!(parse_update_interval(Some("15")), 15);
    }
}
