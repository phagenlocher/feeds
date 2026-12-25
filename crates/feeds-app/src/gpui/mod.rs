//! GPUI Kit application shell.

#![allow(
    clippy::wildcard_imports,
    reason = "GPUI Kit exposes its API through a prelude-style glob"
)]

mod actions;
mod app;
mod args;
mod desktop_notification;
mod menu_bar;
mod menus;
mod model;
mod services;
mod single_instance;
mod title_bar;

use std::borrow::Cow;
use std::sync::Arc;

use clap::Parser as _;
use futures::StreamExt as _;
use gpui_kit::component::{Theme, TitleBar};
use gpui_kit::*;

use app::AppRoot;
use args::Args;
use services::FeedService;

/// Corner radius of the client-decorated window, matching GNOME's own windows.
const WINDOW_RADIUS: Pixels = px(12.);

/// Read the tag colours before the window opens, falling back to no overrides.
fn load_tag_colors(services: &FeedService) -> feeds_core::TagColors {
    match services.tag_colors() {
        Ok(colors) => colors,
        Err(error) => {
            tracing::warn!("could not read the tag colours: {error}");
            feeds_core::TagColors::new()
        }
    }
}

/// Build and run the GPUI Kit application.
///
/// # Panics
///
/// Panics only if the GPUI event loop itself panics. Window creation failures
/// are logged through `detach_and_log_err`.
#[expect(
    clippy::cast_precision_loss,
    reason = "font sizes are small positive integers"
)]
pub fn run() {
    let args = Args::parse();
    // GPUI Kit probes the installed monospace font by resolving a family that
    // cannot exist, and GPUI logs that deliberate miss as a warning. Hide it
    // from the default logs; `-v` still shows it.
    let filter = if args.verbose {
        tracing_subscriber::EnvFilter::new("debug")
    } else {
        tracing_subscriber::EnvFilter::new("info,gpui::text_system=error")
    };
    drop(
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .try_init(),
    );
    #[cfg(target_os = "windows")]
    desktop_notification::log_identity();

    let (activate_tx, activate_rx) = futures::channel::mpsc::unbounded();
    let instance = match single_instance::acquire(activate_tx) {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => return,
        Err(error) => {
            tracing::warn!("could not start the single-instance listener: {error}");
            None
        }
    };

    let services = match FeedService::open(args.data_dir) {
        Ok(services) => Arc::new(services),
        Err(error) => {
            tracing::error!("could not open the feeds database: {error}");
            return;
        }
    };
    let settings = match services.settings() {
        Ok(settings) => settings,
        Err(error) => {
            tracing::warn!("could not read the settings: {error}");
            feeds_core::Settings::default()
        }
    };
    let tag_colors = load_tag_colors(&services);
    let font_size = settings.font_size.as_pixels();

    application().with_assets(assets::Assets).run(move |cx| {
        let _instance = instance;
        init(cx);
        let fonts: Vec<Cow<'static, [u8]>> = vec![
            Cow::Borrowed(include_bytes!("../../assets/fonts/NotoSans-Regular.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../../assets/fonts/NotoSans-Bold.ttf").as_slice()),
        ];
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            tracing::warn!("could not load the bundled fonts: {error}");
        }
        actions::bind_keys(cx);
        Theme::update(cx, |theme| {
            theme.font_family = "Noto Sans".into();
            theme.font_size = px(font_size as f32);
            theme.window_radius = WINDOW_RADIUS;
        });
        let mut activate_rx = activate_rx;
        cx.spawn(async move |cx| {
            while activate_rx.next().await.is_some() {
                cx.update(|cx| {
                    if let Some(handle) = cx.windows().first().copied() {
                        drop(handle.update(cx, |_, window, cx| {
                            window.activate_window();
                            cx.activate(true);
                        }));
                    }
                });
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(480.), px(360.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Feeds".into()),
                    ..TitleBar::title_bar_options()
                }),
                app_id: Some("com.phagenlocher.feeds".into()),
                // Draw our own title bar on Linux so window dragging and
                // minimize/maximize/close work under compositors such as
                // GNOME that do not provide server-side decorations. On
                // Windows `appears_transparent` hides the native caption, so
                // the in-window title bar supplies the window controls too.
                window_decorations: Some(WindowDecorations::Client),
                ..TitleBar::window_options()
            },
            cx,
            move |window, cx| {
                window.set_window_title("Feeds");
                cx.new(|cx| {
                    AppRoot::new(
                        window,
                        cx,
                        Arc::clone(&services),
                        settings.clone(),
                        tag_colors.clone(),
                    )
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
