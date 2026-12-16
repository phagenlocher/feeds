#!/usr/bin/env bash
# Build the Linux release artifacts for feeds.
#
# AppImages link against the build host's glibc and bundle shared libraries from
# the build host, so the packages are built inside a pinned Ubuntu 22.04
# container (glibc 2.35) to keep them portable to older distributions.
#
# Outputs:
#   dist/packages/*.deb
#   dist/packages/*.AppImage
#   dist/packages/*.rpm
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ "${FEEDS_LINUX_PACKAGING_IN_CONTAINER:-}" != "1" ]]; then
    container_engine="${CONTAINER_ENGINE:-}"
    if [[ -z "$container_engine" ]]; then
        if command -v docker >/dev/null 2>&1; then
            container_engine=docker
        elif command -v podman >/dev/null 2>&1; then
            container_engine=podman
        else
            echo "error: Docker or Podman is required to build portable Linux packages." >&2
            echo "       Set FEEDS_LINUX_PACKAGING_IN_CONTAINER=1 when already inside a matching environment." >&2
            exit 1
        fi
    fi

    image="${FEEDS_LINUX_PACKAGING_IMAGE:-feeds-linux-packager:ubuntu-22.04}"
    mkdir -p target/packager-target target/packager-home

    "$container_engine" build \
        -f scripts/linux-packager.Dockerfile \
        -t "$image" \
        scripts

    exec "$container_engine" run --rm \
        --user "$(id -u):$(id -g)" \
        -e CARGO_HOME=/packager-home/.cargo \
        -e FEEDS_LINUX_PACKAGING_IN_CONTAINER=1 \
        -e HOME=/packager-home \
        -v "$ROOT:/workspace" \
        -v "$ROOT/target/packager-home:/packager-home" \
        -v "$ROOT/target/packager-target:/workspace/target" \
        -w /workspace \
        "$image" \
        ./scripts/package-linux.sh
fi

MAX_GLIBC="${FEEDS_MAX_GLIBC:-2.35}"

assert_glibc_compat() {
    local file="$1"
    local required
    required="$(readelf --version-info "$file" 2>/dev/null \
        | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' \
        | sed 's/^GLIBC_//' \
        | sort -Vu \
        | tail -n1 || true)"
    if [[ -n "$required" && "$(printf '%s\n%s\n' "$MAX_GLIBC" "$required" | sort -V | tail -n1)" != "$MAX_GLIBC" ]]; then
        echo "error: $file requires GLIBC_$required (maximum supported: GLIBC_$MAX_GLIBC)." >&2
        echo "       Build the packages in the Ubuntu 22.04 packaging container." >&2
        exit 1
    fi
}

command -v cargo-packager >/dev/null 2>&1 || cargo install cargo-packager --locked
command -v cargo-generate-rpm >/dev/null 2>&1 || cargo install cargo-generate-rpm --locked

cargo build --release -p feeds-app --bin feeds
assert_glibc_compat target/release/feeds

# The cached AppRun is downloaded with user-only permissions; appimagetool
# refuses to package it unless it is executable for everyone. The file may only
# appear during packaging, so fix it before each attempt and between retries.
fix_apprun_permissions() {
    find "$HOME/.cache/.cargo-packager/AppImage" -maxdepth 1 -name 'AppRun-*' \
        -exec chmod 0755 {} + 2>/dev/null || true
}

fix_apprun_permissions

# AppImage tooling must not try to mount itself inside containers/CI.
export APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}"
packaging_attempts=0
until cargo packager --release -p feeds-app; do
    packaging_attempts=$((packaging_attempts + 1))
    if [ "$packaging_attempts" -ge 3 ]; then
        exit 1
    fi
    fix_apprun_permissions
done

while IFS= read -r -d '' file; do
    assert_glibc_compat "$file"
done < <(find dist/packages -path '*feeds.AppDir/*' -type f \( -name '*.so*' -o -name feeds \) -print0)

cargo generate-rpm -p crates/feeds-app -o dist/packages

echo
printf 'Artifacts:\n'
find dist/packages -maxdepth 2 -type f 2>/dev/null | sort
