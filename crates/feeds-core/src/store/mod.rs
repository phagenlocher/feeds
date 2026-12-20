//! SQLite storage for feeds, entries, read state and tags.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::datetime;
use crate::error::{Error, Result};
use crate::models::{Entry, Feed, FeedNode, ParsedFeed, newest_entry_date};
use crate::settings;

/// Current on-disk schema version.
pub const SCHEMA_VERSION: i64 = 2;

/// Fallback cooldown for a `429 Too Many Requests` without a usable
/// `Retry-After` header.
const RATE_LIMIT_COOLDOWN_HOURS: i64 = 6;

/// Read a setting from an open connection.
fn stored_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?)
}

/// Read the configured update interval from an open connection.
fn stored_update_interval(conn: &Connection) -> Result<settings::UpdateInterval> {
    let raw = stored_setting(conn, settings::SETTING_UPDATE_INTERVAL)?;
    Ok(settings::UpdateInterval::parse(raw.as_deref()))
}

/// Write the update interval and shift existing feed schedules to the new
/// interval. Runs inside the caller's transaction.
fn write_update_interval(
    conn: &Connection,
    interval: settings::UpdateInterval,
) -> Result<settings::UpdateInterval> {
    let old = stored_update_interval(conn)?;
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![
            settings::SETTING_UPDATE_INTERVAL,
            interval.as_minutes().to_string()
        ],
    )?;
    if old != interval {
        let delta = interval.duration_since(old);
        let scheduled: Vec<(String, String)> = {
            let mut stmt =
                conn.prepare("SELECT url, update_after FROM feeds WHERE update_after IS NOT NULL")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (url, after) in scheduled {
            if let Ok(after) = datetime::parse(&after)
                && let Some(shifted) = after.checked_add_signed(delta)
            {
                conn.execute(
                    "UPDATE feeds SET update_after = ?2 WHERE url = ?1",
                    params![url, datetime::format(&shifted)],
                )?;
            }
        }
    }
    Ok(interval)
}

const DDL: &str = r"
CREATE TABLE IF NOT EXISTS feeds (
    url             TEXT PRIMARY KEY NOT NULL,
    title           TEXT,
    link            TEXT,
    updated         TEXT,
    user_title      TEXT,
    caching_info    TEXT,
    update_after    TEXT,
    last_retrieved  TEXT,
    last_updated    TEXT,
    added           TEXT NOT NULL,
    last_exception  TEXT,
    stale           INTEGER NOT NULL DEFAULT 0,
    updates_enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS entries (
    id            TEXT NOT NULL,
    feed          TEXT NOT NULL REFERENCES feeds(url) ON DELETE CASCADE,
    title         TEXT,
    link          TEXT,
    updated       TEXT,
    published     TEXT,
    author        TEXT,
    read          INTEGER NOT NULL DEFAULT 0,
    read_modified TEXT,
    added         TEXT NOT NULL,
    recent_sort   TEXT NOT NULL,
    PRIMARY KEY (id, feed)
);

CREATE INDEX IF NOT EXISTS entries_by_recent ON entries (recent_sort DESC, feed, id);
CREATE INDEX IF NOT EXISTS entries_by_feed   ON entries (feed);

CREATE TABLE IF NOT EXISTS feed_tags (
    feed  TEXT NOT NULL REFERENCES feeds(url) ON DELETE CASCADE,
    key   TEXT NOT NULL,
    PRIMARY KEY (feed, key)
);

CREATE TABLE IF NOT EXISTS app_settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tag_colors (
    tag   TEXT PRIMARY KEY NOT NULL,
    color TEXT NOT NULL
);
";

fn migrate_to_v2(conn: &Connection) -> Result<()> {
    conn.execute_batch("ALTER TABLE feeds ADD COLUMN rate_limited_until TEXT")?;
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version < 2 {
        let tx = conn.transaction()?;
        migrate_to_v2(&tx)?;
        tx.pragma_update(None, "user_version", 2)?;
        tx.commit()?;
        tracing::info!("migrated feeds database from schema v{version} to v{SCHEMA_VERSION}");
    }
    Ok(())
}

/// Filter for [`Store::get_feeds`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagFilter {
    /// All feeds (no tag filtering).
    All,
    /// Feeds that have no tags at all.
    Untagged,
    /// Feeds that have any of the given tags (OR semantics).
    Tags(Vec<String>),
}

