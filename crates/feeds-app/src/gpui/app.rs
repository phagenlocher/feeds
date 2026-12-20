//! Main GPUI view and tree delegate.

#![allow(
    clippy::wildcard_imports,
    reason = "GPUI Kit exposes its API through a prelude-style glob"
)]

use core::cell::Cell;
use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use feeds_core::fuzzy::{self, MatchSpan};
use feeds_core::settings::{FetchTimeout, FontSize, NotificationsEnabled, UpdateInterval};
use feeds_core::tags::default_color_for_tag;
use feeds_core::{Appearance, DiscoveredFeed, FeedNode, Settings, TagColors, TagFilter};
use futures::StreamExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Colorize as _, IndexPath, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    color_picker::{ColorPicker, ColorPickerState},
    dialog::DialogEntrance,
    h_flex,
    input::{Input, InputEvent, InputState},
    list::{List, ListDelegate, ListEvent, ListItem, ListState},
    menu::{ContextMenuExt as _, DropdownMenu as _},
    radio::{Radio, RadioGroup},
    status_bar::StatusBar,
    theme::{Theme, ThemeMode},
    v_flex, window_corner_radii,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::WINDOW_RADIUS;
use super::actions::{
    About, ActivateRow, AddFeed, CopyUrl, Dismiss, ExportOpml, ImportOpml, ManageTags, MarkAllRead,
    MarkEntry, OpenSelected, OpenSettings, PruneFeed, RemoveFeed, RenameFeed, ReportIssue,
    SetTagFilter, TagFeed, ToggleMenuBar, ToggleSearch, ToggleTagFilter, UpdateFeed, UpdateFeeds,
    ZoomIn, ZoomOut, ZoomReset,
};
use super::desktop_notification;
use super::menu_bar::MenuBar;
use super::model::dates::format_date;
use super::model::notifications::new_entries_message;
use super::model::rows::{Row, Selection, build_rows};
use super::model::search::{SearchState, byte_ranges, entry_key};
use super::services::{FeedService, UpdateEvent};

/// Tighter line height than GPUI's golden-ratio default for compact rows
/// and dialogs at every zoom level.
const UI_LINE_HEIGHT: f32 = 1.35;

/// Status-bar state.
#[derive(Debug, Default)]
struct StatusState {
    text: String,
    busy: bool,
    progress: Option<(usize, usize)>,
    generation: u64,
}

/// The action performed by the shared text dialog.
#[derive(Debug, Clone)]
enum DialogKind {
    RenameFeed { feed: String },
    PruneFeed { feed: String },
    RenameTag { old: String },
    Settings,
}

/// The application root view.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the UI flags are independent toggles, not a state machine"
)]
pub struct AppRoot {
    services: Arc<FeedService>,
    menu_bar: Entity<MenuBar>,
    tree: Entity<ListState<TreeDelegate>>,
    search: Entity<InputState>,
    add_input: Entity<InputState>,
    dialog_input: Entity<InputState>,
    fetch_timeout_input: Entity<InputState>,
    add_dialog_open: bool,
    dialog_kind: Option<DialogKind>,
    choices: Option<Entity<ChoicesView>>,
    tag_picker: Option<Entity<TagPickerView>>,
    manage_tags: Option<Entity<ManageTagsView>>,
    color_picker: Option<Entity<ColorPickerState>>,
    color_tag: Option<String>,
    appearance_picker: Option<Entity<AppearancePicker>>,
    appearance_pref: Rc<Cell<Appearance>>,
    notifications_enabled: Rc<Cell<NotificationsEnabled>>,
    settings: Settings,
    tag_colors: TagColors,
    tags: Vec<String>,
    tag_filter: TagFilter,
    search_state: SearchState,
    status: StatusState,
    show_search: bool,
    show_tag_filter: bool,
    startup_done: bool,
    periodic_generation: u64,
    last_confirm: Option<(usize, Instant)>,
    _search_sub: Subscription,
    _add_sub: Subscription,
    _dialog_sub: Subscription,
    _fetch_timeout_sub: Subscription,
    _tree_sub: Subscription,
    _theme_sub: Subscription,
}

impl AppRoot {
    /// Build the root view.
    pub fn new(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        services: Arc<FeedService>,
        settings: Settings,
        tag_colors: TagColors,
    ) -> Self {
        let base_font_size = f32::from(i16::try_from(settings.font_size.as_pixels()).unwrap_or(14));
        let appearance = settings.appearance;
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Filter entries…"));
        let add_input = cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com"));
        let dialog_input = cx.new(|cx| InputState::new(window, cx));
        let fetch_timeout_input = cx.new(|cx| InputState::new(window, cx));
        let menu_bar = super::menus::install(cx);
        let tree = cx.new(|cx| ListState::new(TreeDelegate::new(tag_colors.clone()), window, cx));

        let search_sub = cx.subscribe_in(&search, window, Self::on_search_event);
        let add_sub = cx.subscribe_in(&add_input, window, Self::on_add_input_event);
        let dialog_sub = cx.subscribe_in(&dialog_input, window, Self::on_dialog_input_event);
        let fetch_timeout_sub = cx.subscribe_in(
            &fetch_timeout_input,
            window,
            Self::on_fetch_timeout_input_event,
        );
        let tree_sub = cx.subscribe(&tree, |this, _, event, cx| this.on_list_event(event, cx));
        let appearance_pref = Rc::new(Cell::new(settings.appearance));
        let notifications_enabled = Rc::new(Cell::new(settings.notifications_enabled));
        let observer_pref = Rc::clone(&appearance_pref);
        let theme_sub = window.observe_window_appearance(move |window, cx| {
            if observer_pref.get() == Appearance::System {
                let font_size = Theme::global(cx).font_size;
                set_theme_appearance(Appearance::System, font_size, Some(window), cx);
            }
        });

        let mut this = Self {
            services,
            menu_bar,
            tree,
            search,
            add_input,
            dialog_input,
            fetch_timeout_input,
            add_dialog_open: false,
            dialog_kind: None,
            choices: None,
            tag_picker: None,
            manage_tags: None,
            color_picker: None,
            color_tag: None,
            appearance_picker: None,
            appearance_pref,
            notifications_enabled,
            settings,
            tag_colors,
            tags: Vec::new(),
            tag_filter: TagFilter::All,
            search_state: SearchState::default(),
            status: StatusState {
                text: "Loading feeds…".to_string(),
                busy: true,
                progress: None,
                generation: 0,
            },
            show_search: false,
            show_tag_filter: false,
            startup_done: false,
            periodic_generation: 0,
            last_confirm: None,
            _search_sub: search_sub,
            _add_sub: add_sub,
            _dialog_sub: dialog_sub,
            _fetch_timeout_sub: fetch_timeout_sub,
            _tree_sub: tree_sub,
            _theme_sub: theme_sub,
        };
        set_theme_appearance(appearance, px(base_font_size), Some(window), cx);
        this.load_tree(cx);
        this.load_tags(cx);
        this.schedule_next_periodic_check(cx);
        let tree_handle = this.tree.read(cx).focus_handle(cx);
        window.focus(&tree_handle, cx);
        this
    }

