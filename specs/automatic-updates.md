# Automatic updates

## Context

When the program starts, subscribed feeds should be refreshed without the user
having to press "Update Feeds". After that, the app periodically checks for
feeds that need updating for as long as it remains open. Both checks honour the
configured update interval (default 60 minutes): feeds whose `update_after` is
still in the future are skipped, while feeds that have never been fetched (or
are due) are updated.

## Behaviour

**Scenario: feeds are updated on startup**

**Given** the app has at least one subscribed feed
**And** a feed has never been fetched, or its `update_after` has passed
**When** the main window mounts
**Then** the root view checks for due feeds and asks `FeedService` to run
`update_feeds(scheduled: true)` once
**And** the tree is reloaded afterwards so new entries appear
**And** the status bar reads “Feeds updated” when `UpdateReport.updated` is
greater than zero (this includes feeds that answered `304 Not Modified`)
**And** the message clears after 4 seconds

**Scenario: a scheduled update stores new entries**
**Given** a startup or periodic update inserts entries into at least one feed
**When** the update finishes
**Then** a desktop notification is shown unless desktop notifications are
disabled in Settings
**And** its message reads `X new entries in Y feeds`, using singular nouns
when `X` or `Y` is 1
**And** `X` is the total number of inserted entries
**And** `Y` is the number of feeds that gained at least one entry, not the
number of feeds that were fetched

**Scenario: a scheduled update stores nothing new**
**Given** every successful feed update inserts no entries, including
`304 Not Modified` responses
**When** the update finishes
**Then** no desktop notification is shown

**Scenario: a scheduled update stores new entries but another feed fails**
**Given** at least one feed gains new entries and another feed fails
**When** the update finishes
**Then** the desktop notification names the new entries and contributing feeds
**And** the status bar still reports the failure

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

**Given** a feed fails to update during a scheduled check
**When** the update finishes
**Then** the status bar reads `Failed to update <feed title>: <reason>`
**And** the message clears after 4 seconds

**Scenario: a feed within its schedule is not refetched**

**Given** a feed was updated less than the configured interval ago
**When** the main window mounts
**Then** that feed is not fetched again

**Scenario: no feeds at startup**

**Given** no feed is subscribed
**When** the main window mounts
**Then** no update is triggered and no status message is shown

**Scenario: a feed is rate-limited during an automatic update**
**Given** a feed answers `429 Too Many Requests` during a startup or periodic
update
**When** later automatic checks run
**Then** that feed is skipped until the cooldown from `Retry-After`, falling
back to six hours when the header is unusable
**And** other due feeds continue to update normally

**Scenario: feeds are updated on a periodic check**

**Given** the app is running
**And** at least one feed is due
**When** one configured update interval elapses
**Then** the root view checks for due feeds
**And** runs `update_feeds(scheduled: true)`
**And** progress, result messages and the tree reload follow the same
behaviour as the startup update

**Scenario: the next periodic check is scheduled after the update finishes**

**Given** a periodic update is running
**When** the update finishes
**Then** the next periodic check is scheduled one configured interval after
completion
**And** the interval is not measured from when the previous check started

**Scenario: a periodic check finds nothing due**

**Given** the app is running
**And** every subscribed feed was updated less than the configured interval ago
**When** one configured update interval elapses
**Then** no feed is fetched
**And** no progress is reported
**And** the status bar shows no result message
**And** the tree is not reloaded

**Scenario: periodic checks skip while busy**

**Given** the app is running and another operation is in progress
**When** one configured update interval elapses
**Then** the periodic check does not start another update

**Scenario: changing the interval restarts the periodic timer**

**Given** the app is running with a periodic timer
**When** the user saves a new update interval in Settings
**Then** the previous periodic timer is discarded
**And** the next periodic check occurs one new interval after saving
**And** no feed update is triggered immediately

**Scenario: no feeds at a periodic check**

**Given** no feed is subscribed
**When** one configured update interval elapses
**Then** no update is triggered and no status message is shown

## Reference

> **Note:** The update interval is not a strict wall-clock schedule. A feed
> becomes eligible one interval after its last successful update or `304 Not
> Modified` response, and the next periodic timer is armed one interval after
> the previous check or update completes. A full cycle therefore takes roughly
> the configured interval plus the update duration. Failed updates are retried
> on the next cycle, and saving a new interval restarts the timer from the time
> of saving without triggering an immediate update.

The initial check runs after the first tree load in `AppRoot::load_tree`.
`AppRoot::schedule_next_periodic_check` arms a single one-shot timer for the
configured update interval and bumps `periodic_generation`; older timers stop
when their generation no longer matches. The timer invokes
`AppRoot::check_for_updates`, which reschedules the next timer when no update
starts. When an update starts, the next timer is scheduled from the terminal
`UpdateEvent` instead, so the interval is measured from update completion.
Saving a new interval reschedules the timer immediately.

Both startup and periodic paths use `AppRoot::check_for_updates`, which skips
and reschedules when `status.busy`, asks `FeedService::has_due_feeds` (backed
by `Feeds::has_due_feeds` and `Store::feeds_to_update(true, now)`), and only
calls `start_update(true)` when at least one feed is due. Progress and the
final report arrive as `UpdateEvent`s on an mpsc channel owned by that
invocation. The configured update interval
(default 60 minutes) and the per-feed `update_after` value are written by
`feeds_core::store` (`apply_update` and `apply_not_modified`); changing the
interval shifts existing `update_after` values to the new interval.
`feeds_core::update` selects the feeds that are due. See
[`rss-atom.md`](rss-atom.md).
