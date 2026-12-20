//! Feed update engine: conditional GET, parsing, de-duplication, scheduling.

use core::sync::atomic::{AtomicUsize, Ordering};

use chrono::Utc;
use futures::stream::{self, StreamExt as _};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::http::{self, ConditionalHeaders};
use crate::parse;
use crate::settings;
use crate::store::{Store, UpdateOutcome};

/// Caching info persisted for conditional GETs.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachingInfo {
    /// `ETag` header value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    /// `Last-Modified` header value.
    #[serde(rename = "last-modified", skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

impl CachingInfo {
    fn from_json(raw: Option<&str>) -> Self {
        raw.and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    }

    fn to_json(&self) -> Option<String> {
        if self.etag.is_none() && self.last_modified.is_none() {
            None
        } else {
            serde_json::to_string(self).ok()
        }
    }

    fn conditional(&self) -> ConditionalHeaders {
        ConditionalHeaders {
            if_none_match: self.etag.clone(),
            if_modified_since: self.last_modified.clone(),
        }
    }
}

/// A feed that could not be updated, with a reason suitable for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateFailure {
    /// Feed URL.
    pub url: String,
    /// Display title of the feed, falling back to its URL.
    pub title: String,
    /// Human-readable failure reason.
    pub error: String,
}

/// Report summarising a multi-feed update.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReport {
    /// Number of feeds updated successfully.
    pub updated: usize,
    /// Number of newly inserted entries across all feeds.
    pub new_entries: usize,
    /// Number of feeds that gained at least one new entry.
    pub feeds_with_new_entries: usize,
    /// Number of feeds skipped because of a rate-limit cooldown.
    pub deferred: usize,
    /// Number of feeds that failed to update.
    pub failed: usize,
    /// Details of every failed feed, including title and reason.
    pub failures: Vec<UpdateFailure>,
}

/// Fetch and store a single feed.
pub async fn update_feed(
    store: &Store,
    client: &Client,
    url: &str,
    timeout: settings::FetchTimeout,
) -> Result<UpdateOutcome> {
    match update_feed_inner(store, client, url, timeout).await {
        Ok(outcome) => Ok(outcome),
        Err(e) => {
            tracing::warn!("feed update failed for {url}: {e}");
            Err(e)
        }
    }
}

/// Fetch and store a single feed, without the surrounding failure log.
async fn update_feed_inner(
    store: &Store,
    client: &Client,
    url: &str,
    timeout: settings::FetchTimeout,
) -> Result<UpdateOutcome> {
    let state = store
        .feed_update_state(url)?
        .ok_or_else(|| Error::FeedNotFound(url.to_string()))?;
    if !state.updates_enabled {
        return Ok(noop_outcome(url, None, store));
    }
    let now = Utc::now();
    if let Some(until) = state.retry_after.filter(|until| now < *until) {
        tracing::warn!("skipping feed {url}: rate limited until {until}");
        return Ok(UpdateOutcome {
            deferred_until: Some(until),
            ..noop_outcome(url, None, store)
        });
    }
    tracing::info!("updating feed {url}");

    let caching = CachingInfo::from_json(state.caching_info.as_deref());
    let resp =
        match http::get_with_retry(client, url, &caching.conditional(), timeout.duration()).await {
            Ok(resp) => resp,
            Err(e) => {
                store.record_update_error(url, &e.to_string())?;
                return Err(e);
            }
        };

    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        tracing::debug!("feed {url} not modified (304)");
        store.apply_not_modified(url, Utc::now())?;
        return Ok(noop_outcome(url, None, store));
    }

    let status = resp.status();
    let rate_limit = (status == reqwest::StatusCode::TOO_MANY_REQUESTS).then(|| {
        let now = Utc::now();
        (now, http::retry_after_until(resp.headers(), now))
    });
    let resp = match resp.error_for_status() {
        Ok(resp) => resp,
        Err(e) => {
            if let Some((now, retry_after)) = rate_limit {
                store.record_rate_limit(url, &e.to_string(), now, retry_after)?;
            } else {
                store.record_update_error(url, &e.to_string())?;
            }
            return Err(Error::Http(e));
        }
    };

    let (etag, last_modified) = http::caching_from_response(&resp);
    let bytes = match resp.bytes().await {
        Ok(bytes) => bytes,
        Err(e) => {
            let error = Error::Http(e);
            store.record_update_error(url, &error.to_string())?;
            return Err(error);
        }
    };

    let parsed = match parse::parse_bytes(&bytes) {
        Ok(parsed) => parsed,
        Err(e) => {
            store.record_update_error(url, &e.to_string())?;
            return Err(e);
        }
    };

    let caching_json = CachingInfo {
        etag,
        last_modified,
    }
    .to_json();
    store.apply_update(url, &parsed, caching_json, Utc::now())
}

