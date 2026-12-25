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
on first build. Keep the base image old and the `MAX_GLIBC` guard so AppImages
stay portable to older distributions. Packages are written to `dist/packages/`.

Build the Windows executable and NSIS installer:

```sh
just bundle-windows
```

The Windows build produces `dist/packages/feeds-<version>-windows-x64.exe` and
the installer `dist/packages/feeds_<version>_x64-setup.exe`. Rust's standard
library and the MSVC C runtime are linked statically (see `.cargo/config.toml`),
so the standalone executable runs without a Visual C++ Redistributable or DLLs
beside it. As with any Windows executable, it still imports the operating
system's system libraries.

The script installs cargo-packager 0.11.8 for the installer. Its template is
vendored in `crates/feeds-app/nsis/installer.nsi`, which additionally registers
the AppUserModelID `com.phagenlocher.feeds` in the current user's registry for
desktop notifications and removes it on uninstall. Development builds and the
standalone executable do not register the id themselves: they use
`notify-rust`'s PowerShell fallback identity when the registration is absent,
and the registered identity when an installed copy has registered it. Startup
logs which identity is in use.

## Architecture

* `crates/feeds-core` — parsing, storage, updating and discovery. GUI-agnostic.
* `crates/feeds-app` — the GPUI Kit desktop shell:
  - `src/gpui/` — views, actions, menus, dialogs, single-instance handling
  - `src/gpui/services.rs` — the tokio worker bridge to `feeds-core`
  - `src/gpui/model/` — pure, testable tree/search/date helpers

After startup, all `feeds-core` work runs on the owned tokio runtime; the GPUI
thread only renders and handles input. Opening the database and reading the
startup settings and tag colours happen synchronously before the window opens.
The app bundles Noto Sans Regular/Bold so unread bold text renders consistently
across systems; its OFL license is in `crates/feeds-app/assets/fonts/OFL.txt`.

## Checks

```sh
just format   # cargo fmt --all
just lint     # cargo clippy --workspace --all-targets -- -D warnings
just test     # cargo test --workspace
```

`.github/workflows/ci.yml` runs the same checks on every pull request and every
push to `main`.

Third-party notices (regenerate `THIRD-PARTY-NOTICES`, which is attached to
every release):

```sh
just notices
```

Behaviour is specified in [`specs/`](specs/); parsing, storage, updating and
discovery are developed test-first.

## Releases

Releases are cut on GitHub. The release tag must match `Cargo.toml`'s
`workspace.package.version`; the workflow checks the tag (without a leading
`v`) and fails on a mismatch. The app version comes from that workspace value;
there is no separate UI version file.

`.github/workflows/release.yml` builds the Linux bundles (deb, RPM, AppImage for
amd64 and aarch64), the static Windows x64 executable and the NSIS installer,
then publishes all assets from a single `publish` job after the platform builds
succeed.
