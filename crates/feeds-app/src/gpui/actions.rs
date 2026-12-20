//! Actions and key bindings.

#![allow(
    clippy::wildcard_imports,
    reason = "GPUI Kit exposes its API through a prelude-style glob"
)]
#![expect(
    clippy::derive_partial_eq_without_eq,
    reason = "gpui_kit::actions! generates types deriving PartialEq without Eq"
)]

use gpui_kit::base::actions::{SelectLeft, SelectRight};
use gpui_kit::*;

/// Key context for the in-window menu bar.
pub(super) const MENU_BAR_CONTEXT: &str = "FeedsMenuBar";

gpui_kit::actions!(
    feeds,
    [
        AddFeed,
        UpdateFeeds,
        ExportOpml,
        ImportOpml,
        ToggleSearch,
        ToggleTagFilter,
        ManageTags,
        OpenSettings,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        OpenSelected,
        Dismiss,
        ReportIssue,
        About,
        ToggleMenuBar
    ]
);

/// Activate the row at `index` (double click or explicit open).
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct ActivateRow {
    /// Flattened row index.
    pub index: usize,
}

/// Copy `url` to the clipboard.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct CopyUrl {
    /// URL to copy.
    pub url: String,
}

/// Mark one entry read or unread.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct MarkEntry {
    /// Feed URL.
    pub feed: String,
    /// Entry id.
    pub entry: String,
    /// Desired read state.
    pub read: bool,
}

/// Mark every entry of a feed as read.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct MarkAllRead {
    /// Feed URL.
    pub feed: String,
}

/// Remove a feed.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct RemoveFeed {
    /// Feed URL.
    pub feed: String,
}

/// Open the prune dialog for a feed.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct PruneFeed {
    /// Feed URL.
    pub feed: String,
}

/// Open the tag dialog for a feed.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct TagFeed {
    /// Feed URL.
    pub feed: String,
}

/// Open the rename dialog for a feed.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct RenameFeed {
    /// Feed URL.
    pub feed: String,
}

/// Update one feed.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct UpdateFeed {
    /// Feed URL.
    pub feed: String,
}

/// Set the active tag filter (`""` = all, `"__untagged__"` = untagged,
/// otherwise a tag name).
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = feeds, no_json)]
pub(super) struct SetTagFilter {
    /// Filter value.
    pub filter: String,
}

/// Bind the application shortcuts.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-n", AddFeed, None),
        KeyBinding::new("ctrl-r", UpdateFeeds, None),
        KeyBinding::new("ctrl-f", ToggleSearch, None),
        KeyBinding::new("ctrl-t", ToggleTagFilter, None),
        KeyBinding::new("ctrl-=", ZoomIn, None),
        KeyBinding::new("ctrl-shift-=", ZoomIn, None),
        KeyBinding::new("ctrl-+", ZoomIn, None),
        KeyBinding::new("ctrl--", ZoomOut, None),
        KeyBinding::new("ctrl-0", ZoomReset, None),
        KeyBinding::new("escape", Dismiss, None),
        KeyBinding::new("f10", ToggleMenuBar, None),
        KeyBinding::new("left", SelectLeft, Some(MENU_BAR_CONTEXT)),
        KeyBinding::new("right", SelectRight, Some(MENU_BAR_CONTEXT)),
    ]);
}
