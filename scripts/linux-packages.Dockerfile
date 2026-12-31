# Ubuntu 24.04 build environment for the Linux .deb and .rpm.
# The oldest supported distro builds the packages, so they need glibc 2.39
# and WebKitGTK 4.1 and nothing newer. release.yml builds on the GitHub-hosted
# Ubuntu 24.04 runner with the same set. Used by scripts/build-linux-packages.sh.
FROM ubuntu:24.04

ARG NODE_VERSION=24.20.0
ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/opt/rustup \
    PATH=/opt/cargo/bin:/opt/node/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl git xz-utils file \
      build-essential pkg-config libssl-dev \
      libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev patchelf \
      libayatana-appindicator3-dev \
 && rm -rf /var/lib/apt/lists/*

RUN curl -fsSL "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" \
      | tar -xJ -C /opt \
 && mv "/opt/node-v${NODE_VERSION}-linux-x64" /opt/node

RUN curl -fsSL https://sh.rustup.rs \
      | CARGO_HOME=/opt/cargo sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable \
 && chmod -R a+rX /opt/rustup /opt/cargo
