//! Notification text derived from update results.

/// Message for a completed update, or `None` when nothing new was stored.
pub(in crate::gpui) fn new_entries_message(
    new_entries: usize,
    feeds_with_new_entries: usize,
) -> Option<String> {
    if new_entries == 0 || feeds_with_new_entries == 0 {
        return None;
    }
    let entry = if new_entries == 1 { "entry" } else { "entries" };
    let feed = if feeds_with_new_entries == 1 {
        "feed"
    } else {
        "feeds"
    };
    Some(format!(
        "{new_entries} new {entry} in {feeds_with_new_entries} {feed}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omits_notifications_without_new_entries() {
        assert_eq!(new_entries_message(0, 0), None);
        assert_eq!(new_entries_message(0, 2), None);
    }

    #[test]
    fn formats_singular_and_plural_counts() {
        assert_eq!(
            new_entries_message(1, 1).as_deref(),
            Some("1 new entry in 1 feed")
        );
        assert_eq!(
            new_entries_message(2, 1).as_deref(),
            Some("2 new entries in 1 feed")
        );
        assert_eq!(
            new_entries_message(5, 2).as_deref(),
            Some("5 new entries in 2 feeds")
        );
    }
}
