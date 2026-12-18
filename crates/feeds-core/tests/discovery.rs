//! Integration tests for the discovery pipeline.

use feeds_core::discovery;
use feeds_core::http;
use httpmock::prelude::*;

fn client() -> reqwest::Client {
    http::build_client(feeds_core::USER_AGENT)
}

#[tokio::test]
async fn detects_a_direct_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/feed.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Direct</title></channel></rss>");
    });

    let url = server.url("/feed.xml");
    let feeds = discovery::discover_feeds(&client(), &url).await.unwrap();
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].url, url);
    assert_eq!(feeds[0].title, "Direct");
}

#[tokio::test]
async fn detects_html_link_tags() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/blog");
        then.status(200).header("content-type", "text/html").body(
            r#"<html><head>
                    <link rel="alternate" type="application/rss+xml" title="RSS" href="/feed.xml">
                </head><body></body></html>"#,
        );
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/feed.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Feed title</title></channel></rss>");
    });

    let url = server.url("/blog");
    let feeds = discovery::discover_feeds(&client(), &url).await.unwrap();
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].url, server.url("/feed.xml"));
    assert_eq!(feeds[0].title, "RSS");
    feed.assert();
}

#[tokio::test]
async fn detects_link_header() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/page");
        then.status(200)
            .header("content-type", "text/html")
            .header(
                "link",
                "</feed.xml>; rel=\"alternate\"; type=\"application/rss+xml\"",
            )
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/feed.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Feed title</title></channel></rss>");
    });

    let url = server.url("/page");
    let feeds = discovery::discover_feeds(&client(), &url).await.unwrap();
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].url, server.url("/feed.xml"));
    feed.assert();
}

#[tokio::test]
async fn excludes_broken_advertised_feeds() {
    // Both HTML and HTTP Link advertisements must be validated, including
    // redirects back to the page (as on ithinkilikeyou.net).
    for in_html in [true, false] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/");
            let then = then.status(200).header("content-type", "text/html");
            if in_html {
                then.body(
                    r#"<html><head>
                        <link rel="alternate" type="application/rss+xml" href="/feed/">
                        <link rel="alternate" type="application/rss+xml" href="/malformed.xml">
                        <link rel="alternate" type="application/rss+xml" href="/unavailable.xml">
                        <link rel="alternate" type="application/rss+xml" title="Comments" href="/comments/feed/">
                    </head></html>"#,
                );
            } else {
                then.header(
                    "link",
                    concat!(
                        r#"</feed/>; rel="alternate"; type="application/rss+xml","#,
                        r#"</malformed.xml>; rel="alternate"; type="application/rss+xml","#,
                        r#"</unavailable.xml>; rel="alternate"; type="application/rss+xml","#,
                        r#"</comments/feed/>; rel="alternate"; type="application/rss+xml"; title="Comments""#
                    ),
                )
                .body("<html></html>");
            }
        });
        let redirected = server.mock(|when, then| {
            when.method(GET).path("/feed/");
            then.status(301).header("location", server.url("/"));
        });
        let malformed = server.mock(|when, then| {
            when.method(GET).path("/malformed.xml");
            then.status(200)
                .header("content-type", "application/rss+xml")
                .body("not a feed");
        });
        let unavailable = server.mock(|when, then| {
            when.method(GET).path("/unavailable.xml");
            then.status(503);
        });
        let comments = server.mock(|when, then| {
            when.method(GET).path("/comments/feed/");
            then.status(200)
                .header("content-type", "application/rss+xml")
                .body("<rss version=\"2.0\"><channel><title>Comments feed</title></channel></rss>");
        });

        let feeds = discovery::discover_feeds(&client(), &server.url("/"))
            .await
            .unwrap();
        assert_eq!(
            feeds,
            vec![feeds_core::DiscoveredFeed {
                url: server.url("/comments/feed/"),
                title: "Comments".to_string(),
            }]
        );
        redirected.assert_calls(2);
        malformed.assert();
        unavailable.assert();
        comments.assert();
    }
}

