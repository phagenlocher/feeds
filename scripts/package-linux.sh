#!/usr/bin/env bash
# Build the Linux release artifacts for feeds.
#
# Outputs:
#   dist/packages/*.deb
#   dist/packages/*.AppImage
#   target/generate-rpm/*.rpm
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

command -v cargo-packager >/dev/null 2>&1 || cargo install cargo-packager --locked
command -v cargo-generate-rpm >/dev/null 2>&1 || cargo install cargo-generate-rpm --locked

cargo build --release -p feeds-app --bin feeds

# The cached AppRun is sometimes downloaded with group-writable permissions;
# appimagetool refuses to package it unless it is executable for everyone.
if [ -f "$HOME/.cache/.cargo-packager/AppImage/AppRun-x86_64" ]; then
    chmod 0755 "$HOME/.cache/.cargo-packager/AppImage/AppRun-x86_64"
fi

# AppImage tooling must not try to mount itself inside containers/CI.
export APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}"
if ! cargo packager --release -p feeds-app; then
    if [ -f "$HOME/.cache/.cargo-packager/AppImage/AppRun-x86_64" ]; then
        chmod 0755 "$HOME/.cache/.cargo-packager/AppImage/AppRun-x86_64"
    fi
    cargo packager --release -p feeds-app
fi

cargo generate-rpm -p crates/feeds-app

echo
printf 'Artifacts:\n'
find dist/packages target/generate-rpm -maxdepth 2 -type f 2>/dev/null | sort
