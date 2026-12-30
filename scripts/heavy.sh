#!/usr/bin/env bash
# Run a heavy command (cargo build/test/clippy, make check, scripts/ci.sh, difftest, Playwright, karat serve/worker) in
# a separate systemd --user scope with memory limits, so that systemd-oomd throttles or kills that command and not the
# whole user session (editor, agents). Heavy commands of all agents in this clone also take turns through the shared
# lock target/locks/heavy.lock of the main clone. Its location is computed from the location of this script, not from
# the caller's work directory, so it is the same for all worktrees and for calls from outside the repo.
#
# Usage:  scripts/heavy.sh <command> [arg...]
#         HEAVY_NOLOCK=1 scripts/heavy.sh target/debug/karat serve ... &   # long-lived process: without the turn lock
#         HEAVY_EXCLUSIVE=1 scripts/heavy.sh <measurement>                 # holds both slots
#         HEAVY_LIGHT=1 scripts/heavy.sh <difftest, scenario, tests already compiled>   # without a compile slot
#         scripts/heavy.sh --self-test
#         scripts/heavy.sh --lock-dir                                      # print the lock directory
# Variables: HEAVY_HIGH (default 7G), HEAVY_MAX (9G), HEAVY_LOCK_WAIT seconds (5400), CARGO_BUILD_JOBS (default 2).
#
# Second slot (K-M6-17): if target/locks/heavy.slots contains 2, a command that does not get heavy.lock may use
# heavy.2.lock as long as MemAvailable >= HEAVY_SLOT2_MIN_MB (6144), with the limits HEAVY2_HIGH (5G) and HEAVY2_MAX
# (6G), and CARGO_BUILD_JOBS is lowered to HEAVY2_JOBS (1): two jobs that link test binaries exceed 5G and are killed by
# oomd. Without that file there is only one slot. Measurements and `ci.sh full` must not share the machine:
# HEAVY_EXCLUSIVE=1, or a command that contains `ci.sh full`, `bench.sh`, or `res-lock.sh run release`, waits for both
# slots and holds both. Light path (HEAVY_LIGHT=1): for work that does NOT compile (difftest, a test `karat serve`,
# ready-made test binaries). It uses no compile slot, has the limits HEAVY_LIGHT_HIGH (2G) and HEAVY_LIGHT_MAX (3G), and
# waits as long as MemAvailable < HEAVY_LIGHT_MIN_MB (3072). An exclusive command waits until all light ones have ended,
# and light ones do not start while there is an exclusive holder. Compile slots are given in order of arrival: every
# waiter puts a ticket in target/locks/heavy.queue/ and only the oldest ticket whose process is still alive may take a
# slot. The ticket of a dead waiter is removed by the other waiters. A turn that is not acquired within HEAVY_LOCK_WAIT
# seconds cancels the command (exit 75); it is never run without a turn. HEAVY_LOCK_FORCE=1 runs it anyway, with a
# warning. The lock is held by a guard process (`tail --pid`) as long as the main process of the command lives, not
# inherited by the command: children left behind (the OE slot guard, a background `karat serve`) do not hold the slot.
# Without systemd --user (container CI, another machine) the command is run directly with the same turn lock. A nested
# call (HEAVY_HELD=1 from the outer caller) goes straight to exec without a new lock and scope.
set -euo pipefail
[ "$#" -ge 1 ] || { echo "usage: heavy.sh <command> [arg...]" >&2; exit 2; }
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
case "$1" in
  --self-test | --lock-dir) ;;
  -*) echo "heavy.sh: unknown option: $1" >&2; exit 2 ;;
  *) if [ "${HEAVY_HELD:-}" = 1 ]; then exec "$@"; fi ;;