#[tokio::test]
async fn deduplicates_advertised_feeds_after_validation_and_preserves_order() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .header(
                "link",
                concat!(
                    r#"</old.xml>; rel="alternate"; type="application/rss+xml","#,
                    r#"</current.xml>; rel="alternate"; type="application/rss+xml""#
                ),
            )
            .body(
                r#"<html><head>
                    <link rel="alternate" type="application/rss+xml" title="RSS" href="/old.xml">
                    <link rel="alternate" type="application/feed+json" title="JSON" href="/feed.json">
                </head></html>"#,
            );
    });
    let redirected = server.mock(|when, then| {
        when.method(GET).path("/old.xml");
        then.status(301)
            .header("location", server.url("/current.xml"));
    });
    server.mock(|when, then| {
        when.method(GET).path("/current.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Current</title></channel></rss>");
    });
    let json = server.mock(|when, then| {
        when.method(GET).path("/feed.json");
        then.status(200)
            .header("content-type", "application/feed+json")
            .body(
                r#"{"version":"https://jsonfeed.org/version/1.1","title":"JSON feed","items":[]}"#,
            );
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![
            feeds_core::DiscoveredFeed {
                url: server.url("/current.xml"),
                title: "RSS".to_string(),
            },
            feeds_core::DiscoveredFeed {
                url: server.url("/feed.json"),
                title: "JSON".to_string(),
            },
        ]
    );
    redirected.assert();
    json.assert();
}

#[tokio::test]
async fn accepts_an_advertised_feed_without_a_title() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200).header("content-type", "text/html").body(
            r#"<link rel="alternate" type="application/rss+xml" title="Untitled" href="/untitled.xml">"#,
        );
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/untitled.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].url, server.url("/untitled.xml"));
    assert_eq!(feeds[0].title, "Untitled");
    feed.assert();
}

#[tokio::test]
async fn validates_a_feed_without_a_title() {
    let server = MockServer::start();
    let feed = server.mock(|when, then| {
        when.method(GET).path("/untitled.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel></channel></rss>");
    });

    let url = server.url("/untitled.xml");
    let feeds = discovery::utils::validate_feed(&client(), &url).await;
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: url.clone(),
            title: url,
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn probes_common_paths_when_all_advertised_feeds_are_invalid() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .header(
                "link",
                r#"</missing.xml>; rel="alternate"; type="application/rss+xml""#,
            )
            .body(r#"<link rel="alternate" type="application/rss+xml" href="/missing.xml">"#);
    });
    let missing = server.mock(|when, then| {
        when.method(GET).path("/missing.xml");
        then.status(404);
    });
    let fallback = server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Fallback</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].url, server.url("/feed"));
    assert_eq!(feeds[0].title, "Fallback");
    missing.assert();
    fallback.assert();
}

#[tokio::test]
async fn returns_no_feeds_when_advertised_and_common_paths_are_invalid() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body(r#"<link rel="alternate" type="application/rss+xml" href="/missing.xml">"#);
    });
    let missing = server.mock(|when, then| {
        when.method(GET).path("/missing.xml");
        then.status(404);
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(feeds, []);
    missing.assert();
}

#[tokio::test]
async fn probes_common_paths_as_fallback() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    server.mock(|when, then| {
        when.method(GET).path("/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Probed</title></channel></rss>");
    });

    let url = server.url("/");
    let feeds = discovery::discover_feeds(&client(), &url).await.unwrap();
    assert!(
        feeds
            .iter()
            .any(|feed| feed.title == "Probed" && feed.url.ends_with("/feed"))
    );
}

