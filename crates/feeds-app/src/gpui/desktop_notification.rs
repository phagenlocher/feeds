//! Desktop notifications for completed bulk updates.

/// Send a desktop notification. Call this from a background thread.
pub(super) fn show_new_entries(message: &str) {
    let result = notify_rust::Notification::new()
        .appname("Feeds")
        .summary("Feeds")
        .body(message)
        .show();
    match result {
        Ok(_) => tracing::info!("showed new entries notification"),
        Err(error) => tracing::warn!("could not show new entries notification: {error}"),
    }
}
