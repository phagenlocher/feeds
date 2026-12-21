//! Client-side window title bar with fixed-size window controls.

#![allow(
    clippy::wildcard_imports,
    reason = "GPUI Kit exposes its API through a prelude-style glob"
)]

use gpui_kit::base::LayoutDirection;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TITLE_BAR_HEIGHT, TitleBar, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Fixed title-bar title size so zooming the app can never overflow the bar.
const TITLE_BAR_FONT_SIZE: Pixels = px(14.);

/// Width of one window control button, matching the fixed 34 px title bar.
const CONTROL_WIDTH: Pixels = px(34.);

/// Fixed icon size for the window controls, matching GPUI Kit's small icon at
/// the default 14 px font size. The controls belong to the window frame and
/// must not follow the UI zoom.
const CONTROL_ICON_SIZE: Pixels = px(12.25);

/// Whether the app must draw its own title bar for this window.
///
/// On Windows GPUI hides the native caption because `appears_transparent` is
/// set, but the platform backend still reports `Decorations::Server`. The
/// window is client-drawn all the same, so the app draws the title bar and its
/// window controls there too.
pub(super) fn is_client_drawn(window: &Window) -> bool {
    cfg!(target_os = "windows") || matches!(window.window_decorations(), Decorations::Client { .. })
}

/// Render the in-window title bar.
pub(super) fn render(window: &Window, cx: &App, radii: Corners<Pixels>) -> impl IntoElement {
    let is_linux = cfg!(target_os = "linux");
    let is_macos = cfg!(target_os = "macos");
    let is_web = cfg!(target_family = "wasm");
    let rtl = LayoutDirection::global(cx).is_rtl();
    let is_maximized = window.is_maximized();

    let (start, end) = if is_macos || is_web {
        (Vec::new(), Vec::new())
    } else {
        let layout = window_button_layout(cx);
        let supported = window.window_controls();
        let start_corner = Corners {
            top_left: radii.top_left,
            ..Default::default()
        };
        let end_corner = if is_linux || !rtl {
            Corners {
                top_right: radii.top_right,
                ..Default::default()
            }
        } else {
            Corners {
                top_left: radii.top_left,
                ..Default::default()
            }
        };
        let start = if is_linux {
            side_controls(layout.left, supported, start_corner, rtl, is_maximized, cx)
        } else {
            Vec::new()
        };
        let end = side_controls(layout.right, supported, end_corner, rtl, is_maximized, cx);
        (start, end)
    };

    // The controls must be siblings of GPUI Kit's `TitleBar`, not children:
    // everything inside the `TitleBar` sits in its drag hit-test area, and
    // Windows resolves the window control area by picking the first hit pile
    // entry whose hitbox is under the cursor. A nested control would therefore
    // resolve to the drag area (`HTCAPTION`) instead of close/minimize/maximize.
    h_flex()
        .w_full()
        .h(TITLE_BAR_HEIGHT)
        .flex_shrink_0()
        .items_center()
        .rounded_tl(radii.top_left)
        .rounded_tr(radii.top_right)
        .border_b_1()
        .border_color(cx.theme().title_bar_border)
        .bg(title_bar_background(cx))
        .children(start)
        .child(
            div().h_full().min_w_0().flex_1().child(
                TitleBar::new().window_controls(false).child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(TITLE_BAR_FONT_SIZE)
                        .child("Feeds"),
                ),
            ),
        )
        .child(
            h_flex()
                .h_full()
                .flex_shrink_0()
                .items_center()
                .children(end),
        )
}

/// Vertical title-bar gradient matching GPUI Kit's own `TitleBar`, so the
/// strip behind our window controls blends into the kit's bar.
fn title_bar_background(cx: &App) -> Background {
    let title_bar = cx.theme().title_bar;
    let background = cx.theme().background;
    let title_bar_rgb = title_bar.to_rgb();
    let background_rgb = background.to_rgb();
    let mixed = Hsla::from(Rgba {
        r: background_rgb.r.mul_add(0.45, title_bar_rgb.r * 0.55),
        g: background_rgb.g.mul_add(0.45, title_bar_rgb.g * 0.55),
        b: background_rgb.b.mul_add(0.45, title_bar_rgb.b * 0.55),
        a: background_rgb.a.mul_add(0.45, title_bar_rgb.a * 0.55),
    });
    linear_gradient(
        180.,
        linear_color_stop(mixed, 0.),
        linear_color_stop(title_bar, 1.),
    )
}

