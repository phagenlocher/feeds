//! Application menu definitions for the in-window menu bar (Linux/Windows)
//! and the native macOS menu bar.

#![allow(
    clippy::wildcard_imports,
    reason = "GPUI Kit exposes its API through a prelude-style glob"
)]

use gpui_kit::*;

use super::actions::{
    About, AddFeed, ExportOpml, ImportOpml, ManageTags, OpenSettings, ReportIssue, ToggleSearch,
    ToggleTagFilter, UpdateFeeds, ZoomIn, ZoomOut, ZoomReset,
};
use super::menu_bar::MenuBar;

/// Install the menus and create the in-window menu bar.
pub(super) fn install(cx: &mut App) -> Entity<MenuBar> {
    cx.set_menus(build());
    let owned = build().into_iter().map(Menu::owned).collect();
    MenuBar::new(owned, cx)
}

fn build() -> Vec<Menu> {
    vec![
        Menu::new("Feed").items([
            MenuItem::action("Add Feed", AddFeed),
            MenuItem::action("Update Feeds", UpdateFeeds),
            MenuItem::separator(),
            MenuItem::action("Export Feeds…", ExportOpml),
            MenuItem::action("Import Feeds…", ImportOpml),
            MenuItem::separator(),
            MenuItem::action("Settings", OpenSettings),
        ]),
        Menu::new("Display").items([
            MenuItem::action("Show Searchbar", ToggleSearch),
            MenuItem::action("Show Tag Filter", ToggleTagFilter),
            MenuItem::separator(),
            MenuItem::action("Manage Tags…", ManageTags),
            MenuItem::separator(),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::action("Reset Zoom", ZoomReset),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Report Issue", ReportIssue),
            MenuItem::separator(),
            MenuItem::action("About", About),
        ]),
    ]
}
