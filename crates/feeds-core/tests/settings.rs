//! Integration tests for the persisted application settings.

#![allow(
    clippy::unwrap_used,
    reason = "setup helpers panic on failure; the tests rely on that"
)]

use feeds_core::settings::{
    DEFAULT_FONT_SIZE, FetchTimeout, FontSize, MIN_FONT_SIZE, MIN_UPDATE_INTERVAL_MINUTES,
    NotificationsEnabled, SETTING_APPEARANCE, SETTING_FETCH_TIMEOUT, SETTING_FONT_SIZE,
    SETTING_NOTIFICATIONS, SETTING_UPDATE_INTERVAL, UpdateInterval,
};
use feeds_core::{Appearance, Feeds};

const FEED: &str = "https://example.com/feed";

fn open(dir: &std::path::Path) -> Feeds {
    Feeds::open(Some(dir.to_path_buf())).unwrap()
}

const fn size(pixels: i32) -> FontSize {
    FontSize::from_pixels(pixels).unwrap()
}

const fn interval(minutes: i64) -> UpdateInterval {
    UpdateInterval::from_minutes(minutes).unwrap()
}

const fn timeout(seconds: i64) -> FetchTimeout {
    FetchTimeout::from_seconds(seconds).unwrap()
}

#[test]
fn a_fresh_database_yields_the_default_settings() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());

    let settings = feeds.get_settings().unwrap();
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
fn the_notification_preference_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();

    {
        let feeds = open(dir.path());
        let mut settings = feeds.get_settings().unwrap();
        settings.notifications_enabled = NotificationsEnabled::DISABLED;
        let saved = feeds.save_settings(&settings).unwrap();
        assert_eq!(saved.notifications_enabled, NotificationsEnabled::DISABLED);
    }

    let feeds = open(dir.path());
    assert_eq!(
        feeds.get_settings().unwrap().notifications_enabled,
        NotificationsEnabled::DISABLED
    );
    assert_eq!(
        feeds.store().get_setting(SETTING_NOTIFICATIONS).unwrap(),
        Some("false".to_string())
    );
}

#[test]
fn an_invalid_stored_notification_preference_falls_back_to_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds
        .store()
        .set_setting(SETTING_NOTIFICATIONS, "maybe")
        .unwrap();

    assert_eq!(
        feeds.get_settings().unwrap().notifications_enabled,
        NotificationsEnabled::ENABLED
    );
}

#[test]
fn the_fetch_timeout_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();

    {
        let feeds = open(dir.path());
        let mut settings = feeds.get_settings().unwrap();
        settings.fetch_timeout_seconds = timeout(45);
        feeds.save_settings(&settings).unwrap();
    }

    let feeds = open(dir.path());
    assert_eq!(
        feeds.get_settings().unwrap().fetch_timeout_seconds,
        timeout(45)
    );
    assert_eq!(
        feeds.store().get_setting(SETTING_FETCH_TIMEOUT).unwrap(),
        Some("45".to_string())
    );
}

#[test]
fn an_invalid_stored_fetch_timeout_falls_back_to_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds
        .store()
        .set_setting(SETTING_FETCH_TIMEOUT, "0")
        .unwrap();

    assert_eq!(
        feeds.get_settings().unwrap().fetch_timeout_seconds,
        FetchTimeout::DEFAULT
    );
}

#[test]
fn the_update_interval_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();

    {
        let feeds = open(dir.path());
        assert_eq!(feeds.set_update_interval(15).unwrap(), interval(15));
    }

    let feeds = open(dir.path());
    assert_eq!(
        feeds.get_settings().unwrap().update_interval_minutes,
        interval(15)
    );
    assert_eq!(
        feeds.store().get_setting(SETTING_UPDATE_INTERVAL).unwrap(),
        Some("15".to_string())
    );
}

#[test]
fn an_update_interval_below_the_minimum_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());

    assert_eq!(
        feeds
            .set_update_interval(MIN_UPDATE_INTERVAL_MINUTES - 1)
            .unwrap(),
        UpdateInterval::DEFAULT
    );
    assert_eq!(
        feeds.get_settings().unwrap().update_interval_minutes,
        UpdateInterval::DEFAULT
    );
}

#[test]
fn saved_settings_persist_interval_and_appearance_together() {
    let dir = tempfile::tempdir().unwrap();

    let mut expected;
    {
        let feeds = open(dir.path());
        let mut settings = feeds.get_settings().unwrap();
        settings.update_interval_minutes = interval(15);
        settings.fetch_timeout_seconds = timeout(45);
        settings.appearance = Appearance::Dark;
        settings.notifications_enabled = NotificationsEnabled::DISABLED;
        expected = feeds.save_settings(&settings).unwrap();
        assert_eq!(expected.update_interval_minutes, interval(15));
        assert_eq!(expected.fetch_timeout_seconds, timeout(45));
        assert_eq!(expected.appearance, Appearance::Dark);
        assert_eq!(
            expected.notifications_enabled,
            NotificationsEnabled::DISABLED
        );
        expected = feeds.get_settings().unwrap();
        assert_eq!(expected.update_interval_minutes, interval(15));
        assert_eq!(expected.fetch_timeout_seconds, timeout(45));
        assert_eq!(expected.appearance, Appearance::Dark);
        assert_eq!(
            expected.notifications_enabled,
            NotificationsEnabled::DISABLED
        );
        assert_eq!(
            feeds.store().get_setting(SETTING_NOTIFICATIONS).unwrap(),
            Some("false".to_string())
        );
    }

    let feeds = open(dir.path());
    let settings = feeds.get_settings().unwrap();
    assert_eq!(settings.update_interval_minutes, interval(15));
    assert_eq!(settings.fetch_timeout_seconds, timeout(45));
    assert_eq!(settings.appearance, Appearance::Dark);
    assert_eq!(
        settings.notifications_enabled,
        NotificationsEnabled::DISABLED
    );
    assert_eq!(
        feeds.store().get_setting(SETTING_APPEARANCE).unwrap(),
        Some("dark".to_string())
    );
    assert_eq!(
        feeds.store().get_setting(SETTING_FETCH_TIMEOUT).unwrap(),
        Some("45".to_string())
    );
}

