//! Feed discovery pipeline.
//!
//! Stages, tried in order, with the first non-empty handler result winning:
//!
//! 1. Platform pre-handlers (Substack, Medium, Reddit, YouTube)
//! 2. Direct feed parsing of the fetched response
//! 3. HTML `<link rel="alternate">` tags
//! 4. HTTP `Link` headers (RFC 8288)
//! 5. Common-path probing

pub mod common_paths;
pub mod html;
pub mod link_header;
pub mod medium;
pub mod reddit;
pub mod substack;
pub mod utils;
pub mod youtube;

use core::time::Duration;

use reqwest::{Client, Response, header};

use crate::error::Result;
use crate::http::{self, ConditionalHeaders};
use crate::models::DiscoveredFeed;
use crate::parse;

/// Recognised feed MIME types for autodiscovery.
pub const FEED_MIME_TYPES: [&str; 3] = [
    "application/rss+xml",
    "application/atom+xml",
    "application/feed+json",
];

/// Whether `mime` is a recognised feed MIME type.
pub fn is_feed_mime(mime: &str) -> bool {
    FEED_MIME_TYPES.contains(&mime)
}

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);

/// Discover feed URLs from `url`.
pub async fn discover_feeds(client: &Client, url: &str) -> Result<Vec<DiscoveredFeed>> {
    tracing::info!("discovering feeds from {url}");

    // Stage 1: platform pre-handlers.
    for feeds in [
        substack::try_substack(client, url).await,
        medium::try_medium(client, url).await,
        reddit::try_reddit(client, url).await,
        youtube::try_youtube(client, url).await,
    ] {
        if !feeds.is_empty() {
            return Ok(feeds);
        }
    }

    // Stage 2..5: fetch and inspect the response.
    tracing::debug!("trying page URL for feed discovery: {url}");
    let resp = match http::get_with_retry(
        client,
        url,
        &ConditionalHeaders::default(),
        DISCOVERY_TIMEOUT,
    )
    .await
    .and_then(|r| r.error_for_status().map_err(crate::error::Error::Http))
    {
        Ok(resp) => resp,
        Err(e) => {
            tracing::warn!("failed to fetch {url} for feed discovery: {e}");
            // Surface the failure instead of reporting "no feeds found": the
            // user needs to distinguish a broken URL from a network/server
            // error.
            return Err(e);
        }
    };

    Ok(extract_feeds_from_response(client, resp, url).await)
}

async fn extract_feeds_from_response(
    client: &Client,
    resp: Response,
    original_url: &str,
) -> Vec<DiscoveredFeed> {
    let final_url = resp.url().to_string();
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let link_header = resp
        .headers()
        .get(header::LINK)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let Ok(bytes) = resp.bytes().await else {
        return Vec::new();
    };

    let mut candidates = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Method 1: the response itself is a feed.
    if let Ok(parsed) = parse::parse_bytes(&bytes) {
        tracing::debug!(
            "{original_url} is a feed directly (version={})",
            parsed.version
        );
        let title = parsed.title.filter(|t| !t.trim().is_empty());
        return vec![DiscoveredFeed {
            url: original_url.to_string(),
            title: title.unwrap_or_else(|| original_url.to_string()),
        }];
    }

    let is_html =
        content_type.contains("text/html") || content_type.contains("application/xhtml+xml");

    // Method 2: HTML <link> tags.
    if is_html {
        let text = String::from_utf8_lossy(&bytes);
        for feed in html::extract_feed_links(&text, &final_url) {
            if seen.insert(feed.url.clone()) {
                candidates.push(feed);
            }
        }
    }

    // Method 3: HTTP Link headers.
    if let Some(header_value) = link_header {
        for feed in link_header::parse_link_header(&header_value, &final_url) {
            if seen.insert(feed.url.clone()) {
                candidates.push(feed);
            }
        }
    }

    let mut feeds: Vec<DiscoveredFeed> = Vec::new();
    let mut validated_urls = std::collections::HashSet::new();
    let mut probed = false;

    for candidate in candidates {
        if let Some(validated) = utils::validate_feed(client, &candidate.url)
            .await
            .into_iter()
            .next()
        {
            if validated_urls.insert(validated.url.clone()) {
                feeds.push(DiscoveredFeed {
                    url: validated.url,
                    ..candidate
                });
            }
            continue;
        }
        if is_html && !probed {
            probed = true;
            append_probed_feeds(client, &final_url, &mut feeds, &mut validated_urls).await;
        }
    }

    // Method 4: common-path probing (HTML only, when no candidate was valid
    // or any advertised candidate failed validation).
    if feeds.is_empty() && is_html && !probed {
        append_probed_feeds(client, &final_url, &mut feeds, &mut validated_urls).await;
    }

    feeds
}

async fn append_probed_feeds(
    client: &Client,
    url: &str,
    feeds: &mut Vec<DiscoveredFeed>,
    seen: &mut std::collections::HashSet<String>,
) {
    for feed in common_paths::probe_common_paths(client, url).await {
        if seen.insert(feed.url.clone()) {
            feeds.push(feed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_feed_mime_types() {
        assert!(is_feed_mime("application/rss+xml"));
        assert!(is_feed_mime("application/atom+xml"));
        assert!(is_feed_mime("application/feed+json"));
        assert!(!is_feed_mime("text/html"));
    }
}
