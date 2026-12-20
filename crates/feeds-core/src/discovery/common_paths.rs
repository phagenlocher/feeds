//! Fallback discovery: probe well-known feed paths.

use core::time::Duration;
use std::collections::HashSet;

use futures::stream::{self, StreamExt as _};
use reqwest::Client;
use url::Url;

use crate::models::DiscoveredFeed;
use crate::parse;

/// Well-known feed paths probed relative to the site root and parent directory.
pub const FEED_PATHS: &[&str] = &[
    // WordPress core formats
    "/feed/",
    "/feed",
    "/feed/atom/",
    "/feed/rdf/",
    "/feed/rss/",
    "/feed/rss2/",
    // WordPress with plain permalinks
    "/?feed=rss2",
    "/?feed=atom",
    // Legacy WordPress feed endpoints
    "/wp-rss2.php",
    "/wp-atom.php",
    "/wp-rdf.php",
    "/wp-rss.php",
    // WordPress podcast plugins (PowerPress, Seriously Simple Podcasting)
    "/feed/podcast/",
    // Eleventy and static-site generator variants
    "/feed/feed.xml",
    "/feed.rss",
    "/feed.atom",
    // Jekyll (jekyll-feed) and static-site generators
    "/feed.xml",
    // JSON Feed
    "/feed.json",
    // Hugo default feed
    "/index.xml",
    // Static-site generator variants
    "/index.rss",
    "/index.atom",
    // Generic Atom feeds
    "/atom.xml",
    "/atom",
    // Tumblr and Ghost
    "/rss",
    "/rss/",
    // Drupal front page and generic RSS
    "/rss.xml",
    // The Verge-style publisher feeds
    "/rss/index.xml",
    // Squarespace
    "/blog?format=rss",
    // Wix
    "/blog-feed.xml",
    // HubSpot blogs
    "/blog/rss.xml",
    // Shopify blog and product collection
    "/blogs/news.atom",
    "/collections/all.atom",
    // Blogger
    "/feeds/posts/default",
    // Joomla
    "/?format=feed&type=rss",
    "/index.php?format=feed&type=rss",
    // Weebly
    "/1/feed",
];

/// Feed path suffixes probed relative to the current page URL.
pub const PAGE_FEED_PATHS: &[&str] = &[
    // WordPress archive feeds and Drupal Views
    "feed",
    "feed/",
    // TYPO3 EXT:news clean URLs and generic static page feeds
    "feed.xml",
    // Ghost archives, Webflow collections and generic page RSS
    "rss",
    "rss/",
    "rss.xml",
    // Generic Atom page feeds
    "atom.xml",
    // TYPO3 EXT:news default page type
    "?type=9818",
    // Joomla
    "?format=feed&type=rss",
    ".feed?type=rss",
    // Squarespace
    "?format=rss",
];

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const PROBE_CONCURRENCY: usize = 8;

/// Build candidate feed URLs for `url` in deterministic probe order.
pub fn probe_candidates(url: &str) -> Vec<String> {
    let Ok(parsed) = Url::parse(url) else {
        return Vec::new();
    };

    let mut candidates = CandidateList::new();

    let origin = parsed.origin().ascii_serialization();
    let Ok(root) = Url::parse(&origin) else {
        return candidates.into_urls();
    };

    let mut prefixes = vec![root.clone()];
    let stripped = parsed.path().trim_end_matches('/');
    if let Some((parent_path, _)) = stripped.rsplit_once('/')
        && !parent_path.is_empty()
    {
        let mut parent = root;
        parent.set_path(parent_path);
        prefixes.push(parent);
    }

    for prefix in &prefixes {
        for path in FEED_PATHS {
            candidates.push(prefix_candidate(prefix, path));
        }
    }
    for suffix in PAGE_FEED_PATHS {
        candidates.push(page_candidate(&parsed, suffix));
    }
    if let Some(candidate) = shopify_blog_candidate(&parsed) {
        candidates.push(candidate);
    }

    candidates.into_urls()
}

struct CandidateList {
    urls: Vec<String>,
    seen: HashSet<String>,
}

impl CandidateList {
    fn new() -> Self {
        Self {
            urls: Vec::new(),
            seen: HashSet::new(),
        }
    }

    fn push(&mut self, url: Url) {
        let url = url.to_string();
        if self.seen.insert(url.clone()) {
            self.urls.push(url);
        }
    }

    fn into_urls(self) -> Vec<String> {
        self.urls
    }
}