#[test]
fn an_invalid_stored_appearance_falls_back_to_system() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds
        .store()
        .set_setting(SETTING_APPEARANCE, "sepia")
        .unwrap();

    assert_eq!(feeds.get_settings().unwrap().appearance, Appearance::System);
}

#[test]
fn saving_the_appearance_leaves_tag_colors_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds.add_feed(FEED).unwrap();
    feeds.set_feed_tag(FEED, "rust").unwrap();
    feeds.set_tag_color("rust", "#ff0000").unwrap();

    let mut settings = feeds.get_settings().unwrap();
    settings.update_interval_minutes = interval(15);
    settings.appearance = Appearance::Dark;
    feeds.save_settings(&settings).unwrap();

    assert_eq!(feeds.get_settings().unwrap().appearance, Appearance::Dark);
    let colors = feeds.get_tag_colors().unwrap();
    assert_eq!(colors.get("rust").map(String::as_str), Some("#ff0000"));
}

#[test]
fn the_font_size_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();

    {
        let feeds = open(dir.path());
        assert_eq!(feeds.set_font_size(21).unwrap(), size(21));
    }

    let feeds = open(dir.path());
    assert_eq!(feeds.get_settings().unwrap().font_size, size(21));
    assert_eq!(
        feeds.store().get_setting(SETTING_FONT_SIZE).unwrap(),
        Some("21".to_string())
    );
}

#[test]
fn a_font_size_below_the_minimum_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());

    assert_eq!(
        feeds.set_font_size(MIN_FONT_SIZE - 1).unwrap(),
        FontSize::DEFAULT
    );
    assert_eq!(feeds.get_settings().unwrap().font_size, FontSize::DEFAULT);
    assert_eq!(DEFAULT_FONT_SIZE, FontSize::DEFAULT.as_pixels());
}

#[test]
fn tag_colors_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();

    {
        let feeds = open(dir.path());
        feeds.add_feed(FEED).unwrap();
        feeds.set_feed_tag(FEED, "rust").unwrap();
        feeds.set_tag_color("rust", "#ff0000").unwrap();
    }

    let feeds = open(dir.path());
    let colors = feeds.get_tag_colors().unwrap();
    assert_eq!(colors.get("rust").map(String::as_str), Some("#ff0000"));
}

#[test]
fn a_new_tag_is_given_a_deterministic_color() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds.add_feed(FEED).unwrap();
    feeds.set_feed_tag(FEED, "rust").unwrap();

    let colors = feeds.get_tag_colors().unwrap();
    let color = colors.get("rust").cloned().unwrap();
    assert_eq!(
        color,
        feeds_core::tags::default_color_for_tag("rust"),
        "the assigned color is the deterministic default"
    );
}

#[test]
fn an_existing_color_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds.add_feed(FEED).unwrap();
    feeds.set_feed_tag(FEED, "rust").unwrap();
    feeds.set_tag_color("rust", "#ff0000").unwrap();

    // Reading tag colours assigns colours to missing tags only.
    let colors = feeds.get_tag_colors().unwrap();
    assert_eq!(colors.get("rust").map(String::as_str), Some("#ff0000"));
}

#[test]
fn renaming_a_tag_carries_its_color_over() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds.add_feed(FEED).unwrap();
    feeds.set_feed_tag(FEED, "news").unwrap();
    feeds.set_tag_color("news", "#e66100").unwrap();

    feeds.rename_tag("news", "tech").unwrap();

    let colors = feeds.get_tag_colors().unwrap();
    assert!(!colors.contains_key("news"));
    assert_eq!(colors.get("tech").map(String::as_str), Some("#e66100"));
}

#[test]
fn renaming_a_tag_keeps_the_color_of_the_new_name() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds.add_feed(FEED).unwrap();
    feeds.set_feed_tag(FEED, "news").unwrap();
    feeds.set_feed_tag(FEED, "tech").unwrap();
    // "news" has no color of its own, "tech" has one.
    feeds.set_tag_color("tech", "#3584e4").unwrap();

    feeds.rename_tag("news", "tech").unwrap();

    let colors = feeds.get_tag_colors().unwrap();
    assert_eq!(colors.get("tech").map(String::as_str), Some("#3584e4"));
}

#[test]
fn deleting_a_tag_drops_its_color() {
    let dir = tempfile::tempdir().unwrap();
    let feeds = open(dir.path());
    feeds.add_feed(FEED).unwrap();
    feeds.set_feed_tag(FEED, "news").unwrap();
    feeds.set_tag_color("news", "#e66100").unwrap();

    feeds.delete_tag("news").unwrap();

    let colors = feeds.get_tag_colors().unwrap();
    assert!(!colors.contains_key("news"));
    assert_eq!(feeds.get_all_tag_keys().unwrap(), Vec::<String>::new());
}
