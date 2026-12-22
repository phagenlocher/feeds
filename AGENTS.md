# feeds: RSS/Atom/JSON Feed indexer (Rust + GPUI Kit)

## Rules for agents
- Linting and formatting must be checked and fixed after every code change.
- When planning, always check if documentation (README.md, AGENTS.md, specs/) needs updates and plan accordingly.
- Keep `feeds-core` free of any GUI dependency; all behaviour belongs there.

## Commands for agents
- `just format`: `cargo fmt --all`
- `just lint`: `cargo clippy --workspace --all-targets -- -D warnings`
- `just test`: `cargo test --workspace`

Agents may not use any other just commands.

## Conventions
- Rust 2024 edition, stable toolchain (Rust 1.100+ is required by GPUI Kit).
- `feeds-core` is GUI-agnostic; `feeds-app` is the GPUI Kit shell.
- Logging uses `tracing`: `tracing::info!` for user actions, DB writes and
  state changes, and `tracing::warn!` for recoverable errors. Most core modules
  log; the GPUI service layer relies on `feeds-core` for most logging.
- Data models (`Feed`, `Entry`, `ParsedFeed`, …) are plain structs with
  `serde` derives where they cross process boundaries.
- Errors: a single `feeds_core::Error` enum built with `thiserror`; the GPUI
  service layer maps core errors into status-bar messages. There is no IPC
  command layer any more.
- Use `rusqlite` with `params![]` placeholders for values — never interpolate
  values into SQL. Dynamic `WHERE` and placeholder fragments are assembled only
  from fixed strings, as in `Store::query_feeds`.
- All persistent state lives in the SQLite database, settings included
  (`app_settings` for scalars, `tag_colors` for tag colors).
- The schema is created with `CREATE TABLE IF NOT EXISTS`, so new tables are
  added to an existing database on open. `Store::SCHEMA_VERSION` is written to
  the `user_version` pragma, but it gates no migration.
- The SQLite connection is wrapped in a `std::sync::Mutex`, which is **not
  reentrant**: never call a locking method on `Store` while already holding a
  guard/transaction.
- Timestamps: store RFC 3339 (`chrono::DateTime<Utc>`); parsing also accepts a
  space-separated ISO 8601 form via `datetime::parse`.
- Dates shown in the tree are **publication** dates (an entry's update date is
  only the fallback when a feed publishes none); they are rendered as
  `YYYY-MM-DD` in the user's local time zone. A feed row shows the date of its
  newest entry, never the feed's last-updated timestamp.
- Fuzzy title matching uses normalized Indel (LCS) partial-ratio matching
  (threshold 85).
- Search forces feeds with matches to render expanded (without mutating
  `expanded`) and highlights the spans returned by `feeds_core::fuzzy`. Every
  whitespace-separated query token must match the title.
- UI: GPUI Kit views (`gpui_kit::component`) with the kit's light/dark theme.
  App-specific colours come from `cx.theme()`; tag colours are data colours and
  are parsed from the database. Layout uses the kit's rem-based helpers so the
  theme font size remains the application zoom.
- Lint policy lives in `[workspace.lints]` and `clippy.toml`; each crate opts
  in with `[lints] workspace = true`. Pedantic Clippy is enabled, so new code
  must be warning-free. Production code must not `unwrap`, `expect` or print;
  where a panic is genuinely intended, mark it with
  `#[expect(clippy::expect_used, reason = "...")]` and document it in a
  `# Panics` section. Use `drop(value)` for deliberately ignored `Result`s
  instead of `let _ = ...`. Tests may unwrap and expect freely.

## Code style
- Prefer simple, direct code over duplicated conditions. Extract a helper or
  method when the same rule is needed in several places.
- Keep validation and normalization in the type or method that owns the
  invariant. Callers should use the validating constructor or helper rather
  than repeating its checks. For example, `UpdateInterval::from_minutes`
  rejects invalid values and `UpdateInterval::normalize` falls back with
  `unwrap_or_default` instead of reimplementing the minimum check.
