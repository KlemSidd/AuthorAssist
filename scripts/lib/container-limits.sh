# shellcheck shell=bash
# Resource limits for the local package containers, so a build or install test
# never starves the desktop session. Heavy disk writes from an unthrottled
# container can push systemd-oomd past its memory-pressure limit, and it then
# ends the session.
#
# Source this file, then:
#   wait_for_quiet                       # before each container
#   "$ENGINE" run "${LIMIT_ARGS[@]}" ... # on every run
#
# Override with CONTAINER_MEMORY, CONTAINER_CPUS, CONTAINER_WRITE_BPS,
# CONTAINER_READ_BPS, QUIET_MAX_PRESSURE, QUIET_TIMEOUT.

: "${ENGINE:=docker}"
: "${CONTAINER_MEMORY:=2g}"         # hard cap, no swap
: "${CONTAINER_CPUS:=2}"
: "${CONTAINER_WRITE_BPS:=30mb}"    # per container, on Docker's data disk
: "${CONTAINER_READ_BPS:=60mb}"
: "${QUIET_MAX_PRESSURE:=10}"       # % avg10 memory or io "some" pressure
: "${QUIET_TIMEOUT:=1800}"          # seconds to wait before giving up

# The whole disk under Docker's data root, for --device-*-bps.
_container_disk() {
  local root src disk
  root=$("$ENGINE" info -f '{{.DockerRootDir}}' 2>/dev/null) || return 1
  [ -n "$root" ] || return 1
  src=$(findmnt -no SOURCE --target "$root" 2>/dev/null) || return 1
  case "$src" in /dev/*) ;; *) return 1 ;; esac
  disk=$(lsblk -no PKNAME "$src" 2>/dev/null | head -1)
  if [ -n "$disk" ]; then echo "/dev/$disk"; else echo "$src"; fi
}

LIMIT_ARGS=(
  --memory "$CONTAINER_MEMORY" --memory-swap "$CONTAINER_MEMORY"
  --cpus "$CONTAINER_CPUS"
  --cpu-shares 256
  --pids-limit 4096
)
if _disk=$(_container_disk) && [ -b "$_disk" ]; then
  LIMIT_ARGS+=(--device-write-bps "$_disk:$CONTAINER_WRITE_BPS" --device-read-bps "$_disk:$CONTAINER_READ_BPS")
else
  echo "container-limits: no block device for Docker's data root; disk I/O is not throttled" >&2
fi
unset _disk

_pressure() { # $1 = memory|io -> integer avg10 of "some"
  awk '/^some/ { split($2, a, "="); printf "%d", a[2] }' "/proc/pressure/$1" 2>/dev/null || echo 0
}

# Wait until no cargo/rustc runs and memory and io pressure are low.
wait_for_quiet() {
  local waited=0 mem io busy
  while :; do
    mem=$(_pressure memory)
    io=$(_pressure io)
    busy=""
    if pgrep -x cargo >/dev/null || pgrep -x rustc >/dev/null; then busy="cargo is running"; fi
    if [ "$mem" -ge "$QUIET_MAX_PRESSURE" ]; then busy="${busy:+$busy, }memory pressure ${mem}%"; fi
    if [ "$io" -ge "$QUIET_MAX_PRESSURE" ]; then busy="${busy:+$busy, }io pressure ${io}%"; fi
    [ -z "$busy" ] && return 0
    if [ "$waited" -ge "$QUIET_TIMEOUT" ]; then
      echo "container-limits: still busy after ${QUIET_TIMEOUT}s ($busy); giving up" >&2
      return 1
    fi
    [ $((waited % 60)) -eq 0 ] && echo "container-limits: waiting: $busy" >&2
    sleep 10
    waited=$((waited + 10))
  done
}
