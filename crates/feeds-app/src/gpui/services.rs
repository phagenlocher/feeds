//! Worker-side access to `feeds-core`.
//!
//! All calls into [`feeds_core::Feeds`] happen on the owned tokio runtime, never
//! on the GPUI thread. Methods return tokio handles that the UI awaits in a
//! foreground task.

use std::path::PathBuf;
use std::sync::Arc;

use feeds_core::update::UpdateReport;
use feeds_core::{DiscoveredFeed, FeedNode, Feeds, Settings, TagColors, TagFilter, UpdateOutcome};
use futures::channel::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

/// Progress and completion events for a multi-feed update.
#[derive(Debug, Clone)]
pub(super) enum UpdateEvent {
    /// `done` feeds have finished out of `total`.
    Progress { done: usize, total: usize },
    /// The run completed successfully.
    Finished(UpdateReport),
    /// The run could not be started or completed.
    Failed(String),
}

/// Shared worker facade used by the UI.
#[derive(Debug)]
pub(super) struct FeedService {
    feeds: Arc<Feeds>,
    runtime: tokio::runtime::Runtime,
}

impl FeedService {
    /// Open the database and start the worker runtime.
    pub(super) fn open(data_dir: Option<PathBuf>) -> feeds_core::Result<Self> {
        let feeds = Feeds::open(data_dir)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| feeds_core::Error::Io(std::io::Error::other(e.to_string())))?;
        Ok(Self {
            feeds: Arc::new(feeds),
            runtime,
        })
    }

    /// The settings, read synchronously before the window opens.
    pub(super) fn settings(&self) -> feeds_core::Result<Settings> {
        self.feeds.get_settings()
    }

    /// Load the tree on the blocking pool.
    pub(super) fn tree(&self, filter: TagFilter) -> JoinHandle<feeds_core::Result<Vec<FeedNode>>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.get_feed_nodes(filter))
    }

    /// The tag colours, read synchronously before the window opens.
    pub(super) fn tag_colors(&self) -> feeds_core::Result<TagColors> {
        self.feeds.get_tag_colors()
    }

    /// Reload the tag colours on the blocking pool.
    pub(super) fn reload_tag_colors(&self) -> JoinHandle<feeds_core::Result<TagColors>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.get_tag_colors())
    }

    /// Load all tag keys on the blocking pool.
    pub(super) fn tag_keys(&self) -> JoinHandle<feeds_core::Result<Vec<String>>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.get_all_tag_keys())
    }

    /// Whether at least one feed is due for a scheduled update.
    pub(super) fn has_due_feeds(&self) -> JoinHandle<feeds_core::Result<bool>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.has_due_feeds())
    }

    /// Subscribe to a feed URL.
    pub(super) fn add_feed(&self, url: String) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.add_feed(&url))
    }

    /// Remove a feed and its entries.
    pub(super) fn delete_feed(&self, url: String) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.delete_feed(&url))
    }

    /// Rename a feed's display title.
    pub(super) fn rename_feed(
        &self,
        url: String,
        title: String,
    ) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.set_feed_user_title(&url, &title))
    }

    /// Mark a single entry read or unread.
    pub(super) fn set_entry_read(
        &self,
        feed: String,
        entry_id: String,
        read: bool,
    ) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.set_entry_read(&feed, &entry_id, read))
    }

    /// Mark every entry of a feed as read.
    pub(super) fn mark_all_as_read(&self, feed: String) -> JoinHandle<feeds_core::Result<usize>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.mark_all_as_read(&feed))
    }

    /// Keep only the `n` most recent entries of a feed.
    pub(super) fn prune_feed(&self, feed: String, n: i64) -> JoinHandle<feeds_core::Result<usize>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.prune_feed(&feed, n))
    }

    /// Replace the tag set of a feed.
    pub(super) fn set_feed_tags(
        &self,
        feed: String,
        tags: Vec<String>,
    ) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || {
            let current = feeds.get_feed_tags(&feed)?;
            for tag in tags.iter().filter(|tag| !current.contains(tag)) {
                feeds.set_feed_tag(&feed, tag)?;
            }
            for tag in current.iter().filter(|tag| !tags.contains(tag)) {
                feeds.remove_feed_tag(&feed, tag)?;
            }
            feeds.ensure_tag_colors().map(|_| ())
        })
    }

    /// Rename a tag across all feeds.
    pub(super) fn rename_tag(
        &self,
        old: String,
        new: String,
    ) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.rename_tag(&old, &new))
    }

    /// Delete a tag from all feeds.
    pub(super) fn delete_tag(&self, tag: String) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.delete_tag(&tag))
    }

    /// Persist the application settings.
    pub(super) fn save_settings(
        &self,
        settings: Settings,
    ) -> JoinHandle<feeds_core::Result<Settings>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.save_settings(&settings))
    }

    /// Persist a tag color.
    pub(super) fn set_tag_color(
        &self,
        tag: String,
        color: String,
    ) -> JoinHandle<feeds_core::Result<()>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn_blocking(move || feeds.set_tag_color(&tag, &color))
    }

    /// Export all feeds as OPML.
    pub(super) fn export_opml(&self) -> JoinHandle<feeds_core::Result<String>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.export_opml())
    }

    /// Import feeds from an OPML document.
    pub(super) fn import_opml(&self, xml: String) -> JoinHandle<feeds_core::Result<usize>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn_blocking(move || feeds.import_opml(&xml))
    }

    /// Discover feeds from a page or platform URL.
    pub(super) fn discover_feeds(
        &self,
        url: String,
    ) -> JoinHandle<feeds_core::Result<Vec<DiscoveredFeed>>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn(async move { feeds.discover_feeds(&url).await })
    }

    /// Fetch and store a single feed.
    pub(super) fn update_feed(&self, url: String) -> JoinHandle<feeds_core::Result<UpdateOutcome>> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime
            .spawn(async move { feeds.update_feed(&url).await })
    }

    /// Update all feeds, forwarding progress and the final report to `events`.
    pub(super) fn update_feeds(
        &self,
        scheduled: bool,
        events: UnboundedSender<UpdateEvent>,
    ) -> JoinHandle<()> {
        let feeds = Arc::clone(&self.feeds);
        self.runtime.spawn(async move {
            let progress = events.clone();
            let result = feeds
                .update_feeds_with_progress(scheduled, move |done, total| {
                    drop(progress.unbounded_send(UpdateEvent::Progress { done, total }));
                })
                .await;
            let event = match result {
                Ok(report) => UpdateEvent::Finished(report),
                Err(e) => UpdateEvent::Failed(e.to_string()),
            };
            drop(events.unbounded_send(event));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_an_explicit_temporary_database() {
        let dir = tempfile::tempdir().unwrap();
        let service = FeedService::open(Some(dir.path().to_path_buf())).unwrap();

        assert!(dir.path().join(feeds_core::api::DB_FILENAME).exists());
        let tree = service
            .runtime
            .block_on(service.tree(TagFilter::All))
            .unwrap()
            .unwrap();
        assert_eq!(tree, Vec::<FeedNode>::new());
    }
}