/// State needed by the update engine for a single feed.
#[derive(Debug, Clone)]
pub struct FeedUpdateState {
    /// Feed URL.
    pub url: String,
    /// Stored caching info (`ETag` / `Last-Modified`) as raw JSON.
    pub caching_info: Option<String>,
    /// Whether updates are enabled.
    pub updates_enabled: bool,
    /// Whether the feed is marked stale.
    pub stale: bool,
    /// When the feed becomes eligible for a scheduled update.
    pub update_after: Option<DateTime<Utc>>,
    /// When a rate-limit cooldown ends and updates may resume.
    pub retry_after: Option<DateTime<Utc>>,
}

/// A handle to the feeds database.
#[derive(Debug)]
pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    /// Open (creating if needed) a store at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Error::DataDir(format!("{}: {e}", parent.display())))?;
        }
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    /// Open an in-memory store (used by tests).
    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(DDL)?;
        migrate(&mut conn)?;
        tracing::info!("opened feeds database (schema v{SCHEMA_VERSION})");
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Subscribe to a feed URL. If `exist_ok` is true, an existing feed is
    /// left untouched; otherwise a duplicate is reported as an error.
    pub fn add_feed(&self, url: &str, exist_ok: bool) -> Result<()> {
        tracing::info!("subscribing to feed {url}");
        let now = datetime::format(&datetime::now());
        let conn = self.lock();
        let changed = conn.execute(
            "INSERT INTO feeds (url, added) VALUES (?1, ?2)
             ON CONFLICT(url) DO NOTHING",
            params![url, now],
        )?;
        if changed == 0 && !exist_ok {
            return Err(Error::Database(rusqlite::Error::QueryReturnedNoRows));
        }
        Ok(())
    }

    /// Remove a feed and all its entries/tags (cascade).
    pub fn delete_feed(&self, url: &str) -> Result<()> {
        tracing::info!("unsubscribing feed {url}");
        self.lock()
            .execute("DELETE FROM feeds WHERE url = ?1", params![url])?;
        Ok(())
    }

    /// Whether a feed exists.
    pub fn feed_exists(&self, url: &str) -> Result<bool> {
        let count: i64 = self.lock().query_row(
            "SELECT COUNT(*) FROM feeds WHERE url = ?1",
            params![url],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    /// Total number of feeds.
    pub fn feed_count(&self) -> Result<i64> {
        let count: i64 = self
            .lock()
            .query_row("SELECT COUNT(*) FROM feeds", [], |r| r.get(0))?;
        Ok(count)
    }

    /// Whether the store contains at least one feed.
    pub fn has_feeds(&self) -> Result<bool> {
        Ok(self.feed_count()? > 0)
    }

    /// List feeds, optionally filtered by tags.
    ///
    /// Includes feeds that are hidden from the tree (see
    /// [`Store::get_visible_feeds`]); used for export.
    pub fn get_feeds(&self, filter: TagFilter) -> Result<Vec<Feed>> {
        self.query_feeds(filter, false)
    }

    /// List feeds to display in the tree.
    ///
    /// A feed is hidden until it has a title, a user title, or at least one
    /// entry, so a feed whose first update failed (e.g. imported while its
    /// server was down) does not show up as an empty row. The subscription is
    /// kept and the feed reappears once a later update gives it a title or an
    /// entry.
    pub fn get_visible_feeds(&self, filter: TagFilter) -> Result<Vec<Feed>> {
        self.query_feeds(filter, true)
    }

    /// List the visible feeds with the data the tree renders.
    ///
    /// Each node bundles the feed, its unread count, its tags, its entries
    /// (newest first) and the publication date of its newest entry. Hidden
    /// feeds (see [`Store::get_visible_feeds`]) are excluded.
    pub fn get_feed_nodes(&self, filter: TagFilter) -> Result<Vec<FeedNode>> {
        let feeds = self.get_visible_feeds(filter)?;
        let mut nodes = Vec::with_capacity(feeds.len());
        for feed in feeds {
            let unread = self.unread_count(&feed.id)?;
            let tags = self.get_tags(&feed.id)?;
            let entries = self.get_entries(&feed.id)?;
            nodes.push(FeedNode {
                newest_date: newest_entry_date(&entries),
                feed,
                unread,
                tags,
                entries,
            });
        }
        Ok(nodes)
    }

    fn query_feeds(&self, filter: TagFilter, visible_only: bool) -> Result<Vec<Feed>> {
        let conn = self.lock();

        let mut conditions: Vec<String> = Vec::new();
        let mut bound: Vec<String> = Vec::new();
        let mut distinct = "";
        let mut join = "";
        match &filter {
            TagFilter::All => {}
            TagFilter::Untagged => {
                conditions.push(
                    "NOT EXISTS (SELECT 1 FROM feed_tags t WHERE t.feed = f.url)".to_string(),
                );
            }
            TagFilter::Tags(tags) => {
                distinct = "DISTINCT ";
                join = " JOIN feed_tags t ON t.feed = f.url";
                let placeholders = vec!["?"; tags.len()].join(",");
                conditions.push(format!("t.key IN ({placeholders})"));
                bound.clone_from(tags);
            }
        }
        if visible_only {
            conditions.push(
                "((f.title IS NOT NULL AND TRIM(f.title) <> '') \
                 OR (f.user_title IS NOT NULL AND TRIM(f.user_title) <> '') \
                 OR EXISTS (SELECT 1 FROM entries e WHERE e.feed = f.url))"
                    .to_string(),
            );
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", conditions.join(" AND "))
        };
        let sql = format!(
            "SELECT {distinct}f.url, f.title, f.user_title, f.last_updated \
             FROM feeds f{join}{where_clause} \
             ORDER BY COALESCE(f.user_title, f.title, f.url) COLLATE NOCASE"
        );

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bound.iter()), row_to_feed)?;
        let feeds = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(feeds)
    }

    /// Fetch a single feed by URL.
    pub fn get_feed(&self, url: &str) -> Result<Option<Feed>> {
        let conn = self.lock();
        let mut stmt =
            conn.prepare("SELECT url, title, user_title, last_updated FROM feeds WHERE url = ?1")?;
        let mut rows = stmt.query(params![url])?;
        match rows.next()? {
            Some(row) => Ok(Some(row_to_feed(row)?)),
            None => Ok(None),
        }
    }

    /// Set a custom user title for a feed.
    pub fn set_feed_user_title(&self, url: &str, title: &str) -> Result<()> {
        tracing::info!("setting user title for feed {url} to '{title}'");
        self.lock().execute(
            "UPDATE feeds SET user_title = ?2 WHERE url = ?1",
            params![url, title],
        )?;
        Ok(())
    }

    /// List entries of a feed ordered by recency.
    pub fn get_entries(&self, feed: &str) -> Result<Vec<Entry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, feed, title, link, updated, published, author, read
             FROM entries WHERE feed = ?1
             ORDER BY recent_sort DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![feed], row_to_entry)?;
        let entries = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entries)
    }

    /// Number of entries in a feed.
    pub fn entry_count(&self, feed: &str) -> Result<i64> {
        let count: i64 = self.lock().query_row(
            "SELECT COUNT(*) FROM entries WHERE feed = ?1",
            params![feed],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    /// Number of unread entries in a feed.
    pub fn unread_count(&self, feed: &str) -> Result<i64> {
        let count: i64 = self.lock().query_row(
            "SELECT COUNT(*) FROM entries WHERE feed = ?1 AND read = 0",
            params![feed],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    /// Mark a single entry read or unread.
    pub fn set_entry_read(&self, feed: &str, entry_id: &str, read: bool) -> Result<()> {
        let now = datetime::format(&datetime::now());
        self.lock().execute(
            "UPDATE entries SET read = ?3, read_modified = ?4 WHERE feed = ?1 AND id = ?2",
            params![feed, entry_id, i64::from(read), now],
        )?;
        Ok(())
    }

    /// Mark every entry in a feed as read.
    pub fn mark_all_as_read(&self, feed: &str) -> Result<usize> {
        let now = datetime::format(&datetime::now());
        let changed = self.lock().execute(
            "UPDATE entries SET read = 1, read_modified = ?2 WHERE feed = ?1 AND read = 0",
            params![feed, now],
        )?;
        tracing::info!("marked {changed} entries read in feed {feed}");
        Ok(changed)
    }

    /// Keep only the `n` most recent entries; return how many were deleted.
    pub fn prune_feed(&self, feed: &str, n: i64) -> Result<usize> {
        let conn = self.lock();
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM entries WHERE feed = ?1",
            params![feed],
            |r| r.get(0),
        )?;
        if total <= n {
            return Ok(0);
        }
        let deleted = conn.execute(
            "DELETE FROM entries WHERE feed = ?1 AND id NOT IN (
                 SELECT id FROM entries WHERE feed = ?1
                 ORDER BY recent_sort DESC, id DESC LIMIT ?2
             )",
            params![feed, n],
        )?;
        tracing::info!("pruned {deleted} entries from feed {feed} (keeping {n})");
        Ok(deleted)
    }

    /// Return the tag names of a feed.
    pub fn get_tags(&self, feed: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT key FROM feed_tags WHERE feed = ?1 ORDER BY key")?;
        let rows = stmt.query_map(params![feed], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Add a tag on a feed.
    pub fn set_tag(&self, feed: &str, key: &str) -> Result<()> {
        tracing::info!("setting tag '{key}' on feed {feed}");
        self.lock().execute(
            "INSERT INTO feed_tags (feed, key) VALUES (?1, ?2)
             ON CONFLICT(feed, key) DO NOTHING",
            params![feed, key],
        )?;
        Ok(())
    }

    /// Remove a tag from a feed.
    pub fn delete_tag(&self, feed: &str, key: &str) -> Result<()> {
        tracing::info!("removing tag '{key}' from feed {feed}");
        self.lock().execute(
            "DELETE FROM feed_tags WHERE feed = ?1 AND key = ?2",
            params![feed, key],
        )?;
        Ok(())
    }

    /// All distinct tag keys across all feeds, sorted.
    pub fn tag_keys(&self) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT DISTINCT key FROM feed_tags ORDER BY key")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Rename a tag across all feeds.
    pub fn rename_tag(&self, old: &str, new: &str) -> Result<()> {
        tracing::info!("renaming tag '{old}' to '{new}'");
        let conn = self.lock();
        conn.execute(
            "DELETE FROM feed_tags WHERE key = ?1 AND feed IN (
                SELECT feed FROM feed_tags WHERE key = ?2)",
            params![new, old],
        )?;
        conn.execute(
            "UPDATE feed_tags SET key = ?1 WHERE key = ?2",
            params![new, old],
        )?;
        Ok(())
    }

    /// Delete a tag from all feeds.
    pub fn delete_tag_globally(&self, key: &str) -> Result<()> {
        tracing::info!("deleting tag '{key}' from all feeds");
        self.lock()
            .execute("DELETE FROM feed_tags WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// Return feeds eligible for update.
    ///
    /// Manual runs ignore the normal interval and are selected even during a
    /// rate-limit cooldown so `update_feed` can report the deferral. Scheduled
    /// runs skip feeds in a cooldown.
    pub fn feeds_to_update(&self, scheduled: bool, now: DateTime<Utc>) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT url, update_after, rate_limited_until
             FROM feeds
             WHERE updates_enabled = 1
             ORDER BY url",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut urls = Vec::new();
        for row in rows {
            let (url, update_after, retry_after) = row?;
            if !scheduled {
                urls.push(url);
                continue;
            }
            if datetime::parse_opt(retry_after).is_some_and(|after| now < after) {
                continue;
            }
            let eligible = match datetime::parse_opt(update_after) {
                None => true,
                Some(after) => now >= after,
            };
            if eligible {
                urls.push(url);
            }
        }
        Ok(urls)
    }

    /// Load update state for a single feed.
    pub fn feed_update_state(&self, url: &str) -> Result<Option<FeedUpdateState>> {
        let conn = self.lock();
        let row = conn
            .query_row(
                "SELECT url, caching_info, updates_enabled, stale,
                        update_after, rate_limited_until
                 FROM feeds
                 WHERE url = ?1",
                params![url],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(url, caching_info, enabled, stale, after, retry_after)| FeedUpdateState {
                url,
                caching_info,
                updates_enabled: enabled != 0,
                stale: stale != 0,
                update_after: datetime::parse_opt(after),
                retry_after: datetime::parse_opt(retry_after),
            },
        ))
    }

    /// Apply the results of a successful fetch+parse for a feed.
    ///
    /// Entries are ordered by their published (or, failing that, updated)
    /// date; entries without any date fall back to the moment they were first
    /// imported. The sort key is set when an entry is first stored and is not
    /// changed by later fetches.
    pub fn apply_update(
        &self,
        url: &str,
        parsed: &ParsedFeed,
        caching_info: Option<String>,
        now: DateTime<Utc>,
    ) -> Result<UpdateOutcome> {
        let now_s = datetime::format(&now);
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let interval_minutes = stored_update_interval(&tx)?;

        let mut new_entries = 0usize;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO entries
                     (id, feed, title, link, updated, published, author, read, read_modified, added, recent_sort)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, NULL, ?8, ?9)
                 ON CONFLICT(id, feed) DO NOTHING",
            )?;
            let mut update_metadata = tx.prepare_cached(
                "UPDATE entries
                 SET title = ?3, link = ?4, updated = ?5, published = ?6, author = ?7
                 WHERE feed = ?1 AND id = ?2
                   AND (title IS NOT ?3
                     OR link IS NOT ?4
                     OR updated IS NOT ?5
                     OR published IS NOT ?6
                     OR author IS NOT ?7)",
            )?;
            for entry in &parsed.entries {
                let updated = entry.updated.map(|d| datetime::format(&d));
                let published = entry.published.map(|d| datetime::format(&d));
                let recent_sort =
                    datetime::format(&entry.published.or(entry.updated).unwrap_or(now));
                let inserted = insert.execute(params![
                    entry.id,
                    url,
                    entry.title,
                    entry.link,
                    updated,
                    published,
                    entry.author,
                    now_s,
                    recent_sort,
                ])?;
                if inserted > 0 {
                    new_entries += 1;
                } else {
                    update_metadata.execute(params![
                        url,
                        entry.id,
                        entry.title,
                        entry.link,
                        updated,
                        published,
                        entry.author,
                    ])?;
                }
            }
        }

        tx.execute(
            "UPDATE feeds SET
                 title = COALESCE(?2, title),
                 link = COALESCE(?3, link),
                 updated = COALESCE(?4, updated),
                 caching_info = ?5,
                 last_retrieved = ?6,
                 last_updated = ?6,
                 last_exception = NULL,
                 stale = 0,
                 rate_limited_until = NULL,
                 update_after = ?7
             WHERE url = ?1",
            params![
                url,
                parsed.title,
                parsed.link,
                parsed.updated.map(|d| datetime::format(&d)),
                caching_info,
                now_s,
                datetime::format(&settings::next_update_time(now, interval_minutes)),
            ],
        )?;

        tx.commit()?;

        Ok(UpdateOutcome {
            url: url.to_string(),
            title: parsed.title.clone(),
            new_entries,
            total_entries: parsed.entries.len(),
            deferred_until: None,
        })
    }

    /// Record a failed update attempt.
    pub fn record_update_error(&self, url: &str, message: &str) -> Result<()> {
        let now = datetime::format(&datetime::now());
        self.lock().execute(
            "UPDATE feeds SET last_exception = ?2, last_retrieved = ?3 WHERE url = ?1",
            params![url, message, now],
        )?;
        Ok(())
    }

    /// Record a `429 Too Many Requests` response. Use the server's
    /// `Retry-After` deadline when available, otherwise defer for six hours.
    /// An existing later cooldown is preserved.
    pub fn record_rate_limit(
        &self,
        url: &str,
        message: &str,
        now: DateTime<Utc>,
        server_retry_after: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let now_s = datetime::format(&now);
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let candidate = server_retry_after
            .unwrap_or_else(|| now + chrono::Duration::hours(RATE_LIMIT_COOLDOWN_HOURS));
        let existing = tx
            .query_row(
                "SELECT rate_limited_until FROM feeds WHERE url = ?1",
                params![url],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let retry_after =
            datetime::parse_opt(existing).map_or(candidate, |existing| existing.max(candidate));
        tx.execute(
            "UPDATE feeds SET last_exception = ?2, last_retrieved = ?3,
                 rate_limited_until = ?4
             WHERE url = ?1",
            params![url, message, now_s, datetime::format(&retry_after)],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Handle a `304 Not Modified` response: push the next scheduled
    /// update forward and clear any previous error.
    pub fn apply_not_modified(&self, url: &str, now: DateTime<Utc>) -> Result<()> {
        let conn = self.lock();
        let interval_minutes = stored_update_interval(&conn)?;
        let next = datetime::format(&settings::next_update_time(now, interval_minutes));
        conn.execute(
            "UPDATE feeds SET last_retrieved = ?2, update_after = ?3, last_exception = NULL,
                 rate_limited_until = NULL
             WHERE url = ?1",
            params![url, datetime::format(&now), next],
        )?;
        Ok(())
    }

    /// Store the caching info (ETag/Last-Modified) for a feed.
    pub fn set_caching_info(&self, url: &str, caching_info: Option<&str>) -> Result<()> {
        self.lock().execute(
            "UPDATE feeds SET caching_info = ?2 WHERE url = ?1",
            params![url, caching_info],
        )?;
        Ok(())
    }

    /// Get a persisted application setting.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Persist an application setting, replacing any previous value.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        tracing::info!("setting '{key}' to '{value}'");
        self.lock().execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Persist the automatic update interval and shift existing feed
    /// schedules to the new interval.
    pub fn set_update_interval(&self, minutes: i64) -> Result<settings::UpdateInterval> {
        let interval = settings::UpdateInterval::normalize(minutes);
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let interval = write_update_interval(&tx, interval)?;
        tx.commit()?;
        tracing::info!(
            "setting '{key}' to '{value}'",
            key = settings::SETTING_UPDATE_INTERVAL,
            value = interval.as_minutes()
        );
        Ok(interval)
    }

    /// Persist the settings stored in `app_settings` and shift existing feed
    /// schedules when the update interval changes.
    ///
    /// Tag colours live in their own table and are not written here.
    pub fn save_settings(&self, settings: &settings::Settings) -> Result<settings::Settings> {
        let mut settings = settings.clone();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        settings.update_interval_minutes =
            write_update_interval(&tx, settings.update_interval_minutes)?;
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![settings::SETTING_APPEARANCE, settings.appearance.as_str()],
        )?;
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![
                settings::SETTING_FONT_SIZE,
                settings.font_size.as_pixels().to_string()
            ],
        )?;
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![
                settings::SETTING_FETCH_TIMEOUT,
                settings.fetch_timeout_seconds.as_seconds().to_string()
            ],
        )?;
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![
                settings::SETTING_NOTIFICATIONS,
                settings.notifications_enabled.is_enabled().to_string()
            ],
        )?;
        tx.commit()?;
        tracing::info!(
            "saved settings: font size {}, interval {} minute(s), timeout {} second(s), appearance {}, notifications {}",
            settings.font_size.as_pixels(),
            settings.update_interval_minutes.as_minutes(),
            settings.fetch_timeout_seconds.as_seconds(),
            settings.appearance.as_str(),
            settings.notifications_enabled.is_enabled()
        );
        Ok(settings)
    }

    /// Remove a persisted application setting.
    pub fn delete_setting(&self, key: &str) -> Result<()> {
        tracing::info!("removing setting '{key}'");
        self.lock()
            .execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// The color assigned to a tag, if any.
    pub fn get_tag_color(&self, tag: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT color FROM tag_colors WHERE tag = ?1",
                params![tag],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Assign a color to a tag, replacing any previous one.
    pub fn set_tag_color(&self, tag: &str, color: &str) -> Result<()> {
        tracing::info!("setting color of tag '{tag}' to {color}");
        self.lock().execute(
            "INSERT INTO tag_colors (tag, color) VALUES (?1, ?2)
             ON CONFLICT(tag) DO UPDATE SET color = excluded.color",
            params![tag, color],
        )?;
        Ok(())
    }

    /// Remove the color assigned to a tag.
    pub fn delete_tag_color(&self, tag: &str) -> Result<()> {
        tracing::info!("removing color of tag '{tag}'");
        self.lock()
            .execute("DELETE FROM tag_colors WHERE tag = ?1", params![tag])?;
        Ok(())
    }

    /// All assigned tag colors, keyed by tag name.
    pub fn all_tag_colors(&self) -> Result<BTreeMap<String, String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT tag, color FROM tag_colors ORDER BY tag")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<BTreeMap<_, _>>>()?)
    }
}