esac
# lock_dir: HEAVY_LOCK_DIR, or target/locks of the main clone. The caller's GIT_* is dropped (a git hook sets a relative
# GIT_DIR).
lock_dir() {
  local here common
  if [ -n "${HEAVY_LOCK_DIR:-}" ]; then echo "$HEAVY_LOCK_DIR"; return; fi
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  common="$(env -u GIT_DIR -u GIT_WORK_TREE -u GIT_COMMON_DIR git -C "$here" rev-parse --path-format=absolute \
    --git-common-dir 2>/dev/null)" || common="$here"
  echo "$(dirname "$common")/target/locks"
}
# exclusive_cmd COMMAND: true if the command must hold both slots.
exclusive_cmd() {
  [ "${HEAVY_EXCLUSIVE:-}" = 1 ] && return 0
  case "$1" in *'ci.sh full'* | *bench.sh* | *'res-lock.sh run release'*) return 0 ;; esac
  return 1
}
mem_available_mb() { awk '/^MemAvailable:/ { print int($2 / 1024) }' "${HEAVY_MEMINFO:-/proc/meminfo}"; }
# slot2_open: the second slot is enabled, there is enough memory, and the holder of the first slot is not exclusive.
slot2_open() {
  [ "$(cat "$lockdir/heavy.slots" 2>/dev/null)" = 2 ] || return 1
  case "$(cat "$lock.owner" 2>/dev/null)" in exclusive*) return 1 ;; esac
  [ "$(mem_available_mb)" -ge "${HEAVY_SLOT2_MIN_MB:-6144}" ]
}
# exclusive_held: there is an exclusive holder now (the marker in the owner file may be stale, so its lock is checked
# too).
exclusive_held() {
  case "$(cat "$lock.owner" 2>/dev/null)" in exclusive*) ;; *) return 1 ;; esac
  ! flock -n "$lock" true
}
# take_light: a shared lock on heavy.light.lock at fd 7; an exclusive command takes it as the only holder.
take_light() {
  local deadline=$((SECONDS + ${HEAVY_LOCK_WAIT:-5400}))
  exec 7>>"$lockdir/heavy.light.lock"
  while :; do
    if ! exclusive_held && [ "$(mem_available_mb)" -ge "${HEAVY_LIGHT_MIN_MB:-3072}" ] && flock -s -n 7; then
      exclusive_held || return 0
      flock -u 7
    fi
    if [ "$SECONDS" -ge "$deadline" ]; then
      echo "heavy.sh: the light path did not open within ${HEAVY_LOCK_WAIT:-5400} s" >&2
      exit 75
    fi
    sleep "${HEAVY_LIGHT_POLL:-2}"
  done
}
# no_turn MESSAGE: no turn was acquired. Cancel with code 75, unless HEAVY_LOCK_FORCE=1.
no_turn() {
  if [ "${HEAVY_LOCK_FORCE:-}" = 1 ]; then
    echo "heavy.sh: WARNING: $1 within ${HEAVY_LOCK_WAIT:-5400} s; running anyway (HEAVY_LOCK_FORCE=1)" >&2
    return 0
  fi
  echo "heavy.sh: $1 within ${HEAVY_LOCK_WAIT:-5400} s; command cancelled" >&2
  exit 75
}