    fn load_tree(&mut self, cx: &mut Context<'_, Self>) {
        let handle = self.services.tree(self.tag_filter.clone());
        cx.spawn(async move |this, cx| {
            let result = handle.await;
            let result = match result {
                Ok(result) => result,
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.status.busy = false;
                        this.set_status(format!("Failed to load feeds: {error}"), cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            match result {
                Ok(nodes) => {
                    this.update(cx, |this, cx| {
                        this.status.busy = false;
                        this.tree.update(cx, |state, cx| {
                            state.delegate_mut().set_nodes(nodes);
                            cx.notify();
                        });
                        this.status.text.clear();
                        cx.notify();
                        if !this.startup_done {
                            this.startup_done = true;
                            this.check_for_updates(cx);
                        }
                    })
                    .ok();
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.status.busy = false;
                        this.set_status(format!("Failed to load feeds: {error}"), cx);
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    fn load_tag_colors(&mut self, cx: &mut Context<'_, Self>) {
        let handle = self.services.reload_tag_colors();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(colors)) = handle.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.tag_colors = colors.clone();
                this.tree.update(cx, |tree, cx| {
                    tree.delegate_mut().set_tag_colors(colors);
                    cx.notify();
                });
                if let Some(view) = &this.manage_tags {
                    view.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_tags(&mut self, cx: &mut Context<'_, Self>) {
        let handle = self.services.tag_keys();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(tags)) = handle.await {
                this.update(cx, |this, cx| {
                    let stale = match &this.tag_filter {
                        TagFilter::Tags(tags_filter) => {
                            tags_filter.iter().any(|tag| !tags.contains(tag))
                        }
                        TagFilter::All | TagFilter::Untagged => false,
                    };
                    this.tags = tags;
                    if let Some(view) = &this.manage_tags {
                        view.update(cx, |_, cx| cx.notify());
                    }
                    if stale {
                        this.tag_filter = TagFilter::All;
                        this.load_tree(cx);
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn on_search_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let query = input.read(cx).value().to_string();
        self.apply_search(query, cx);
    }

    fn apply_search(&mut self, query: String, cx: &mut Context<'_, Self>) {
        let generation = self.search_state.begin(&query);
        if self.search_state.query.trim().is_empty() {
            self.search_state.clear();
            self.tree.update(cx, |state, cx| {
                state.delegate_mut().clear_search();
                cx.notify();
            });
            return;
        }

        let mut texts = Vec::new();
        let mut keys = Vec::new();
        self.tree.read(cx).delegate().for_each_entry(|entry| {
            texts.push(entry.title.clone());
            keys.push(entry_key(&entry.feed_id, &entry.entry_id));
        });
        if texts.is_empty() {
            self.search_state.clear();
            self.tree.update(cx, |state, cx| {
                state.delegate_mut().clear_search();
                cx.notify();
            });
            return;
        }

        let query_for_task = query.clone();
        let task = cx.background_spawn(async move {
            texts
                .iter()
                .map(|text| fuzzy::find_matches(&query_for_task, text))
                .collect::<Vec<Vec<MatchSpan>>>()
        });
        cx.spawn(async move |this, cx| {
            let matches = task.await;
            this.update(cx, |this, cx| {
                let mut hidden = HashSet::new();
                let mut spans = HashMap::new();
                for (key, found) in keys.into_iter().zip(matches) {
                    if found.is_empty() {
                        hidden.insert(key);
                    } else {
                        spans.insert(key, found);
                    }
                }
                if this
                    .search_state
                    .apply(generation, hidden.clone(), spans.clone())
                {
                    let query = this.search_state.query.clone();
                    this.tree.update(cx, |state, cx| {
                        state.delegate_mut().set_search(&query, hidden, spans);
                        cx.notify();
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_add_input_event(
        &mut self,
        _input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. }) && self.add_dialog_open {
            self.submit_add(window, cx);
        }
    }

    fn on_dialog_input_event(
        &mut self,
        _input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. }) && self.dialog_kind.is_some() {
            self.submit_dialog(window, cx);
        }
    }

    fn on_fetch_timeout_input_event(
        &mut self,
        _input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. })
            && matches!(self.dialog_kind, Some(DialogKind::Settings))
        {
            self.submit_dialog(window, cx);
        }
    }

    fn open_text_dialog(
        &mut self,
        kind: DialogKind,
        title: &'static str,
        label: &'static str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.dialog_kind = Some(kind);
        self.dialog_input.update(cx, |state, cx| {
            state.set_value(value.to_string(), window, cx);
        });
        let input = self.dialog_input.clone();
        let this = cx.entity();
        let muted = cx.theme().muted_foreground;
        window.open_dialog(cx, move |dialog, _, _| {
            let view = this.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title(title)
                .w(px(420.))
                .child(div().text_sm().text_color(muted).child(label))
                .child(Input::new(&input).w_full())
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("dialog-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(Button::new("dialog-submit").primary().label("OK").on_click(
                            move |_, window, cx| {
                                let view = view.clone();
                                view.update(cx, |this, cx| this.submit_dialog(window, cx));
                            },
                        )),
                )
        });
        cx.notify();
    }

    fn submit_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(kind) = self.dialog_kind.take() else {
            return;
        };
        let value = self.dialog_input.read(cx).value().to_string();
        if matches!(kind, DialogKind::Settings) {
            let timeout = self.fetch_timeout_input.read(cx).value().to_string();
            self.submit_settings_dialog(&value, &timeout, window, cx);
            cx.notify();
            return;
        }
        window.close_dialog(cx);
        match kind {
            DialogKind::Settings => {}
            DialogKind::RenameFeed { feed } => {
                let title = value.trim().to_string();
                if title.is_empty() {
                    return;
                }
                self.status.busy = true;
                self.status.text = "Renaming feed…".to_string();
                let services = Arc::clone(&self.services);
                cx.spawn(async move |this, cx| {
                    let result = services.rename_feed(feed, title).await;
                    this.update(cx, |this, cx| {
                        this.status.busy = false;
                        match result {
                            Ok(Ok(())) => {
                                this.set_status("Feed renamed", cx);
                                this.load_tree(cx);
                            }
                            Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                            Err(error) => this.set_status(format!("Failed: {error}"), cx),
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            DialogKind::PruneFeed { feed } => {
                let n = value.trim().parse::<i64>().unwrap_or(25).max(1);
                self.status.busy = true;
                self.status.text = "Pruning entries…".to_string();
                let services = Arc::clone(&self.services);
                cx.spawn(async move |this, cx| {
                    let result = services.prune_feed(feed, n).await;
                    this.update(cx, |this, cx| {
                        this.status.busy = false;
                        match result {
                            Ok(Ok(_)) => {
                                this.set_status("Pruned", cx);
                                this.load_tree(cx);
                            }
                            Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                            Err(error) => this.set_status(format!("Failed: {error}"), cx),
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            DialogKind::RenameTag { old } => {
                let new = value.trim().to_string();
                if new.is_empty() || new == old {
                    return;
                }
                self.status.busy = true;
                self.status.text = "Renaming tag…".to_string();
                let services = Arc::clone(&self.services);
                cx.spawn(async move |this, cx| {
                    let result = services.rename_tag(old, new).await;
                    this.update(cx, |this, cx| {
                        this.status.busy = false;
                        match result {
                            Ok(Ok(())) => {
                                this.set_status("Tag renamed", cx);
                                this.load_tags(cx);
                                this.load_tree(cx);
                                this.load_tag_colors(cx);
                            }
                            Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                            Err(error) => this.set_status(format!("Failed: {error}"), cx),
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn submit_add(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let raw = self.add_input.read(cx).value().to_string();
        let url = raw.trim().to_string();
        let valid = url::Url::parse(&url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
        if !valid {
            self.set_status("Please enter a full URL (including https://)", cx);
            cx.notify();
            return;
        }

        self.add_dialog_open = false;
        window.close_dialog(cx);
        self.status.busy = true;
        self.status.text = "Discovering feeds…".to_string();
        let services = Arc::clone(&self.services);
        cx.spawn_in(window, async move |this, cx| {
            let result = services.discover_feeds(url.clone()).await;
            this.update_in(cx, |this, window, cx| {
                this.finish_discovery(&url, result, window, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_discovery(
        &mut self,
        url: &str,
        result: Result<feeds_core::Result<Vec<DiscoveredFeed>>, tokio::task::JoinError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.status.busy = false;
        let discovered = match result {
            Ok(Ok(feeds)) => feeds,
            Ok(Err(error)) => {
                self.set_status(format!("Failed to add feed {url}: {error}"), cx);
                return;
            }
            Err(error) => {
                self.set_status(format!("Failed to add feed {url}: {error}"), cx);
                return;
            }
        };
        if discovered.is_empty() {
            self.set_status("No feed found at this URL", cx);
            return;
        }
        if discovered.len() == 1 {
            let feed = discovered[0].url.clone();
            self.add_feeds(vec![feed], window, cx);
            return;
        }
        let choices = cx.new(|_| ChoicesView::new(discovered));
        self.choices = Some(choices.clone());
        let this = cx.entity();
        let muted = cx.theme().muted_foreground;
        window.open_dialog(cx, move |dialog, _, _| {
            let view = this.clone();
            let choices = choices.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("Choose feeds")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child("Multiple feeds found. Select which to add:"),
                )
                .child(choices)
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("choices-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("choices-add")
                                .primary()
                                .label("Add Selected")
                                .on_click(move |_, window, cx| {
                                    let view = view.clone();
                                    view.update(cx, |this, cx| this.confirm_choices(window, cx));
                                }),
                        ),
                )
        });
    }

    fn confirm_choices(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(choices) = self.choices.take() else {
            return;
        };
        let urls = choices.read(cx).selected_urls();
        window.close_dialog(cx);
        if urls.is_empty() {
            return;
        }
        self.add_feeds(urls, window, cx);
    }

    fn add_feeds(&mut self, urls: Vec<String>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let total = urls.len();
        let services = Arc::clone(&self.services);
        self.status.busy = true;
        self.status.text = "Adding feeds…".to_string();
        cx.spawn_in(window, async move |this, cx| {
            let mut added = Vec::new();
            let mut failures = Vec::new();
            for url in urls {
                let result = async {
                    let add = services
                        .add_feed(url.clone())
                        .await
                        .map_err(|error| error.to_string())?;
                    add.map_err(|error| error.to_string())?;
                    let update = services
                        .update_feed(url.clone())
                        .await
                        .map_err(|error| error.to_string())?;
                    update.map_err(|error| error.to_string())?;
                    Ok::<(), String>(())
                }
                .await;
                match result {
                    Ok(()) => added.push(url),
                    Err(error) => failures.push(format!("{url}: {error}")),
                }
            }
            this.update_in(cx, |this, _window, cx| {
                this.status.busy = false;
                for url in &added {
                    this.tree.update(cx, |state, cx| {
                        state.delegate_mut().expand(url);
                        cx.notify();
                    });
                }
                if failures.is_empty() {
                    if total == 1 {
                        this.set_status("Feed added", cx);
                    } else {
                        this.set_status(format!("Added {} feeds", added.len()), cx);
                    }
                } else if added.is_empty() {
                    this.set_status(format!("Failed to update {}", failures.join("; ")), cx);
                } else {
                    this.set_status(
                        format!(
                            "Added {} of {} feeds; {}",
                            added.len(),
                            total,
                            failures.join("; ")
                        ),
                        cx,
                    );
                }
                this.load_tree(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn on_list_event(&mut self, event: &ListEvent, cx: &mut Context<'_, Self>) {
        match event {
            ListEvent::Select(_) => {}
            ListEvent::Confirm(ix) => {
                let index = ix.row;
                let now = Instant::now();
                let double = self.last_confirm.is_some_and(|(last, at)| {
                    last == index && now.duration_since(at) < Duration::from_millis(500)
                });
                self.last_confirm = Some((index, now));
                if double {
                    self.last_confirm = None;
                    self.activate_row(index, cx);
                }
            }
            ListEvent::Cancel => {
                self.tree.update(cx, |state, cx| {
                    state.delegate_mut().clear_selection();
                    cx.notify();
                });
            }
        }
    }

    fn selected_row(&self, cx: &App) -> Option<Row> {
        let index = self.tree.read(cx).selected_index()?;
        self.tree.read(cx).delegate().row(index.row)
    }

    fn feed_title(&self, cx: &App, feed: &str) -> String {
        self.tree
            .read(cx)
            .delegate()
            .feed_title(feed)
            .unwrap_or(feed)
            .to_string()
    }

    fn activate_row(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.tree.read(cx).delegate().row(index) else {
            return;
        };
        match row {
            Row::Feed(_) => {
                self.tree.update(cx, |state, cx| {
                    state.delegate_mut().toggle_row(index);
                    cx.notify();
                });
            }
            Row::Entry(_, _) => self.open_row(index, cx),
        }
    }

    fn open_row(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.tree.read(cx).delegate().row(index) else {
            return;
        };
        let Some(entry) = row.entry(&self.tree.read(cx).delegate().nodes).cloned() else {
            return;
        };
        if !entry.read {
            self.set_read(&entry.feed_id, &entry.entry_id, true, cx);
            let services = Arc::clone(&self.services);
            let feed = entry.feed_id.clone();
            let entry_id = entry.entry_id.clone();
            cx.spawn(async move |this, cx| {
                if let Ok(Err(error)) = services.set_entry_read(feed, entry_id, true).await {
                    this.update(cx, |this, cx| {
                        this.set_status(format!("Failed to mark entry read: {error}"), cx);
                        cx.notify();
                    })
                    .ok();
                }
            })
            .detach();
        }
        if !entry.url.is_empty() {
            cx.open_url(&entry.url);
        }
    }

    fn set_read(&mut self, feed: &str, entry: &str, read: bool, cx: &mut Context<'_, Self>) {
        self.tree.update(cx, |state, cx| {
            state.delegate_mut().set_read(feed, entry, read);
            cx.notify();
        });
    }

    fn schedule_next_periodic_check(&mut self, cx: &mut Context<'_, Self>) {
        self.periodic_generation = self.periodic_generation.wrapping_add(1);
        let generation = self.periodic_generation;
        let minutes =
            u64::try_from(self.settings.update_interval_minutes.as_minutes()).unwrap_or_default();
        let interval = Duration::from_secs(minutes.saturating_mul(60));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(interval).await;
            this.update(cx, |this, cx| {
                if this.periodic_generation == generation {
                    this.check_for_updates(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn check_for_updates(&mut self, cx: &mut Context<'_, Self>) {
        if self.status.busy {
            self.schedule_next_periodic_check(cx);
            return;
        }
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            let due = match services.has_due_feeds().await {
                Ok(Ok(due)) => due,
                Ok(Err(error)) => {
                    tracing::warn!("could not check for due feeds: {error}");
                    false
                }
                Err(error) => {
                    tracing::warn!("could not check for due feeds: {error}");
                    false
                }
            };
            if !due {
                this.update(cx, Self::schedule_next_periodic_check).ok();
                return;
            }
            this.update(cx, |this, cx| {
                if this.status.busy {
                    this.schedule_next_periodic_check(cx);
                } else {
                    tracing::info!("starting scheduled feed update");
                    this.start_update(true, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn start_update(&mut self, scheduled: bool, cx: &mut Context<'_, Self>) {
        if self.status.busy {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let handle = self.services.update_feeds(scheduled, tx);
        self.status.busy = true;
        self.status.progress = Some((0, 0));
        self.status.text = "Updating feeds…".to_string();
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                let terminal = matches!(event, UpdateEvent::Finished(_) | UpdateEvent::Failed(_));
                this.update(cx, |this, cx| {
                    this.on_update_event(event, cx);
                    cx.notify();
                })
                .ok();
                if terminal {
                    break;
                }
            }
            drop(handle.await);
        })
        .detach();
        cx.notify();
    }

    fn on_update_event(&mut self, event: UpdateEvent, cx: &mut Context<'_, Self>) {
        match event {
            UpdateEvent::Progress { done, total } => {
                self.status.progress = Some((done, total));
            }
            UpdateEvent::Finished(report) => {
                self.status.busy = false;
                self.status.progress = None;
                if self.settings.notifications_enabled.is_enabled()
                    && let Some(message) =
                        new_entries_message(report.new_entries, report.feeds_with_new_entries)
                {
                    cx.background_spawn(async move {
                        desktop_notification::show_new_entries(&message);
                    })
                    .detach();
                }
                if report.failed > 0 {
                    let details = report
                        .failures
                        .iter()
                        .map(|failure| format!("{}: {}", failure.title, failure.error))
                        .collect::<Vec<_>>()
                        .join("; ");
                    let message = if report.failed == 1 {
                        format!("Failed to update {details}")
                    } else {
                        format!("Failed to update {} feeds: {details}", report.failed)
                    };
                    self.set_status(message, cx);
                } else if report.updated > 0 {
                    let message = if report.deferred > 0 {
                        format!("Feeds updated; {} rate-limited", report.deferred)
                    } else {
                        "Feeds updated".to_string()
                    };
                    self.set_status(message, cx);
                } else if report.deferred == 1 {
                    self.set_status("Feed is rate-limited; try again later", cx);
                } else if report.deferred > 1 {
                    self.set_status(
                        format!(
                            "{} feeds are rate-limited; try again later",
                            report.deferred
                        ),
                        cx,
                    );
                } else {
                    self.status.text.clear();
                }
                self.load_tree(cx);
                self.schedule_next_periodic_check(cx);
            }
            UpdateEvent::Failed(error) => {
                self.status.busy = false;
                self.status.progress = None;
                self.set_status(format!("Failed to update feeds: {error}"), cx);
                self.schedule_next_periodic_check(cx);
            }
        }
    }

    fn set_status(&mut self, text: impl Into<String>, cx: &mut Context<'_, Self>) {
        self.status.text = text.into();
        self.status.generation = self.status.generation.wrapping_add(1);
        let generation = self.status.generation;
        let this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |this, cx| {
                if this.status.generation == generation && !this.status.busy {
                    this.status.text.clear();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn status_line(&self) -> String {
        let mut text = if self.status.busy {
            if self.status.text.is_empty() {
                "Working…".to_string()
            } else {
                self.status.text.clone()
            }
        } else {
            self.status.text.clone()
        };
        if let Some((done, total)) = self.status.progress {
            text.push_str(" (");
            text.push_str(&done.to_string());
            text.push('/');
            text.push_str(&total.to_string());
            text.push(')');
        }
        text
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "font sizes are small positive integers"
    )]
    fn zoom(&mut self, delta: Option<i32>, cx: &mut Context<'_, Self>) {
        let next = match delta {
            None => FontSize::DEFAULT,
            Some(delta) => {
                FontSize::from_pixels(self.settings.font_size.as_pixels().saturating_add(delta))
                    .unwrap_or(FontSize::MIN)
            }
        };
        self.settings.font_size = next;
        let size = next.as_pixels() as f32;
        Theme::update(cx, |theme| theme.font_size = px(size));
        let settings = self.settings.clone();
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = services.save_settings(settings).await {
                this.update(cx, |this, cx| {
                    this.set_status(format!("Failed to save zoom: {error}"), cx);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }
}

impl Render for AppRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let menu_bar = self.menu_bar.clone();
        let radii = window_corner_radii(window, cx);
        let title_bar = matches!(window.window_decorations(), Decorations::Client { .. })
            .then(|| super::title_bar::render(window, cx, radii));
        v_flex()
            .size_full()
            .line_height(relative(UI_LINE_HEIGHT))
            .bg(cx.theme().background)
            .rounded_tl(radii.top_left)
            .rounded_tr(radii.top_right)
            .rounded_bl(radii.bottom_left)
            .rounded_br(radii.bottom_right)
            .text_color(cx.theme().foreground)
            .children(title_bar)
            .when(!cfg!(target_os = "macos"), |this| {
                this.child(div().h_7().w_full().child(menu_bar))
            })
            .child(self.render_toolbar(cx))
            .child(List::new(&self.tree).flex_1().min_h_0())
            .child(
                StatusBar::new()
                    .px_1p5()
                    .py_0p5()
                    .rounded_bl(radii.bottom_left)
                    .rounded_br(radii.bottom_right)
                    .left(self.status_line()),
            )
            .on_action(cx.listener(Self::on_activate_row))
            .on_action(cx.listener(Self::on_open_selected))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_toggle_menu_bar))
            .on_action(cx.listener(Self::on_toggle_search))
            .on_action(cx.listener(Self::on_update_feeds))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(Self::on_copy_url))
            .on_action(cx.listener(Self::on_mark_entry))
            .on_action(cx.listener(Self::on_mark_all_read))
            .on_action(cx.listener(Self::on_update_feed))
            .on_action(cx.listener(Self::on_report_issue))
            .on_action(cx.listener(Self::on_about))
            .on_action(cx.listener(Self::on_add_feed))
            .on_action(cx.listener(Self::on_export_opml))
            .on_action(cx.listener(Self::on_import_opml))
            .on_action(cx.listener(Self::on_manage_tags))
            .on_action(cx.listener(Self::on_open_settings))
            .on_action(cx.listener(Self::on_toggle_tag_filter))
            .on_action(cx.listener(Self::on_set_tag_filter))
            .on_action(cx.listener(Self::on_remove_feed))
            .on_action(cx.listener(Self::on_prune_feed))
            .on_action(cx.listener(Self::on_tag_feed))
            .on_action(cx.listener(Self::on_rename_feed))
    }
}

impl AppRoot {
    fn render_toolbar(&self, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let tags = self.tags.clone();
        let current = match &self.tag_filter {
            TagFilter::All => String::new(),
            TagFilter::Untagged => "__untagged__".to_string(),
            TagFilter::Tags(tags) => tags.first().cloned().unwrap_or_default(),
        };
        let label = match current.as_str() {
            "" => "All tags".to_string(),
            "__untagged__" => "Untagged".to_string(),
            tag => tag.to_string(),
        };
        let filter_current = current;
        let filter_button =
            Button::new("tag-filter")
                .label(label)
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu
                        .menu_with_check(
                            "All tags",
                            filter_current.is_empty(),
                            Box::new(SetTagFilter {
                                filter: String::new(),
                            }),
                        )
                        .menu_with_check(
                            "Untagged",
                            filter_current == "__untagged__",
                            Box::new(SetTagFilter {
                                filter: "__untagged__".to_string(),
                            }),
                        )
                        .separator();
                    for tag in &tags {
                        menu = menu.menu_with_check(
                            tag.clone(),
                            filter_current == *tag,
                            Box::new(SetTagFilter {
                                filter: tag.clone(),
                            }),
                        );
                    }
                    menu
                });
        h_flex()
            .when(self.show_search || self.show_tag_filter, |this| {
                this.w_full().px_1().py_1().gap_1()
            })
            .when(self.show_search, |this| {
                this.child(Input::new(&self.search).w_full())
            })
            .when(!self.show_search && self.show_tag_filter, |this| {
                this.child(div().flex_1())
            })
            .when(self.show_tag_filter, |this| this.child(filter_button))
    }

    fn on_activate_row(
        &mut self,
        action: &ActivateRow,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.activate_row(action.index, cx);
    }

    fn on_open_selected(
        &mut self,
        _: &OpenSelected,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(row) = self.selected_row(cx) {
            let index = self.tree.read(cx).delegate().index_of(row);
            self.activate_row(index, cx);
        }
    }

    fn on_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.search_state.query.is_empty() {
            self.menu_bar
                .update(cx, |menu_bar, cx| menu_bar.close_if_open(window, cx));
        } else {
            self.search_state.clear();
            self.search.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            self.tree.update(cx, |state, cx| {
                state.delegate_mut().clear_search();
                cx.notify();
            });
            cx.notify();
        }
    }

    fn on_toggle_menu_bar(
        &mut self,
        _: &ToggleMenuBar,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if cfg!(target_os = "macos") {
            return;
        }
        self.menu_bar
            .update(cx, |menu_bar, cx| menu_bar.toggle(window, cx));
    }

    fn on_toggle_search(
        &mut self,
        _: &ToggleSearch,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_search = !self.show_search;
        if self.show_search {
            let handle = self.search.read(cx).focus_handle(cx);
            // Menu popups restore the focus they captured when they opened after
            // the action runs, so focus on the next frame to win that race.
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        } else {
            self.search_state.clear();
            self.search.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            self.tree.update(cx, |state, cx| {
                state.delegate_mut().clear_search();
                cx.notify();
            });
            let handle = self.tree.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }
        cx.notify();
    }

    fn on_update_feeds(
        &mut self,
        _: &UpdateFeeds,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.start_update(false, cx);
    }

    fn on_zoom_in(&mut self, _: &ZoomIn, _window: &mut Window, cx: &mut Context<'_, Self>) {
        self.zoom(Some(1), cx);
    }

    fn on_zoom_out(&mut self, _: &ZoomOut, _window: &mut Window, cx: &mut Context<'_, Self>) {
        self.zoom(Some(-1), cx);
    }

    fn on_zoom_reset(&mut self, _: &ZoomReset, _window: &mut Window, cx: &mut Context<'_, Self>) {
        self.zoom(None, cx);
    }

    fn on_copy_url(&mut self, action: &CopyUrl, _window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.url.clone()));
        self.set_status("Copied to clipboard", cx);
        cx.notify();
    }

    fn on_mark_entry(
        &mut self,
        action: &MarkEntry,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.set_read(&action.feed, &action.entry, action.read, cx);
        let services = Arc::clone(&self.services);
        let feed = action.feed.clone();
        let entry = action.entry.clone();
        let read = action.read;
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = services.set_entry_read(feed, entry, read).await {
                this.update(cx, |this, cx| {
                    this.set_status(format!("Failed to update entry: {error}"), cx);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    fn on_mark_all_read(
        &mut self,
        action: &MarkAllRead,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let services = Arc::clone(&self.services);
        let feed = action.feed.clone();
        self.status.busy = true;
        self.status.text = "Marking all as read…".to_string();
        cx.spawn(async move |this, cx| {
            let result = services.mark_all_as_read(feed).await;
            this.update(cx, |this, cx| {
                this.status.busy = false;
                match result {
                    Ok(Ok(_)) => {
                        this.set_status("All marked as read", cx);
                        this.load_tree(cx);
                    }
                    Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                    Err(error) => this.set_status(format!("Failed: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn on_update_feed(
        &mut self,
        action: &UpdateFeed,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let services = Arc::clone(&self.services);
        let feed = action.feed.clone();
        self.status.busy = true;
        self.status.text = "Updating feed…".to_string();
        cx.spawn(async move |this, cx| {
            let result = services.update_feed(feed).await;
            this.update(cx, |this, cx| {
                this.status.busy = false;
                match result {
                    Ok(Ok(outcome)) if outcome.deferred_until.is_some() => {
                        this.set_status("Feed is rate-limited; try again later", cx);
                    }
                    Ok(Ok(_)) => {
                        this.set_status("Feed updated", cx);
                        this.load_tree(cx);
                    }
                    Ok(Err(error)) => this.set_status(format!("Failed to update: {error}"), cx),
                    Err(error) => this.set_status(format!("Failed to update: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    #[expect(
        clippy::unused_self,
        reason = "kept as a method so it can be used with cx.listener"
    )]
    fn on_report_issue(
        &mut self,
        _: &ReportIssue,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.open_url("https://github.com/phagenlocher/feeds/issues");
    }

    #[expect(
        clippy::unused_self,
        reason = "kept as a method so it can be used with cx.listener"
    )]
    fn on_about(&mut self, _: &About, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.open_dialog(cx, |dialog, _, _| {
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("feeds")
                .w(px(360.))
                .child(
                    v_flex()
                        .gap_1p5()
                        .child("An RSS/Atom feed indexer.")
                        .child(format!("Version {}", feeds_core::APP_VERSION)),
                )
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("about-github")
                                .label("Visit on GitHub")
                                .on_click(|_, _, cx| {
                                    cx.open_url("https://github.com/phagenlocher/feeds");
                                }),
                        )
                        .child(
                            Button::new("about-ok")
                                .primary()
                                .label("OK")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        ),
                )
        });
    }

    fn on_add_feed(&mut self, _: &AddFeed, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.add_dialog_open = true;
        self.add_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        let input = self.add_input.clone();
        let this = cx.entity();
        let muted = cx.theme().muted_foreground;
        window.open_dialog(cx, move |dialog, _, _| {
            let view = this.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("Add Feed")
                .w(px(520.))
                .child(div().text_sm().text_color(muted).child("Feed URL:"))
                .child(Input::new(&input).w_full())
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("add-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(Button::new("add-submit").primary().label("Add").on_click(
                            move |_, window, cx| {
                                let view = view.clone();
                                view.update(cx, |this, cx| this.submit_add(window, cx));
                            },
                        )),
                )
        });
        cx.notify();
    }

    fn on_export_opml(&mut self, _: &ExportOpml, window: &mut Window, cx: &mut Context<'_, Self>) {
        let directory = directories::BaseDirs::new()
            .map_or_else(|| PathBuf::from("."), |dirs| dirs.home_dir().to_path_buf());
        let receiver = cx.prompt_for_new_path(&directory, Some("feeds.opml"));
        let services = Arc::clone(&self.services);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let result = async {
                let xml = services
                    .export_opml()
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())?;
                let path = path.clone();
                cx.background_spawn(async move {
                    std::fs::write(&path, xml).map_err(|error| error.to_string())
                })
                .await
            }
            .await;
            this.update_in(cx, |this, _window, cx| {
                match result {
                    Ok(()) => this.set_status(format!("Exported feeds to {}", path.display()), cx),
                    Err(error) => this.set_status(format!("Export failed: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_import_opml(&mut self, _: &ImportOpml, window: &mut Window, cx: &mut Context<'_, Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import Feeds".into()),
        });
        let services = Arc::clone(&self.services);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read_path = path.clone();
            let xml = cx
                .background_spawn(async move { std::fs::read_to_string(read_path) })
                .await;
            let xml = match xml {
                Ok(xml) => xml,
                Err(error) => {
                    this.update_in(cx, |this, _window, cx| {
                        this.set_status(format!("Import failed: {error}"), cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let result = async {
                let count = services
                    .import_opml(xml)
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())?;
                Ok::<usize, String>(count)
            }
            .await;
            this.update_in(cx, |this, _window, cx| {
                match result {
                    Ok(count) => {
                        this.set_status(format!("Imported {count} feeds"), cx);
                        this.load_tags(cx);
                        this.start_update(false, cx);
                    }
                    Err(error) => this.set_status(format!("Import failed: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_manage_tags(&mut self, _: &ManageTags, window: &mut Window, cx: &mut Context<'_, Self>) {
        let app = cx.entity().downgrade();
        let view = cx.new(move |_| ManageTagsView::new(app));
        self.manage_tags = Some(view.clone());
        window.open_dialog(cx, move |dialog, _, _| {
            let view = view.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("Manage Tags")
                .w(px(560.))
                .child(view)
                .footer(
                    h_flex().justify_end().child(
                        Button::new("manage-close")
                            .primary()
                            .label("Close")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }

    fn submit_settings_dialog(
        &mut self,
        value: &str,
        timeout_value: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Ok(minutes) = value.trim().parse::<i64>() else {
            self.dialog_kind = Some(DialogKind::Settings);
            self.set_status("Please enter a whole number of minutes", cx);
            return;
        };
        let Some(interval) = UpdateInterval::from_minutes(minutes) else {
            self.dialog_kind = Some(DialogKind::Settings);
            self.set_status("The update interval must be at least 1 minute", cx);
            return;
        };
        let Ok(seconds) = timeout_value.trim().parse::<i64>() else {
            self.dialog_kind = Some(DialogKind::Settings);
            self.set_status("Please enter a whole number of seconds", cx);
            return;
        };
        let Some(timeout) = FetchTimeout::from_seconds(seconds) else {
            self.dialog_kind = Some(DialogKind::Settings);
            self.set_status("The fetch timeout must be at least 1 second", cx);
            return;
        };
        let appearance = self
            .appearance_picker
            .as_ref()
            .map_or(self.settings.appearance, |picker| picker.read(cx).selected);
        let mut settings = self.settings.clone();
        settings.update_interval_minutes = interval;
        settings.fetch_timeout_seconds = timeout;
        settings.appearance = appearance;
        settings.notifications_enabled = self.notifications_enabled.get();
        window.close_dialog(cx);
        self.save_settings(settings, cx);
    }

    fn on_open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.dialog_kind = Some(DialogKind::Settings);
        let value = self
            .settings
            .update_interval_minutes
            .as_minutes()
            .to_string();
        self.dialog_input.update(cx, |state, cx| {
            state.set_value(value, window, cx);
        });
        let timeout_value = self.settings.fetch_timeout_seconds.as_seconds().to_string();
        self.fetch_timeout_input.update(cx, |state, cx| {
            state.set_value(timeout_value, window, cx);
        });
        let picker = cx.new(|_| AppearancePicker::new(self.settings.appearance));
        self.appearance_picker = Some(picker.clone());
        self.notifications_enabled
            .set(self.settings.notifications_enabled);
        let notifications_enabled = Rc::clone(&self.notifications_enabled);
        let input = self.dialog_input.clone();
        let timeout_input = self.fetch_timeout_input.clone();
        let this = cx.entity();
        let muted = cx.theme().muted_foreground;
        window.open_dialog(cx, move |dialog, _, _| {
            let view = this.clone();
            let notifications = Rc::clone(&notifications_enabled);
            let notifications_view = this.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("Settings")
                .w(px(420.))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            v_flex()
                                .gap_1()
                                .child(div().text_sm().text_color(muted).child("Appearance:"))
                                .child(picker.clone()),
                        )
                        .child(
                            Checkbox::new("settings-notifications")
                                .checked(notifications.get().is_enabled())
                                .label("Enable desktop notifications")
                                .on_click(move |checked, _, cx| {
                                    notifications.set(NotificationsEnabled::new(*checked));
                                    notifications_view.update(cx, |_, cx| cx.notify());
                                }),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(muted)
                                        .child("Automatic update interval (minutes):"),
                                )
                                .child(Input::new(&input).w_full()),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(muted)
                                        .child("Feed fetch timeout (seconds):"),
                                )
                                .child(Input::new(&timeout_input).w_full()),
                        ),
                )
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("settings-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(Button::new("settings-save").primary().label("OK").on_click(
                            move |_, window, cx| {
                                let view = view.clone();
                                view.update(cx, |this, cx| this.submit_dialog(window, cx));
                            },
                        )),
                )
        });
        cx.notify();
    }

    fn save_settings(&mut self, settings: Settings, cx: &mut Context<'_, Self>) {
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            let result = services.save_settings(settings).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(saved)) => {
                        let interval_changed =
                            this.settings.update_interval_minutes != saved.update_interval_minutes;
                        let appearance_changed = this.settings.appearance != saved.appearance;
                        this.settings.update_interval_minutes = saved.update_interval_minutes;
                        this.settings.fetch_timeout_seconds = saved.fetch_timeout_seconds;
                        this.settings.appearance = saved.appearance;
                        this.settings.notifications_enabled = saved.notifications_enabled;
                        this.appearance_pref.set(saved.appearance);
                        this.notifications_enabled.set(saved.notifications_enabled);
                        if interval_changed {
                            this.schedule_next_periodic_check(cx);
                        }
                        if appearance_changed {
                            let font_size = Theme::global(cx).font_size;
                            set_theme_appearance(saved.appearance, font_size, None, cx);
                        }
                        this.set_status("Settings saved", cx);
                    }
                    Ok(Err(error)) => {
                        this.set_status(format!("Failed to save settings: {error}"), cx);
                    }
                    Err(error) => {
                        this.set_status(format!("Failed to save settings: {error}"), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_rename_tag(&mut self, tag: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_text_dialog(
            DialogKind::RenameTag { old: tag.clone() },
            "Rename Tag",
            "Tag name:",
            &tag,
            window,
            cx,
        );
    }

    fn open_color_tag(&mut self, tag: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        let color = self
            .tag_colors
            .get(&tag)
            .and_then(|color| Hsla::parse_hex(color).ok())
            .unwrap_or_else(|| {
                Hsla::parse_hex(&default_color_for_tag(&tag)).unwrap_or_else(|_| cx_fallback())
            });
        let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(color));
        self.color_picker = Some(state.clone());
        self.color_tag = Some(tag.clone());
        let this = cx.entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let view = this.clone();
            let state = state.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title(format!("Color for “{tag}”"))
                .w(px(420.))
                .child(ColorPicker::new(&state))
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("color-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(Button::new("color-ok").primary().label("OK").on_click(
                            move |_, window, cx| {
                                let view = view.clone();
                                let state = state.clone();
                                view.update(cx, |this, cx| {
                                    this.save_tag_color(state, window, cx);
                                });
                            },
                        )),
                )
        });
    }

    fn save_tag_color(
        &mut self,
        state: Entity<ColorPickerState>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(tag) = self.color_tag.take() else {
            return;
        };
        let color = state
            .read(cx)
            .value()
            .map_or_else(|| "#888888".to_string(), |color| color.to_hex());
        window.close_dialog(cx);
        self.tag_colors.insert(tag.clone(), color.clone());
        self.tree.update(cx, |tree, cx| {
            tree.delegate_mut().set_tag_color(&tag, &color);
            cx.notify();
        });
        if let Some(view) = &self.manage_tags {
            view.update(cx, |_, cx| cx.notify());
        }
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = services.set_tag_color(tag, color).await {
                this.update(cx, |this, cx| {
                    this.set_status(format!("Failed to save color: {error}"), cx);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        self.set_status("Tag color updated", cx);
        cx.notify();
    }

    #[expect(
        clippy::unused_self,
        reason = "kept as a method so the manage-tags view can call it"
    )]
    fn confirm_delete_tag(&mut self, tag: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        let this = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let view = this.clone();
            let tag = tag.clone();
            alert
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("Delete Tag")
                .description(format!("Remove tag '{tag}' from all feeds?"))
                .confirm()
                .on_ok(move |_, window, cx| {
                    let tag = tag.clone();
                    view.update(cx, |this, cx| this.delete_tag_now(tag, window, cx));
                    true
                })
        });
    }

    fn delete_tag_now(&mut self, tag: String, _window: &mut Window, cx: &mut Context<'_, Self>) {
        self.status.busy = true;
        self.status.text = "Deleting tag…".to_string();
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            let result = services.delete_tag(tag).await;
            this.update(cx, |this, cx| {
                this.status.busy = false;
                match result {
                    Ok(Ok(())) => {
                        this.set_status("Tag deleted", cx);
                        this.load_tags(cx);
                        this.load_tree(cx);
                    }
                    Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                    Err(error) => this.set_status(format!("Failed: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn on_toggle_tag_filter(
        &mut self,
        _: &ToggleTagFilter,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_tag_filter = !self.show_tag_filter;
        if !self.show_tag_filter && !matches!(self.tag_filter, TagFilter::All) {
            self.tag_filter = TagFilter::All;
            self.load_tree(cx);
        }
        cx.notify();
    }

    fn on_set_tag_filter(
        &mut self,
        action: &SetTagFilter,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.tag_filter = match action.filter.as_str() {
            "" => TagFilter::All,
            "__untagged__" => TagFilter::Untagged,
            tag => TagFilter::Tags(vec![tag.to_string()]),
        };
        self.load_tree(cx);
        cx.notify();
    }

    fn on_remove_feed(
        &mut self,
        action: &RemoveFeed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let title = self.feed_title(cx, &action.feed);
        let feed = action.feed.clone();
        let this = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let view = this.clone();
            let feed = feed.clone();
            alert
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title("Remove feed")
                .description(format!("Remove '{title}'?"))
                .confirm()
                .on_ok(move |_, window, cx| {
                    let feed = feed.clone();
                    view.update(cx, |this, cx| this.remove_feed_now(feed, window, cx));
                    true
                })
        });
    }

    fn remove_feed_now(&mut self, feed: String, _window: &mut Window, cx: &mut Context<'_, Self>) {
        self.status.busy = true;
        self.status.text = "Removing feed…".to_string();
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            let result = services.delete_feed(feed).await;
            this.update(cx, |this, cx| {
                this.status.busy = false;
                match result {
                    Ok(Ok(())) => {
                        this.set_status("Feed removed", cx);
                        this.load_tree(cx);
                    }
                    Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                    Err(error) => this.set_status(format!("Failed: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn on_prune_feed(
        &mut self,
        action: &PruneFeed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_text_dialog(
            DialogKind::PruneFeed {
                feed: action.feed.clone(),
            },
            "Prune entries",
            "Number of entries to keep:",
            "25",
            window,
            cx,
        );
    }

    fn on_tag_feed(&mut self, action: &TagFeed, window: &mut Window, cx: &mut Context<'_, Self>) {
        let selected = self
            .tree
            .read(cx)
            .delegate()
            .feed_tags(&action.feed)
            .unwrap_or_default();
        let all_tags = self.tags.clone();
        let picker_title = self.feed_title(cx, &action.feed);
        let picker = cx.new(|cx| {
            TagPickerView::new(
                window,
                cx,
                action.feed.clone(),
                picker_title,
                all_tags,
                selected,
            )
        });
        self.tag_picker = Some(picker.clone());
        let this = cx.entity();
        let dialog_title = picker.read(cx).title();
        window.open_dialog(cx, move |dialog, _, _| {
            let view = this.clone();
            let picker = picker.clone();
            dialog
                .entrance(DialogEntrance::None)
                .line_height(relative(UI_LINE_HEIGHT))
                .title(format!("Tag Feed — {dialog_title}"))
                .w(px(460.))
                .child(picker)
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_1p5()
                        .child(
                            Button::new("tag-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(Button::new("tag-save").primary().label("OK").on_click(
                            move |_, window, cx| {
                                let view = view.clone();
                                view.update(cx, |this, cx| this.save_tags(window, cx));
                            },
                        )),
                )
        });
        cx.notify();
    }

    fn save_tags(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(picker) = self.tag_picker.take() else {
            return;
        };
        let feed = picker.read(cx).feed.clone();
        let tags = picker.read(cx).selected_tags(cx);
        window.close_dialog(cx);
        self.status.busy = true;
        self.status.text = "Saving tags…".to_string();
        let services = Arc::clone(&self.services);
        cx.spawn(async move |this, cx| {
            let result = services.set_feed_tags(feed, tags).await;
            this.update(cx, |this, cx| {
                this.status.busy = false;
                match result {
                    Ok(Ok(())) => {
                        this.set_status("Tags updated", cx);
                        this.load_tree(cx);
                        this.load_tags(cx);
                    }
                    Ok(Err(error)) => this.set_status(format!("Failed: {error}"), cx),
                    Err(error) => this.set_status(format!("Failed: {error}"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn on_rename_feed(
        &mut self,
        action: &RenameFeed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let title = self.feed_title(cx, &action.feed);
        self.open_text_dialog(
            DialogKind::RenameFeed {
                feed: action.feed.clone(),
            },
            "Rename Feed",
            "Feed title:",
            &title,
            window,
            cx,
        );
    }
}

/// Delegate backing the virtualized feed/entry list.
pub struct TreeDelegate {
    nodes: Vec<FeedNode>,
    rows: Vec<Row>,
    expanded: HashSet<String>,
    selected: Option<Selection>,
    hidden: HashSet<String>,
    spans: HashMap<String, Vec<MatchSpan>>,
    searching: bool,
    loading: bool,
    tag_colors: TagColors,
}

impl TreeDelegate {
    fn new(tag_colors: TagColors) -> Self {
        Self {
            nodes: Vec::new(),
            rows: Vec::new(),
            expanded: HashSet::new(),
            selected: None,
            hidden: HashSet::new(),
            spans: HashMap::new(),
            searching: false,
            loading: true,
            tag_colors,
        }
    }

    fn set_nodes(&mut self, nodes: Vec<FeedNode>) {
        self.nodes = nodes;
        self.loading = false;
        self.rebuild();
    }

    fn set_search(
        &mut self,
        query: &str,
        hidden: HashSet<String>,
        spans: HashMap<String, Vec<MatchSpan>>,
    ) {
        self.searching = !query.trim().is_empty();
        self.hidden = hidden;
        self.spans = spans;
        self.rebuild();
    }

    fn clear_search(&mut self) {
        self.searching = false;
        self.hidden.clear();
        self.spans.clear();
        self.rebuild();
    }

    fn toggle_row(&mut self, index: usize) {
        let Some(Row::Feed(node)) = self.row(index) else {
            return;
        };
        let feed = self.nodes[node].feed.id.clone();
        if !self.expanded.remove(&feed) {
            self.expanded.insert(feed);
        }
        self.rebuild();
    }

    fn toggle_and_select(&mut self, index: usize) {
        self.selected = self.selection_for(index);
        self.toggle_row(index);
    }

    fn expand(&mut self, feed: &str) {
        self.expanded.insert(feed.to_string());
        self.rebuild();
    }

    fn set_read(&mut self, feed: &str, entry_id: &str, read: bool) {
        if let Some(node) = self.nodes.iter_mut().find(|node| node.feed.id == feed) {
            if let Some(entry) = node
                .entries
                .iter_mut()
                .find(|entry| entry.entry_id == entry_id)
            {
                entry.read = read;
            }
            node.unread = i64::try_from(node.entries.iter().filter(|entry| !entry.read).count())
                .unwrap_or(i64::MAX);
        }
        self.rebuild();
    }

    fn set_tag_color(&mut self, tag: &str, color: &str) {
        self.tag_colors.insert(tag.to_string(), color.to_string());
    }

    fn set_tag_colors(&mut self, tag_colors: TagColors) {
        self.tag_colors = tag_colors;
    }

    fn clear_selection(&mut self) {
        self.selected = None;
    }

    fn rebuild(&mut self) {
        self.rows = build_rows(&self.nodes, &self.expanded, self.searching, &self.hidden);
    }

    fn row(&self, index: usize) -> Option<Row> {
        self.rows.get(index).copied()
    }

    fn feed_title<'a>(&'a self, feed: &str) -> Option<&'a str> {
        self.nodes
            .iter()
            .find(|node| node.feed.id == feed)
            .map(|node| node.feed.display_title())
    }

    fn feed_tags(&self, feed: &str) -> Option<Vec<String>> {
        self.nodes
            .iter()
            .find(|node| node.feed.id == feed)
            .map(|node| node.tags.clone())
    }

    fn index_of(&self, row: Row) -> usize {
        self.rows
            .iter()
            .position(|candidate| *candidate == row)
            .unwrap_or(0)
    }

    fn for_each_entry(&self, mut f: impl FnMut(&feeds_core::Entry)) {
        for node in &self.nodes {
            for entry in &node.entries {
                f(entry);
            }
        }
    }

    fn selection_for(&self, index: usize) -> Option<Selection> {
        match self.row(index)? {
            Row::Feed(node) => Some(Selection::feed(self.nodes[node].feed.id.clone())),
            Row::Entry(node, entry) => {
                let entry = self.nodes[node].entries.get(entry)?;
                Some(Selection::entry(
                    self.nodes[node].feed.id.clone(),
                    entry.entry_id.clone(),
                ))
            }
        }
    }

    fn tag_color(&self, tag: &str) -> Hsla {
        self.tag_colors
            .get(tag)
            .and_then(|color| Hsla::parse_hex(color).ok())
            .unwrap_or_else(|| {
                Hsla::parse_hex(&default_color_for_tag(tag)).unwrap_or_else(|_| cx_fallback())
            })
    }

    fn render_feed(
        &mut self,
        ix: IndexPath,
        node_index: usize,
        selected: bool,
        cx: &mut Context<'_, ListState<Self>>,
    ) -> ListItem {
        let node = &self.nodes[node_index];
        let feed = node.feed.id.clone();
        let title = node.feed.display_title().to_string();
        let unread = node.unread;
        let expanded = self.expanded.contains(&feed) || self.searching;
        let date = node.newest_date.map_or_default(format_date);
        let row_index = ix.row;

        let content = h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .child(
                div()
                    .w_4()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .id(("feed-toggle", row_index))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.delegate_mut().toggle_and_select(row_index);
                        cx.notify();
                    }))
                    .child(if expanded { "▾" } else { "▸" }),
            )
            .child(
                div()
                    .min_w(px(48.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .flex_shrink(1.)
                    .when(unread > 0, |this| this.font_weight(FontWeight::BOLD))
                    .child(if unread > 0 {
                        format!("{title} ({unread})")
                    } else {
                        title
                    }),
            )
            .children(
                node.tags
                    .iter()
                    .map(|tag| pill(tag, self.tag_color(tag), cx)),
            )
            .child(div().flex_1())
            .child(row_date(date, cx))
            .context_menu(move |menu, _, _| {
                menu.menu(
                    "Mark all as read",
                    Box::new(MarkAllRead { feed: feed.clone() }),
                )
                .menu("Remove feed", Box::new(RemoveFeed { feed: feed.clone() }))
                .separator()
                .menu("Prune entries…", Box::new(PruneFeed { feed: feed.clone() }))
                .separator()
                .menu("Tag feed…", Box::new(TagFeed { feed: feed.clone() }))
                .menu("Rename", Box::new(RenameFeed { feed: feed.clone() }))
                .menu("Copy URL", Box::new(CopyUrl { url: feed.clone() }))
                .menu("Update feed", Box::new(UpdateFeed { feed: feed.clone() }))
            });

        ListItem::new(ix)
            .selected(selected)
            .px_1p5()
            .py(rems(0.2))
            .child(content)
    }

    fn render_entry(
        &mut self,
        ix: IndexPath,
        node_index: usize,
        entry_index: usize,
        selected: bool,
        cx: &mut Context<'_, ListState<Self>>,
    ) -> ListItem {
        let node = &self.nodes[node_index];
        let entry = &node.entries[entry_index];
        let read = entry.read;
        let date = entry.date.map_or_default(format_date);
        let key = entry_key(&node.feed.id, &entry.entry_id);
        let highlights = self.spans.get(&key).map_or_else(Vec::new, |spans| {
            byte_ranges(&entry.title, spans)
                .into_iter()
                .map(|range| {
                    (
                        range,
                        HighlightStyle {
                            background_color: Some(cx.theme().selection),
                            color: Some(cx.theme().accent_foreground),
                            ..Default::default()
                        },
                    )
                })
                .collect::<Vec<_>>()
        });
        let title = entry.title.clone();
        let feed = node.feed.id.clone();
        let entry_id = entry.entry_id.clone();
        let url = entry.url.clone();
        let title_element = StyledText::new(title).with_highlights(highlights);

        let content = h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .pl_5()
            .child(
                div()
                    .min_w(px(48.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .flex_shrink(1.)
                    .when(!read, |this| this.font_weight(FontWeight::BOLD))
                    .child(title_element),
            )
            .child(div().flex_1())
            .child(row_date(date, cx))
            .context_menu(move |menu, _, _| {
                menu.menu(
                    if read { "Mark Unread" } else { "Mark Read" },
                    Box::new(MarkEntry {
                        feed: feed.clone(),
                        entry: entry_id.clone(),
                        read: !read,
                    }),
                )
                .separator()
                .menu("Copy URL", Box::new(CopyUrl { url: url.clone() }))
            });

        ListItem::new(ix)
            .selected(selected)
            .px_1p5()
            .py(rems(0.2))
            .child(content)
    }
}

impl ListDelegate for TreeDelegate {
    type Item = ListItem;

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.rows.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        cx: &mut Context<'_, ListState<Self>>,
    ) -> Option<Self::Item> {
        let row = self.row(ix.row)?;
        let selected = row.is_selected(&self.nodes, self.selected.as_ref());
        Some(match row {
            Row::Feed(node) => self.render_feed(ix, node, selected, cx),
            Row::Entry(node, entry) => self.render_entry(ix, node, entry, selected, cx),
        })
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        cx: &mut Context<'_, ListState<Self>>,
    ) {
        self.selected = ix.and_then(|ix| self.selection_for(ix.row));
        cx.notify();
    }

    fn confirm(
        &mut self,
        _secondary: bool,
        window: &mut Window,
        cx: &mut Context<'_, ListState<Self>>,
    ) {
        if window.last_input_was_keyboard() {
            window.dispatch_action(Box::new(OpenSelected), cx);
        }
    }

    fn cancel(&mut self, _window: &mut Window, cx: &mut Context<'_, ListState<Self>>) {
        self.selected = None;
        cx.notify();
    }

    fn loading(&self, _cx: &App) -> bool {
        self.loading
    }
}

/// The appearance selector shown in the Settings dialog.
struct AppearancePicker {
    selected: Appearance,
}

impl AppearancePicker {
    const fn new(selected: Appearance) -> Self {
        Self { selected }
    }
}

impl Render for AppearancePicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let selected = match self.selected {
            Appearance::Light => 0,
            Appearance::Dark => 1,
            Appearance::System => 2,
        };
        RadioGroup::horizontal("appearance")
            .selected_index(Some(selected))
            .on_click(cx.listener(|this, index, _, cx| {
                this.selected = match index {
                    0 => Appearance::Light,
                    1 => Appearance::Dark,
                    _ => Appearance::System,
                };
                cx.notify();
            }))
            .child(Radio::new("appearance-light").label("Light"))
            .child(Radio::new("appearance-dark").label("Dark"))
            .child(Radio::new("appearance-system").label("System"))
    }
}

/// Apply an appearance preference and keep the app's font settings.
fn set_theme_appearance(
    appearance: Appearance,
    font_size: Pixels,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let mode = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
        Appearance::System => {
            let window_appearance = window
                .as_ref()
                .map_or_else(|| cx.window_appearance(), |window| window.appearance());
            ThemeMode::from(window_appearance)
        }
    };
    Theme::change(mode, window, cx);
    Theme::update(cx, |theme| {
        theme.font_family = "Noto Sans".into();
        theme.font_size = font_size;
        theme.window_radius = WINDOW_RADIUS;
    });
}

/// Selection view for multiple discovered feeds.
pub struct ChoicesView {
    feeds: Vec<DiscoveredFeed>,
    selected: HashSet<String>,
}

impl ChoicesView {
    fn new(feeds: Vec<DiscoveredFeed>) -> Self {
        let selected = feeds.iter().map(|feed| feed.url.clone()).collect();
        Self { feeds, selected }
    }

    fn selected_urls(&self) -> Vec<String> {
        self.feeds
            .iter()
            .filter(|feed| self.selected.contains(&feed.url))
            .map(|feed| feed.url.clone())
            .collect()
    }
}

impl Render for ChoicesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let feeds = self.feeds.clone();
        v_flex()
            .gap_1()
            .py_1p5()
            .children(feeds.into_iter().map(|feed| {
                let url = feed.url.clone();
                let selected = self.selected.contains(&url);
                Checkbox::new(url.clone())
                    .gap_1p5()
                    .checked(selected)
                    .label(format!("{} — {}", feed.title, feed.url))
                    .on_click(cx.listener(move |this, checked, _, cx| {
                        if *checked {
                            this.selected.insert(url.clone());
                        } else {
                            this.selected.remove(&url);
                        }
                        cx.notify();
                    }))
            }))
    }
}

/// Manage-tags dialog content.
pub struct ManageTagsView {
    app: WeakEntity<AppRoot>,
}

impl ManageTagsView {
    const fn new(app: WeakEntity<AppRoot>) -> Self {
        Self { app }
    }
}

impl Render for ManageTagsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let (tags, colors) = self.app.upgrade().map_or_default(|app| {
            let app = app.read(cx);
            (app.tags.clone(), app.tag_colors.clone())
        });
        v_flex().gap_1().children(tags.into_iter().map(|tag| {
            let color = colors
                .get(&tag)
                .and_then(|color| Hsla::parse_hex(color).ok())
                .unwrap_or_else(|| {
                    Hsla::parse_hex(&default_color_for_tag(&tag)).unwrap_or_else(|_| cx_fallback())
                });
            let rename_app = self.app.clone();
            let color_app = self.app.clone();
            let delete_app = self.app.clone();
            let rename_tag = tag.clone();
            let color_tag = tag.clone();
            let delete_tag = tag.clone();
            h_flex()
                .gap_1()
                .items_center()
                .child(pill(&tag, color, cx))
                .child(div().flex_1())
                .child(
                    Button::new(format!("rename-tag-{tag}"))
                        .xsmall()
                        .label("Rename…")
                        .on_click(move |_, window, cx| {
                            let tag = rename_tag.clone();
                            rename_app
                                .update(cx, |this, cx| {
                                    this.open_rename_tag(tag, window, cx);
                                })
                                .ok();
                        }),
                )
                .child(
                    Button::new(format!("color-tag-{tag}"))
                        .xsmall()
                        .label("Recolor…")
                        .on_click(move |_, window, cx| {
                            let tag = color_tag.clone();
                            color_app
                                .update(cx, |this, cx| {
                                    this.open_color_tag(tag, window, cx);
                                })
                                .ok();
                        }),
                )
                .child(
                    Button::new(format!("delete-tag-{tag}"))
                        .xsmall()
                        .danger()
                        .label("Delete")
                        .on_click(move |_, window, cx| {
                            let tag = delete_tag.clone();
                            delete_app
                                .update(cx, |this, cx| {
                                    this.confirm_delete_tag(tag, window, cx);
                                })
                                .ok();
                        }),
                )
        }))
    }
}

/// Tag selection dialog content.
pub struct TagPickerView {
    feed: String,
    title: String,
    all: Vec<String>,
    selected: HashSet<String>,
    new_tag: Entity<InputState>,
}

impl TagPickerView {
    fn new(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        feed: String,
        title: String,
        all: Vec<String>,
        selected: Vec<String>,
    ) -> Self {
        let new_tag = cx.new(|cx| InputState::new(window, cx).placeholder("New tag name…"));
        Self {
            feed,
            title,
            all,
            selected: selected.into_iter().collect(),
            new_tag,
        }
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn selected_tags(&self, cx: &App) -> Vec<String> {
        let mut tags = self.selected.iter().cloned().collect::<Vec<_>>();
        let new_tag = self.new_tag.read(cx).value().trim().to_string();
        if !new_tag.is_empty() && !tags.contains(&new_tag) {
            tags.push(new_tag);
        }
        tags.sort();
        tags
    }
}

impl Render for TagPickerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let all = self.all.clone();
        let checkboxes = all.into_iter().map(|tag| {
            let selected = self.selected.contains(&tag);
            let toggle_tag = tag.clone();
            Checkbox::new(format!("tag-{tag}"))
                .gap_1p5()
                .checked(selected)
                .label(tag)
                .on_click(cx.listener(move |this, checked, _, cx| {
                    if *checked {
                        this.selected.insert(toggle_tag.clone());
                    } else {
                        this.selected.remove(&toggle_tag);
                    }
                    cx.notify();
                }))
        });
        v_flex().gap_1().py_1p5().children(checkboxes).child(
            h_flex()
                .gap_1p5()
                .child(Input::new(&self.new_tag).flex_1())
                .child(Button::new("add-tag").label("Add").on_click(cx.listener(
                    |this, _, window, cx| {
                        let tag = this.new_tag.read(cx).value().trim().to_string();
                        if tag.is_empty() {
                            return;
                        }
                        if !this.all.contains(&tag) {
                            this.all.push(tag.clone());
                        }
                        this.selected.insert(tag);
                        this.new_tag.update(cx, |state, cx| {
                            state.set_value("", window, cx);
                        });
                        cx.notify();
                    },
                ))),
        )
    }
}

fn row_date(date: String, cx: &App) -> impl IntoElement {
    div()
        .min_w(rems(1.5))
        .overflow_hidden()
        .text_ellipsis()
        .flex_shrink(1_000_000_000.)
        .text_size(rems(0.8))
        .text_color(cx.theme().muted_foreground)
        .child(date)
}

fn pill(tag: &str, color: Hsla, cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    div()
        .min_w(rems(1.5))
        .flex_shrink(1_000_000.)
        .px_1()
        .py(rems(0.05))
        .rounded_md()
        .border_1()
        .border_color(color)
        .text_xs()
        .text_color(theme.foreground)
        .bg(color.opacity(PILL_BG_ALPHA))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(tag.to_string()),
        )
}

/// The pill's colour at its actual opacity over the row background.
const PILL_BG_ALPHA: f32 = 0.12;

const fn cx_fallback() -> Hsla {
    hsla(0.0, 0.0, 0.5, 1.0)
}
