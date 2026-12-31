#!/bin/sh
# Drop group/other write from every file the Linux packages copy from the
# source tree. Tauri's rpm writer keeps the source file's mode, so a checkout
# made under umask 002 would ship 664/775 files (rpmlint
# non-standard-executable-perm, and a group-writable file in /usr).
set -eu
cd "$(dirname "$0")/.."
chmod -R go-w \
  LICENSE \
  apps/desktop/src-tauri/NOTICE \
  apps/desktop/src-tauri/licenses \
  apps/desktop/src-tauri/icons \
  apps/desktop/src-tauri/linux
if [ -d apps/desktop/src-tauri/binaries ]; then chmod -R go-w apps/desktop/src-tauri/binaries; fi
