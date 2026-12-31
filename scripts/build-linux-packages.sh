#!/usr/bin/env bash
# Build the .deb and .rpm in an Ubuntu 24.04 container, the same distro
# release.yml builds on, so the packages run on Ubuntu 24.04 / Debian 13 /
# Fedora 42 and newer.
#
#   scripts/build-linux-packages.sh
#
# Output: $OUT_DIR/release/bundle/{deb,rpm}/ (default ${CARGO_TARGET_DIR:-target}/linux-noble).
# Then: BUNDLE_DIR=$OUT_DIR/release/bundle scripts/test-linux-packages.sh
#
# Follow the cargo rules in AGENTS.md: one cargo at a time on the machine.
# The script waits until no other cargo runs and memory/io pressure is low,
# then builds under scripts/lib/container-limits.sh (6 GiB, 2 CPUs, throttled
# disk I/O). The container runs as you, so the tree stays owned by you. It
# runs `npm ci` in this checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$(pwd)

ENGINE=${ENGINE:-docker}
IMAGE=${IMAGE:-authorassist-linux-packages:noble}
OUT_DIR=$(realpath -m "${OUT_DIR:-${CARGO_TARGET_DIR:-target}/linux-noble}")
CACHE_DIR=$(realpath -m "${CACHE_DIR:-$OUT_DIR/cache}")
JOBS=${CARGO_BUILD_JOBS:-2}
# Linking the release app needs more than the install tests' 2 GiB.
CONTAINER_MEMORY=${CONTAINER_MEMORY:-6g}
# shellcheck source=lib/container-limits.sh
source scripts/lib/container-limits.sh

"$ENGINE" build -q -t "$IMAGE" -f scripts/linux-packages.Dockerfile scripts >/dev/null
mkdir -p "$OUT_DIR" "$CACHE_DIR/cargo" "$CACHE_DIR/npm"

# A worktree's .git points into the main repository. Mount that read-only so
# the changelog can read history.
git_mount=()
common=$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)
if [ -n "$common" ] && [ "${common#"$repo"/}" = "$common" ]; then
  git_mount=(-v "$common:$common:ro")
fi

wait_for_quiet
"$ENGINE" run --rm "${LIMIT_ARGS[@]}" \
  --user "$(id -u):$(id -g)" \
  -e HOME=/tmp \
  -e CARGO_HOME=/cache/cargo \
  -e npm_config_cache=/cache/npm \
  -e CARGO_TARGET_DIR=/out \
  -e CARGO_BUILD_JOBS="$JOBS" \
  -e CARGO_TERM_COLOR=always \
  -v "$repo:$repo" "${git_mount[@]}" \
  -v "$OUT_DIR:/out" \
  -v "$CACHE_DIR:/cache" \
  -w "$repo" \
  "$IMAGE" \
  bash -c '
    set -euo pipefail
    umask 022
    scripts/normalize-bundle-modes.sh
    npm ci --no-audit --no-fund
    scripts/stage-mcp-bridge.sh
    npm run tauri -w authorassist-desktop -- build --ci --bundles deb,rpm --config src-tauri/tauri.mcp.conf.json
  '

echo
ls -l "$OUT_DIR/release/bundle/deb/"*.deb "$OUT_DIR/release/bundle/rpm/"*.rpm
