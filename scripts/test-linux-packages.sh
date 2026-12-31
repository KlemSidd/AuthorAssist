#!/usr/bin/env bash
# Install the built .deb and .rpm in clean distro containers and check them.
# This is a local sanity check, not part of CI.
#
#   scripts/test-linux-packages.sh                 # every image, then lint
#   scripts/test-linux-packages.sh ubuntu:24.04    # one or more images
#   scripts/test-linux-packages.sh lint:deb lint:rpm   # lint only
#   BUNDLE_DIR=/path/to/bundle scripts/test-linux-packages.sh
#
# Each container installs the package through its own package manager, so
# missing or misnamed dependencies fail here. The checks never start a display:
# `authorassist git-askpass` loads every linked library (WebKitGTK included)
# and exits without opening a window.
#
# lint:deb runs lintian, desktop-file-validate, and appstreamcli in Debian 13.
# lint:rpm runs rpmlint in Fedora 43. Each fails on an error or warning that is
# not in the allowlists below.
#
# Containers run one at a time under scripts/lib/container-limits.sh: 2 GiB
# memory, 2 CPUs, throttled disk I/O, and each waits until no cargo runs and
# memory/io pressure is low. Installs skip recommended packages; the test
# checks declared dependencies, not the optional extras.
#
# The output ends with one PASS/FAIL line per image. Logs go to $LOG_DIR.
set -uo pipefail
cd "$(dirname "$0")/.."

ENGINE=${ENGINE:-docker}
# shellcheck source=lib/container-limits.sh
source scripts/lib/container-limits.sh
BUNDLE_DIR=${BUNDLE_DIR:-${CARGO_TARGET_DIR:-target}/release/bundle}
LOG_DIR=${LOG_DIR:-${BUNDLE_DIR}/install-test}

DEB_IMAGES=(ubuntu:24.04 ubuntu:26.04 debian:13)
RPM_IMAGES=(fedora:42 fedora:43 opensuse/tumbleweed)
LINT=(lint:deb lint:rpm)

# Known findings we accept, with the reason.
LINTIAN_ALLOW=(
  embedded-library               # pure-Rust ports (unsafe-libyaml, font crates) match by string
  no-manual-page                 # GUI app; --help is not a CLI contract
  hardening-no-fortify-functions # Rust code does not call the glibc _chk functions
  appstream-metadata-validation-failed # only url-homepage-missing; homepage waits for #349
)
# appstreamcli validate findings we accept.
APPSTREAM_ALLOW=(
  url-homepage-missing           # homepage waits for the public repo (#349)
)
RPMLINT_ALLOW=(
  "spelling-error .*novelWriter" # product name
  no-changelogname-tag           # Tauri's rpm writer has no changelog option
  no-buildhost-tag               # Tauri's rpm writer leaves Build Host empty
  non-coherent-filename          # file AuthorAssist-*.rpm, package author-assist
  no-manual-page-for-binary      # GUI app
  crypto-policy-non-compliance-openssl # libgit2 sets its own TLS cipher list
  only-non-binary-in-usr-lib     # bundled resources (NOTICE, licenses) in /usr/lib/AuthorAssist
  no-url-tag                     # homepage waits for the public repo (#349)
  no-documentation               # Tauri's rpm writer cannot mark %doc / %license files
)

if [ "$#" -gt 0 ]; then
  IMAGES=("$@")
else
  IMAGES=("${DEB_IMAGES[@]}" "${RPM_IMAGES[@]}" "${LINT[@]}")
fi