/// Derive Shopify's `/blogs/<handle>.atom` feed from a blog page URL.
fn shopify_blog_candidate(page: &Url) -> Option<Url> {
    let mut segments = page.path_segments()?;
    if segments.next() != Some("blogs") {
        return None;
    }
    let handle = segments.next()?;
    if handle.is_empty() {
        return None;
    }
    let mut url = page.clone();
    url.set_path(&format!("/blogs/{handle}.atom"));
    url.set_query(None);
    Some(url)
}

fn prefix_candidate(base: &Url, path: &str) -> Url {
    let (path_part, query) = split_path_query(path);
    let path_prefix = base.path().trim_end_matches('/');
    let mut url = base.clone();
    if path_part.starts_with('/') {
        url.set_path(&format!("{path_prefix}{path_part}"));
    } else {
        url.set_path(&format!("{path_prefix}/{path_part}"));
    }
    url.set_query(query);
    url
}

fn page_candidate(page: &Url, suffix: &str) -> Url {
    let mut url = page.clone();
    if let Some(query) = suffix.strip_prefix('?') {
        url.set_query(Some(query));
        return url;
    }
    let (suffix_path, query) = split_path_query(suffix);
    let page_path = page.path();
    let combined = if suffix_path.starts_with('.') {
        format!("{}{suffix_path}", page_path.trim_end_matches('/'))
    } else {
        let base = if page_path.ends_with('/') {
            page_path.to_string()
        } else {
            format!("{page_path}/")
        };
        format!("{base}{}", suffix_path.trim_start_matches('/'))
    };
    url.set_path(&combined);
    url.set_query(query);
    url
}

fn split_path_query(path: &str) -> (&str, Option<&str>) {
    match path.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path, None),
    }
}

/// Probe `url`'s origin, parent directory and current page for common feed
/// paths.
pub async fn probe_common_paths(client: &Client, url: &str) -> Vec<DiscoveredFeed> {
    let candidates = probe_candidates(url);
    let mut probed: Vec<(usize, DiscoveredFeed)> = stream::iter(candidates.into_iter().enumerate())
        .map(|(index, feed_url)| {
            let client = client.clone();
            async move {
                probe_feed(&client, &feed_url)
                    .await
                    .map(|feed| (index, feed))
            }
        })
        .buffer_unordered(PROBE_CONCURRENCY)
        .filter_map(|result| async move { result })
        .collect()
        .await;
    probed.sort_by_key(|(index, _)| *index);

    let mut feeds = Vec::new();
    let mut seen = HashSet::new();
    for (_, feed) in probed {
        if seen.insert(feed.url.clone()) {
            feeds.push(feed);
        }
    }
    feeds
}

async fn probe_feed(client: &Client, feed_url: &str) -> Option<DiscoveredFeed> {
    tracing::debug!("probing common feed URL: {feed_url}");
    let resp = client
        .get(feed_url)
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let final_url = resp.url().to_string();
    let bytes = resp.bytes().await.ok()?;
    let parsed = parse::parse_bytes(&bytes).ok()?;
    let title = parsed
        .title
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| final_url.clone());
    Some(DiscoveredFeed {
        url: final_url,
        title,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_root_parent_and_page_candidates() {
        let candidates = probe_candidates("https://example.com/blog/post/");
        assert!(candidates.contains(&"https://example.com/feed/".to_string()));
        assert!(candidates.contains(&"https://example.com/blog/feed/".to_string()));
        assert!(candidates.contains(&"https://example.com/blog/post/feed/".to_string()));
    }

    #[test]
    fn builds_query_candidates_for_root_and_pages() {
        let root = probe_candidates("https://example.com/");
        assert!(root.contains(&"https://example.com/blog?format=rss".to_string()));

        let page = probe_candidates("https://example.com/blog");
        assert!(page.contains(&"https://example.com/blog?format=rss".to_string()));
    }

    #[test]
    fn builds_extension_style_candidates() {
        let candidates = probe_candidates("https://example.com/blog/");
        assert!(candidates.contains(&"https://example.com/blog.feed?type=rss".to_string()));
    }

    #[test]
    fn derives_shopify_blog_candidates() {
        let candidates = probe_candidates("https://example.com/blogs/journal/post");
        assert!(candidates.contains(&"https://example.com/blogs/journal.atom".to_string()));
    }

    #[test]
    fn deduplicates_candidates() {
        let candidates = probe_candidates("https://example.com/");
        let unique: HashSet<_> = candidates.iter().collect();
        assert_eq!(unique.len(), candidates.len());
    }
}
