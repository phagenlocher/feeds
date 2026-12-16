# Startup update

## Context

When the program starts, subscribed feeds should be refreshed without the user
having to press "Update Feeds". This first update of a session honours the
configured update interval (default 60 minutes): feeds whose `update_after` is
still in the future are skipped, while feeds that have never been fetched (or
are due) are updated.

## Behaviour

**Scenario: feeds are updated on startup**

**Given** the app has at least one subscribed feed
**And** a feed has never been fetched, or its `update_after` has passed
**When** the main window mounts
**Then** the root view asks `FeedService` to run
`update_feeds(scheduled: true)` once
**And** the tree is reloaded afterwards so new entries appear
**And** the status bar reads “Feeds updated” when `UpdateReport.updated` is
greater than zero (this includes feeds that answered `304 Not Modified`)
**And** the message clears after 4 seconds

**Scenario: the startup update reports progress**

**Given** at least one feed is due at startup
**When** the startup update runs
**Then** the status bar reads `Updating feeds… (x/y)` while feeds are fetched
**And** `y` is the number of due feeds
**And** the counter reaches `y/y` even when some feeds fail
**And** the suffix is cleared when the update finishes

**Scenario: no feed is due on startup**

**Given** every subscribed feed was updated less than the configured interval
ago
**When** the main window mounts
**Then** no feed is fetched
**And** no progress is reported
**And** the status bar shows no result message

**Scenario: a feed fails to update**

**Given** a feed fails to update during the startup update
**When** the update finishes
**Then** the status bar reads `Failed to update <feed title>: <reason>`
**And** the message clears after 4 seconds

**Scenario: a feed within its schedule is not refetched**

**Given** a feed was updated less than the configured interval ago
**When** the main window mounts
**Then** that feed is not fetched again

**Scenario: no feeds**

**Given** no feed is subscribed
**When** the main window mounts
**Then** no update is triggered and no status message is shown

## Reference

The startup update is a single `update_feeds(scheduled: true)` request from the
GPUI root view (`AppRoot::load_tree`), made after the first tree load. The root
checks `has_feeds` first and skips the update entirely when nothing is
subscribed. Progress and the final report arrive as `UpdateEvent`s on an
mpsc channel owned by that invocation; an update with no due feeds simply sends
nothing. The configured update interval (default 60 minutes) and the per-feed
`update_after` value are written by `feeds_core::store` (`apply_update` and
`apply_not_modified`); changing the interval shifts existing `update_after`
values to the new interval. `feeds_core::update` selects the feeds that are
due. See [`rss-atom.md`](rss-atom.md).
