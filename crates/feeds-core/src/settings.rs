//! Persistent application settings, stored in the database.

use core::time::Duration;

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
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    /// Parse a stored appearance preference, falling back to the system
    /// appearance when missing or invalid.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        match raw {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }
}

/// Whether desktop notifications are enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationsEnabled(bool);

impl NotificationsEnabled {
    /// Notifications are enabled.
    pub const ENABLED: Self = Self(true);
    /// Notifications are disabled.
    pub const DISABLED: Self = Self(false);

    /// Build a preference from a boolean flag.
    #[must_use]
    pub const fn new(enabled: bool) -> Self {
        Self(enabled)
    }

    /// Whether notifications are enabled.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        self.0
    }

    /// Parse a stored notification preference, falling back to enabled when
    /// missing or invalid.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        if raw == Some("false") {
            Self::DISABLED
        } else {
            Self::ENABLED
        }
    }
}

impl Default for NotificationsEnabled {
    fn default() -> Self {
        Self::ENABLED
    }
}

impl Serialize for NotificationsEnabled {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(self.0)
    }
}

impl<'de> Deserialize<'de> for NotificationsEnabled {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self(bool::deserialize(deserializer)?))
    }
}

/// A validated application font size, stored in CSS pixels.
///
/// Values below [`MIN_FONT_SIZE`] are rejected by
/// [`FontSize::from_pixels`] and normalized to the default when parsed from
/// stored input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FontSize(i32);

impl FontSize {
    /// The smallest usable font size.
    pub const MIN: Self = Self(MIN_FONT_SIZE);
    /// The default font size.
    pub const DEFAULT: Self = Self(DEFAULT_FONT_SIZE);

    /// Build a font size from a pixel count, rejecting values below the
    /// minimum.
    #[must_use]
    pub const fn from_pixels(pixels: i32) -> Option<Self> {
        if pixels < MIN_FONT_SIZE {
            None
        } else {
            Some(Self(pixels))
        }
    }

    /// The font size in CSS pixels.
    #[must_use]
    pub const fn as_pixels(self) -> i32 {
        self.0
    }

    /// Fall back to the default font size when `pixels` is not valid.
    #[must_use]
    pub fn normalize(pixels: i32) -> Self {
        Self::from_pixels(pixels).unwrap_or_default()
    }

    /// Parse a stored font size, falling back to the default when missing,
    /// invalid, or below the minimum.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let pixels = raw
            .and_then(|raw| raw.parse::<i32>().ok())
            .unwrap_or(DEFAULT_FONT_SIZE);
        Self::normalize(pixels)
    }
}

impl Default for FontSize {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Serialize for FontSize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.0)
    }
}

impl<'de> Deserialize<'de> for FontSize {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let pixels = i32::deserialize(deserializer)?;
        Ok(Self::normalize(pixels))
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

    /// Fall back to the default interval when `minutes` is not valid.
    #[must_use]
    pub fn normalize(minutes: i64) -> Self {
        Self::from_minutes(minutes).unwrap_or_default()
    }

    /// Parse a stored update interval, falling back to the default when
    /// missing, invalid, or below the minimum.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let minutes = raw
            .and_then(|raw| raw.parse::<i64>().ok())
            .unwrap_or(DEFAULT_UPDATE_INTERVAL_MINUTES);
        Self::normalize(minutes)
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
        Ok(Self::normalize(minutes))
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

    /// Fall back to the default timeout when `seconds` is not valid.
    #[must_use]
    pub fn normalize(seconds: i64) -> Self {
        Self::from_seconds(seconds).unwrap_or_default()
    }

    /// Parse a stored feed fetch timeout, falling back to the default when
    /// missing, invalid, or below the minimum.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let seconds = raw
            .and_then(|raw| raw.parse::<i64>().ok())
            .unwrap_or(DEFAULT_FETCH_TIMEOUT_SECONDS);
        Self::normalize(seconds)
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
        Ok(Self::normalize(seconds))
    }
}

/// Application settings, as stored in the database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Application font size in CSS pixels.
    #[serde(default)]
    pub font_size: FontSize,
    /// Automatic update interval in minutes.
    #[serde(default)]
    pub update_interval_minutes: UpdateInterval,
    /// Feed fetch timeout in seconds.
    #[serde(default)]
    pub fetch_timeout_seconds: FetchTimeout,
    /// Preferred colour scheme.
    #[serde(default)]
    pub appearance: Appearance,
    /// Whether desktop notifications are shown for completed updates.
    #[serde(default)]
    pub notifications_enabled: NotificationsEnabled,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: FontSize::DEFAULT,
            update_interval_minutes: UpdateInterval::DEFAULT,
            fetch_timeout_seconds: FetchTimeout::DEFAULT,
            appearance: Appearance::System,
            notifications_enabled: NotificationsEnabled::ENABLED,
        }
    }
}

impl Settings {
    /// Build settings from their stored parts.
    pub const fn new(
        font_size: FontSize,
        update_interval_minutes: UpdateInterval,
        fetch_timeout_seconds: FetchTimeout,
        appearance: Appearance,
        notifications_enabled: NotificationsEnabled,
    ) -> Self {
        Self {
            font_size,
            update_interval_minutes,
            fetch_timeout_seconds,
            appearance,
            notifications_enabled,
        }
    }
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

