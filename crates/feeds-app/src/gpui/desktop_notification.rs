//! Desktop notifications for completed bulk updates.

/// `AppUserModelID` Windows uses to attribute notifications to feeds.
///
/// It matches the `identifier` in `Cargo.toml`, the `app_id` passed to GPUI's
/// window options, and the key registered by the Windows installer.
#[cfg(target_os = "windows")]
const APP_ID: &str = "com.phagenlocher.feeds";

/// Registry key the Windows installer creates for [`APP_ID`].
#[cfg(target_os = "windows")]
const APP_USER_MODEL_ID_KEY: &str = r"Software\Classes\AppUserModelId\com.phagenlocher.feeds";

/// Whether the current installation registered [`APP_ID`].
///
/// Windows silently drops notifications sent under an unregistered
/// `AppUserModelID`. Development builds and the portable executable have no
/// registration, so they keep leaving the id unset and use `notify-rust`'s
/// `PowerShell` fallback instead.
#[cfg(target_os = "windows")]
fn registered_for_notifications() -> bool {
    windows_registry::CURRENT_USER
        .open(APP_USER_MODEL_ID_KEY)
        .and_then(|key| key.get_string("DisplayName"))
        .is_ok_and(|display_name| !display_name.is_empty())
}

/// Log which identity Windows attributes desktop notifications to.
#[cfg(target_os = "windows")]
pub(super) fn log_identity() {
    if registered_for_notifications() {
        tracing::info!("desktop notifications use the {APP_ID} app identity");
    } else {
        tracing::info!(
            "desktop notifications use the PowerShell fallback identity; install feeds to register {APP_ID}"
        );
    }
}

/// Send a desktop notification. Call this from a background thread.
pub(super) fn show_new_entries(message: &str) {
    let mut notification = notify_rust::Notification::new();
    notification.appname("Feeds").summary("Feeds").body(message);
    #[cfg(target_os = "windows")]
    if registered_for_notifications() {
        notification.app_id(APP_ID);
    }
    match notification.show() {
        Ok(_) => tracing::info!("showed new entries notification"),
        Err(error) => tracing::warn!("could not show new entries notification: {error}"),
    }
}
