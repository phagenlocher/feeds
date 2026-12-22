//! Data models shared across parsing, storage and the IPC boundary.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A single RSS/Atom feed tracked in the local database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    /// The feed's URL (used as the unique identifier).
    pub id: String,
    /// Timestamp of the last successful fetch, or `None` if never fetched.
    ///
    /// This is not shown in the tree; the tree shows the publication date of
    /// the feed's newest entry instead.
    pub last_updated: Option<DateTime<Utc>>,
    /// Original feed title, empty if the feed publishes none.
    title: String,
    /// Custom title set by the user, or `None`.
    user_title: Option<String>,
}

impl Feed {
    /// Create a feed from its stored fields, treating blank titles as unset.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        user_title: Option<String>,
        last_updated: Option<DateTime<Utc>>,
    ) -> Self {
        let title = title.into();
        let title = if title.trim().is_empty() {
            String::new()
        } else {
            title
        };
        let user_title = user_title.filter(|t| !t.trim().is_empty());
        Self {
            id: id.into(),
            title,
            user_title,
            last_updated,
        }
    }

    /// The user title if set, else the original title if present.
    pub(crate) fn preferred_title(&self) -> Option<&str> {
        self.user_title
            .as_deref()
            .or_else(|| (!self.title.is_empty()).then_some(self.title.as_str()))
    }

    /// The title to display, falling back to a placeholder.
    pub fn display_title(&self) -> &str {
        self.preferred_title().unwrap_or("No Title")
    }
}

/// A single entry (article/post) within a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Permalink to the entry.
    pub url: String,
    /// Entry headline.
    pub title: String,
    /// Publication date of the entry.
    ///
    /// Falls back to the entry's update date when the feed does not publish
    /// one, and is `None` when the feed provides neither. This is the date
    /// shown in the GUI.
    pub date: Option<DateTime<Utc>>,
    /// Unique identifier within the feed.
    pub entry_id: String,
    /// The [`Feed::id`] this entry belongs to.
    pub feed_id: String,
    /// Whether the entry has been marked as read.
    pub read: bool,
    /// Author name(s) as a string, or empty if unknown.
    pub author: String,
}

/// The publication date of the newest entry in a list of entries.
///
/// The list must be ordered newest-first, as returned by
/// [`crate::store::Store::get_entries`]. Entries without a date are skipped,
/// so the result is the date of the newest entry that carries one, or `None`
/// when no entry has a date.
pub fn newest_entry_date(entries: &[Entry]) -> Option<DateTime<Utc>> {
    entries.iter().find_map(|e| e.date)
}

/// A feed together with the entries and metadata shown in the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedNode {
    /// The feed itself.
    pub feed: Feed,
    /// Unread entry count.
    pub unread: i64,
    /// Tag names attached to the feed.
    pub tags: Vec<String>,
    /// Entries, newest first.
    pub entries: Vec<Entry>,
    /// Publication date of the newest entry, shown in the tree.
    pub newest_date: Option<DateTime<Utc>>,
}

/// A discovered feed candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredFeed {
    /// Feed URL.
    pub url: String,
    /// Feed title.
    pub title: String,
}

/// A parsed feed ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedFeed {
    /// Feed title, if present.
    pub title: Option<String>,
    /// Feed link (site URL), if present.
    pub link: Option<String>,
    /// Feed-level updated timestamp, if present.
    pub updated: Option<DateTime<Utc>>,
    /// Feed-level author, if present.
    pub author: Option<String>,
    /// Detected format/version string (e.g. `rss20`, `atom10`).
    pub version: String,
    /// Entries contained in the feed.
    pub entries: Vec<ParsedEntry>,
}

/// A parsed entry ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEntry {
    /// Unique identifier within the feed.
    pub id: String,
    /// Entry title, if present.
    pub title: Option<String>,
    /// Entry permalink, if present.
    pub link: Option<String>,
    /// Entry updated timestamp, if present.
    pub updated: Option<DateTime<Utc>>,
    /// Entry published timestamp, if present.
    pub published: Option<DateTime<Utc>>,
    /// Joined author names, if present.
    pub author: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime;

    fn entry(id: &str, date: Option<&str>) -> Entry {
        Entry {
            url: format!("https://example.com/{id}"),
            title: id.into(),
            date: date.map(|d| datetime::parse(d).unwrap()),
            entry_id: id.into(),
            feed_id: "https://example.com/feed".into(),
            read: false,
            author: String::new(),
        }
    }

    #[test]
    fn newest_entry_date_of_an_empty_list_is_none() {
        assert_eq!(newest_entry_date(&[]), None);
    }

    #[test]
    fn newest_entry_date_is_the_first_entrys_date() {
        let entries = vec![
            entry("new", Some("2024-05-05T10:00:00Z")),
            entry("old", Some("2024-01-01T10:00:00Z")),
        ];
        assert_eq!(
            newest_entry_date(&entries),
            Some(datetime::parse("2024-05-05T10:00:00Z").unwrap())
        );
    }

    #[test]
    fn newest_entry_date_skips_entries_without_a_date() {
        let entries = vec![
            entry("undated", None),
            entry("dated", Some("2024-05-05T10:00:00Z")),
        ];
        assert_eq!(
            newest_entry_date(&entries),
            Some(datetime::parse("2024-05-05T10:00:00Z").unwrap())
        );
    }

    #[test]
    fn newest_entry_date_is_none_when_no_entry_is_dated() {
        let entries = vec![entry("a", None), entry("b", None)];
        assert_eq!(newest_entry_date(&entries), None);
    }

    #[test]
    fn display_title_prefers_the_user_title() {
        let feed = Feed::new(
            "https://example.com/feed",
            "Original",
            Some("Custom".into()),
            None,
        );
        assert_eq!(feed.title, "Original");
        assert_eq!(feed.display_title(), "Custom");
    }

    #[test]
    fn display_title_falls_back_to_the_original_title() {
        let feed = Feed::new("https://example.com/feed", "Original", None, None);
        assert_eq!(feed.display_title(), "Original");
    }

    #[test]
    fn display_title_ignores_a_blank_user_title() {
        let feed = Feed::new(
            "https://example.com/feed",
            "Original",
            Some("   ".into()),
            None,
        );
        assert_eq!(feed.display_title(), "Original");
    }

    #[test]
    fn display_title_uses_a_placeholder_when_both_titles_are_blank() {
        let feed = Feed::new("https://example.com/feed", "", Some(String::new()), None);
        assert_eq!(feed.display_title(), "No Title");
    }
}
