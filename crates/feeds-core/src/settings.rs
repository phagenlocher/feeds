//! Persistent application settings, stored in the database.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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
/// Key of the appearance preference in the `app_settings` table.
pub const SETTING_APPEARANCE: &str = "appearance";

/// The application's colour-scheme preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    /// Always use the light theme.
    Light,
    /// Always use the dark theme.
    Dark,
    /// Follow the operating system's appearance.
    #[default]
    System,
}

impl Appearance {
    /// The value stored in `app_settings`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }
}

/// Parse a stored appearance preference, falling back to the system
/// appearance when missing or invalid.
#[must_use]
pub fn parse_appearance(raw: Option<&str>) -> Appearance {
    match raw {
        Some("light") => Appearance::Light,
        Some("dark") => Appearance::Dark,
        _ => Appearance::System,
    }
}

/// A validated automatic update interval, stored as whole minutes.
///
/// Values below [`MIN_UPDATE_INTERVAL_MINUTES`] are rejected by
/// [`UpdateInterval::from_minutes`] and normalized to the default when parsed
/// from stored input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UpdateInterval(i64);

impl UpdateInterval {
    /// The smallest usable interval.
    pub const MIN: Self = Self(MIN_UPDATE_INTERVAL_MINUTES);
    /// The default interval.
    pub const DEFAULT: Self = Self(DEFAULT_UPDATE_INTERVAL_MINUTES);

    /// Build an interval from a minute count, rejecting values below the
    /// minimum.
    #[must_use]
    pub const fn from_minutes(minutes: i64) -> Option<Self> {
        if minutes < MIN_UPDATE_INTERVAL_MINUTES {
            None
        } else {
            Some(Self(minutes))
        }
    }

    /// The interval in minutes.
    #[must_use]
    pub const fn as_minutes(self) -> i64 {
        self.0
    }

    /// Signed duration from `earlier` to this interval.
    #[must_use]
    pub fn duration_since(self, earlier: Self) -> ChronoDuration {
        ChronoDuration::try_minutes(self.0 - earlier.0).unwrap_or_default()
    }
}

impl Default for UpdateInterval {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Serialize for UpdateInterval {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.0)
    }
}

impl<'de> Deserialize<'de> for UpdateInterval {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let minutes = i64::deserialize(deserializer)?;
        Ok(normalize_update_interval(minutes))
    }
}

/// Application settings, as stored in the database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Application font size in CSS pixels.
    #[serde(default = "default_font_size")]
    pub font_size: i32,
    /// Automatic update interval in minutes.
    #[serde(default = "default_update_interval")]
    pub update_interval_minutes: UpdateInterval,
    /// Preferred colour scheme.
    #[serde(default)]
    pub appearance: Appearance,
}

fn default_font_size() -> i32 {
    DEFAULT_FONT_SIZE
}

fn default_update_interval() -> UpdateInterval {
    UpdateInterval::DEFAULT
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            update_interval_minutes: UpdateInterval::DEFAULT,
            appearance: Appearance::System,
        }
    }
}

impl Settings {
    /// Build settings from their stored parts.
    pub fn new(
        font_size: i32,
        update_interval_minutes: UpdateInterval,
        appearance: Appearance,
    ) -> Self {
        Self {
            font_size,
            update_interval_minutes,
            appearance,
        }
    }

    /// Return the settings with the font size clamped to a usable value.
    ///
    /// A font size below [`MIN_FONT_SIZE`] is not usable and falls back to
    /// [`DEFAULT_FONT_SIZE`].
    #[must_use]
    pub fn normalized(&self) -> Self {
        let mut settings = self.clone();
        if settings.font_size < MIN_FONT_SIZE {
            settings.font_size = DEFAULT_FONT_SIZE;
        }
        settings
    }
}

/// Fall back to the default interval when `minutes` is not valid.
#[must_use]
pub fn normalize_update_interval(minutes: i64) -> UpdateInterval {
    UpdateInterval::from_minutes(minutes).unwrap_or_default()
}

