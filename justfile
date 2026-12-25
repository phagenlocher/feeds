# List just recipes
list-recipes:
    @just --list


# Format all files
format:
    cargo fmt --all

# Lint all files
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Run all tests
test:
    cargo test --workspace

# Build a release binary (workspace)
build:
    cargo build --release --workspace

# Build and install the app binary to ~/.local/bin
install: build
    cp target/release/feeds ~/.local/bin/feeds

# Build the Linux packages (deb, AppImage, RPM)
bundle:
    ./scripts/package-linux.sh

# Build the static Windows executable and NSIS installer
bundle-windows:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-windows.ps1

# Run the app with given arguments
run *args:
    cargo run -p feeds-app -- {{args}}

# Regenerate THIRD-PARTY-NOTICES (installs cargo-about on first use)
notices:
    @command -v cargo-about >/dev/null 2>&1 || cargo install cargo-about --locked --features cli
    python3 scripts/gen-notices.py