fn noop_outcome(url: &str, title: Option<String>, store: &Store) -> UpdateOutcome {
    UpdateOutcome {
        url: url.to_string(),
        title,
        new_entries: 0,
        total_entries: usize::try_from(store.entry_count(url).unwrap_or(0).max(0))
            .unwrap_or_default(),
        deferred_until: None,
    }
}

/// Update the given set of feeds concurrently.
pub async fn update_urls(
    store: &Store,
    client: &Client,
    urls: Vec<String>,
    timeout: settings::FetchTimeout,
) -> UpdateReport {
    update_urls_with_progress(store, client, urls, timeout, |_, _| {}).await
}

/// Update the given set of feeds concurrently, reporting `(done, total)` as
/// feeds finish.
///
/// The callback is invoked once with `(0, total)` before the first fetch and
/// then after every feed, whether it succeeded, failed or answered `304 Not
/// Modified`.
pub async fn update_urls_with_progress<F>(
    store: &Store,
    client: &Client,
    urls: Vec<String>,
    timeout: settings::FetchTimeout,
    progress: F,
) -> UpdateReport
where
    F: Fn(usize, usize) + Sync,
{
    let total = urls.len();
    if total == 0 {
        return UpdateReport::default();
    }
    let workers = default_workers(total);
    tracing::info!("updating {total} feed(s) with {workers} workers");
    progress(0, total);

    let done = AtomicUsize::new(0);
    let results: Vec<(String, Result<UpdateOutcome>)> = stream::iter(urls)
        .map(|url| {
            let progress = &progress;
            let done = &done;
            async move {
                let result = update_feed(store, client, &url, timeout).await;
                let completed = done.fetch_add(1, Ordering::Relaxed) + 1;
                progress(completed, total);
                (url, result)
            }
        })
        .buffer_unordered(workers)
        .collect()
        .await;

    let mut report = UpdateReport::default();
    for (url, result) in results {
        match result {
            Ok(outcome) if outcome.deferred_until.is_some() => {
                report.deferred += 1;
            }
            Ok(outcome) => {
                report.updated += 1;
                report.new_entries += outcome.new_entries;
                if outcome.new_entries > 0 {
                    report.feeds_with_new_entries += 1;
                }
            }
            // `update_feed` already logged the failing URL and reason.
            Err(e) => {
                report.failed += 1;
                report.failures.push(UpdateFailure {
                    title: failure_title(store, &url),
                    url,
                    error: e.to_string(),
                });
            }
        }
    }
    report
}

/// Best display name for a feed that failed to update.
fn failure_title(store: &Store, url: &str) -> String {
    store
        .get_feed(url)
        .ok()
        .flatten()
        .map(|feed| feed.title)
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| url.to_string())
}

/// Update all feeds, optionally honouring the schedule.
pub async fn update_feeds(
    store: &Store,
    client: &Client,
    scheduled: bool,
    timeout: settings::FetchTimeout,
) -> Result<UpdateReport> {
    update_feeds_with_progress(store, client, scheduled, timeout, |_, _| {}).await
}

/// Update all feeds, optionally honouring the schedule, reporting
/// `(done, total)` as feeds finish.
///
/// A run with no eligible feeds does not invoke the callback.
pub async fn update_feeds_with_progress<F>(
    store: &Store,
    client: &Client,
    scheduled: bool,
    timeout: settings::FetchTimeout,
    progress: F,
) -> Result<UpdateReport>
where
    F: Fn(usize, usize) + Sync,
{
    let now = Utc::now();
    let urls = store.feeds_to_update(scheduled, now)?;
    if urls.is_empty() {
        tracing::info!("no feeds to update");
        return Ok(UpdateReport::default());
    }
    Ok(update_urls_with_progress(store, client, urls, timeout, progress).await)
}

fn default_workers(feed_count: usize) -> usize {
    let cpus = std::thread::available_parallelism().map_or(1, core::num::NonZeroUsize::get);
    feed_count.min(cpus * 2).max(1)
}

/// Next scheduled update time given the default interval.
pub fn next_update_after(now: chrono::DateTime<Utc>) -> chrono::DateTime<Utc> {
    settings::next_update_time(now, settings::UpdateInterval::DEFAULT)
}