/// Parse a stored update interval, falling back to the default when missing,
/// invalid, or below the minimum.
#[must_use]
pub fn parse_update_interval(raw: Option<&str>) -> UpdateInterval {
    let minutes = raw
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(DEFAULT_UPDATE_INTERVAL_MINUTES);
    normalize_update_interval(minutes)
}

/// Duration for a normalized update interval, guarding against values that
/// cannot be represented as a chrono duration.
#[must_use]
pub fn update_interval_duration(interval: UpdateInterval) -> ChronoDuration {
    ChronoDuration::try_minutes(interval.as_minutes())
        .unwrap_or_else(|| ChronoDuration::minutes(DEFAULT_UPDATE_INTERVAL_MINUTES))
}

/// The next scheduled update time, `minutes` after `now`.
#[must_use]
pub fn next_update_time(now: DateTime<Utc>, interval: UpdateInterval) -> DateTime<Utc> {
    now.checked_add_signed(update_interval_duration(interval))
        .unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interval(minutes: i64) -> UpdateInterval {
        UpdateInterval::from_minutes(minutes).expect("test intervals are valid")
    }

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(settings.update_interval_minutes, UpdateInterval::DEFAULT);
        assert_eq!(settings.appearance, Appearance::System);
    }

    #[test]
    fn new_keeps_the_given_values() {
        let settings = Settings::new(15, interval(30), Appearance::Dark);
        assert_eq!(settings.font_size, 15);
        assert_eq!(settings.update_interval_minutes, interval(30));
        assert_eq!(settings.appearance, Appearance::Dark);
    }

    #[test]
    fn a_too_small_font_size_falls_back_to_the_default() {
        let settings = Settings::new(2, interval(30), Appearance::System).normalized();
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
    }

    #[test]
    fn a_usable_font_size_is_kept() {
        let settings = Settings::new(MIN_FONT_SIZE, interval(30), Appearance::System).normalized();
        assert_eq!(settings.font_size, MIN_FONT_SIZE);
    }

    #[test]
    fn a_too_small_update_interval_falls_back_to_the_default() {
        assert_eq!(
            normalize_update_interval(MIN_UPDATE_INTERVAL_MINUTES - 1),
            UpdateInterval::DEFAULT
        );
    }

    #[test]
    fn a_usable_update_interval_is_kept() {
        assert_eq!(
            normalize_update_interval(MIN_UPDATE_INTERVAL_MINUTES),
            interval(MIN_UPDATE_INTERVAL_MINUTES)
        );
    }

    #[test]
    fn stored_appearances_parse_and_fall_back_to_system() {
        assert_eq!(parse_appearance(Some("light")), Appearance::Light);
        assert_eq!(parse_appearance(Some("dark")), Appearance::Dark);
        assert_eq!(parse_appearance(Some("system")), Appearance::System);
        assert_eq!(parse_appearance(Some("sepia")), Appearance::System);
        assert_eq!(parse_appearance(None), Appearance::System);
    }

    #[test]
    fn appearance_values_round_trip_through_their_names() {
        for appearance in [Appearance::Light, Appearance::Dark, Appearance::System] {
            assert_eq!(parse_appearance(Some(appearance.as_str())), appearance);
        }
    }

    #[test]
    fn stored_update_intervals_fall_back_to_the_default() {
        assert_eq!(parse_update_interval(None), UpdateInterval::DEFAULT);
        assert_eq!(parse_update_interval(Some("nope")), UpdateInterval::DEFAULT);
        assert_eq!(parse_update_interval(Some("0")), UpdateInterval::DEFAULT);
        assert_eq!(parse_update_interval(Some("15")), interval(15));
    }

    #[test]
    fn update_intervals_reject_values_below_the_minimum() {
        assert_eq!(
            UpdateInterval::from_minutes(MIN_UPDATE_INTERVAL_MINUTES - 1),
            None
        );
        assert_eq!(
            UpdateInterval::from_minutes(MIN_UPDATE_INTERVAL_MINUTES),
            Some(interval(MIN_UPDATE_INTERVAL_MINUTES))
        );
    }
}