#[tokio::test]
async fn discovers_wordpress_atom_feed_as_fallback() {
    let server = MockServer::start();
    let main = server.mock(|when, then| {
        when.method(GET).path("/feed/");
        then.status(301).header("location", server.url("/"));
    });
    let comments = server.mock(|when, then| {
        when.method(GET).path("/comments/feed/");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Comments</title></channel></rss>");
    });
    let atom = server.mock(|when, then| {
        when.method(GET).path("/feed/atom/");
        then.status(200)
            .header("content-type", "application/atom+xml")
            .body("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Main</title></feed>");
    });
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200).header("content-type", "text/html").body(
            r#"<html><head>
                <link rel="alternate" type="application/rss+xml" title="Main" href="/feed/">
                <link rel="alternate" type="application/rss+xml" title="Comments" href="/comments/feed/">
            </head></html>"#,
        );
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![
            feeds_core::DiscoveredFeed {
                url: server.url("/feed/atom/"),
                title: "Main".to_string(),
            },
            feeds_core::DiscoveredFeed {
                url: server.url("/comments/feed/"),
                title: "Comments".to_string(),
            },
        ]
    );
    // Candidate validation and path probing both request the advertised feed.
    main.assert_calls(2);
    comments.assert();
    atom.assert();
}

#[tokio::test]
async fn probes_common_paths_when_advertised_feeds_are_invalid() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200).header("content-type", "text/html").body(
            r#"<html><head>
                <link rel="alternate" type="application/rss+xml" href="/missing.xml">
            </head></html>"#,
        );
    });
    let missing = server.mock(|when, then| {
        when.method(GET).path("/missing.xml");
        then.status(404);
    });
    let atom = server.mock(|when, then| {
        when.method(GET).path("/feed/atom/");
        then.status(200)
            .header("content-type", "application/atom+xml")
            .body("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Atom</title></feed>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/feed/atom/"),
            title: "Atom".to_string(),
        }]
    );
    missing.assert();
    atom.assert();
}

#[tokio::test]
async fn discovers_wordpress_plain_permalink_feed() {
    let server = MockServer::start();
    let feed = server.mock(|when, then| {
        when.method(GET).path("/").query_param("feed", "rss2");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Plain</title></channel></rss>");
    });
    server.mock(|when, then| {
        when.method(GET).path("/").query_param_missing("feed");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/?feed=rss2"),
            title: "Plain".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_wordpress_podcast_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/feed/podcast/");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Podcast</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/feed/podcast/"),
            title: "Podcast".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_typo3_news_feed_by_page_type() {
    let server = MockServer::start();
    let feed = server.mock(|when, then| {
        when.method(GET).path("/news").query_param("type", "9818");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>News</title></channel></rss>");
    });
    server.mock(|when, then| {
        when.method(GET).path("/news").query_param_missing("type");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/news"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/news?type=9818"),
            title: "News".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_joomla_feed_query_variants() {
    let server = MockServer::start();
    let root_feed = server.mock(|when, then| {
        when.method(GET)
            .path("/")
            .query_param("format", "feed")
            .query_param("type", "rss");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Root</title></channel></rss>");
    });
    server.mock(|when, then| {
        when.method(GET).path("/").query_param_missing("format");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/?format=feed&type=rss"),
            title: "Root".to_string(),
        }]
    );
    root_feed.assert();

    let page_server = MockServer::start();
    let page_feed = page_server.mock(|when, then| {
        when.method(GET)
            .path("/blog")
            .query_param("format", "feed")
            .query_param("type", "rss");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Page</title></channel></rss>");
    });
    page_server.mock(|when, then| {
        when.method(GET).path("/blog").query_param_missing("format");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });

    let feeds = discovery::discover_feeds(&client(), &page_server.url("/blog"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: page_server.url("/blog?format=feed&type=rss"),
            title: "Page".to_string(),
        }]
    );
    page_feed.assert();
}

#[tokio::test]
async fn discovers_wix_blog_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/blog-feed.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Wix</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/blog-feed.xml"),
            title: "Wix".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_squarespace_page_feed() {
    let server = MockServer::start();
    let feed = server.mock(|when, then| {
        when.method(GET)
            .path("/journal")
            .query_param("format", "rss");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Journal</title></channel></rss>");
    });
    server.mock(|when, then| {
        when.method(GET)
            .path("/journal")
            .query_param_missing("format");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/journal"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/journal?format=rss"),
            title: "Journal".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_shopify_news_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/blogs/news.atom");
        then.status(200)
            .header("content-type", "application/atom+xml")
            .body("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>News</title></feed>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/blogs/news.atom"),
            title: "News".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_shopify_blog_feed_from_blog_page() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/blogs/journal/post");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/blogs/journal.atom");
        then.status(200)
            .header("content-type", "application/atom+xml")
            .body("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Journal</title></feed>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/blogs/journal/post"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/blogs/journal.atom"),
            title: "Journal".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_webflow_collection_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/portfolio");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/portfolio/rss");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Portfolio</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/portfolio"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/portfolio/rss"),
            title: "Portfolio".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_hubspot_blog_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/blog/rss.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>HubSpot</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/blog/rss.xml"),
            title: "HubSpot".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_weebly_feed() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/1/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Weebly</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/1/feed"),
            title: "Weebly".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn discovers_static_generator_feed_variants() {
    for path in [
        "/feed/feed.xml",
        "/feed.rss",
        "/feed.atom",
        "/index.rss",
        "/index.atom",
        "/rss/index.xml",
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/");
            then.status(200)
                .header("content-type", "text/html")
                .body("<html><head></head><body></body></html>");
        });
        let feed = server.mock(|when, then| {
            when.method(GET).path(path);
            then.status(200)
                .header("content-type", "application/rss+xml")
                .body("<rss version=\"2.0\"><channel><title>Static</title></channel></rss>");
        });

        let feeds = discovery::discover_feeds(&client(), &server.url("/"))
            .await
            .unwrap();
        assert_eq!(
            feeds,
            vec![feeds_core::DiscoveredFeed {
                url: server.url(path),
                title: "Static".to_string(),
            }],
            "path {path}"
        );
        feed.assert();
    }
}

