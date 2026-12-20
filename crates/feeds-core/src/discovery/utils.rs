//! Shared helpers for feed discovery.

use core::time::Duration;

use reqwest::Client;

use crate::models::DiscoveredFeed;
use crate::parse;

/// Timeout used when validating candidate feed URLs.
pub const FEED_TIMEOUT: Duration = Duration::from_secs(10);

/// Fetch `feed_url` and confirm it returns parseable feed content.
///
/// Returns a one-element vector on success, or an empty vector.
pub async fn validate_feed(client: &Client, feed_url: &str) -> Vec<DiscoveredFeed> {
    tracing::debug!("trying candidate feed URL: {feed_url}");
    let resp = match client.get(feed_url).timeout(FEED_TIMEOUT).send().await {
        Ok(resp) => resp,
        Err(e) => {
            tracing::debug!("feed {feed_url} is not valid (http: {e})");
            return Vec::new();
        }
    };
    let resp = match resp.error_for_status() {
        Ok(resp) => resp,
        Err(e) => {
            tracing::debug!("feed {feed_url} is not valid (status: {e})");
            return Vec::new();
        }
    };
    let final_url = resp.url().to_string();
    let Ok(bytes) = resp.bytes().await else {
        return Vec::new();
    };
    match parse::parse_bytes(&bytes) {
        Ok(parsed) => vec![DiscoveredFeed {
            title: parsed.title.unwrap_or_else(|| final_url.clone()),
            url: final_url,
        }],
        Err(error) => {
            tracing::debug!("feed {feed_url} is not valid (parse: {error})");
            Vec::new()
        }
    }
}
