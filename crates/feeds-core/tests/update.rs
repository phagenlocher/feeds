//! Integration tests for the update engine (conditional GET + parsing).

use feeds_core::Feeds;
use httpmock::prelude::*;

const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>Example Feed</title>
    <link>https://example.com</link>
    <item>
      <title>First Post</title>
      <link>https://example.com/post/1</link>
      <guid>post-1</guid>
      <pubDate>Mon, 06 Sep 2010 00:01:00 +0000</pubDate>
    </item>
    <item>
      <title>Second Post</title>
      <link>https://example.com/post/2</link>
      <guid>post-2</guid>
      <pubDate>Tue, 07 Sep 2010 00:01:00 +0000</pubDate>
    </item>
  </channel>
</rss>"#;

const SINGLE: &str = r#"<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>Single Feed</title>
    <link>https://example.com</link>
    <item>
      <title>Only Post</title>
      <link>https://example.com/only</link>
      <guid>only</guid>
      <pubDate>Mon, 06 Sep 2010 00:01:00 +0000</pubDate>
    </item>
  </channel>
</rss>"#;

#[tokio::test]
async fn updates_feed_and_stores_entries() {
    let server = MockServer::start();
    let feed = server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let url = server.url("/feed");
    feeds.add_feed(&url).unwrap();

    let outcome = feeds.update_feed(&url).await.unwrap();
    assert_eq!(outcome.new_entries, 2);
    assert_eq!(feeds.store().entry_count(&url).unwrap(), 2);

    let stored = feeds.get_feed(&url).unwrap().unwrap();
    assert_eq!(stored.display_title(), "Example Feed");
    feed.assert();
}

