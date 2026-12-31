#!/bin/sh
# Copy the release authorassist-mcp bin to the Tauri externalBin path for this host.
# The app does not spawn it. Pass --config src-tauri/tauri.mcp.conf.json to `tauri build`.
set -eu
cd "$(dirname "$0")/.."
triple=$(rustc --print host-tuple 2>/dev/null || rustc -Vv | awk '/^host:/ { print $2 }')
case "$triple" in
  *windows*) ext=".exe" ;;
  *) ext="" ;;
esac
cargo build -p aa-mcp-bridge --release --locked
mkdir -p apps/desktop/src-tauri/binaries
dest="apps/desktop/src-tauri/binaries/authorassist-mcp-${triple}${ext}"
# install sets the mode; cp onto an existing file would keep the old one, and
# the packages copy it (a group-writable binary fails rpmlint).
rm -f "$dest"
install -m 0755 "${CARGO_TARGET_DIR:-target}/release/authorassist-mcp${ext}" "$dest"
echo "staged $dest"
