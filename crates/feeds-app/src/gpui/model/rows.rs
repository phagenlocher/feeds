//! Flattened feed/entry rows used by the virtualized list.

use std::collections::HashSet;

use feeds_core::{Entry, FeedNode};

use super::search::entry_key;

/// A stable selection in the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::gpui) struct Selection {
    /// Feed URL.
    pub feed: String,
    /// Entry id, or `None` when the feed row is selected.
    pub entry: Option<String>,
}

impl Selection {
    /// Select a feed row.
    pub(crate) fn feed(feed: impl Into<String>) -> Self {
        Self {
            feed: feed.into(),
            entry: None,
        }
    }

    /// Select an entry row.
    pub(crate) fn entry(feed: impl Into<String>, entry: impl Into<String>) -> Self {
        Self {
            feed: feed.into(),
            entry: Some(entry.into()),
        }
    }
}

/// One visible row in the flattened tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::gpui) enum Row {
    /// A feed row, indexing into the node list.
    Feed(usize),
    /// An entry row, indexing into the node list and that feed's entries.
    Entry(usize, usize),
}

impl Row {
    /// The entry for an entry row.
    pub(crate) fn entry<'a>(&self, nodes: &'a [FeedNode]) -> Option<&'a Entry> {
        match *self {
            Self::Feed(_) => None,
            Self::Entry(node, entry) => nodes.get(node).and_then(|node| node.entries.get(entry)),
        }
    }

    /// Whether the row matches the given selection.
    pub(crate) fn is_selected(self, nodes: &[FeedNode], selection: Option<&Selection>) -> bool {
        let Some(selection) = selection else {
            return false;
        };
        match self {
            Self::Feed(node) => nodes[node].feed.id == selection.feed && selection.entry.is_none(),
            Self::Entry(node, entry) => {
                let entry = &nodes[node].entries[entry];
                nodes[node].feed.id == selection.feed
                    && selection.entry.as_deref() == Some(entry.entry_id.as_str())
            }
        }
    }
}

/// Build the flattened row list.
///
/// When `searching` is true, only entries that are not in `hidden` are shown,
/// and feeds with no visible entries disappear. Feeds are force-expanded while
/// searching, without changing the caller's expansion set.
pub(in crate::gpui) fn build_rows(
    nodes: &[FeedNode],
    expanded: &HashSet<String>,
    searching: bool,
    hidden: &HashSet<String>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    for (node_index, node) in nodes.iter().enumerate() {
        if searching {
            let visible_entries: Vec<usize> = node
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| !hidden.contains(&entry_key(&entry.feed_id, &entry.entry_id)))
                .map(|(entry_index, _)| entry_index)
                .collect();
            if visible_entries.is_empty() {
                continue;
            }
            rows.push(Row::Feed(node_index));
            rows.extend(
                visible_entries
                    .into_iter()
                    .map(|entry_index| Row::Entry(node_index, entry_index)),
            );
        } else {
            rows.push(Row::Feed(node_index));
            if expanded.contains(&node.feed.id) {
                rows.extend(
                    (0..node.entries.len()).map(|entry_index| Row::Entry(node_index, entry_index)),
                );
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use feeds_core::models::{Entry, Feed};

    fn entry(feed: &str, id: &str) -> Entry {
        Entry {
            url: format!("https://example.com/{id}"),
            title: id.to_string(),
            date: None,
            entry_id: id.to_string(),
            feed_id: feed.to_string(),
            read: false,
            author: String::new(),
        }
    }

    fn node(id: &str, entries: Vec<Entry>) -> FeedNode {
        FeedNode {
            feed: Feed {
                id: id.to_string(),
                title: id.to_string(),
                last_updated: None,
                user_title: None,
            },
            unread: i64::try_from(entries.len()).unwrap_or_default(),
            tags: Vec::new(),
            entries,
            newest_date: None,
        }
    }

    #[test]
    fn collapsed_feeds_have_no_entry_rows() {
        let nodes = vec![node("a", vec![entry("a", "1")])];
        let rows = build_rows(&nodes, &HashSet::new(), false, &HashSet::new());
        assert_eq!(rows, vec![Row::Feed(0)]);
    }

    #[test]
    fn searching_hides_feeds_without_visible_entries() {
        let nodes = vec![
            node("a", vec![entry("a", "1")]),
            node("b", vec![entry("b", "1"), entry("b", "2")]),
        ];
        let hidden = HashSet::from([entry_key("a", "1"), entry_key("b", "2")]);
        let rows = build_rows(&nodes, &HashSet::new(), true, &hidden);
        assert_eq!(rows, vec![Row::Feed(1), Row::Entry(1, 0)]);
    }
}
