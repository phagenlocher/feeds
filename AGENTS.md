# feeds: RSS/Atom/JSON Feed indexer (Rust + GPUI Kit)

## Rules for agents
- Linting and formatting must be checked and fixed after every code change.
- When planning, always check if documentation (README.md, AGENTS.md,
  DEVELOPMENT.md, specs/) needs updates and plan accordingly.
- Keep `feeds-core` free of any GUI dependency; all behaviour belongs there.

## Commands for agents
- `just format`: `cargo fmt --all`
- `just lint`: `cargo clippy --workspace --all-targets -- -D warnings`
- `just test`: `cargo test --workspace`

Agents may not use any other just commands.

## Sources of truth
- `specs/` defines how the application behaves. Read the relevant spec before
  changing behaviour and update it when behaviour changes.
- `DEVELOPMENT.md` documents requirements, architecture, build, packaging,
  releases and checks.
- `README.md` is the user-facing overview.

## Conventions
- Rust 2024 edition on the stable toolchain; toolchain requirements are in
  `DEVELOPMENT.md`.
- `feeds-core` is GUI-agnostic; `feeds-app` is the GPUI Kit shell and depends
  on `feeds-core`, never the reverse.
- Follow the module boundaries, data-model conventions and storage rules in
  `DEVELOPMENT.md` and the Reference sections of `specs/`.
- Logging uses `tracing`: `tracing::info!` for user actions, DB writes and
  state changes, and `tracing::warn!` for recoverable errors.
- Errors use the single `feeds_core::Error` enum built with `thiserror`; the
  GPUI service layer maps core errors into status-bar messages.
- Use `rusqlite` with `params![]` placeholders for values — never interpolate
  values into SQL. Dynamic `WHERE` and placeholder fragments are assembled only
  from fixed strings.
- Production code must not `unwrap`, `expect` or print; where a panic is
  genuinely intended, mark it with
  `#[expect(clippy::expect_used, reason = "...")]` and document it in a
  `# Panics` section. Use `drop(value)` for deliberately ignored `Result`s
  instead of `let _ = ...`. Tests may unwrap and expect freely.
- Lint policy lives in `[workspace.lints]` and `clippy.toml`; each crate opts
  in with `[lints] workspace = true`. Pedantic Clippy is enabled, so new code
  must be warning-free.

## Code style
- Prefer simple, direct code over duplicated conditions. Extract a helper or
  method when the same rule is needed in several places.
- Keep validation and normalization in the type or method that owns the
  invariant. Callers should use the validating constructor or helper rather
  than repeating its checks.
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

## Development method
- All behaviour is specified in `specs/` as acceptance criteria
  (Given/When/Then scenarios); each spec also keeps non-normative
  implementation detail in a **Reference** section.
- RSS/Atom/JSON Feed parsing, storage, updating and discovery are developed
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
- Release workflow, packaging, artifacts and CI expectations are documented in
  `DEVELOPMENT.md`; the workflows themselves live in `.github/workflows/`.

## Documentation map
- `README.md`: user-facing overview
- `DEVELOPMENT.md`: requirements, architecture, build, packaging, releases and
  checks
- `specs/README.md`: spec format and index
- `specs/gui.md`: GPUI Kit shell, tree, dialogs, notifications, zoom, status
  bar, theme
- `specs/rss-atom.md`: parsing, data models, storage, migrations, updating,
  read state, tags, settings, OPML
- `specs/discovery.md`: feed discovery pipeline and platform handlers
- `specs/automatic-updates.md`: startup and periodic automatic update behaviour
  and schedule