# turn_first: true if there is no live waiter that came earlier (the ticket in `ticket`).
turn_first() {
  local t
  for t in "$lockdir"/heavy.queue/*; do
    [ "$t" != "$ticket" ] || return 0
    if grep -qa 'heavy\.sh' "/proc/${t##*.}/cmdline" 2>/dev/null; then return 1; fi
    rm -f "$t"
  done
}
# take_slot COMMAND: take a turn on fd 9 (slot 1) or fd 8 (slot 2); exclusive holds both. Sets `slot`.
take_slot() {
  local cmd="$1" kind='' deadline=$((SECONDS + ${HEAVY_LOCK_WAIT:-5400})) told=0 left
  slot=1
  exec 9>>"$lock" 8>>"$lockdir/heavy.2.lock"
  mkdir -p "$lockdir/heavy.queue"
  ticket="$lockdir/heavy.queue/$(date +%s%N).$$"
  : >"$ticket"
  if exclusive_cmd "$cmd"; then kind='exclusive '; fi
  while ! { turn_first && flock -n 9; }; do
    if [ -z "$kind" ] && turn_first && slot2_open && flock -n 8; then
      slot=2
      rm -f "$ticket"
      exec 9>&-
      printf 'pid %s since %s: %s\n' "$$" "$(date '+%F %T')" "$cmd" >"$lockdir/heavy.2.lock.owner" 2>/dev/null || true
      return 0
    fi
    if [ "$told" = 0 ]; then
      echo "heavy.sh: waiting for a turn; holder of the lock $lock: $(cat "$lock.owner" 2>/dev/null || echo '?')" >&2
      told=1
    fi
    if [ "$SECONDS" -ge "$deadline" ]; then
      rm -f "$ticket"
      no_turn "lock not acquired"
      break
    fi
    # Wait in the kernel for at most 5 seconds (or the rest of the wait time), so that a released slot 1 is taken right
    # away and slot 2 is checked periodically.
    left=$((deadline - SECONDS))
    if ! turn_first; then sleep 0.5; continue; fi
    if flock -w "$((left < 5 ? left : 5))" 9; then break; fi
  done
  rm -f "$ticket"
  printf '%spid %s since %s: %s\n' "$kind" "$$" "$(date '+%F %T')" "$cmd" >"$lock.owner" 2>/dev/null || true
  # The exclusive marker above already closed slot 2 for newcomers; what is left is waiting for its holder to end.
  if [ -n "$kind" ]; then
    flock -w "${HEAVY_LOCK_WAIT:-5400}" 8 || no_turn "slot 2 not released"
    exec 7>>"$lockdir/heavy.light.lock"
    flock -w "${HEAVY_LOCK_WAIT:-5400}" 7 || no_turn "light path not empty"
  else
    exec 8>&-
  fi
}

# hand_over: move the locks of fd 7/8/9 to a guard that lives as long as this pid (unchanged after exec), then close
# them here. Two forks, so that the guard is not a child of the command.
hand_over() {
  ( tail --pid="$$" -s 0.2 -f /dev/null </dev/null >/dev/null 2>&1 & )
  exec 7>&- 8>&- 9>&-
}

self_test() {
  local d pass=0 fail=0 out
  d="$(mktemp -d "${TMPDIR:-/tmp}/heavy-selftest.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$d'" EXIT
  ok() { if [ "$2" = "$3" ]; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $1 (got '$2', want '$3')" >&2; fi; }
  printf 'MemAvailable: 9000000 kB\n' >"$d/ample"
  printf 'MemAvailable: 3000000 kB\n' >"$d/tight"
  # h NAME MEMINFO [ENV=...] -- SECONDS: a fake command that records its start and end.
  h() {
    local name="$1" mem="$2"; shift 2
    env HEAVY_LOCK_DIR="$d" HEAVY_NO_SCOPE=1 HEAVY_HELD='' HEAVY_MEMINFO="$d/$mem" "${@:1:$#-1}" "$0" \
      bash -c "echo start-$name >>'$d/log'; sleep ${*: -1}; echo end-$name >>'$d/log'" 2>/dev/null
  }
  # fresh: an empty log, after the lock guard of the previous test has let go (at most 0.2 seconds).
  fresh() {
    local l
    for l in heavy.lock heavy.2.lock heavy.light.lock; do flock "$d/$l" true; done
    : >"$d/log"
  }
  # h_orphan: a command that ends right away but leaves a child alive for 6 seconds.
  h_orphan() {
    env HEAVY_LOCK_DIR="$d" HEAVY_NO_SCOPE=1 HEAVY_HELD='' "$0" \
      bash -c "sleep 6 >/dev/null 2>&1 & echo end-a >>'$d/log'"
  }
  run2() { fresh; h a "$1" A=1 1.2 & sleep 0.4; h b "$1" "$2" 0.1 & wait; out="$(tr '\n' ' ' <"$d/log")"; }
  local serial='start-a end-a start-b end-b ' together='start-a start-b end-b end-a '
  run2 ample A=1; ok "without heavy.slots: in turns" "$out" "$serial"
  # The holder lets go after b restarts its wait (5 seconds) and before c does: without tickets c would overtake b.
  fresh; h a ample A=1 5.6 & sleep 0.3; h b ample A=1 0.1 & sleep 1; h c ample A=1 0.1 & wait
  ok "waiters are served in order of arrival" "$(tr '\n' ' ' <"$d/log")" "${serial}start-c end-c "
  sleep 0 & out=$!; wait "$out"; : >"$d/heavy.queue/1.$out"
  fresh; h a ample HEAVY_LOCK_WAIT=2 0.1 || true
  ok "the ticket of a dead waiter does not block" "$(tr '\n' ' ' <"$d/log")$(ls "$d/heavy.queue")" 'start-a end-a '
  echo 2 >"$d/heavy.slots"
  run2 ample A=1; ok "two slots, ample memory: concurrent" "$out" "$together"
  run2 tight A=1; ok "two slots, tight memory: in turns" "$out" "$serial"
  run2 ample HEAVY_EXCLUSIVE=1; ok "exclusive waits for slot 1" "$out" "$serial"
  fresh; h a ample HEAVY_EXCLUSIVE=1 1.2 & sleep 0.4; h b ample A=1 0.1 & wait
  ok "slot 2 is closed while there is an exclusive holder" "$(tr '\n' ' ' <"$d/log")" "$serial"
  fresh; h a ample A=1 0.6 & sleep 0.3; h b ample A=1 3 & sleep 0.3; h c ample HEAVY_EXCLUSIVE=1 0.1 & sleep 1.6
  h d ample A=1 0.1 & wait
  ok "exclusive waits for slot 2 and is not overtaken" "$(tr '\n' ' ' <"$d/log")" \
    'start-a start-b end-a end-b start-c end-c start-d end-d '
  ok "ci.sh full is exclusive" "$(exclusive_cmd 'scripts/ci.sh full' && echo yes)" yes
  ok "t6 through the release slot is exclusive" \
    "$(exclusive_cmd 'scripts/res-lock.sh run release --label S6 -- t6.sh' && echo yes)" yes
  ok "cargo test is not exclusive" "$(exclusive_cmd 'cargo test -p karat-http' || echo no)" no
  fresh; h a ample A=1 1.2 & sleep 0.3; h b tight A=1 1.2 & sleep 0.3; h c ample HEAVY_LIGHT=1 0.1 & wait
  ok "light does not wait for a compile slot" "$(head -2 "$d/log" | tr '\n' ' ')" 'start-a start-c '
  fresh; h a ample HEAVY_EXCLUSIVE=1 1.2 & sleep 0.4; h b ample HEAVY_LIGHT=1 HEAVY_LIGHT_POLL=0.1 0.1 & wait
  ok "light waits for the exclusive holder" "$(tr '\n' ' ' <"$d/log")" "$serial"
  fresh; h a ample HEAVY_LIGHT=1 1.2 & sleep 0.4; h b ample HEAVY_EXCLUSIVE=1 0.1 & sleep 0.3
  h c ample HEAVY_LIGHT=1 HEAVY_LIGHT_POLL=0.1 0.1 & wait
  ok "exclusive waits for the light ones and is not overtaken" "$(tr '\n' ' ' <"$d/log")" \
    'start-a end-a start-b end-b start-c end-c '
  fresh; h a ample HEAVY_EXCLUSIVE=1 0.1; h b ample HEAVY_LIGHT=1 0.1
  ok "a stale exclusive marker does not block the light ones" "$(tr '\n' ' ' <"$d/log")" "$serial"
  fresh; h a tight HEAVY_LIGHT=1 HEAVY_LIGHT_MIN_MB=3072 HEAVY_LOCK_WAIT=1 HEAVY_LIGHT_POLL=0.2 0.1 || true
  ok "light is refused if memory is short" "$(cat "$d/log")" ''
  echo 1 >"$d/heavy.slots"
  fresh; h_orphan
  h b ample HEAVY_LOCK_WAIT=30 0.1 & sleep 3
  ok "a child left behind does not hold the slot" "$(tr '\n' ' ' <"$d/log")" 'end-a start-b end-b '
  wait
  fresh; h a ample A=1 2.5 & sleep 1.8
  out="$(flock -n "$d/heavy.lock" true && echo free || echo locked)"; wait
  ok "the slot stays locked while the command runs" "$out" locked
  fresh; h a ample A=1 4 & sleep 0.3
  out=0; h b ample HEAVY_LOCK_WAIT=1 0.1 || out=$?
  ok "no turn: cancelled" "$out $(grep -c 'start-b' "$d/log")" '75 0'
  out=0; h c ample HEAVY_LOCK_WAIT=1 HEAVY_EXCLUSIVE=1 0.1 || out=$?
  ok "exclusive without a turn: cancelled" "$out $(grep -c 'start-c' "$d/log")" '75 0'
  out=0; h d ample HEAVY_LOCK_WAIT=1 HEAVY_LOCK_FORCE=1 0.1 || out=$?
  ok "HEAVY_LOCK_FORCE=1 runs anyway" "$out $(grep -c 'start-d' "$d/log")" '0 1'; wait
  echo 2 >"$d/heavy.slots"; fresh; h a ample A=1 0.4 & sleep 0.2; h b ample A=1 3 & sleep 0.3
  out=0; h c ample HEAVY_LOCK_WAIT=1 HEAVY_EXCLUSIVE=1 0.1 || out=$?
  ok "exclusive without slot 2: cancelled" "$out $(grep -c 'start-c' "$d/log")" '75 0'; wait
  fresh; h a ample HEAVY_LIGHT=1 3 & sleep 0.4
  out=0; h c ample HEAVY_LOCK_WAIT=1 HEAVY_EXCLUSIVE=1 0.1 || out=$?
  ok "exclusive while the light path is in use: cancelled" "$out $(grep -c 'start-c' "$d/log")" '75 0'; wait
  fresh; h a ample A=1 2 & sleep 0.4
  jobs() {
    env HEAVY_LOCK_DIR="$d" HEAVY_NO_SCOPE=1 HEAVY_HELD='' HEAVY_MEMINFO="$d/ample" CARGO_BUILD_JOBS=4 "$@" \
      bash -c 'echo "$CARGO_BUILD_JOBS"'
  }
  out="$(jobs A=1 "$0")"; flock "$d/heavy.2.lock" true
  out="$out $(jobs HEAVY2_JOBS=2 "$0")"; wait; fresh
  ok "slot 2 limits the cargo jobs, slot 1 does not" "$out $(jobs A=1 "$0")" '1 2 4'
  echo 1 >"$d/heavy.slots"
  out=0; env HEAVY_LOCK_DIR="$d" HEAVY_NO_SCOPE=1 HEAVY_HELD='' "$0" false || out=$?
  ok "the exit code of the command is passed on" "$out" 1
  out=0; env HEAVY_LOCK_DIR="$d" HEAVY_HELD='' HEAVY_LIGHT=1 "$0" cargo --version >/dev/null 2>&1 || out=$?
  ok "light refuses cargo" "$out" 2
  # ld SCRIPT [ENV=...]: the default lock directory when the script is called from outside the repo.
  ld() { (cd / && env -u HEAVY_LOCK_DIR "${@:2}" "$1/scripts/heavy.sh" --lock-dir); }
  git init -q "$d/repo"
  git -C "$d/repo" -c user.name=test -c user.email=test@localhost commit -q --allow-empty --no-verify --no-gpg-sign -m test
  git -C "$d/repo" worktree add -q --detach "$d/wt"
  mkdir -p "$d/repo/scripts" "$d/wt/scripts" "$d/nogit/scripts"
  cp "$0" "$d/repo/scripts/"; cp "$0" "$d/wt/scripts/"; cp "$0" "$d/nogit/scripts/"
  ok "lock directory from outside the repo" "$(ld "$d/repo" A=1)" "$d/repo/target/locks"
  ok "lock directory of a worktree = main clone" "$(ld "$d/wt" A=1)" "$d/repo/target/locks"
  ok "lock directory inside a git hook" "$(ld "$d/wt" GIT_DIR=.git GIT_WORK_TREE=.)" "$d/repo/target/locks"
  ok "lock directory without git" "$(ld "$d/nogit" A=1)" "$d/nogit/target/locks"
  out=0; env HEAVY_LOCK_DIR="$d/opts" HEAVY_NO_SCOPE=1 HEAVY_HELD='' "$0" --status >/dev/null 2>&1 || out=$?
  ok "an unknown option is refused before a slot is taken" "$out $([ -e "$d/opts" ] && echo exists)" "2 "
  echo "heavy.sh --self-test: $pass passed, $fail failed"
  [ "$fail" = 0 ]
}
case "$1" in
  --self-test) self_test; exit ;;
  --lock-dir) lock_dir; exit ;;
esac

slot=0
if [ "${HEAVY_NOLOCK:-}" != 1 ]; then
  lockdir="$(lock_dir)"
  mkdir -p "$lockdir"
  lock="$lockdir/heavy.lock"
  if [ "${HEAVY_LIGHT:-}" = 1 ]; then
    if exclusive_cmd "$*" || [ "${1##*/}" = cargo ]; then
      echo "heavy.sh: HEAVY_LIGHT is only for work that does not compile and is not a measurement: $*" >&2
      exit 2
    fi
    take_light
  else
    take_slot "$*"
  fi
  hand_over
fi
high="${HEAVY_HIGH:-7G}" max="${HEAVY_MAX:-9G}"
if [ "$slot" = 2 ]; then
  high="${HEAVY2_HIGH:-5G}" max="${HEAVY2_MAX:-6G}"
  if [ "$CARGO_BUILD_JOBS" -gt "${HEAVY2_JOBS:-1}" ]; then CARGO_BUILD_JOBS="${HEAVY2_JOBS:-1}"; fi
fi
if [ "${HEAVY_LIGHT:-}" = 1 ]; then high="${HEAVY_LIGHT_HIGH:-2G}" max="${HEAVY_LIGHT_MAX:-3G}"; fi
export HEAVY_HELD=1
if [ "${HEAVY_NO_SCOPE:-}" != 1 ] && command -v systemd-run >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; then
  exec systemd-run --user --scope --quiet --collect \
    -p MemoryHigh="$high" -p MemoryMax="$max" -- "$@"
fi
exec "$@"