#[tokio::test]
async fn sends_conditional_headers_and_handles_304() {
    let server = MockServer::start();
    let fresh = server.mock(|when, then| {
        when.method(GET)
            .path("/feed")
            .header_missing("if-none-match");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .header("etag", "\"v1\"")
            .body(RSS);
    });
    let not_modified = server.mock(|when, then| {
        when.method(GET)
            .path("/feed")
            .header("if-none-match", "\"v1\"");
        then.status(304);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let url = server.url("/feed");
    feeds.add_feed(&url).unwrap();

    feeds.update_feed(&url).await.unwrap();
    fresh.assert();

    let second = feeds.update_feed(&url).await.unwrap();
    assert_eq!(second.new_entries, 0);
    not_modified.assert();
    assert_eq!(feeds.store().entry_count(&url).unwrap(), 2);
}

#[tokio::test]
async fn uses_the_configured_fetch_timeout() {
    use core::time::Duration;

    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/slow");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .delay(Duration::from_secs(2))
            .body(RSS);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let url = server.url("/slow");
    feeds.add_feed(&url).unwrap();
    let mut settings = feeds.get_settings().unwrap();
    settings.fetch_timeout_seconds = feeds_core::FetchTimeout::from_seconds(1).unwrap();
    feeds.save_settings(&settings).unwrap();

    assert!(feeds.update_feed(&url).await.is_err());
    assert_eq!(feeds.store().entry_count(&url).unwrap(), 0);
}

#[tokio::test]
async fn records_error_on_http_failure() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/broken");
        then.status(500);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let url = server.url("/broken");
    feeds.add_feed(&url).unwrap();

    assert!(feeds.update_feed(&url).await.is_err());
    let state = feeds.store().feed_update_state(&url).unwrap().unwrap();
    assert_eq!(state.retry_after, None);
}

#[tokio::test]
async fn rate_limit_defers_feed_for_six_hours() {
    let server = MockServer::start();
    let limited = server.mock(|when, then| {
        when.method(GET).path("/limited");
        then.status(429);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let url = server.url("/limited");
    feeds.add_feed(&url).unwrap();

    let before = chrono::Utc::now();
    assert!(feeds.update_feed(&url).await.is_err());
    let after = chrono::Utc::now();
    limited.assert_calls(1);

    let retry_after = feeds
        .store()
        .feed_update_state(&url)
        .unwrap()
        .unwrap()
        .retry_after
        .unwrap();
    assert!(retry_after >= before + chrono::Duration::hours(6));
    assert!(retry_after <= after + chrono::Duration::hours(6));

    let store = feeds.store();
    let before_expiry = retry_after - chrono::Duration::seconds(1);
    let no_feeds = Vec::<String>::new();
    assert_eq!(
        store.feeds_to_update(true, before_expiry).unwrap(),
        no_feeds
    );
    assert_eq!(
        store.feeds_to_update(false, before_expiry).unwrap(),
        vec![url.clone()]
    );
    assert_eq!(
        store.feeds_to_update(true, retry_after).unwrap(),
        vec![url.clone()]
    );

    let deferred = feeds.update_feed(&url).await.unwrap();
    assert_eq!(deferred.deferred_until, Some(retry_after));
    let report = feeds.update_feeds(false).await.unwrap();
    assert_eq!(report.deferred, 1);
    assert_eq!(report.updated, 0);
    assert_eq!(report.failed, 0);
    limited.assert_calls(1);
}

#[tokio::test]
async fn retry_after_header_sets_the_rate_limit_cooldown() {
    let server = MockServer::start();
    for (path, seconds) in [("/shorter", 60), ("/longer", 43_200)] {
        server.mock(|when, then| {
            when.method(GET).path(path);
            then.status(429).header("retry-after", seconds.to_string());
        });
    }

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let shorter = server.url("/shorter");
    let longer = server.url("/longer");
    feeds.add_feed(&shorter).unwrap();
    feeds.add_feed(&longer).unwrap();

    let before = chrono::Utc::now();
    assert!(feeds.update_feed(&shorter).await.is_err());
    assert!(feeds.update_feed(&longer).await.is_err());
    let after = chrono::Utc::now();

    let retry_after = |url: &str| {
        feeds
            .store()
            .feed_update_state(url)
            .unwrap()
            .unwrap()
            .retry_after
            .unwrap()
    };
    let short_deadline = retry_after(&shorter);
    assert!(short_deadline >= before + chrono::Duration::seconds(60));
    assert!(short_deadline <= after + chrono::Duration::seconds(60));

    let long_deadline = retry_after(&longer);
    assert!(long_deadline >= before + chrono::Duration::hours(12));
    assert!(long_deadline <= after + chrono::Duration::hours(12));
}

#[tokio::test]
async fn report_counts_feeds_that_gained_new_entries() {
    let server = MockServer::start();
    for path in ["/two", "/one", "/unchanged"] {
        let body = if path == "/one" { SINGLE } else { RSS };
        server.mock(|when, then| {
            when.method(GET).path(path);
            then.status(200)
                .header("content-type", "application/rss+xml")
                .body(body);
        });
    }
    server.mock(|when, then| {
        when.method(GET).path("/broken");
        then.status(500);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    for path in ["/two", "/one", "/unchanged", "/broken"] {
        feeds.add_feed(&server.url(path)).unwrap();
    }
    feeds.update_feed(&server.url("/unchanged")).await.unwrap();

    let report = feeds.update_feeds(false).await.unwrap();
    assert_eq!(report.updated, 3);
    assert_eq!(report.failed, 1);
    assert_eq!(report.new_entries, 3);
    assert_eq!(report.feeds_with_new_entries, 2);
}

#[tokio::test]
async fn report_counts_no_contributing_feeds_when_nothing_is_new() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    feeds.add_feed(&server.url("/feed")).unwrap();
    feeds.update_feeds(false).await.unwrap();

    let report = feeds.update_feeds(false).await.unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(report.new_entries, 0);
    assert_eq!(report.feeds_with_new_entries, 0);
}

#[tokio::test]
async fn failed_feeds_are_counted_and_others_still_update() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });
    server.mock(|when, then| {
        when.method(GET).path("/broken");
        then.status(500);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    let broken = server.url("/broken");
    feeds.add_feed(&server.url("/feed")).unwrap();
    feeds.add_feed(&broken).unwrap();
    feeds.set_feed_user_title(&broken, "Broken Feed").unwrap();

    let report = feeds.update_feeds(false).await.unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(report.failed, 1);
    assert_eq!(report.new_entries, 2);
    assert_eq!(report.failures.len(), 1);
    let failure = &report.failures[0];
    assert_eq!(failure.url, broken);
    assert_eq!(failure.title, "Broken Feed");
    assert!(failure.error.contains("http error"), "{}", failure.error);
}

#[tokio::test]
async fn update_progress_reports_initial_and_completed_counts() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/a");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });
    server.mock(|when, then| {
        when.method(GET).path("/b");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    feeds.add_feed(&server.url("/a")).unwrap();
    feeds.add_feed(&server.url("/b")).unwrap();

    let events = std::sync::Mutex::new(Vec::new());
    let report = feeds
        .update_feeds_with_progress(false, |done, total| {
            events.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();

    assert_eq!(report.updated, 2);
    let events = events.into_inner().unwrap();
    assert_eq!(events.first(), Some(&(0, 2)));
    assert_eq!(events.last(), Some(&(2, 2)));
    assert_eq!(events.len(), 3);
    assert!(
        events
            .windows(2)
            .all(|pair| pair[0].1 == 2 && pair[1].0 > pair[0].0),
        "{events:?}"
    );
}

#[tokio::test]
async fn update_progress_advances_past_failed_feeds() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });
    server.mock(|when, then| {
        when.method(GET).path("/broken");
        then.status(500);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    feeds.add_feed(&server.url("/feed")).unwrap();
    feeds.add_feed(&server.url("/broken")).unwrap();

    let events = std::sync::Mutex::new(Vec::new());
    let report = feeds
        .update_feeds_with_progress(false, |done, total| {
            events.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();

    assert_eq!(report.failed, 1);
    assert_eq!(events.into_inner().unwrap().last(), Some(&(2, 2)));
}

#[tokio::test]
async fn update_progress_is_silent_when_no_feed_is_due() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body(RSS);
    });

    let dir = tempfile::tempdir().unwrap();
    let feeds = Feeds::open(Some(dir.path().to_path_buf())).unwrap();
    feeds.add_feed(&server.url("/feed")).unwrap();
    feeds.update_feeds(false).await.unwrap();

    let events = std::sync::Mutex::new(Vec::new());
    let report = feeds
        .update_feeds_with_progress(true, |done, total| {
            events.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();

    assert_eq!(report.updated, 0);
    assert_eq!(events.into_inner().unwrap(), Vec::<(usize, usize)>::new());
}