/// Summary of an applied update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateOutcome {
    /// Feed URL.
    pub url: String,
    /// Feed title after the update, if present.
    pub title: Option<String>,
    /// Number of entries newly inserted.
    pub new_entries: usize,
    /// Number of entries seen in the feed.
    pub total_entries: usize,
    /// Set when the update was skipped because of a rate-limit cooldown.
    pub deferred_until: Option<DateTime<Utc>>,
}

fn row_to_feed(row: &Row<'_>) -> rusqlite::Result<Feed> {
    let url: String = row.get(0)?;
    let raw_title: Option<String> = row.get(1)?;
    let user_title: Option<String> = row.get(2)?;
    let last_updated: Option<String> = row.get(3)?;
    let title = user_title
        .clone()
        .or(raw_title)
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_default();
    Ok(Feed {
        id: url,
        title,
        last_updated: datetime::parse_opt(last_updated),
        user_title,
    })
}

fn row_to_entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    let id: String = row.get(0)?;
    let feed: String = row.get(1)?;
    let title: Option<String> = row.get(2)?;
    let link: Option<String> = row.get(3)?;
    let updated: Option<String> = row.get(4)?;
    let published: Option<String> = row.get(5)?;
    let author: Option<String> = row.get(6)?;
    let read: i64 = row.get(7)?;
    // The publication date is the entry's date; feeds that publish none fall
    // back to the update date.
    let date = datetime::parse_opt(published).or_else(|| datetime::parse_opt(updated));
    Ok(Entry {
        url: link.unwrap_or_default(),
        title: title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "No Title".to_string()),
        date,
        entry_id: id,
        feed_id: feed,
        read: read != 0,
        author: author.unwrap_or_default(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::models::{ParsedEntry, ParsedFeed};

    const FEED: &str = "https://example.com/feed";

    type EntryColumns = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );

    fn at(raw: &str) -> DateTime<Utc> {
        datetime::parse(raw).unwrap()
    }

    fn entry(id: &str, title: Option<&str>) -> ParsedEntry {
        ParsedEntry {
            id: id.to_string(),
            title: title.map(str::to_string),
            link: None,
            updated: None,
            published: None,
            author: None,
        }
    }

    fn parsed(entries: Vec<ParsedEntry>) -> ParsedFeed {
        ParsedFeed {
            title: Some("Example".to_string()),
            link: None,
            updated: None,
            author: None,
            version: "rss20".to_string(),
            entries,
        }
    }

    fn total_changes(store: &Store) -> i64 {
        store
            .lock()
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap()
    }

    fn entry_columns(store: &Store, id: &str) -> EntryColumns {
        store
            .lock()
            .query_row(
                "SELECT title, link, updated, published, author
                 FROM entries WHERE feed = ?1 AND id = ?2",
                params![FEED, id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap()
    }

    #[test]
    fn unchanged_entries_are_not_rewritten() {
        let store = Store::open_in_memory().unwrap();
        store.add_feed(FEED, true).unwrap();
        let feed = parsed(vec![entry("a", Some("A")), entry("b", Some("B"))]);
        let now = at("2026-01-01T00:00:00Z");

        let before = total_changes(&store);
        let first = store.apply_update(FEED, &feed, None, now).unwrap();
        assert_eq!(first.new_entries, 2);
        // Two inserted entries plus the feed row update.
        assert_eq!(total_changes(&store) - before, 3);

        let before = total_changes(&store);
        let second = store.apply_update(FEED, &feed, None, now).unwrap();
        assert_eq!(second.new_entries, 0);
        // Only the feed row is written; the unchanged entries are untouched.
        assert_eq!(total_changes(&store) - before, 1);
    }

    #[test]
    fn only_new_and_changed_entries_are_written() {
        let store = Store::open_in_memory().unwrap();
        store.add_feed(FEED, true).unwrap();
        store
            .apply_update(
                FEED,
                &parsed(vec![
                    entry("same", Some("Same")),
                    entry("edit", Some("Old")),
                ]),
                None,
                at("2026-01-01T00:00:00Z"),
            )
            .unwrap();
        store.set_entry_read(FEED, "edit", true).unwrap();

        let before_row: (i64, Option<String>, String, String) = store
            .lock()
            .query_row(
                "SELECT read, read_modified, added, recent_sort
                 FROM entries WHERE feed = ?1 AND id = ?2",
                params![FEED, "edit"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();

        let before = total_changes(&store);
        let outcome = store
            .apply_update(
                FEED,
                &parsed(vec![
                    entry("same", Some("Same")),
                    entry("edit", Some("New")),
                    entry("fresh", Some("Fresh")),
                ]),
                None,
                at("2026-01-02T00:00:00Z"),
            )
            .unwrap();

        assert_eq!(outcome.new_entries, 1);
        assert_eq!(total_changes(&store) - before, 3);

        let after_row: (i64, Option<String>, String, String) = store
            .lock()
            .query_row(
                "SELECT read, read_modified, added, recent_sort
                 FROM entries WHERE feed = ?1 AND id = ?2",
                params![FEED, "edit"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(after_row, before_row);
        assert_eq!(entry_columns(&store, "edit").0.as_deref(), Some("New"));
    }

    #[test]
    fn metadata_changes_handle_null_transitions() {
        let store = Store::open_in_memory().unwrap();
        store.add_feed(FEED, true).unwrap();
        let now = at("2026-01-01T00:00:00Z");
        let empty = entry("entry", None);
        store
            .apply_update(FEED, &parsed(vec![empty.clone()]), None, now)
            .unwrap();

        let before = total_changes(&store);
        let outcome = store
            .apply_update(FEED, &parsed(vec![empty.clone()]), None, now)
            .unwrap();
        assert_eq!(outcome.new_entries, 0);
        assert_eq!(total_changes(&store) - before, 1);

        let mut populated = empty;
        populated.title = Some("Title".to_string());
        populated.link = Some("https://example.com/entry".to_string());
        populated.updated = Some(at("2026-01-01T01:00:00Z"));
        populated.published = Some(at("2026-01-01T02:00:00Z"));
        populated.author = Some("Alice".to_string());
        let before = total_changes(&store);
        store
            .apply_update(FEED, &parsed(vec![populated.clone()]), None, now)
            .unwrap();
        assert_eq!(total_changes(&store) - before, 2);
        assert_eq!(
            entry_columns(&store, "entry"),
            (
                Some("Title".to_string()),
                Some("https://example.com/entry".to_string()),
                Some(datetime::format(&at("2026-01-01T01:00:00Z"))),
                Some(datetime::format(&at("2026-01-01T02:00:00Z"))),
                Some("Alice".to_string()),
            )
        );

        let before = total_changes(&store);
        store
            .apply_update(FEED, &parsed(vec![entry("entry", None)]), None, now)
            .unwrap();
        assert_eq!(total_changes(&store) - before, 2);
        assert_eq!(
            entry_columns(&store, "entry"),
            (None, None, None, None, None)
        );
    }

    #[test]
    fn duplicate_ids_in_one_update_count_once() {
        let store = Store::open_in_memory().unwrap();
        store.add_feed(FEED, true).unwrap();
        let outcome = store
            .apply_update(
                FEED,
                &parsed(vec![
                    entry("duplicate", Some("First")),
                    entry("duplicate", Some("Second")),
                ]),
                None,
                at("2026-01-01T00:00:00Z"),
            )
            .unwrap();
        assert_eq!(outcome.new_entries, 1);
        assert_eq!(store.entry_count(FEED).unwrap(), 1);
        assert_eq!(
            entry_columns(&store, "duplicate").0.as_deref(),
            Some("Second")
        );
    }
}
