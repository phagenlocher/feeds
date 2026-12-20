//! Persistent application settings, stored in the database.

use std::time::Duration;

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

/// Default feed fetch timeout, in seconds.
pub const DEFAULT_FETCH_TIMEOUT_SECONDS: i64 = 30;
/// Minimum feed fetch timeout, in seconds.
pub const MIN_FETCH_TIMEOUT_SECONDS: i64 = 1;

/// Key of the font size in the `app_settings` table.
pub const SETTING_FONT_SIZE: &str = "font_size";
/// Key of the update interval in the `app_settings` table.
pub const SETTING_UPDATE_INTERVAL: &str = "update_interval_minutes";
/// Key of the feed fetch timeout in the `app_settings` table.
pub const SETTING_FETCH_TIMEOUT: &str = "fetch_timeout_seconds";
/// Key of the appearance preference in the `app_settings` table.
pub const SETTING_APPEARANCE: &str = "appearance";
/// Key of the desktop-notification preference in the `app_settings` table.
pub const SETTING_NOTIFICATIONS: &str = "notifications_enabled";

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

/// Parse a stored notification preference, falling back to enabled when
/// missing or invalid.
#[must_use]
pub fn parse_notifications_enabled(raw: Option<&str>) -> bool {
    raw != Some("false")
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

/// A validated feed fetch timeout, stored as whole seconds.
///
/// Values below [`MIN_FETCH_TIMEOUT_SECONDS`] are rejected by
/// [`FetchTimeout::from_seconds`] and normalized to the default when parsed
/// from stored input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FetchTimeout(i64);

impl FetchTimeout {
    /// The smallest usable timeout.
    pub const MIN: Self = Self(MIN_FETCH_TIMEOUT_SECONDS);
    /// The default timeout.
    pub const DEFAULT: Self = Self(DEFAULT_FETCH_TIMEOUT_SECONDS);

    /// Build a timeout from a second count, rejecting values below the
    /// minimum.
    #[must_use]
    pub const fn from_seconds(seconds: i64) -> Option<Self> {
        if seconds < MIN_FETCH_TIMEOUT_SECONDS {
            None
        } else {
            Some(Self(seconds))
        }
    }

    /// The timeout in seconds.
    #[must_use]
    pub const fn as_seconds(self) -> i64 {
        self.0
    }

    /// The timeout as a standard duration.
    #[must_use]
    pub fn duration(self) -> Duration {
        let seconds = u64::try_from(self.0).unwrap_or(DEFAULT_FETCH_TIMEOUT_SECONDS.unsigned_abs());
        Duration::from_secs(seconds)
    }
}

impl Default for FetchTimeout {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Serialize for FetchTimeout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.0)
    }
}

impl<'de> Deserialize<'de> for FetchTimeout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let seconds = i64::deserialize(deserializer)?;
        Ok(normalize_fetch_timeout(seconds))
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
    /// Feed fetch timeout in seconds.
    #[serde(default = "default_fetch_timeout")]
    pub fetch_timeout_seconds: FetchTimeout,
    /// Preferred colour scheme.
    #[serde(default)]
    pub appearance: Appearance,
    /// Whether desktop notifications are shown for completed updates.
    #[serde(default = "default_notifications_enabled")]
    pub notifications_enabled: bool,
}

fn default_font_size() -> i32 {
    DEFAULT_FONT_SIZE
}

fn default_notifications_enabled() -> bool {
    true
}

fn default_update_interval() -> UpdateInterval {
    UpdateInterval::DEFAULT
}

fn default_fetch_timeout() -> FetchTimeout {
    FetchTimeout::DEFAULT
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            update_interval_minutes: UpdateInterval::DEFAULT,
            fetch_timeout_seconds: FetchTimeout::DEFAULT,
            appearance: Appearance::System,
            notifications_enabled: true,
        }
    }
}

impl Settings {
    /// Build settings from their stored parts.
    pub fn new(
        font_size: i32,
        update_interval_minutes: UpdateInterval,
        fetch_timeout_seconds: FetchTimeout,
        appearance: Appearance,
        notifications_enabled: bool,
    ) -> Self {
        Self {
            font_size,
            update_interval_minutes,
            fetch_timeout_seconds,
            appearance,
            notifications_enabled,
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

/// Fall back to the default timeout when `seconds` is not valid.
#[must_use]
pub fn normalize_fetch_timeout(seconds: i64) -> FetchTimeout {
    FetchTimeout::from_seconds(seconds).unwrap_or_default()
}

/// Parse a stored feed fetch timeout, falling back to the default when
/// missing, invalid, or below the minimum.
#[must_use]
pub fn parse_fetch_timeout(raw: Option<&str>) -> FetchTimeout {
    let seconds = raw
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(DEFAULT_FETCH_TIMEOUT_SECONDS);
    normalize_fetch_timeout(seconds)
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

    fn timeout(seconds: i64) -> FetchTimeout {
        FetchTimeout::from_seconds(seconds).expect("test timeouts are valid")
    }

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(settings.update_interval_minutes, UpdateInterval::DEFAULT);
        assert_eq!(settings.fetch_timeout_seconds, FetchTimeout::DEFAULT);
        assert_eq!(settings.appearance, Appearance::System);
        assert!(settings.notifications_enabled);
    }

    #[test]
    fn new_keeps_the_given_values() {
        let settings = Settings::new(15, interval(30), timeout(45), Appearance::Dark, false);
        assert_eq!(settings.font_size, 15);
        assert_eq!(settings.update_interval_minutes, interval(30));
        assert_eq!(settings.fetch_timeout_seconds, timeout(45));
        assert_eq!(settings.appearance, Appearance::Dark);
        assert!(!settings.notifications_enabled);
    }

    #[test]
    fn a_too_small_font_size_falls_back_to_the_default() {
        let settings =
            Settings::new(2, interval(30), timeout(45), Appearance::System, true).normalized();
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
    }

    #[test]
    fn a_usable_font_size_is_kept() {
        let settings = Settings::new(
            MIN_FONT_SIZE,
            interval(30),
            timeout(45),
            Appearance::System,
            true,
        )
        .normalized();
        assert_eq!(settings.font_size, MIN_FONT_SIZE);
    }

    #[test]
    fn stored_notifications_fall_back_to_enabled() {
        assert!(parse_notifications_enabled(None));
        assert!(parse_notifications_enabled(Some("nope")));
        assert!(parse_notifications_enabled(Some("true")));
        assert!(!parse_notifications_enabled(Some("false")));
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

    #[test]
    fn stored_fetch_timeouts_fall_back_to_the_default() {
        assert_eq!(parse_fetch_timeout(None), FetchTimeout::DEFAULT);
        assert_eq!(parse_fetch_timeout(Some("nope")), FetchTimeout::DEFAULT);
        assert_eq!(parse_fetch_timeout(Some("0")), FetchTimeout::DEFAULT);
        assert_eq!(parse_fetch_timeout(Some("45")), timeout(45));
    }

    #[test]
    fn fetch_timeouts_reject_values_below_the_minimum() {
        assert_eq!(
            FetchTimeout::from_seconds(MIN_FETCH_TIMEOUT_SECONDS - 1),
            None
        );
        assert_eq!(
            FetchTimeout::from_seconds(MIN_FETCH_TIMEOUT_SECONDS),
            Some(timeout(MIN_FETCH_TIMEOUT_SECONDS))
        );
    }

    #[test]
    fn fetch_timeout_duration_matches_seconds() {
        assert_eq!(timeout(45).duration(), Duration::from_secs(45));
    }
}
