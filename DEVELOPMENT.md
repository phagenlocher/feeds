# Development

## Requirements

* Rust 1.100 or newer (required by GPUI Kit 0.13)
* On Linux: a GPU with a working Vulkan or OpenGL driver, and a Wayland or X11
  session, plus the Ubuntu 24.04 build dependencies:

  ```sh
  sudo apt install build-essential clang pkg-config libfontconfig-dev \
    libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev \
    libx11-xcb-dev libssl-dev libzstd-dev libasound2-dev libvulkan1
  ```

* On Linux: `xdg-desktop-portal` with a file-chooser backend for OPML
  import/export
* On Windows: Windows 10 or newer, Visual Studio 2022 Build Tools with the
  Desktop development with C++ workload (MSVC and Windows SDK), and CMake on
  `PATH`

## Build & run

```sh
just run
```

Release build:

```sh
just build          # cargo build --release --workspace
```

Install the release binary into `~/.local/bin`:

```sh
just install
```

Build the Linux packages (deb, AppImage, RPM):

```sh
just bundle
```

Packages are built in an Ubuntu 22.04 container (glibc 2.35) so the AppImage
and binaries stay runnable on older distributions. This requires Docker or
Podman; the container image installs `cargo-packager` and `cargo-generate-rpm`
on first build. Packages are written to `dist/packages/`.

Build the static Windows executable:

```sh
just bundle-windows
```

The Windows build is a single `dist/packages/feeds-<version>-windows-x64.exe`.
Rust's standard library and the MSVC C runtime are linked statically (see
`.cargo/config.toml`), so no Visual C++ Redistributable or DLLs need to be
installed beside it. As with any Windows executable, it still imports the
operating system's system libraries.

## Architecture

* `crates/feeds-core` — parsing, storage, updating and discovery. GUI-agnostic.
* `crates/feeds-app` — the GPUI Kit desktop shell:
  - `src/gpui/` — views, actions, menus, dialogs, single-instance handling
  - `src/gpui/services.rs` — the tokio worker bridge to `feeds-core`
  - `src/gpui/model/` — pure, testable tree/search/date helpers

All `feeds-core` work runs on the owned tokio runtime; the GPUI thread only
renders and handles input. The app bundles Noto Sans Regular/Bold so unread
bold text renders consistently across systems; its OFL license is in
`crates/feeds-app/assets/fonts/OFL.txt`.

## Checks

```sh
just format   # cargo fmt --all
just lint     # cargo clippy --workspace --all-targets -- -D warnings
just test     # cargo test --workspace
```

Third-party notices (regenerate `THIRD-PARTY-NOTICES`, which is attached to
every release):

```sh
just notices
```

Behaviour is specified in [`specs/`](specs/); parsing, storage, updating and
discovery are developed test-first.
