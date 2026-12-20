//! In-window application menu bar with closed-state keyboard activation.

#![allow(
    clippy::wildcard_imports,
    reason = "GPUI Kit exposes its API through a prelude-style glob"
)]

use gpui_kit::base::actions::{SelectLeft, SelectRight};
use gpui_kit::component::{
    Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{PopupMenu, PopupMenuItem},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::actions::MENU_BAR_CONTEXT;

/// One open menu in the bar.
struct OpenMenu {
    index: usize,
    popup: Entity<PopupMenu>,
    _subscription: Subscription,
}

/// The application's in-window menu bar.
pub(super) struct MenuBar {
    menus: Vec<OwnedMenu>,
    open: Option<OpenMenu>,
    action_context: Option<FocusHandle>,
}

impl MenuBar {
    /// Create the menu bar from the application's menu definitions.
    pub(super) fn new(menus: Vec<OwnedMenu>, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            menus,
            open: None,
            action_context: None,
        })
    }

    /// Open the first menu, or close the menu bar when a menu is open.
    pub(super) fn toggle(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.open.is_some() {
            self.close(window, cx);
        } else if !self.menus.is_empty() {
            self.action_context = window.focused(cx);
            self.show_menu(0, window, cx);
        }
    }

    /// Close the open menu, if any. Returns whether a menu was closed.
    pub(super) fn close_if_open(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.open.is_none() {
            return false;
        }
        self.close(window, cx);
        true
    }

    fn toggle_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.open.as_ref().is_some_and(|open| open.index == index) {
            self.close(window, cx);
        } else {
            if self.open.is_none() {
                self.action_context = window.focused(cx);
            }
            self.show_menu(index, window, cx);
        }
    }

    fn show_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(menu) = self.menus.get(index).cloned() else {
            return;
        };
        let action_context = self.action_context.clone();
        let name = menu.name.clone();
        let popup = PopupMenu::build(window, cx, move |popup, window, cx| {
            let popup = popup.accessibility_label(name);
            let popup = match action_context {
                Some(handle) => popup.action_context(handle),
                None => popup,
            };
            build_menu_items(popup, menu.items, window, cx)
        });
        let subscription = cx.subscribe_in(&popup, window, Self::handle_dismiss);
        popup.read(cx).focus_handle(cx).focus(window, cx);
        self.open = Some(OpenMenu {
            index,
            popup,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let popup_contains_focus = self.open.as_ref().is_some_and(|open| {
            open.popup
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        });
        let had_focus = window.focused(cx).is_some();
        let action_context = self.action_context.take();
        self.open = None;
        if (!had_focus || popup_contains_focus)
            && let Some(handle) = action_context
        {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    fn handle_dismiss(
        &mut self,
        _: &Entity<PopupMenu>,
        _: &DismissEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close(window, cx);
    }

    fn handle_hover(
        &mut self,
        index: usize,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !hovered {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        if open.index == index {
            return;
        }
        self.show_menu(index, window, cx);
    }

    fn on_move_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(next) = self.neighbor_index(false) {
            self.show_menu(next, window, cx);
            cx.stop_propagation();
        }
    }

    fn on_move_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(next) = self.neighbor_index(true) {
            self.show_menu(next, window, cx);
            cx.stop_propagation();
        }
    }

    fn neighbor_index(&self, forward: bool) -> Option<usize> {
        let open = self.open.as_ref()?;
        let count = self.menus.len();
        if count == 0 {
            return None;
        }
        Some(if forward {
            if open.index + 1 >= count {
                0
            } else {
                open.index + 1
            }
        } else if open.index == 0 {
            count - 1
        } else {
            open.index - 1
        })
    }
}

fn build_menu_items(
    mut popup: PopupMenu,
    items: Vec<OwnedMenuItem>,
    window: &mut Window,
    cx: &mut Context<'_, PopupMenu>,
) -> PopupMenu {
    for item in items {
        match item {
            OwnedMenuItem::Action {
                name,
                action,
                checked,
                disabled,
                ..
            } => {
                popup = popup.item(
                    PopupMenuItem::new(name)
                        .action(action)
                        .checked(checked)
                        .disabled(disabled),
                );
            }
            OwnedMenuItem::Separator => {
                popup = popup.separator();
            }
            OwnedMenuItem::Submenu(submenu) => {
                let label = submenu.name;
                let items = submenu.items;
                popup = popup.submenu(label, window, cx, move |popup, window, cx| {
                    build_menu_items(popup, items.clone(), window, cx)
                });
            }
            OwnedMenuItem::SystemMenu(_) => {}
        }
    }
    popup
}

impl Render for MenuBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let menus = self.menus.iter().enumerate().map(|(index, menu)| {
            let is_open = self.open.as_ref().is_some_and(|open| open.index == index);
            let popup = self
                .open
                .as_ref()
                .filter(|open| open.index == index)
                .map(|open| open.popup.clone());
            let name = menu.name.clone();

            div()
                .id(index)
                .relative()
                .child(
                    Button::new(SharedString::from(format!("app-menu-{index}")))
                        .small()
                        .py_0p5()
                        .compact()
                        .ghost()
                        .label(name)
                        .open(is_open)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                // Stop propagation to avoid dragging the window.
                                window.prevent_default();
                                cx.stop_propagation();
                                this.toggle_at(index, window, cx);
                            }),
                        )
                        .on_click(cx.listener(move |this, event, window, cx| {
                            if !matches!(event, ClickEvent::Mouse(_)) {
                                this.toggle_at(index, window, cx);
                            }
                        })),
                )
                .on_hover(cx.listener(move |this, hovered, window, cx| {
                    this.handle_hover(index, *hovered, window, cx);
                }))
                .when(is_open, |this| {
                    this.child(deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.))
                            .child(div().size_full().occlude().top_1().children(popup)),
                    ))
                })
        });

        h_flex()
            .id("app-menu-bar")
            .role(Role::MenuBar)
            .key_context(MENU_BAR_CONTEXT)
            .on_action(cx.listener(Self::on_move_left))
            .on_action(cx.listener(Self::on_move_right))
            .size_full()
            .gap_x_1()
            .children(menus)
    }
}
