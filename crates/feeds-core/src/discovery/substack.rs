//! Substack feed discovery.

use core::time::Duration;
use std::collections::HashSet;

use reqwest::Client;
use scraper::{Html, Selector};
use url::Url;

use super::utils::validate_feed;
use crate::models::DiscoveredFeed;

const PROFILE_TIMEOUT: Duration = Duration::from_secs(10);

/// Internal or non-publication subdomains that must not be treated as feeds.
const RESERVED_SUBDOMAINS: &[&str] = &["www", "api", "app", "support", "help", "blog"];

/// Return the feed URL for a Substack publication URL (`*.substack.com`).
pub fn publication_feed_url(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let hostname = parsed.host_str()?.to_ascii_lowercase();
    let subdomain = hostname.strip_suffix(".substack.com")?;
    if subdomain.is_empty() || RESERVED_SUBDOMAINS.contains(&subdomain) {
        return None;
    }
    Some(format!("https://{hostname}/feed"))
}

/// Return the normalised profile page URL for a `substack.com/@HANDLE` URL.
pub fn profile_page_url(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let hostname = parsed.host_str()?.to_ascii_lowercase();
    if hostname != "substack.com" && hostname != "www.substack.com" {
        return None;
    }
    let mut segments = parsed.path().split('/').filter(|s| !s.is_empty());
    let handle = segments.next()?;
    if !handle.starts_with('@') || handle.len() <= 1 || segments.next().is_some() {
        return None;
    }
    Some(format!("https://substack.com/{handle}"))
}

/// Extract candidate publication subdomains linked from a Substack profile page.
///
/// Returns unique lowercase subdomains in document order, ignoring internal
/// Substack hosts and links outside `*.substack.com`.
pub fn publication_hosts_from_html(html: &str, page_url: &str) -> Vec<String> {
    let base_url = Url::parse(page_url).ok();
    let document = Html::parse_document(html);
    let Ok(selector) = Selector::parse("a[href]") else {
        return Vec::new();
    };

    let mut hosts = Vec::new();
    let mut seen = HashSet::new();
    for element in document.select(&selector) {
        let Some(href) = element.value().attr("href") else {
            continue;
        };
        let resolved = base_url
            .as_ref()
            .and_then(|base| base.join(href).ok())
            .or_else(|| Url::parse(href).ok());
        let Some(resolved) = resolved else {
            continue;
        };
        let Some(host) = resolved.host_str() else {
            continue;
        };
        let host = host.to_ascii_lowercase();
        let Some(subdomain) = host.strip_suffix(".substack.com") else {
            continue;
        };
        if subdomain.is_empty() || RESERVED_SUBDOMAINS.contains(&subdomain) {
            continue;
        }
        if seen.insert(host.clone()) {
            hosts.push(host);
        }
    }
    hosts
}

/// Discover a Substack feed from `url`.
pub async fn try_substack(client: &Client, url: &str) -> Vec<DiscoveredFeed> {
    if let Some(feed_url) = publication_feed_url(url) {
        tracing::info!("detected Substack publication: {feed_url}");
        return validate_feed(client, &feed_url).await;
    }

    let Some(profile_url) = profile_page_url(url) else {
        return Vec::new();
    };
    tracing::info!("detected Substack profile: {profile_url}");
    tracing::debug!("trying Substack profile URL: {profile_url}");

    let resp = match client
        .get(&profile_url)
        .timeout(PROFILE_TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
    {
        Ok(resp) => resp,
        Err(e) => {
            tracing::debug!("failed to fetch Substack profile {profile_url}: {e}");
            return Vec::new();
        }
    };
    let final_url = resp.url().to_string();
    let Ok(bytes) = resp.bytes().await else {
        return Vec::new();
    };
    let html = String::from_utf8_lossy(&bytes);
    let mut feeds = Vec::new();
    for host in publication_hosts_from_html(&html, &final_url) {
        let feed_url = format!("https://{host}/feed");
        feeds.extend(validate_feed(client, &feed_url).await);
    }
    feeds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_url_maps_to_feed() {
        assert_eq!(
            publication_feed_url("https://michaeljburry.substack.com/"),
            Some("https://michaeljburry.substack.com/feed".to_string())
        );
        assert_eq!(publication_feed_url("https://substack.com/feed"), None);
        assert_eq!(publication_feed_url("https://www.substack.com/"), None);
        assert_eq!(publication_feed_url("https://example.com/"), None);
    }

    #[test]
    fn profile_url_ignores_query_and_trailing_slash() {
        assert_eq!(
            profile_page_url("https://substack.com/@michaeljburry?utm_source=explore_sidebar"),
            Some("https://substack.com/@michaeljburry".to_string())
        );
        assert_eq!(
            profile_page_url("https://www.substack.com/@alice/"),
            Some("https://substack.com/@alice".to_string())
        );
        assert_eq!(profile_page_url("https://substack.com/"), None);
        assert_eq!(profile_page_url("https://substack.com/@alice/post"), None);
        assert_eq!(profile_page_url("https://example.com/@alice"), None);
    }

    #[test]
    fn extracts_publication_hosts_from_profile_html() {
        let html = r#"<html><body>
            <a href="https://michaeljburry.substack.com/?utm_campaign=profile_chips">Cassandra</a>
            <a href="https://michaeljburry.substack.com/subscribe">Subscribe</a>
            <a href="https://other.substack.com/">Other</a>
            <a href="https://substack.com/@michaeljburry">Profile</a>
            <a href="https://www.substack.com/">Home</a>
            <a href="https://example.com/">External</a>
        </body></html>"#;
        assert_eq!(
            publication_hosts_from_html(html, "https://substack.com/@michaeljburry"),
            vec![
                "michaeljburry.substack.com".to_string(),
                "other.substack.com".to_string()
            ]
        );
    }

    #[test]
    fn resolves_relative_publication_links() {
        let html = r#"<a href="//michaeljburry.substack.com/">Cassandra</a>"#;
        assert_eq!(
            publication_hosts_from_html(html, "https://substack.com/@michaeljburry"),
            vec!["michaeljburry.substack.com".to_string()]
        );
    }
}
