# Packaging environment for Linux release artifacts.
#
# Ubuntu 22.04 provides glibc 2.35 and older bundled shared libraries, so the
# resulting AppImage and packages run on distributions newer than 22.04 as
# well. Do not upgrade the base image to a newer glibc without bumping
# MAX_GLIBC in scripts/package-linux.sh.
FROM ubuntu:22.04

ARG DEBIAN_FRONTEND=noninteractive
ARG RUST_VERSION=1.100.1

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential ca-certificates clang cmake curl file \
        libasound2-dev libfontconfig-dev libssl-dev libvulkan1 \
        libwayland-dev libx11-xcb-dev libxcb1-dev libxkbcommon-dev \
        libxkbcommon-x11-dev libzstd-dev nasm patchelf pkg-config rpm \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:${PATH}

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal --default-toolchain "${RUST_VERSION}" \
    && cargo install cargo-packager --locked \
    && cargo install cargo-generate-rpm --locked