#[tokio::test]
async fn discovers_drupal_root_and_page_feeds() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let root_feed = server.mock(|when, then| {
        when.method(GET).path("/rss.xml");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>Front</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/rss.xml"),
            title: "Front".to_string(),
        }]
    );
    root_feed.assert();

    let page_server = MockServer::start();
    page_server.mock(|when, then| {
        when.method(GET).path("/news");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let page_feed = page_server.mock(|when, then| {
        when.method(GET).path("/news/feed");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>News view</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &page_server.url("/news"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: page_server.url("/news/feed"),
            title: "News view".to_string(),
        }]
    );
    page_feed.assert();
}

#[tokio::test]
async fn probes_page_relative_feed_paths() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/category/news/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head></head><body></body></html>");
    });
    let feed = server.mock(|when, then| {
        when.method(GET).path("/category/news/feed/");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>News</title></channel></rss>");
    });

    let feeds = discovery::discover_feeds(&client(), &server.url("/category/news/"))
        .await
        .unwrap();
    assert_eq!(
        feeds,
        vec![feeds_core::DiscoveredFeed {
            url: server.url("/category/news/feed/"),
            title: "News".to_string(),
        }]
    );
    feed.assert();
}

#[tokio::test]
async fn reports_network_error_instead_of_no_feeds() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/broken");
        then.status(502);
    });

    let err = discovery::discover_feeds(&client(), &server.url("/broken"))
        .await
        .expect_err("an HTTP failure must not look like 'no feeds found'");
    assert!(err.to_string().contains("http error"), "{err}");
}

#[tokio::test]
async fn subreddit_url_maps_to_rss() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/r/rust/.rss");
        then.status(200)
            .header("content-type", "application/rss+xml")
            .body("<rss version=\"2.0\"><channel><title>r/rust</title></channel></rss>");
    });

    // Point the handler at the mock by using a reddit.com-like host that we
    // cannot rewrite; instead verify the *pattern* through the generic path.
    // The dedicated handler is unit-tested via the URL builder below.
    drop(server);

    let built = discovery::reddit::reddit_feed_url("https://www.reddit.com/r/rust");
    assert_eq!(built.as_deref(), Some("https://www.reddit.com/r/rust/.rss"));
    let built_user = discovery::reddit::reddit_feed_url("https://reddit.com/user/alice/posts");
    assert_eq!(
        built_user.as_deref(),
        Some("https://www.reddit.com/user/alice/.rss")
    );
}
