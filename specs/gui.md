# GUI (GPUI Kit)

## Context

feeds uses **[GPUI Kit](https://gpui-kit.com)** for its native desktop UI. The
application is a single Rust process; there is no webview and no IPC between the
UI and `feeds-core`.

```
GPUI Kit foreground                       tokio worker
┌───────────────────────────────┐         ┌───────────────────────────────┐
│ AppRoot                       │         │ FeedService                   │
│  - List<TreeDelegate>         │ ──────→ │  - Arc<Feeds>                  │
│  - InputState / Search        │         │  - rusqlite on spawn_blocking │
│  - dialogs, menus, status bar │ ←────── │  - reqwest on tokio           │
└───────────────────────────────┘ events  └───────────────────────────────┘
```

`AppRoot` renders the tree, toolbar, menu bar, dialogs and status bar. All
database, discovery and update work runs on an owned multi-thread tokio runtime
via `src/gpui/services.rs`; only plain data crosses back to the GPUI thread.

## Behaviour

### Window and startup

**Scenario: the main window opens**
**Given** the app is launched
**When** `feeds_app::gpui::run()` has completed setup
**Then** a single window titled "Feeds" is shown at 800×600 (minimum 480×360)
**And** it has the app id `com.phagenlocher.feeds`
**And** the menu bar contains the Feed, Display and Help menus
**And** the `Feeds` facade is open, the settings are read from the database, and
the font size is applied to the GPUI theme
**And** the search bar is hidden
**And** the feed tree has focus so keyboard navigation and application
shortcuts work immediately

**Scenario: the window is client-side decorated on Linux**
**Given** the platform grants client-side decorations (for example GNOME
Wayland, or a compositing X11 window manager)
**When** the main window renders
**Then** an in-window title bar titled "Feeds" is shown above the menu bar
**And** the window has 12 px rounded corners clipped by the client-side frame
**And** the root surface, title bar and status bar backgrounds all follow those
rounded corners
**And** dragging the title bar moves the window
**And** the title bar shows the window manager's minimize, maximize and close
controls
**And** the title uses a fixed 14 px font size that does not change with zoom
**And** the window controls keep a fixed width and fixed-size icons that do not
change with zoom
**And** under server-side decorations no duplicate in-window title bar is shown

**Scenario: the window is decorated on Windows**
**Given** the app runs on Windows
**When** the main window renders
**Then** an in-window title bar titled "Feeds" is shown above the menu bar
**And** dragging the title bar moves the window and double-clicking it
maximizes or restores the window
**And** the trailing edge of the title bar shows minimize, maximize (or
restore when maximized) and close controls
**And** the controls use the Windows control hit-test areas so Windows handles
the clicks and snap layouts
**And** the title uses a fixed 14 px font size and the controls keep a fixed
width and fixed-size icons that do not change with zoom

**Scenario: a menu item is selected**
**Given** the main window is open
**When** the user selects a menu item
**Then** the corresponding GPUI action is dispatched
**And** `AppRoot` performs the action from the menu table in the Reference
section

**Scenario: the app is started a second time**
**Given** an instance of feeds is already running
**When** the app is launched again
**Then** the second process sends an activation request to the first process's
single-instance endpoint and exits
**And** the existing window is activated
**And** no second window is created

### Feed tree

**Scenario: a feed with unread entries is rendered**
**Given** the tree contains a feed with an unread count greater than zero
**When** the feed row is rendered
**Then** it reads `"Title (N)"` in semibold, where `N` is the unread count
**And** it shows its colored tag pills and the publication date of its newest
entry

**Scenario: a feed row shows the date of the newest entry**
**Given** the tree contains a feed whose entries carry dates
**When** the feed row is rendered
**Then** it shows the publication date of the feed's newest entry as
`YYYY-MM-DD`
**And** it never shows the feed's last-updated (last fetch) timestamp
**And** the date is not affected by an active search filter
**And** a feed whose entries carry no date shows no date

**Scenario: a feed has never been fetched successfully**
**Given** a subscribed feed has no title, no user title, and no entries
**When** the tree is rendered
**Then** the feed is hidden from the tree
**And** it remains subscribed and included in OPML exports
**And** it reappears after a later update once it has a title or at least one
entry

**Scenario: entries are rendered**
**Given** a feed with entries is expanded
**When** its child rows are rendered
**Then** each entry uses a single-line layout: the title on the left and the
date `YYYY-MM-DD` on the right
**And** the author is not shown
**And** the title is elided when it does not fit, so the date stays visible
**And** the date is the entry's publication date
**And** unread entries are semibold

**Scenario: dates are rendered in the local time zone**
**Given** an entry with a timestamp
**When** its date is rendered
**Then** the calendar day shown is the local day of that timestamp

**Scenario: an entry is opened**
**Given** an entry is selected
**When** the user double-clicks it
**Then** the entry is marked read
**And** its URL is opened in the system browser when the entry has a link

**Scenario: a row is too narrow**
**Given** a feed row whose title, tags and date do not fit the window
**Then** the date is truncated first
**And** the tags are truncated after the date has collapsed
**And** the title is truncated last
**And** entry rows truncate their date before their title

**Scenario: a feed is expanded**
**Given** a feed row
**When** the user clicks the disclosure triangle once
**Then** its entries are shown or hidden
**And** the feed row is selected
**And** the disclosure indicator follows the expansion state

**Scenario: a feed is expanded by double-clicking the row**
**Given** a feed row
**When** the user double-clicks the title area
**Then** its entries are shown or hidden
**And** a single click on the title area only selects the row

### Automatic updates

The startup check and periodic automatic updates are specified in
[`automatic-updates.md`](automatic-updates.md).

### Context menus

**Scenario: a feed is right-clicked**
**Given** a feed row
**When** the user opens its context menu
**Then** the menu offers Mark all as read, Remove, Prune, Tag, Rename,
Copy URL and Update

**Scenario: an entry is right-clicked**
**Given** an entry row
**When** the user opens its context menu
**Then** the menu offers Mark Read/Unread and Copy URL

**Scenario: the context menu is dismissed**
**Given** an open context menu
**When** the user clicks outside it, scrolls, or presses Escape
**Then** the menu closes

### Dialogs

**Scenario: a dialog is opened**
**Given** the main window
**When** the user triggers Add Feed, Choose feeds, Rename, Prune, Tag feed,
Manage Tags, Tag color, Settings or About
**Then** the dialog is shown as a modal overlay above the window
**And** it appears and disappears without an entrance or exit animation
**And** Escape closes it and focus returns to the previous control

**Scenario: a tag is recolored**
**Given** the Manage Tags or Tag color dialog
**When** the user picks a color
**Then** the GPUI Kit colour picker offers a palette and a hex field accepting
`#rrggbb`
**And** the tag's pill is recoloured in the feed tree and in Manage Tags
without reopening the dialog

**Scenario: a tag pill is rendered**
**Given** any tag colour
**When** the pill is rendered
**Then** its background and border use the tag's stored colour
**And** its label always uses the theme's foreground colour

**Scenario: a tag is renamed in the GUI**
**Given** a tag with a stored colour
**When** the user renames it from Manage Tags
**Then** the renamed tag keeps that colour in the feed tree and in Manage Tags
**And** the colour does not fall back to the default derived from the new name

**Scenario: OPML import or export is chosen**
**Given** the Feed menu
**When** the user selects Import Feeds… or Export Feeds…
**Then** the platform file prompt is used
**And** the file is read or written by the application
**And** the Linux runtime provides `xdg-desktop-portal` and a file-chooser
backend

**Scenario: the settings dialog is opened from the Feed menu**
**Given** the main window
**When** the user selects Feed → Settings
**Then** a Settings dialog is shown with the current appearance (Light, Dark
or System), whether desktop notifications are enabled, automatic update
interval in minutes and feed fetch timeout in seconds
**And** OK saves all settings and closes the dialog
**And** Cancel and Escape close the dialog without saving

**Scenario: a valid update interval is saved**
**Given** the Settings dialog
**When** the user enters a whole number of minutes of at least 1 and confirms
**Then** the interval, fetch timeout, appearance and notification preference
are persisted together through `Feeds::save_settings`
**And** the status bar reads “Settings saved”
**And** the periodic update timer restarts with the new interval when it
changed
**And** no feed update is triggered immediately

**Scenario: a valid feed fetch timeout is saved**
**Given** the Settings dialog
**When** the user enters a whole number of seconds of at least 1 and confirms
**Then** the timeout is persisted through `Feeds::save_settings`
**And** the status bar reads “Settings saved”
**And** the periodic update timer is not restarted

**Scenario: changing only the appearance does not touch the timer**
**Given** the Settings dialog
**When** the user changes only the appearance and confirms
**Then** the appearance is saved and applied
**And** the periodic update timer is not restarted

**Scenario: desktop notifications are disabled**
**Given** the Settings dialog
**When** the user unchecks “Enable desktop notifications” and confirms
**Then** the preference is saved as disabled
**And** completed updates show no desktop notifications
**And** the status bar still reports update results
**And** the periodic update timer is not restarted

**Scenario: desktop notifications are re-enabled**
**Given** desktop notifications are disabled
**When** the user checks “Enable desktop notifications” and confirms
**Then** the preference is saved as enabled
**And** subsequent completed updates with new entries show desktop
notifications again without restarting the application

**Scenario: the appearance changes**
**Given** the Settings dialog
**When** the user chooses Light or Dark and confirms
**Then** the UI uses that theme regardless of the operating system appearance
**And** the font size and font family stay unchanged
**And** tag colours remain the stored data colours

**Scenario: the appearance follows the system**
**Given** the appearance setting is System
**When** the operating system appearance changes
**Then** the UI follows the new system appearance
**And** the font size and font family stay unchanged

**Scenario: an invalid update interval is rejected**
**Given** the Settings dialog
**When** the user enters an empty, non-integer or non-positive value and confirms
**Then** the dialog stays open and the interval is not changed

**Scenario: an invalid feed fetch timeout is rejected**
**Given** the Settings dialog
**When** the user enters an empty, non-integer or non-positive timeout and
confirms
**Then** the dialog stays open and the timeout is not changed

**Scenario: several feeds are discovered**
**Given** discovery returns more than one feed
**When** Add Feed completes
**Then** a selection dialog is shown before subscribing

### Search and tag filter

**Scenario: the search bar is hidden by default**
**Given** the app is launched
**Then** the search bar is not rendered
**And** the feed tree has focus

**Scenario: the search bar is toggled from the menu**
**Given** the main window is open
**When** the user selects Display → Show Searchbar
**Then** the search bar is shown and focused
**When** the user selects Display → Show Searchbar again
**Then** the search bar is hidden and its query is cleared
**And** the feed tree has focus
**And** the menu toggle works for any number of repetitions
**And** `Ctrl+F` performs the same toggle

**Scenario: the tag filter stays on the right**
**Given** the search bar is hidden
**When** the user shows the tag filter
**Then** the tag filter is right-aligned in the toolbar
**When** the search bar is also shown
**Then** the search bar takes the remaining width to the left of the tag filter

**Scenario: the user searches for text**
**Given** the search bar is visible
**When** the user types a query
**Then** all entry titles are matched with `feeds_core::fuzzy::find_matches` on
the GPUI background executor on every input
**And** non-matching rows are hidden
**And** feeds with no visible entries are hidden
**And** stale results from an earlier query are discarded

**Scenario: the search is substring-oriented**
**Given** the search bar is visible
**When** the user searches for `latex`
**Then** a title containing “LaTeX” is shown
**And** titles without a near-substring match, such as “Paintings”, are hidden
even though they share letters with the query

**Scenario: a multi-word query matches titles word by word**
**Given** the search bar is visible
**When** the user searches for `defeat return`
**Then** “Defeating Return Type Polymorphism” is shown
**And** “Defeat” and “Return” are highlighted

**Scenario: matching entries are expanded and highlighted**
**Given** the search bar is visible and a query has been entered
**When** matching entries are shown
**Then** every feed with matching entries is expanded
**And** the matched part of each entry title is highlighted
**And** clearing the query restores the expansion state from before the search

**Scenario: the tag filter changes**
**Given** the tag filter is set to `""`, `"__untagged__"` or a tag name
**When** the filter changes
**Then** the tree is reloaded with the corresponding `TagFilter`
**And** a filter whose tag no longer exists resets to All before the tree is
reloaded

### Zoom

**Scenario: the app starts with default settings**
**Given** no font-size setting has been stored
**When** the UI loads
**Then** the font size is 14 px

**Scenario: the user zooms in, out or resets**
**Given** the UI is visible
**When** the user presses `Ctrl++` (or `Ctrl+=`), `Ctrl+-` or `Ctrl+0`
**Then** the theme font size changes, is clamped to a minimum of 6 px, and is
persisted to the database
**And** the GPUI Kit `Root` applies the theme font size as the window's rem size,
so text, controls, spacing and icons scale together
**And** the in-window title bar keeps its fixed 14 px title font size and
fixed-size window controls

### Status bar

**Scenario: an operation reports progress**
**Given** an operation is running
**When** the status bar shows a progress label such as “Updating feeds…”
**Then** the label is cleared automatically when the operation finishes without
reporting its own result
**And** transient messages clear after 4 seconds

**Scenario: a multi-feed update reports its progress**
**Given** a multi-feed update is running over `y` feeds
**When** `x` feeds have finished processing
**Then** the status bar reads `Updating feeds… (x/y)`
**And** the counter starts at `0/y`
**And** `x` includes feeds that succeeded, failed or answered `304 Not Modified`
**And** `y` is the number of feeds selected for this update run
**And** the suffix disappears when the update finishes and the result message is
shown

**Scenario: a feed fails to update**
**Given** an update report with `failed` entries
**When** the update finishes
**Then** the status bar reads `Failed to update <feed title>: <reason>`
**And** a summary is shown when several feeds failed
**And** the message clears after 4 seconds

**Scenario: manual updates skip rate-limited feeds**
**Given** one or more feeds are in a cooldown after `429 Too Many Requests`
**When** the user triggers a bulk or single-feed update
**Then** the cooldown feed is not fetched
**And** a single-feed update reports `Feed is rate-limited; try again later`
**And** a bulk update with no other work reports one or several rate-limited
feeds and clears after 4 seconds
**And** a bulk update that also updated feeds includes the number of
rate-limited feeds in its result

### Desktop notifications

**Scenario: a manual multi-feed update stores new entries**
**Given** the user triggers a multi-feed update
**When** it finishes with new entries in at least one feed
**Then** a desktop notification shows `X new entries in Y feeds`
**And** singular nouns are used when `X` or `Y` is 1
**And** entries and feeds are counted as in
[`automatic-updates.md`](automatic-updates.md)

**Scenario: a manual multi-feed update stores nothing new**
**Given** the user triggers a multi-feed update
**When** no entries are inserted
**Then** no desktop notification is shown

**Scenario: a single feed is updated**
**Given** the user triggers an update for one feed
**When** the update finishes with new entries
**Then** no desktop notification is shown

**Scenario: desktop notifications are disabled**
**Given** desktop notifications are disabled in Settings
**When** a manual multi-feed update finishes with new entries
**Then** no desktop notification is shown
**And** the status bar still reports the update result

**Scenario: the Windows notification identity follows installer registration**
**Given** the app runs on Windows
**When** a desktop notification is shown
**Then** it uses the AppUserModelID `com.phagenlocher.feeds` when the NSIS
installer's registration exists for the current user
**And** otherwise it uses `notify-rust`'s PowerShell fallback identity

### Theme

**Scenario: the stored appearance is applied on startup**
**Given** a stored appearance setting
**When** the app starts
**Then** GPUI Kit's active theme uses the corresponding mode
**And** System resolves to the current window appearance
**And** the app uses the bundled Noto Sans family so regular and bold weights
resolve consistently

**Scenario: the system appearance changes in a fixed mode**
**Given** the appearance setting is Light or Dark
**When** the operating system light/dark appearance changes
**Then** the active theme does not change

**Scenario: the UI uses compact spacing**
**Given** the main window at any theme font size
**When** the tree, toolbar, status bar and dialogs render
**Then** text uses a 1.35 line height instead of GPUI's taller default
**And** feed and entry rows use tighter horizontal and vertical padding and
gaps, with compact pill padding
**And** toolbar, menu bar, status bar and dialog content gaps follow the same
compact rem-based spacing so they scale with zoom

### Keyboard shortcuts

**Scenario: a shortcut is pressed**
**Given** the main window has focus and a view inside it has keyboard focus
**When** the user presses a key from the shortcut table in the Reference section
**Then** the corresponding action is performed
**And** `Escape` first clears the search bar, then closes menus and dialogs
**And** `Enter` opens the selected entry only when no dialog or text input is
focused
**And** zoom shortcuts work while a text input is focused

### Menus

**Scenario: F10 opens and closes the in-window menu bar**
**Given** the main window is on Linux or Windows and a view in it has focus
**When** the user presses `F10`
**Then** the first menu (`Feed`) opens and receives keyboard focus
**When** the user presses `F10` again
**Then** the menu closes and focus returns to the previously focused view

**Scenario: keys navigate an open menu**
**Given** an in-window menu is open
**When** the user presses `Left` or `Right`
**Then** the previous or next top-level menu opens with keyboard focus
**And** `Up` and `Down` move between items
**And** `Enter` activates the selected item
**And** `Escape` closes the menu and restores focus

## Reference

### Entry point

`crates/feeds-app/src/main.rs` calls `feeds_app::gpui::run()`, which:

1. Parses CLI arguments with `clap` (`-d/--data-dir`, `-v/--verbose`;
   `--version` is provided by `clap`).
2. Initialises `tracing-subscriber`.
3. Claims the single-instance socket (second launches exit after activating the
   first).
4. Opens the `Feeds` facade and reads the settings from the database.
5. Starts `gpui_kit::application().with_assets(gpui_kit::assets::Assets)`.
6. In `run`: `gpui_kit::init(cx)`, binds keys, initialises the theme, and opens
   the main window with `gpui_kit::open_window` (which wraps the view in
   `gpui_kit::base::Root`).
7. `AppRoot::new` starts the background tree/tag loads and the periodic
   update timer; the first tree load triggers the startup update check.

### Main window

`WindowOptions` sets a single window titled "Feeds" (800×600, min 480×360,
app id `com.phagenlocher.feeds`), requests client-side decorations on Linux and
uses `TitleBar::window_options()`. `AppRoot` renders the GPUI Kit `TitleBar`
above the menu bar when `title_bar::is_client_drawn(window)` is true: always on
Windows, where `appears_transparent` hides the native caption but GPUI still
reports `Decorations::Server`, and on Linux only when
`window.window_decorations()` reports client-side decorations; otherwise the
window manager's title bar is used. The theme's
`window_radius` is set to 12 px so GPUI Kit's `WindowBorder` clips the
client-side frame and its title bar to rounded corners; the GPUI Kit default is
0 (square), and GNOME does not round client-side decorated windows itself.
Because GPUI only clips overflow to a rectangle, the application root and the
status bar also round their backgrounds with `window_corner_radii` so no square
corners paint behind the rounded frame. The title text uses a fixed `px(14.)`
size rather than the rem-based theme size, so zoom does not overflow the 34 px
bar. `src/gpui/title_bar.rs` renders the title bar with
`TitleBar::window_controls(false)` and adds the minimize, maximize and close
controls itself: GPUI Kit's own controls use rem-based icon sizes, so they grow
with the font size, while the custom controls keep a fixed 34 px width and a
fixed-size icon. They follow the platform button layout and supported window
controls, and round their hover backgrounds with `window_corner_radii`. The
controls are siblings of the kit `TitleBar`, not children inside it: everything
inside the `TitleBar` belongs to its drag hit-test area, and Windows resolves a
window control area by taking the first hitbox under the cursor, so a nested
control would hit the drag area (`HTCAPTION`) and ignore the click.
`gpui_kit::open_window` mounts the dialog, sheet and notification layers above
the application view.

Desktop notifications for completed bulk updates are sent with `notify-rust`
from a background task after the terminal `UpdateEvent`. The in-window
notification layer is separate. The message is built by
`model::notifications::new_entries_message` from `UpdateReport.new_entries`
and `UpdateReport.feeds_with_new_entries`; notification delivery failures are
logged as warnings and do not alter the status bar.

On Windows, `desktop_notification.rs` checks whether the current user's
registry contains the installer-registered
`Software\Classes\AppUserModelId\com.phagenlocher.feeds` key. It passes that
AppUserModelID to `notify-rust` only when the registration exists; development
builds and the standalone executable leave it unset and use `notify-rust`'s
PowerShell fallback identity. The installer's template
(`crates/feeds-app/nsis/installer.nsi`) writes the key with display name and
icon and removes it on uninstall. Startup logs which identity is in use.

Spacing is compact and rem-based so it scales with zoom. `AppRoot` and each
dialog set `line_height(relative(1.35))`; list rows override GPUI Kit's
`ListItem` padding with `px_1p5()` and `py(rems(0.2))` and use `gap_1()`
between row items. Dates use `rems(0.8)` and pills use `py(rems(0.05))`. The
toolbar uses `px_1() py_1()`, the status bar `px_1p5() py_0p5()`, the in-window
menu bar `h_7()`, and dialog footers/rows use `gap_1p5()`/`gap_1()`.

### Menus

`crates/feeds-app/src/gpui/menus.rs` defines the menus once and installs them
both in the native macOS menu bar and in the in-window menu bar on
Linux/Windows:

| Menu | Items |
|------|-------|
| Feed | Add Feed (`Ctrl+N`), Update Feeds (`Ctrl+R`), Export Feeds…, Import Feeds…, Settings |
| Display | Show Searchbar (`Ctrl+F`), Show Tag Filter (`Ctrl+T`), Manage Tags…, Zoom In, Zoom Out, Reset Zoom |
| Help | Report Issue, About |

Menu items dispatch GPUI actions; shortcut hints are derived from the key
bindings. On Linux/Windows the menu bar is drawn in-window by the app's
`MenuBar` (`menu_bar.rs`) over GPUI Kit's `PopupMenu`, because GPUI Kit's
`AppMenuBar` has no closed-state activation API. Its top-level labels are ghost
buttons; clicking or hovering behaves as before. `F10` opens the first menu
from the closed state and closes an open menu, restoring the previous focus.
While a menu is open, `Left`/`Right` switch menus, `Up`/`Down` move between
items, `Enter` activates, and `Escape` closes. `Alt` mnemonics are not
supported. On macOS the same definitions are installed in the native menu bar.

### Services

`crates/feeds-app/src/gpui/services.rs` owns an `Arc<Feeds>` and a tokio runtime.
UI code never calls `Feeds` directly.

| UI operation | Service call |
|---|---|
| Load tree | `FeedService::tree(TagFilter)` → `Feeds::get_feed_nodes` |
| Tag keys | `FeedService::tag_keys` |
| Tag colours | `FeedService::tag_colors` (sync at startup) / `reload_tag_colors` |
| Add/delete/rename feed | `FeedService::add_feed` / `delete_feed` / `rename_feed` |
| Read state | `set_entry_read` / `mark_all_as_read` |
| Prune | `prune_feed` |
| Tags | feed tags come on the tree node; `set_feed_tags` / `rename_tag` / `delete_tag` / `set_tag_color` |
| Settings | `settings` / `save_settings` |
| Discovery/update | `discover_feeds` / `update_feed` / `update_feeds` / `has_due_feeds` |
| OPML | `export_opml` / `import_opml` |
| Fuzzy filter | `feeds_core::fuzzy::find_matches` on the GPUI background executor |
| File I/O | `std::fs` on the GPUI background executor, only for paths from a GPUI prompt |

Progress and completion for multi-feed updates arrive as `UpdateEvent`s on an
mpsc channel owned by that invocation.

### Fuzzy matching

`crates/feeds-core/src/fuzzy.rs` implements normalized Indel (LCS)
partial-ratio matching:

- Both strings are lowercased.
- `ratio` is `(1 - (len1 + len2 - 2·LCS) / (len1 + len2)) · 100`.
- `partial_ratio` returns the best ratio between the shorter string and any
  same-length window of the longer one, plus prefix and suffix alignments.
- A token matches when its `partial_ratio` with the title is at least 85.
- Every whitespace-separated query token must match the title independently.
- `find_matches` returns character spans; the UI converts them to UTF-8 byte
  ranges for GPUI `TextRun` highlights.
- While a query is active, feeds with matching entries render expanded without
  mutating the user's expansion set.

### Root state

`crates/feeds-app/src/gpui/app.rs`:

| State | Purpose |
|-------|---------|
| `tree: Entity<ListState<TreeDelegate>>` | flattened feeds + entries |
| `search: Entity<InputState>` | search query input |
| `add_input` / `dialog_input` / `fetch_timeout_input` | Add Feed, shared text-dialog and Settings fetch-timeout inputs |
| `add_dialog_open` / `dialog_kind` | Add Feed visibility and the active shared text dialog |
| `choices` | discovered-feed selection dialog |
| `tag_picker` / `manage_tags` | tag and manage-tag dialog content |
| `color_picker` / `color_tag` | tag colour dialog |
| `appearance_picker` / `appearance_pref` | appearance selector and current preference |
| `notifications_enabled` | notification preference while editing Settings |
| `settings` | font size, update interval, fetch timeout, appearance and notification preference |
| `tags` | all tag names for the tag filter and Manage Tags dialog |
| `tag_colors` | tag name to colour mapping, loaded separately from settings |
| `tag_filter` / `show_tag_filter` | active tag filter and its toolbar visibility |
| `search_state` | query, hidden set, highlight spans and generation |
| `status` | status text, busy flag, progress and timer generation |
| `show_search` | search-bar visibility |
| `last_confirm` | double-click detection for list rows |
| `startup_done` | ensures one scheduled start-up check |
| `periodic_generation` | invalidates the previous periodic-update timer |

`TreeDelegate` owns the loaded `FeedNode`s, the flattened `Row` list, the
expansion set and the selected feed/entry. The GPUI Kit `List` virtualizes the
rows; feed and entry rows share one height.

### Keyboard shortcuts

| Key | Action |
|-----|--------|
| `Ctrl+N` | Add Feed |
| `Ctrl+R` | Update Feeds |
| `Ctrl+F` | Toggle the search bar |
| `Ctrl+T` | Toggle the tag filter |
| `Ctrl++` (or `Ctrl+=`) / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `Enter` | Open the selected entry (or submit a dialog) |
| `Escape` | Clear the search bar / close menus and dialogs |
| `F10` | Open/close the in-window menu bar (Linux/Windows) |

### Single instance

`crates/feeds-app/src/gpui/single_instance.rs` owns a per-user single-instance
endpoint:

- On Unix it binds a Unix socket at `$XDG_RUNTIME_DIR/feeds-$USER.sock`.
- On Windows it creates a named pipe at
  `\\.\pipe\feeds-<hex of USERDOMAIN\USERNAME>`. The pipe rejects remote
  clients and disappears when the owning process exits, so no stale-pipe
  cleanup is required.

A second process connects and writes `activate`, then exits; the first process
receives the message and calls `Window::activate_window` on its window. On
Windows, if binding fails because another process created the pipe first, the
process retries the connection briefly before reporting an error.

### Source layout

- `crates/feeds-app/src/gpui/mod.rs` — CLI, tracing, runtime, window setup
- `crates/feeds-app/src/gpui/app.rs` — root view, list delegate, dialogs, actions
- `crates/feeds-app/src/gpui/services.rs` — tokio bridge to `feeds-core`
- `crates/feeds-app/src/gpui/menu_bar.rs` — in-window menu bar and F10 handling
- `crates/feeds-app/src/gpui/menus.rs` — menu definitions
- `crates/feeds-app/src/gpui/actions.rs` — actions and key bindings
- `crates/feeds-app/src/gpui/single_instance.rs` — single-instance activation
- `crates/feeds-app/src/gpui/model/` — rows, search and date helpers