shopt -s nullglob
debs=("$BUNDLE_DIR"/deb/*.deb)
rpms=("$BUNDLE_DIR"/rpm/*.rpm)
shopt -u nullglob
[ "${#debs[@]}" -le 1 ] || { echo "more than one .deb in $BUNDLE_DIR/deb"; exit 2; }
[ "${#rpms[@]}" -le 1 ] || { echo "more than one .rpm in $BUNDLE_DIR/rpm"; exit 2; }
mkdir -p "$LOG_DIR"

# Runs inside the container. $PKG is the package path, $FAMILY is deb or rpm.
read -r -d '' INNER <<'EOS'
set -euo pipefail
step() { printf '\n== %s\n' "$*"; }

case "$FAMILY" in
  deb) NAME=$(dpkg-deb -f "$PKG" Package) ;;
  rpm) NAME=$(rpm -qp --qf '%{NAME}' "$PKG") ;;
esac
step "install $NAME"
case "$FAMILY" in
  deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends "$PKG"
    ;;
  rpm)
    if command -v dnf >/dev/null; then
      dnf install -y -q --setopt=install_weak_deps=False "$PKG"
    else
      zypper --non-interactive install --no-recommends --allow-unsigned-rpm "$PKG"
    fi
    ;;
esac

step files
for f in /usr/bin/authorassist /usr/bin/authorassist-mcp; do
  test -x "$f" || { echo "missing $f"; exit 1; }
done
ls /usr/share/applications/*.desktop
grep -E '^(Exec|Icon|Categories)=' /usr/share/applications/*.desktop
ls /usr/share/icons/hicolor/*/apps/ | sort -u
test -f /usr/share/icons/hicolor/256x256/apps/authorassist.png
ls /usr/share/metainfo/*.metainfo.xml
case "$FAMILY" in
  deb)
    test -f "/usr/share/doc/$NAME/copyright"
    test -f "/usr/share/doc/$NAME/THIRD-PARTY-NOTICES.txt.gz"
    test -f "/usr/share/doc/$NAME/changelog.gz"
    test ! -e /usr/share/doc/AuthorAssist
    dpkg -s "$NAME" | grep -E '^(Depends|Provides|Maintainer):'
    ;;
  rpm)
    test -f "/usr/share/licenses/$NAME/LICENSE"
    test -f "/usr/share/licenses/$NAME/THIRD-PARTY-NOTICES.txt"
    rpm -q --whatprovides authorassist
    ;;
esac
case "$FAMILY" in
  deb) owned=$(dpkg -L "$NAME") ;;
  rpm) owned=$(rpm -ql "$NAME") ;;
esac
# stat, not find: openSUSE's base image has no findutils.
writable=$(printf '%s\n' "$owned" | while read -r f; do
  [ -f "$f" ] || continue
  mode=$(stat -c %a "$f")
  if (( 8#$mode & 8#022 )); then echo "$mode $f"; fi
done)
if [ -n "$writable" ]; then echo "group/world-writable files:"; echo "$writable"; exit 1; fi

step libraries
missing=$(ldd /usr/bin/authorassist /usr/bin/authorassist-mcp 2>&1 | grep -E 'not found|version .* not found' || true)
if [ -n "$missing" ]; then echo "$missing"; exit 1; fi

step "app starts and exits without a display"
env -u DISPLAY -u WAYLAND_DISPLAY timeout 30 /usr/bin/authorassist git-askpass "Username for test"

step "MCP bridge refuses with the app closed"
set +e
# A well-formed dummy token gets past the token check to the endpoint lookup.
token="aamcp_$(printf '0%.0s' $(seq 64))"
out=$(AUTHORASSIST_MCP_TOKEN=$token timeout 10 /usr/bin/authorassist-mcp </dev/null 2>&1)
code=$?
set -e
echo "exit $code: $out"
[ "$code" -ne 0 ] && [ "$code" -ne 124 ] || { echo "bridge should fail fast"; exit 1; }
grep -q "Open AuthorAssist" <<<"$out"

step uninstall
case "$FAMILY" in
  deb) apt-get remove -y -qq "$NAME" ;;
  rpm)
    if command -v dnf >/dev/null; then dnf remove -y -q "$NAME"
    else zypper --non-interactive remove "$NAME"; fi
    ;;
esac
for f in /usr/bin/authorassist /usr/bin/authorassist-mcp; do
  test ! -e "$f" || { echo "$f left behind"; exit 1; }
done
echo OK
EOS

# lint:deb and lint:rpm. $PKG is the package path, $ALLOW one regex per line.
read -r -d '' LINT_DEB <<'EOS'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends lintian desktop-file-utils appstream file binutils xz-utils >/dev/null
echo "== lintian"
lintian --version
lintian -I --pedantic --no-tag-display-limit "$PKG" | tee /tmp/lintian.txt || true
grep -E '^[EW]: ' /tmp/lintian.txt | grep -v -E -f <(printf '%s\n' "$ALLOW") > /tmp/bad.txt || true
mkdir /tmp/x && dpkg-deb -x "$PKG" /tmp/x
echo "== stripped binaries"
for b in /tmp/x/usr/bin/*; do
  file "$b"
  if file "$b" | grep -q 'not stripped'; then echo "$b is not stripped"; exit 1; fi
done
echo "== desktop-file-validate"
desktop-file-validate /tmp/x/usr/share/applications/*.desktop
echo "== appstreamcli validate"
appstreamcli validate --no-net --explain /tmp/x/usr/share/metainfo/*.xml | tee /tmp/as.txt || true
grep -E '^[EW]: ' /tmp/as.txt | grep -v -E -f <(printf '%s\n' "$APPSTREAM_ALLOW") >> /tmp/bad.txt || true
if [ -s /tmp/bad.txt ]; then echo "== not allowed:"; cat /tmp/bad.txt; exit 1; fi
echo OK
EOS
read -r -d '' LINT_RPM <<'EOS'
set -euo pipefail
dnf install -y -q --setopt=install_weak_deps=False rpmlint >/dev/null
echo "== rpmlint"
rpmlint --version
rpmlint "$PKG" | tee /tmp/rpmlint.txt || true
grep -E ': [EW]: ' /tmp/rpmlint.txt | grep -v -E -f <(printf '%s\n' "$ALLOW") > /tmp/bad.txt || true
if [ -s /tmp/bad.txt ]; then echo "== not allowed:"; cat /tmp/bad.txt; exit 1; fi
echo OK
EOS

allow_regex() {
  # Match a lint line whose tag starts with the entry (a regex).
  local tag
  for tag in "$@"; do printf ': %s([^a-z0-9-]|$)\n' "$tag"; done
}

results=()
fail=0
for image in "${IMAGES[@]}"; do
  case "$image" in
    lint:deb) family=deb; pkg=${debs[0]:-}; run_image=debian:13; script=$LINT_DEB
      allow=$(allow_regex "${LINTIAN_ALLOW[@]}") ;;
    lint:rpm) family=rpm; pkg=${rpms[0]:-}; run_image=fedora:43; script=$LINT_RPM
      allow=$(allow_regex "${RPMLINT_ALLOW[@]}") ;;
    *) run_image=$image; script=$INNER; allow="" ;;
  esac
  case "$image" in
    lint:*) ;;
    ubuntu:*|debian:*) family=deb; pkg=${debs[0]:-} ;;
    *) family=rpm; pkg=${rpms[0]:-} ;;
  esac
  log="$LOG_DIR/$(echo "$image" | tr '/:' '__').log"
  if [ -z "$pkg" ]; then
    results+=("SKIP  $image  (no .$family in $BUNDLE_DIR)")
    continue
  fi
  if ! wait_for_quiet; then
    results+=("SKIP  $image  (system stayed busy)")
    fail=1
    continue
  fi
  echo ">>> $image  $(basename "$pkg")  log: $log"
  if "$ENGINE" run --rm "${LIMIT_ARGS[@]}" \
      -e FAMILY="$family" -e PKG="/pkg/$(basename "$pkg")" -e ALLOW="$allow" \
      -e APPSTREAM_ALLOW="$(printf ':~?: %s([^a-z0-9-]|$)\n' "${APPSTREAM_ALLOW[@]}")" \
      -v "$(realpath "$pkg"):/pkg/$(basename "$pkg"):ro" \
      "$run_image" bash -c "$script" >"$log" 2>&1; then
    results+=("PASS  $image")
  else
    results+=("FAIL  $image  (tail of $log below)")
    fail=1
    tail -15 "$log" | sed 's/^/      /'
  fi
done

printf '\n'
printf '%s\n' "${results[@]}"
exit "$fail"
