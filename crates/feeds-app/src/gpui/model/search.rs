//! Search state and key helpers.

use core::ops::Range;
use std::collections::{HashMap, HashSet};

use feeds_core::fuzzy::MatchSpan;

/// Stable key for an entry across feeds.
pub(in crate::gpui) fn entry_key(feed: &str, entry: &str) -> String {
    format!("{feed}\u{0}{entry}")
}

/// Convert character-index spans into UTF-8 byte ranges for GPUI text runs.
pub(in crate::gpui) fn byte_ranges(text: &str, spans: &[MatchSpan]) -> Vec<Range<usize>> {
    spans
        .iter()
        .filter(|span| span.start < span.end)
        .filter_map(|span| {
            let start = text
                .char_indices()
                .nth(span.start)
                .map(|(index, _)| index)?;
            let end = text
                .char_indices()
                .nth(span.end)
                .map_or(text.len(), |(index, _)| index);
            Some(start..end)
        })
        .collect()
}

/// The result of a fuzzy-filter run.
#[derive(Debug, Default)]
pub(in crate::gpui) struct SearchState {
    /// Current query.
    pub query: String,
    /// Entries that did not match.
    pub hidden: HashSet<String>,
    /// Highlight spans for entries that matched.
    pub spans: HashMap<String, Vec<MatchSpan>>,
    /// Sequence number used to discard stale results.
    pub generation: u64,
}

impl SearchState {
    /// Clear the query and its results.
    pub(crate) fn clear(&mut self) {
        self.query.clear();
        self.hidden.clear();
        self.spans.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Start a new filter run and return its generation.
    pub(crate) fn begin(&mut self, query: &str) -> u64 {
        self.query = query.to_string();
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    /// Apply a result if it still belongs to the current query.
    pub(crate) fn apply(
        &mut self,
        generation: u64,
        hidden: HashSet<String>,
        spans: HashMap<String, Vec<MatchSpan>>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.hidden = hidden;
        self.spans = spans;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_spans_are_converted_to_byte_ranges() {
        let spans = [MatchSpan { start: 3, end: 8 }];
        assert_eq!(byte_ranges("Is LaTeX worth it?", &spans), vec![3..8]);
    }

    #[test]
    fn multibyte_characters_are_accounted_for() {
        let spans = [MatchSpan { start: 1, end: 2 }];
        assert_eq!(byte_ranges("äöü", &spans), vec![2..4]);
    }
}