- Use newtypes when a primitive has a constrained meaning, so invalid values
  cannot silently enter the domain. Use one struct for values that are saved or
  passed together instead of parallel arguments.
- Prefer `Option` and `Result` methods (`?`, `map`, `and_then`, `ok`,
  `unwrap_or_default`) and early returns when they make the intent clearer
  than a manual `match` or nested `if`. Do not contort readable code just to
  use a combinator.
- Keep one path for one operation. Related settings changes should build the
  settings value once and save it through the same function rather than
  maintaining parallel save methods.
- Keep functions focused; extract a helper when a function grows past its
  responsibility or when a block has a clear name of its own.

## Layout
- `crates/feeds-core/src/parse` — `feed-rs` adapter
- `crates/feeds-core/src/store` — SQLite storage
- `crates/feeds-core/src/update` — conditional GET, de-duplication, scheduling
- `crates/feeds-core/src/discovery` — platform handlers + HTML/Link/probing
- `crates/feeds-app/src/gpui/app.rs` — root view, list, dialogs and actions
- `crates/feeds-app/src/gpui/services.rs` — tokio bridge to `feeds-core`
- `crates/feeds-app/src/gpui/model/` — pure tree/search/date helpers
- `crates/feeds-app/src/gpui/menu_bar.rs` — in-window menu bar and F10 handling
- `crates/feeds-app/src/gpui/menus.rs` — menu bar definitions

## Development method
- All behaviour is specified in `specs/` as acceptance criteria
  (Given/When/Then scenarios); each spec also keeps non-normative
  implementation detail in a **Reference** section.
- RSS/Atom parsing, storage, updating and discovery are developed
  **test-first** (`cargo test`, `httpmock`); the specs define what those tests
  verify.
- UI behaviour is **spec-driven** directly from the scenarios in `specs/`.

## Commits
- Use Conventional Commits: `type(scope): summary`, with an optional scope
  (`gui`, `core`, `discovery`, `scripts`) and a lowercase summary
  (`feat(gui): …`, `fix: …`). Common types are `feat`, `fix`, `refactor`,
  `chore`, `docs`, `ci` and `build`.
- Keep the subject concise and add a body when the reason or behaviour is not
  obvious; wrap body text at roughly 72 columns.

## Releases
- Releases are cut on GitHub; `.github/workflows/release.yml` builds the Linux
  bundles (deb/rpm/AppImage, amd64 + aarch64) and the static Windows x64
  executable for every published release. The workflow publishes all assets
  from a single `publish` job after the platform builds succeed.
- `scripts/package-linux.sh` always builds packages in a pinned Ubuntu 22.04
  container (glibc 2.35, via Docker or Podman) and rejects binaries or bundled
  libraries needing a newer glibc; keep the base image old and the `MAX_GLIBC`
  guard so AppImages stay portable to older distributions.
- `scripts/package-windows.ps1` builds `feeds.exe` as a single statically
  linked executable and writes `dist/packages/feeds-<version>-windows-x64.exe`.
  The `+crt-static` setting for `x86_64-pc-windows-msvc` lives in
  `.cargo/config.toml`; keep it so no Visual C++ Redistributable is needed,
  and keep the script's check that rejects dynamic CRT imports.
- The release tag must match `Cargo.toml`'s
  `workspace.package.version`. The workflow checks the tag (minus `v`) and
  fails on a mismatch. There is no separate UI version file.
- `.github/workflows/ci.yml` runs the `just format` / `just lint` / `just test`
  equivalents on every pull request and every push to `main`.

## Specs
- `README.md`: overview
- `DEVELOPMENT.md`: architecture, requirements, build, packaging and checks
- `specs/README.md`: spec format and index
- `specs/gui.md`: GPUI Kit shell, tree, dialogs, zoom, status bar, theme
- `specs/rss-atom.md`: parsing, storage, updating, read state, tags, OPML
- `specs/discovery.md`: feed discovery pipeline and platform handlers
- `specs/automatic-updates.md`: startup and periodic automatic update behaviour and schedule