    fn size(pixels: i32) -> FontSize {
        FontSize::from_pixels(pixels).expect("test font sizes are valid")
    }

    fn interval(minutes: i64) -> UpdateInterval {
        UpdateInterval::from_minutes(minutes).expect("test intervals are valid")
    }

    fn timeout(seconds: i64) -> FetchTimeout {
        FetchTimeout::from_seconds(seconds).expect("test timeouts are valid")
    }

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.font_size, FontSize::DEFAULT);
        assert_eq!(settings.update_interval_minutes, UpdateInterval::DEFAULT);
        assert_eq!(settings.fetch_timeout_seconds, FetchTimeout::DEFAULT);
        assert_eq!(settings.appearance, Appearance::System);
        assert_eq!(
            settings.notifications_enabled,
            NotificationsEnabled::ENABLED
        );
    }

    #[test]
    fn new_keeps_the_given_values() {
        let settings = Settings::new(
            size(15),
            interval(30),
            timeout(45),
            Appearance::Dark,
            NotificationsEnabled::DISABLED,
        );
        assert_eq!(settings.font_size, size(15));
        assert_eq!(settings.update_interval_minutes, interval(30));
        assert_eq!(settings.fetch_timeout_seconds, timeout(45));
        assert_eq!(settings.appearance, Appearance::Dark);
        assert_eq!(
            settings.notifications_enabled,
            NotificationsEnabled::DISABLED
        );
    }

    #[test]
    fn a_too_small_font_size_falls_back_to_the_default() {
        assert_eq!(FontSize::normalize(MIN_FONT_SIZE - 1), FontSize::DEFAULT);
    }

    #[test]
    fn a_usable_font_size_is_kept() {
        assert_eq!(FontSize::normalize(MIN_FONT_SIZE), size(MIN_FONT_SIZE));
    }

    #[test]
    fn stored_font_sizes_fall_back_to_the_default() {
        assert_eq!(FontSize::parse(None), FontSize::DEFAULT);
        assert_eq!(FontSize::parse(Some("nope")), FontSize::DEFAULT);
        assert_eq!(FontSize::parse(Some("0")), FontSize::DEFAULT);
        assert_eq!(FontSize::parse(Some("18")), size(18));
    }

    #[test]
    fn font_sizes_reject_values_below_the_minimum() {
        assert_eq!(FontSize::from_pixels(MIN_FONT_SIZE - 1), None);
        assert_eq!(
            FontSize::from_pixels(MIN_FONT_SIZE),
            Some(size(MIN_FONT_SIZE))
        );
    }

    #[test]
    fn stored_notifications_fall_back_to_enabled() {
        assert_eq!(
            NotificationsEnabled::parse(None),
            NotificationsEnabled::ENABLED
        );
        assert_eq!(
            NotificationsEnabled::parse(Some("nope")),
            NotificationsEnabled::ENABLED
        );
        assert_eq!(
            NotificationsEnabled::parse(Some("true")),
            NotificationsEnabled::ENABLED
        );
        assert_eq!(
            NotificationsEnabled::parse(Some("false")),
            NotificationsEnabled::DISABLED
        );
    }

    #[test]
    fn a_too_small_update_interval_falls_back_to_the_default() {
        assert_eq!(
            UpdateInterval::normalize(MIN_UPDATE_INTERVAL_MINUTES - 1),
            UpdateInterval::DEFAULT
        );
    }

    #[test]
    fn a_usable_update_interval_is_kept() {
        assert_eq!(
            UpdateInterval::normalize(MIN_UPDATE_INTERVAL_MINUTES),
            interval(MIN_UPDATE_INTERVAL_MINUTES)
        );
    }

    #[test]
    fn stored_appearances_parse_and_fall_back_to_system() {
        assert_eq!(Appearance::parse(Some("light")), Appearance::Light);
        assert_eq!(Appearance::parse(Some("dark")), Appearance::Dark);
        assert_eq!(Appearance::parse(Some("system")), Appearance::System);
        assert_eq!(Appearance::parse(Some("sepia")), Appearance::System);
        assert_eq!(Appearance::parse(None), Appearance::System);
    }

    #[test]
    fn appearance_values_round_trip_through_their_names() {
        for appearance in [Appearance::Light, Appearance::Dark, Appearance::System] {
            assert_eq!(Appearance::parse(Some(appearance.as_str())), appearance);
        }
    }

    #[test]
    fn stored_update_intervals_fall_back_to_the_default() {
        assert_eq!(UpdateInterval::parse(None), UpdateInterval::DEFAULT);
        assert_eq!(UpdateInterval::parse(Some("nope")), UpdateInterval::DEFAULT);
        assert_eq!(UpdateInterval::parse(Some("0")), UpdateInterval::DEFAULT);
        assert_eq!(UpdateInterval::parse(Some("15")), interval(15));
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
        assert_eq!(FetchTimeout::parse(None), FetchTimeout::DEFAULT);
        assert_eq!(FetchTimeout::parse(Some("nope")), FetchTimeout::DEFAULT);
        assert_eq!(FetchTimeout::parse(Some("0")), FetchTimeout::DEFAULT);
        assert_eq!(FetchTimeout::parse(Some("45")), timeout(45));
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