#[cfg(target_os = "linux")]
fn window_button_layout(cx: &App) -> WindowButtonLayout {
    cx.button_layout()
        .unwrap_or_else(WindowButtonLayout::linux_default)
}

#[cfg(not(target_os = "linux"))]
const fn window_button_layout(_cx: &App) -> WindowButtonLayout {
    WindowButtonLayout {
        left: [None; MAX_BUTTONS_PER_SIDE],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    }
}

fn supported_buttons(
    buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
    supported: WindowControls,
) -> Vec<WindowButton> {
    buttons
        .into_iter()
        .flatten()
        .filter(|button| match button {
            WindowButton::Minimize => supported.minimize,
            WindowButton::Maximize => supported.maximize,
            WindowButton::Close => true,
        })
        .collect()
}

fn side_controls(
    buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
    supported: WindowControls,
    outer: Corners<Pixels>,
    rtl: bool,
    is_maximized: bool,
    cx: &App,
) -> Vec<AnyElement> {
    let buttons = supported_buttons(buttons, supported);
    let last = buttons.len().saturating_sub(1);
    let (leftmost, rightmost) = if rtl { (last, 0) } else { (0, last) };

    buttons
        .into_iter()
        .enumerate()
        .map(|(ix, button)| {
            let corner_radii = Corners {
                top_left: if ix == leftmost {
                    outer.top_left
                } else {
                    px(0.)
                },
                top_right: if ix == rightmost {
                    outer.top_right
                } else {
                    px(0.)
                },
                ..Default::default()
            };
            control_button(button, is_maximized, corner_radii, cx).into_any_element()
        })
        .collect()
}

fn control_button(
    button: WindowButton,
    is_maximized: bool,
    corner_radii: Corners<Pixels>,
    cx: &App,
) -> impl IntoElement {
    let is_linux = cfg!(target_os = "linux");
    let is_windows = cfg!(target_os = "windows");
    let is_close = matches!(button, WindowButton::Close);
    let foreground = cx.theme().foreground;
    let hover_foreground = if is_close {
        cx.theme().danger_foreground
    } else {
        cx.theme().secondary_foreground
    };
    let hover_background = if is_close {
        cx.theme().danger
    } else {
        cx.theme().secondary_hover
    };
    let active_background = if is_close {
        cx.theme().danger_active
    } else {
        cx.theme().secondary_active
    };
    let icon = match button {
        WindowButton::Minimize => IconName::WindowMinimize,
        WindowButton::Maximize if is_maximized => IconName::WindowRestore,
        WindowButton::Maximize => IconName::WindowMaximize,
        WindowButton::Close => IconName::WindowClose,
    };

    div()
        .id(button.id())
        .flex()
        .w(CONTROL_WIDTH)
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .items_center()
        .rounded_tl(corner_radii.top_left)
        .rounded_tr(corner_radii.top_right)
        .text_color(foreground)
        .hover(|style| style.bg(hover_background).text_color(hover_foreground))
        .active(|style| style.bg(active_background).text_color(hover_foreground))
        .when(is_windows, |this| {
            this.window_control_area(match button {
                WindowButton::Minimize => WindowControlArea::Min,
                WindowButton::Maximize => WindowControlArea::Max,
                WindowButton::Close => WindowControlArea::Close,
            })
        })
        .when(is_linux, |this| {
            this.on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                match button {
                    WindowButton::Minimize => window.minimize_window(),
                    WindowButton::Maximize => window.zoom_window(),
                    WindowButton::Close => window.remove_window(),
                }
            })
        })
        .child(Icon::new(icon).with_size(CONTROL_ICON_SIZE))
}
