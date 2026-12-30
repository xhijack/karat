#!/usr/bin/env bash
# Semaphore of host resources for parallel work (docs/m5/plan.md section 9 "Sumber daya host", M5-D24; inherited by
# M6-D24). Written by Bootstrap ORCH M5 part B, the memory criterion replaced by ORCH after wave 1 (K-M5-4, 14 Dec
# 2026); the heartbeat-bound holder and `held` added by S3 M6 (M6-D7). Its owner is in docs/m6/owners.tsv.
#
# Classes and capacity (flock per slot on target/locks/res-<class>-<n>.lock):
#   oe          throwaway copy of the oracle (scripts/oracle-sandbox.sh)     2 slots
#   playwright  one Playwright run (TARGET=oracle or TARGET=karat)           2 slots
#   release     release build on /mnt (cargo build --release, bench)         1 slot (exclusive)
# Before it gives a slot (all classes) the script checks two things (criterion K-M5-4, docs/m5/decisions.md "Keputusan
# ORCH sesudah gelombang 1"):
#   - MemAvailable of /proc/meminfo >= 3 GiB (the same unit as `free -m`);
#   - swap-in rate <= 512 pages/second: the difference of `pswpin` in /proc/vmstat between two samples 2 seconds apart,
#     divided by 2.
# Used swap (SwapTotal - SwapFree) is only printed in the message and holds back no slot: the host's swap can be full of
# cold pages of other services without thrashing (14 Dec 2026: 7.5 of 8 GiB used, swap-in ±4 pages/second, MemAvailable
# ±7.8 GiB), while thrashing shows in the swap-in rate. One check takes ±2 seconds because of the vmstat samples. If the
# slots are full or the memory threshold is not met, the script waits and checks again every RES_LOCK_POLL seconds, for
# at most RES_LOCK_WAIT seconds (default 900 = 15 minutes). After that the script fails with code 3 and a message that
# names the last cause: who holds the slots, or the memory numbers. An agent that fails reports to ORCH and does not
# relax the threshold (plan section 9). A meminfo without MemAvailable or a vmstat without `pswpin` = error code 1, not
# a silent pass.
#
# Usage:
#   scripts/res-lock.sh run <class> [--label L] -- <command> [arguments...]
#       Take one slot, run the command while the slot is held, then release it when the command ends. Exit code = the
#       code of the command, or 3 if no slot was acquired. The lock fd is not inherited by the command: a background
#       process left behind does not hold the slot.
#   scripts/res-lock.sh hold <class> [--label L] [--max-seconds N] [--heartbeat-file F [--heartbeat-max D]]
#       For a slot that spans several shell calls (e.g. an OE from `oracle-sandbox.sh serve` to `down`, because an
#       agent's shell does not survive between calls). A holder process in the background (setsid) holds the slot, and
#       the token is printed to stdout. The slot is released on `release <token>`, when the age of the holder exceeds
#       --max-seconds (default 14400 = 4 hours), or when the holder dies.
#       --heartbeat-file F (M6-D7): the slot is tied to the heartbeat file F (absolute path, must exist; OE:
#       `<work>/ctl/alive`). The slot is also released if the mtime of F is older than --heartbeat-max D seconds
#       (integer 1-900, default 900; counted from the time the slot was acquired at the earliest, because `hold` may
#       wait 15 minutes) or if F disappears, the same rule as the heartbeat guard of the OE containers, so the slot of
#       a disconnected agent is released in <= 15 minutes and not in 4 hours. With --heartbeat-file the default maximum
#       age does not apply (the heartbeat is the limit), unless --max-seconds is given.
#   scripts/res-lock.sh release <token>
#       Release a `hold` slot. Idempotent: a token that is already released (release, age reached, heartbeat stopped)
#       is reported with code 0.
#   scripts/res-lock.sh held <token>
#       Code 0 if the holder of that token is still alive and holds the slot, 1 if not.
#   scripts/res-lock.sh status
#       Lock directory, memory state, and every slot (free, or held: pid, mode, label, since, token, heartbeat age
#       if it is tied to a heartbeat file).
#   scripts/res-lock.sh mem
#       Check the memory threshold once (code 0 met, 3 not met, 1 meminfo/vmstat unreadable); the numbers go to stderr.
#   scripts/res-lock.sh --self-test
#       Small test in a temporary directory with a fake meminfo and vmstat (does not touch target/locks).
#   source scripts/res-lock.sh; res_lock_acquire <class> [label]; ...; res_lock_release [class]
#       Inside one bash script: the slot is held by an fd of that shell until res_lock_release or until the shell
#       exits. One slot per class per shell. Child processes of the script inherit this fd; close it for background
#       processes that live longer (`command {_fd}>&-` with `_fd=${_RES_HELD_FD[<class>]}`), or use `run`/`hold`.
#
# Examples:
#   scripts/res-lock.sh run playwright --label S3 -- scripts/e2e-oracle-local.sh --grep @M5
#   tok="$(scripts/res-lock.sh hold oe --label S2)" && echo "$tok" >"$scratch/oe.token"
#   ...; scripts/res-lock.sh release "$(cat "$scratch/oe.token")"
#
# Env:
#   RES_LOCK_DIR      lock directory (default target/locks of the main clone, the same for all worktrees)
#   RES_LOCK_WAIT     maximum wait in seconds (default 900; 0 = fail fast after one attempt)
#   RES_LOCK_POLL     seconds between checks (default 10; fractions allowed)
#   RES_LOCK_MEMINFO  file in /proc/meminfo format (default /proc/meminfo; for tests)
#   RES_LOCK_VMSTAT   file in /proc/vmstat format for the first sample (default /proc/vmstat; for tests)
#   RES_LOCK_VMSTAT2  file of the second sample (for tests). If set, the second sample is read from this file without
#                     sleeping and the sample distance still counts as 2 seconds; if empty, the script sleeps 2 seconds
#                     and then reads RES_LOCK_VMSTAT again.
# The memory threshold (3 GiB, 512 pages/second) and the sample distance (2 seconds) deliberately cannot be changed
# through the env; the env above only replaces the source files.
#
# Exit codes: 0 success, 2 wrong usage, 3 no slot acquired within RES_LOCK_WAIT, 1 other errors.

_RES_SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
# The main clone is computed from the location of the script; the caller's GIT_* is dropped (a git hook sets a relative
# GIT_DIR). Without git: the parent of the script's directory.
_RES_REPO="$(dirname "$(env -u GIT_DIR -u GIT_WORK_TREE -u GIT_COMMON_DIR git -C "${_RES_SELF%/*}" rev-parse \
  --path-format=absolute --git-common-dir 2>/dev/null || echo "${_RES_SELF%/*}")")"
_RES_MIN_AVAIL_KB=$((3 * 1024 * 1024))
_RES_MAX_SWPIN_RATE=512 # pages/second
_RES_SWPIN_SAMPLE_S=2   # distance between the two pswpin samples, seconds
declare -gA _RES_HELD_FD=() _RES_HELD_SLOT=() _RES_HELD_TOKEN=()

_res_dir() { printf '%s\n' "${RES_LOCK_DIR:-$_RES_REPO/target/locks}"; }

# _res_cap CLASS: capacity of the class, code 2 if the class is unknown.
_res_cap() {
  case "$1" in
    oe | playwright) echo 2 ;;
    release) echo 1 ;;
    *)
      echo "res-lock: unknown class: '$1' (oe, playwright, release)" >&2
      return 2
      ;;
  esac
}

_res_check_num() { # NAME VALUE: a non-negative integer or decimal number
  case "$2" in
    '' | *[!0-9.]* | *.*.* | .)
      echo "res-lock: $1 is not a number: '$2'" >&2
      return 2
      ;;
  esac
}

_res_check_int() {
  case "$2" in
    '' | *[!0-9]*)
      echo "res-lock: $1 is not an integer: '$2'" >&2
      return 2
      ;;
  esac
}

# _res_pswpin FILE: print the `pswpin` value of a file in /proc/vmstat format; code 1 if unreadable or not a number.
_res_pswpin() {
  awk '$1 == "pswpin" && $2 ~ /^[0-9]+$/ {v = $2; found = 1} END {if (!found) exit 1; print v}' "$1" 2>/dev/null
}

# _res_mem: fill _RES_MEM_MSG and return 0 if the memory threshold is met (MemAvailable >= 3 GiB and swap-in rate
# <= 512 pages/second, K-M5-4), 3 if not, 1 if meminfo or vmstat is unreadable. Used swap is only printed.
_res_mem() {
  local f="${RES_LOCK_MEMINFO:-/proc/meminfo}" vf="${RES_LOCK_VMSTAT:-/proc/vmstat}" vf2="${RES_LOCK_VMSTAT2:-}"
  local vals avail used p1 p2 delta rate
  if ! vals="$(awk '/^MemAvailable:/ {a = $2} /^SwapTotal:/ {t = $2} /^SwapFree:/ {f = $2}
      END {if (a == "") exit 1; printf "%d %d\n", a, t - f}' "$f" 2>/dev/null)"; then
    _RES_MEM_MSG="cannot read MemAvailable from $f"
    return 1
  fi
  read -r avail used <<<"$vals"
  if ! p1="$(_res_pswpin "$vf")"; then
    _RES_MEM_MSG="cannot read pswpin from $vf"
    return 1
  fi
  if [ -n "$vf2" ]; then
    p2="$(_res_pswpin "$vf2")" || { _RES_MEM_MSG="cannot read pswpin from $vf2"; return 1; }
  else
    sleep "$_RES_SWPIN_SAMPLE_S"
    p2="$(_res_pswpin "$vf")" || { _RES_MEM_MSG="cannot read pswpin from $vf (second sample)"; return 1; }
  fi
  delta=$((p2 - p1))
  if [ "$delta" -lt 0 ]; then
    _RES_MEM_MSG="pswpin went down between the two samples ($p1, then $p2)"
    return 1
  fi
  # Rate = delta / 2 seconds; compared as delta <= 512 * 2 so that 512.5 is rejected.
  rate="$((delta / _RES_SWPIN_SAMPLE_S))"
  [ $((delta % _RES_SWPIN_SAMPLE_S)) -eq 0 ] || rate="$rate.5"
  _RES_MEM_MSG="MemAvailable $((avail / 1024)) MiB (threshold >= $((_RES_MIN_AVAIL_KB / 1024))), swap-in rate $rate \
pages/second (sample $_RES_SWPIN_SAMPLE_S seconds, threshold <= $_RES_MAX_SWPIN_RATE), used swap $((used / 1024)) MiB \
(information only, holds back no slot)"
  [ "$avail" -ge "$_RES_MIN_AVAIL_KB" ] && [ "$delta" -le $((_RES_MAX_SWPIN_RATE * _RES_SWPIN_SAMPLE_S)) ] && return 0
  return 3
}

_res_info_get() { # FILE KEY
  sed -n "s/^$2=//p" "$1" 2>/dev/null | head -n 1
}

# _res_slot_desc CLASS N: "free" or a description of the holder. Tries flock -n for a moment on a new fd.
_res_slot_desc() {
  local lock info fd pid hb mt
  lock="$(_res_dir)/res-$1-$2.lock"
  info="$(_res_dir)/res-$1-$2.info"
  [ -e "$lock" ] || { echo free; return; }
  exec {fd}<"$lock" || { echo "unreadable"; return; }
  if flock -n "$fd"; then
    exec {fd}<&-
    echo free
    return
  fi
  exec {fd}<&-
  if [ -e "$info" ]; then
    pid="$(_res_info_get "$info" pid)"
    hb="$(_res_info_get "$info" heartbeat)"
    if [ -n "$hb" ]; then
      mt="$(stat -c %Y "$hb" 2>/dev/null)" && hb=", heartbeat $(($(date +%s) - mt)) s ago" || hb=", heartbeat file gone"
    fi
    printf 'held by pid %s%s (%s, label "%s", since %s, token %s%s)\n' "$pid" \
      "$(kill -0 "$pid" 2>/dev/null || echo ' [the recorded pid is dead; its fd was inherited by another process]')" \
      "$(_res_info_get "$info" mode)" "$(_res_info_get "$info" label)" "$(_res_info_get "$info" since)" \
      "$(_res_info_get "$info" token)" "$hb"
  else
    echo "held (no info file)"
  fi
}

_res_holders() { # CLASS: summary of the holders for the wait/failure messages
  local cap i out=
  cap="$(_res_cap "$1")" || return 2
  for ((i = 1; i <= cap; i++)); do
    out+="${out:+; }slot $i $(_res_slot_desc "$1" "$i")"
  done
  printf '%s\n' "$out"
}

# _res_try CLASS: try every slot once (flock -n). On success: _RES_TRY_FD and _RES_TRY_SLOT are filled.
_res_try() {
  local cap i fd lock
  cap="$(_res_cap "$1")" || return 2
  for ((i = 1; i <= cap; i++)); do
    lock="$(_res_dir)/res-$1-$i.lock"
    exec {fd}>>"$lock" || return 1
    if flock -n "$fd"; then
      _RES_TRY_FD=$fd
      _RES_TRY_SLOT=$i
      return 0
    fi
    exec {fd}>&-
  done
  return 4
}

# _res_waiter_alive: the `hold` caller that waits for this holder is still alive (without _RES_WAITER: always true). The
# holder runs in its own session (setsid), so it does not die with its caller when that is stopped while waiting in the
# queue.
_res_waiter_alive() { [ -z "${_RES_WAITER:-}" ] || kill -0 "$_RES_WAITER" 2>/dev/null; }

# res_lock_acquire CLASS [LABEL] [MODE] [TOKEN]: take one slot for this shell (the fd stays open). Default MODE is
# `shell`; `run` and `hold` are used by this script itself.
res_lock_acquire() {
  local cls="${1:-}" label="${2:-}" mode="${3:-shell}" token="${4:-}" cap wait poll start now reason rc dir
  cap="$(_res_cap "$cls")" || return 2
  if [ -n "${_RES_HELD_FD[$cls]:-}" ]; then
    echo "res-lock: this shell already holds slot $cls ${_RES_HELD_SLOT[$cls]}" >&2
    return 2
  fi
  wait="${RES_LOCK_WAIT:-900}"
  poll="${RES_LOCK_POLL:-10}"
  _res_check_int RES_LOCK_WAIT "$wait" || return 2
  _res_check_num RES_LOCK_POLL "$poll" || return 2
  dir="$(_res_dir)"
  mkdir -p "$dir" || return 1
  [ -n "$token" ] || token="$cls-$(date -u +%Y%m%dT%H%M%SZ)-$$-$RANDOM"
  start="$(date +%s)"
  local announced=0
  while :; do
    # `|| rc=$?`: safe in a calling script that uses `set -e` (a nonzero code here is not an error).
    rc=0
    _res_mem || rc=$?
    if [ "$rc" -eq 0 ]; then
      _res_try "$cls" || rc=$?
      if [ "$rc" -eq 0 ]; then
        _RES_HELD_FD[$cls]=$_RES_TRY_FD
        _RES_HELD_SLOT[$cls]=$_RES_TRY_SLOT
        _RES_HELD_TOKEN[$cls]=$token
        printf 'token=%s\npid=%s\nmode=%s\nlabel=%s\nsince=%s\n' "$token" "${_RES_PID:-$$}" "$mode" "$label" \
          "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >"$dir/res-$cls-$_RES_TRY_SLOT.info.tmp" &&
          mv "$dir/res-$cls-$_RES_TRY_SLOT.info.tmp" "$dir/res-$cls-$_RES_TRY_SLOT.info"
        return 0
      fi
      [ "$rc" -eq 4 ] || return "$rc"
      reason="all $cap slots of $cls are held: $(_res_holders "$cls")"
    elif [ "$rc" -eq 3 ]; then
      reason="memory threshold not met: $_RES_MEM_MSG"
    else
      echo "res-lock: $_RES_MEM_MSG" >&2
      return 1
    fi
    if ! _res_waiter_alive; then
      echo "res-lock: the caller of hold (pid $_RES_WAITER) is dead; no longer waiting for slot $cls" >&2
      return 1
    fi
    now="$(date +%s)"
    if [ $((now - start)) -ge "$wait" ]; then
      echo "res-lock: slot $cls not acquired within $wait seconds; last cause: $reason. Report to ORCH" \
        "(docs/m5/plan.md section 9 \"Sumber daya host\"); do not relax the threshold." >&2
      return 3
    fi
    if [ "$announced" -eq 0 ]; then
      echo "res-lock: waiting for slot $cls (at most $wait seconds): $reason" >&2
      announced=1
    fi
    sleep "$poll"
  done
}

# res_lock_release [CLASS]: release the slot of CLASS (or all slots) held by this shell.
res_lock_release() {
  local cls info fd classes=("$@")
  [ "${#classes[@]}" -gt 0 ] || classes=("${!_RES_HELD_FD[@]}")
  for cls in "${classes[@]}"; do
    fd="${_RES_HELD_FD[$cls]:-}"
    [ -n "$fd" ] || continue
    info="$(_res_dir)/res-$cls-${_RES_HELD_SLOT[$cls]}.info"
    [ "$(_res_info_get "$info" token)" = "${_RES_HELD_TOKEN[$cls]}" ] && rm -f "$info"
    flock -u "$fd" 2>/dev/null || true
    exec {fd}>&-
    unset "_RES_HELD_FD[$cls]" "_RES_HELD_SLOT[$cls]" "_RES_HELD_TOKEN[$cls]"
  done
  return 0
}

_res_usage() {
  sed -n '/^# Usage:/,/^# Examples:/p' "$_RES_SELF" | sed '$d' | sed 's/^# \{0,1\}//' >&2
  return 2
}

_res_check_token() {
  case "$1" in
    oe-* | playwright-* | release-*) ;;
    *) echo "res-lock: invalid token: '$1'" >&2; return 2 ;;
  esac
  case "$1" in
    *[!A-Za-z0-9-]*) echo "res-lock: invalid token: '$1'" >&2; return 2 ;;
  esac
}

_res_cmd_run() {
  local cls="" label="" rc fd
  cls="${1:-}"
  shift || true
  _res_cap "$cls" >/dev/null || return 2
  while [ $# -gt 0 ]; do
    case "$1" in
      --label) label="${2:-}"; shift 2 || return 2 ;;
      --) shift; break ;;
      *) echo "res-lock: unknown argument for run: '$1' (the command goes after --)" >&2; return 2 ;;
    esac
  done
  [ $# -gt 0 ] || { echo "res-lock: run needs a command after --" >&2; return 2; }
  res_lock_acquire "$cls" "$label" run || return
  fd="${_RES_HELD_FD[$cls]}"
  "$@" {fd}>&-
  rc=$?
  res_lock_release "$cls"
  return "$rc"
}

_res_cmd_hold() {
  local cls="" label="" max="" hb="" hbmax="" dir token state pid deadline now rc slot hpid
  cls="${1:-}"
  shift || true
  _res_cap "$cls" >/dev/null || return 2
  while [ $# -gt 0 ]; do
    case "$1" in
      --label) label="${2:-}"; shift 2 || return 2 ;;
      --max-seconds)
        _res_check_int --max-seconds "${2:-}" || return 2
        max="$2"
        shift 2
        ;;
      --heartbeat-file) hb="${2:-}"; shift 2 || return 2 ;;
      --heartbeat-max) hbmax="${2:-}"; shift 2 || return 2 ;;
      *) echo "res-lock: unknown argument for hold: '$1'" >&2; return 2 ;;
    esac
  done
  if [ -n "$hb" ]; then
    hbmax="${hbmax:-900}"
    if ! [[ "$hbmax" =~ ^[1-9][0-9]{0,2}$ ]] || [ "$hbmax" -gt 900 ]; then
      echo "res-lock: --heartbeat-max is not an integer 1-900: '$hbmax'" >&2
      return 2
    fi
    case "$hb" in
      /*) ;;
      *) echo "res-lock: --heartbeat-file must be an absolute path: '$hb'" >&2; return 2 ;;
    esac
    [ -f "$hb" ] || { echo "res-lock: heartbeat file does not exist: '$hb'" >&2; return 2; }
  elif [ -n "$hbmax" ]; then
    echo "res-lock: --heartbeat-max needs --heartbeat-file" >&2
    return 2
  else
    max="${max:-14400}"
  fi
  _res_check_int RES_LOCK_WAIT "${RES_LOCK_WAIT:-900}" || return 2
  _res_check_num RES_LOCK_POLL "${RES_LOCK_POLL:-10}" || return 2
  dir="$(_res_dir)"
  mkdir -p "$dir" || return 1
  token="$cls-$(date -u +%Y%m%dT%H%M%SZ)-$$-$RANDOM"
  state="$dir/hold-$token"
  RES_LOCK_DIR="$dir" _RES_WAITER=$$ setsid -w bash "$_RES_SELF" __holder "$cls" "$token" "$label" "$max" "$hb" "$hbmax" </dev/null \
    >/dev/null 2>"$state.log" &
  pid=$!
  deadline=$(($(date +%s) + ${RES_LOCK_WAIT:-900} + 60))
  while :; do
    if [ -e "$state.ok" ]; then
      [ -s "$state.log" ] && cat "$state.log" >&2
      rm -f "$state.log"
      read -r slot hpid <"$state.ok"
      echo "res-lock: slot $cls $slot is held by holder pid $hpid; release it with: $_RES_SELF release $token" >&2
      printf '%s\n' "$token"
      return 0
    fi
    if [ -e "$state.fail" ]; then
      cat "$state.log" >&2 2>/dev/null
      rc="$(cat "$state.fail")"
      rm -f "$state.fail" "$state.log"
      return "${rc:-3}"
    fi
    if ! kill -0 "$pid" 2>/dev/null && [ ! -e "$state.ok" ] && [ ! -e "$state.fail" ]; then
      cat "$state.log" >&2 2>/dev/null
      rm -f "$state.log"
      echo "res-lock: holder pid $pid exited without a result" >&2
      return 1
    fi
    now="$(date +%s)"
    if [ "$now" -gt "$deadline" ]; then
      kill "$pid" 2>/dev/null
      echo "res-lock: holder pid $pid gave no result before the deadline" >&2
      return 1
    fi
    sleep 0.1
  done
}

# _res_heartbeat_ok FILE D NOW START: the heartbeat file exists and the last heartbeat (mtime, START = the time the slot
# was acquired at the earliest) is not older than D seconds; the limit is the same as sandbox_heartbeat_loop in
# scripts/oracle-sandbox.sh. The caller's lock fd is closed through the caller's redirection.
_res_heartbeat_ok() {
  local mt
  mt="$(stat -c %Y "$1" 2>/dev/null)" || return 1
  [ "$mt" -ge "$4" ] || mt="$4"
  [ $(($3 - mt)) -le "$2" ]
}

# The `hold` holder process (internal): take a slot, mark .ok, wait until the .hold file is deleted, the age is reached
# (empty MAX = no age limit), or the heartbeat stops (heartbeat file HB older than HBMAX seconds; checked every <= 2
# seconds).
_res_holder() {
  local cls="$1" token="$2" label="$3" max="$4" hb="${5:-}" hbmax="${6:-}" state start now next=0 rc fd
  state="$(_res_dir)/hold-$token"
  _RES_PID=$$
  res_lock_acquire "$cls" "$label" hold "$token"
  rc=$?
  if ! _res_waiter_alive; then
    # Nobody reads the result any more: the slot (if it was acquired) is released and no state files are left behind.
    [ "$rc" -ne 0 ] || res_lock_release "$cls"
    rm -f "$state.log"
    return 1
  fi
  if [ "$rc" -ne 0 ]; then
    echo "$rc" >"$state.fail"
    return "$rc"
  fi
  : >"$state.hold"
  fd="${_RES_HELD_FD[$cls]}"
  [ -z "$hb" ] || printf 'heartbeat=%s\n' "$hb" >>"$(_res_dir)/res-$cls-${_RES_HELD_SLOT[$cls]}.info"
  echo "${_RES_HELD_SLOT[$cls]} $$" >"$state.ok.tmp" && mv "$state.ok.tmp" "$state.ok" {fd}>&-
  # Clock from the printf builtin and `sleep` without the lock fd: no child process holds the slot after the holder
  # dies.
  printf -v start '%(%s)T' -1
  printf -v now '%(%s)T' -1
  while [ -e "$state.hold" ] && { [ -z "$max" ] || [ $((now - start)) -lt "$max" ]; }; do
    if [ -n "$hb" ] && [ "$now" -ge "$next" ]; then
      _res_heartbeat_ok "$hb" "$hbmax" "$now" "$start" {fd}>&- || break
      next=$((now + 2))
    fi
    sleep 0.2 {fd}>&-
    printf -v now '%(%s)T' -1
  done
  res_lock_release "$cls"
  rm -f "$state.hold" "$state.ok"
}

_res_cmd_release() {
  local token="${1:-}" state i slot hpid
  _res_check_token "$token" || return 2
  state="$(_res_dir)/hold-$token"
  if [ ! -e "$state.hold" ]; then
    echo "res-lock: token $token is already released (earlier release, age reached, or heartbeat stopped)" >&2
    return 0
  fi
  slot= hpid=
  [ -e "$state.ok" ] && read -r slot hpid <"$state.ok"
  rm -f "$state.hold"
  if [ -z "$hpid" ] || ! kill -0 "$hpid" 2>/dev/null; then
    # The holder died (e.g. SIGKILL): the flock lock was released with its process; clean up the state files.
    rm -f "$state.ok"
    echo "res-lock: the holder of token $token is dead; the slot is already released" >&2
    return 0
  fi
  for ((i = 0; i < 100; i++)); do
    [ -e "$state.ok" ] || { echo "res-lock: slot $slot token $token released" >&2; return 0; }
    sleep 0.1
  done
  echo "res-lock: the holder of token $token did not exit within 10 seconds" >&2
  return 1
}

# _res_cmd_held TOKEN: the holder of the token still holds the slot. The pid in `.ok` may be reused by another process
# after the holder died without cleaning up, so the command line of that process must contain the token.
_res_cmd_held() {
  local token="${1:-}" state slot hpid
  _res_check_token "$token" || return 2
  state="$(_res_dir)/hold-$token"
  [ -e "$state.hold" ] && [ -e "$state.ok" ] || return 1
  read -r slot hpid <"$state.ok" || return 1
  tr '\0' ' ' 2>/dev/null <"/proc/$hpid/cmdline" | grep -qF " $token "
}

_res_cmd_status() {
  local cls cap i
  echo "lock directory: $(_res_dir)"
  if _res_mem; then echo "memory: $_RES_MEM_MSG: met"; else echo "memory: $_RES_MEM_MSG: NOT met"; fi
  for cls in oe playwright release; do
    cap="$(_res_cap "$cls")"
    for ((i = 1; i <= cap; i++)); do
      echo "$cls $i/$cap: $(_res_slot_desc "$cls" "$i")"
    done
  done
}

# ===== --self-test =====================================================================================
_res_self_test() {
  local tmp pass=0 fail=0 out out2 rc rc2 rc3 tok tok2 tok3 t0 t1 bgpid self="$_RES_SELF"
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/res-lock-test.XXXXXX")" || return 1
  export RES_LOCK_DIR="$tmp/locks" RES_LOCK_MEMINFO="$tmp/meminfo" RES_LOCK_POLL=0.1 RES_LOCK_WAIT=0
  # Two fake vmstat samples: the second sample from RES_LOCK_VMSTAT2 without sleeping (the distance still counts as 2
  # seconds).
  export RES_LOCK_VMSTAT="$tmp/vmstat1" RES_LOCK_VMSTAT2="$tmp/vmstat2"
  mem() { # AVAIL_MiB SWAPTOTAL_MiB SWAPFREE_MiB (empty = no swap lines)
    {
      echo "MemTotal:       16326656 kB"
      echo "MemAvailable:   $(($1 * 1024)) kB"
      if [ -n "${2:-}" ]; then
        echo "SwapTotal:      $(($2 * 1024)) kB"
        echo "SwapFree:       $(($3 * 1024)) kB"
      fi
    } >"$RES_LOCK_MEMINFO.tmp" && mv "$RES_LOCK_MEMINFO.tmp" "$RES_LOCK_MEMINFO"
  }
  swpin() { # DELTA_PSWPIN_IN_2_SECONDS: write two vmstat samples with this difference of pswpin
    printf 'nr_free_pages 51234\npswpin %d\npswpout 9869806\n' 8025682 >"$RES_LOCK_VMSTAT.tmp" &&
      mv "$RES_LOCK_VMSTAT.tmp" "$RES_LOCK_VMSTAT"
    printf 'nr_free_pages 51234\npswpin %d\npswpout 9869806\n' $((8025682 + $1)) >"$RES_LOCK_VMSTAT2.tmp" &&
      mv "$RES_LOCK_VMSTAT2.tmp" "$RES_LOCK_VMSTAT2"
  }
  ok() {
    if [ "$1" -eq 0 ]; then
      pass=$((pass + 1))
      [ -z "${RES_LOCK_TEST_VERBOSE:-}" ] || echo "ok   - $2"
    else
      fail=$((fail + 1))
      echo "FAILED - $2"
      [ -z "${3:-}" ] || printf '       %s\n' "$3"
    fi
  }
  free_slot() { # CLASS: 0 if a slot of that class can be taken at once
    RES_LOCK_WAIT=0 bash "$self" run "$1" -- true 2>/dev/null
  }
  mem 7987 8191 518
  swpin 8

  # 1-10. Memory threshold K-M5-4 (MiB as in free -m; swap-in rate = difference of pswpin / 2 seconds): exact limits.
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == *"swap-in rate 4 pages/second"* ]] && [[ "$out" == *"used swap 7673 MiB"* ]]
  ok $? "memory of the host on 14 Dec (available 7987, used swap 7673, swap-in 4/second) is met; swap is printed" \
    "rc=$rc out=$out"
  mem 3072 8192 0
  swpin 1024
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == *"swap-in rate 512 pages/second"* ]]
  ok $? "available of exactly 3072 MiB and a rate of exactly 512 pages/second are met" "rc=$rc out=$out"
  mem 3071 8192 4096
  swpin 0
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"MemAvailable 3071 MiB"* ]]
  ok $? "available 3071 MiB is rejected (code 3, the number is named)" "rc=$rc out=$out"
  mem 8000 8192 4096
  swpin 1026
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"swap-in rate 513 pages/second"* ]]
  ok $? "swap-in rate 513 pages/second is rejected (code 3, the number is named)" "rc=$rc out=$out"
  swpin 1025
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"swap-in rate 512.5 pages/second"* ]]
  ok $? "swap-in rate 512.5 pages/second is rejected (no rounding down)" "rc=$rc out=$out"
  mem 8000 8192 0
  swpin 0
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == *"used swap 8192 MiB (information"* ]]
  ok $? "full swap (8192 of 8192 MiB) with rate 0 is met" "rc=$rc out=$out"
  mem 4000
  bash "$self" mem >/dev/null 2>&1
  ok $? "meminfo without swap lines: used swap 0, met"
  echo "MemTotal: 1 kB" >"$RES_LOCK_MEMINFO"
  bash "$self" mem >/dev/null 2>&1
  [ $? -eq 1 ]
  ok $? "meminfo without MemAvailable: an error (code 1), not a silent pass"
  mem 7987 8191 518
  out="$(RES_LOCK_VMSTAT="$tmp/missing" bash "$self" mem 2>&1)"
  rc=$?
  out2="$(RES_LOCK_WAIT=1 RES_LOCK_VMSTAT="$tmp/missing" bash "$self" run oe -- true 2>&1)"
  rc2=$?
  printf 'nr_free_pages 1\npswpout 2\n' >"$tmp/vmstat-without-pswpin"
  RES_LOCK_VMSTAT2="$tmp/vmstat-without-pswpin" bash "$self" mem >/dev/null 2>&1
  rc3=$?
  [ "$rc" -eq 1 ] && [[ "$out" == *"cannot read pswpin from $tmp/missing"* ]] && [ "$rc2" -eq 1 ] && [ "$rc3" -eq 1 ]
  ok $? "vmstat unreadable or without pswpin: an error (code 1) for mem and run, not a pass or a wait" \
    "rc=$rc out=$out rc2=$rc2 out2=$out2 rc3=$rc3"
  swpin 8
  printf 'pswpin 100\n' >"$tmp/vmstat-down"
  RES_LOCK_VMSTAT2="$tmp/vmstat-down" bash "$self" mem >/dev/null 2>&1
  [ $? -eq 1 ]
  ok $? "pswpin goes down between the two samples: an error (code 1)"
  out="$(RES_LOCK_VMSTAT2='' bash -c 'source "$1"; RES_LOCK_VMSTAT="$2"; t0=$SECONDS; _res_mem; rc=$?
    echo "rc=$rc dt=$((SECONDS - t0)) $_RES_MEM_MSG"' _ "$self" "$tmp/vmstat1" 2>&1)"
  [[ "$out" == "rc=0 dt="[23]" "*"swap-in rate 0 pages/second (sample 2 seconds"* ]]
  ok $? "without RES_LOCK_VMSTAT2: sleeps 2 seconds and reads the same file again (rate 0)" "$out"
  # The threshold cannot be changed through the env: internal variables from the environment are ignored.
  swpin 2000
  out="$(_RES_MAX_SWPIN_RATE=99999 _RES_SWPIN_SAMPLE_S=60 _RES_MIN_AVAIL_KB=1 bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"swap-in rate 1000 pages/second (sample 2 seconds, threshold <= 512)"* ]]
  ok $? "the threshold and the sample distance cannot be changed through the env" "rc=$rc out=$out"
  swpin 8

  # 5-6. run: the exit code is passed on, the slot is released afterwards, the command does not inherit the lock fd.
  bash "$self" run release --label test -- sh -c 'exit 7' 2>/dev/null
  rc=$?
  [ "$rc" -eq 7 ] && free_slot release
  ok $? "run passes on the exit code of the command (7) and releases the slot" "rc=$rc"
  bash "$self" run release -- bash -c 'sleep 3 </dev/null >/dev/null 2>&1 & echo $! >"$1"' _ "$tmp/bg.pid"
  free_slot release
  ok $? "a background process left behind by the command of run does not hold the slot"
  kill "$(cat "$tmp/bg.pid")" 2>/dev/null

  # 7. While run is running: status names the holder, another attempt fails fast with code 3 and the name of the holder.
  bash "$self" run release --label "S99 test" -- bash -c ': >"$1"; while [ ! -e "$2" ]; do sleep 0.05; done' _ \
    "$tmp/run.started" "$tmp/run.stop" 2>/dev/null &
  bgpid=$!
  for _ in $(seq 100); do [ -e "$tmp/run.started" ] && break; sleep 0.05; done
  out="$(RES_LOCK_WAIT=0 bash "$self" run release -- true 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *'label "S99 test"'* ]] && [[ "$out" == *"Report to ORCH"* ]]
  ok $? "a second run for the exclusive release fails with code 3 and names the holder" "rc=$rc out=$out"
  out="$(bash "$self" status 2>&1)"
  [[ "$out" == *"release 1/1: held by pid"*"(run, label \"S99 test\""* ]] && [[ "$out" == *"oe 1/2: free"* ]]
  ok $? "status shows that slot release is held (mode run, label) and slot oe is free" "$out"
  : >"$tmp/run.stop"
  wait "$bgpid"
  free_slot release
  ok $? "slot release is free again after run ends"

  # 8-10. hold: capacity of oe is 2, classes are separate, release, idempotent token.
  tok="$(bash "$self" hold oe --label A 2>/dev/null)"
  tok2="$(bash "$self" hold oe --label B 2>/dev/null)"
  [[ "$tok" == oe-* ]] && [[ "$tok2" == oe-* ]] && [ "$tok" != "$tok2" ]
  ok $? "two holds of oe get different tokens" "tok=$tok tok2=$tok2"
  out="$(RES_LOCK_WAIT=1 bash "$self" hold oe --label C 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"all 2 slots of oe are held"* ]] && [[ "$out" == *'label "A"'* ]] &&
    [[ "$out" == *'label "B"'* ]]
  ok $? "a third hold of oe fails after RES_LOCK_WAIT with the list of holders" "rc=$rc out=$out"
  free_slot playwright
  ok $? "slot playwright is not affected by a full oe"
  bash "$self" release "$tok" 2>/dev/null
  rc=$?
  tok3="$(RES_LOCK_WAIT=0 bash "$self" hold oe --label C 2>/dev/null)"
  [ "$rc" -eq 0 ] && [[ "$tok3" == oe-* ]]
  ok $? "release frees one slot of oe for the next hold" "rc=$rc tok3=$tok3"
  out="$(bash "$self" release "$tok" 2>&1)"
  ok $? "release of a token that is already released is idempotent (code 0)" "$out"
  bash "$self" release "$tok2" 2>/dev/null && bash "$self" release "$tok3" 2>/dev/null
  free_slot oe
  ok $? "all slots of oe are free after release"

  # The hold caller is killed while waiting in the queue: its holder stops and does not take a slot that becomes free
  # later.
  tok="$(bash "$self" hold release --label hold 2>/dev/null)"
  RES_LOCK_WAIT=20 bash "$self" hold release --label orphan >/dev/null 2>&1 &
  bgpid=$!
  for _ in $(seq 50); do pid="$(pgrep -f "__holder release release-[^ ]* orphan ")" && break; sleep 0.1; done
  kill -9 "$bgpid" 2>/dev/null
  wait "$bgpid" 2>/dev/null
  for _ in $(seq 50); do kill -0 "${pid:-0}" 2>/dev/null || break; sleep 0.1; done
  [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null
  ok $? "the caller of hold dies in the queue: its holder stops too" "pid=$pid"
  bash "$self" release "$tok" 2>/dev/null
  sleep 0.5
  free_slot release && ! compgen -G "$RES_LOCK_DIR/hold-*" >/dev/null
  ok $? "the slot stays free and no state file is left behind" "$(ls "$RES_LOCK_DIR")"

  # 11. Waiting for a slot: hold release is held, run waits and gets it as soon as the slot is released.
  tok="$(bash "$self" hold release --label hold 2>/dev/null)"
  t0="$(date +%s.%N)"
  RES_LOCK_WAIT=20 bash "$self" run release -- true 2>"$tmp/wait.err" &
  bgpid=$!
  sleep 1
  bash "$self" release "$tok" 2>/dev/null
  wait "$bgpid"
  rc=$?
  t1="$(date +%s.%N)"
  [ "$rc" -eq 0 ] && grep -q "waiting for slot release" "$tmp/wait.err" &&
    awk -v a="$t0" -v b="$t1" 'BEGIN {exit !(b - a >= 0.9 && b - a < 15)}'
  ok $? "run waits for a held slot and succeeds after its release" "rc=$rc $(cat "$tmp/wait.err")"

  # 12-14. Memory: too little -> the command is not run; it recovers during the wait -> success.
  mem 2048 8192 4096
  rm -f "$tmp/ran"
  out="$(RES_LOCK_WAIT=1 bash "$self" run oe -- touch "$tmp/ran" 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [ ! -e "$tmp/ran" ] && [[ "$out" == *"memory threshold not met: MemAvailable 2048 MiB"* ]]
  ok $? "available too low: no slot of oe is given, the command is not run, the number is named" "rc=$rc out=$out"
  mem 8000 8192 1024
  swpin 4000
  out="$(RES_LOCK_WAIT=0 bash "$self" hold playwright 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"swap-in rate 2000 pages/second"* ]]
  ok $? "swap thrash (rate 2000/second): hold playwright is rejected with the rate" "rc=$rc out=$out"
  mem 8000 8192 0
  swpin 8
  out="$(RES_LOCK_WAIT=0 bash "$self" hold playwright 2>/dev/null)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == playwright-* ]] && bash "$self" release "$out" 2>/dev/null
  ok $? "full swap without thrash: hold playwright is granted" "rc=$rc out=$out"
  mem 2048 8192 4096
  RES_LOCK_WAIT=20 bash "$self" run oe -- touch "$tmp/ran" 2>/dev/null &
  bgpid=$!
  sleep 0.7
  mem 6000 8192 4096
  wait "$bgpid"
  rc=$?
  [ "$rc" -eq 0 ] && [ -e "$tmp/ran" ]
  ok $? "memory recovers during the wait: the slot is given and the command is run" "rc=$rc"

  # 15-16. The holder dies (SIGKILL) or its age is reached: the slot is released by itself.
  tok="$(bash "$self" hold release --label dead 2>/dev/null)"
  pid="$(sed -n 's/^pid=//p' "$RES_LOCK_DIR/res-release-1.info")"
  kill -9 "$pid" 2>/dev/null
  for _ in $(seq 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
  [ -n "$pid" ] && free_slot release
  ok $? "the holder of hold is killed with SIGKILL: slot release is free" "tok=$tok pid=$pid"
  out="$(bash "$self" release "$tok" 2>&1)"
  ok $? "release after the holder died is still code 0" "$out"
  tok="$(bash "$self" hold release --label age --max-seconds 1 2>/dev/null)"
  free_slot release && fail_now=1 || fail_now=0
  sleep 2
  free_slot release
  rc=$?
  [[ "$tok" == release-* ]] && [ "$fail_now" -eq 0 ] && [ "$rc" -eq 0 ]
  ok $? "hold --max-seconds 1: held, then released when the age is reached" "tok=$tok free_early=$fail_now rc=$rc"

  # 16a-16f. Heartbeat-bound holder (M6-D7): the slot stays as long as the heartbeat file is fresh and is released by
  # itself after the heartbeat stops, without waiting for the maximum age; `held` tells the two apart.
  printf run >"$tmp/alive"
  tok="$(bash "$self" hold release --label heartbeat --heartbeat-file "$tmp/alive" --heartbeat-max 3 2>/dev/null)"
  rc=0
  for _ in 1 2 3 4 5; do
    sleep 1
    touch "$tmp/alive"
    bash "$self" held "$tok" || rc=1
  done
  free_slot release && fail_now=1 || fail_now=0
  [[ "$tok" == release-* ]] && [ "$rc" -eq 0 ] && [ "$fail_now" -eq 0 ]
  ok $? "hold --heartbeat-file: the slot stays 5 s (> --heartbeat-max 3) while the file is touched" "tok=$tok rc=$rc"
  out="$(bash "$self" status 2>&1)"
  [[ "$out" == *"token $tok, heartbeat "[0-9]*" s ago)"* ]]
  ok $? "status shows the heartbeat age of the holder" "$out"
  t0=$SECONDS
  for _ in $(seq 100); do bash "$self" held "$tok" || break; sleep 0.1; done
  rc=$((SECONDS - t0))
  free_slot release && [ "$rc" -ge 2 ] && [ "$rc" -le 9 ]
  ok $? "the heartbeat stops: the slot is released after --heartbeat-max, not after 4 hours" "released after $rc s"
  bash "$self" release "$tok" 2>/dev/null
  ok $? "release after the heartbeat stopped is still code 0"
  touch "$tmp/alive"
  tok="$(bash "$self" hold release --heartbeat-file "$tmp/alive" 2>/dev/null)"
  bash "$self" held "$tok"
  rc=$?
  rm -f "$tmp/alive"
  for _ in $(seq 50); do bash "$self" held "$tok" || break; sleep 0.1; done
  [ "$rc" -eq 0 ] && ! bash "$self" held "$tok" && free_slot release
  ok $? "the heartbeat file disappears: the slot is released" "rc=$rc"
  printf run >"$tmp/alive"
  rc=0
  for args in "--heartbeat-file $tmp/missing" "--heartbeat-file alive" "--heartbeat-max 5" \
    "--heartbeat-file $tmp/alive --heartbeat-max 901" "--heartbeat-file $tmp/alive --heartbeat-max 0"; do
    # shellcheck disable=SC2086
    out="$(bash "$self" hold release $args 2>/dev/null)"
    [ $? -eq 2 ] || rc=1
    [ -z "$out" ] || bash "$self" release "$out" 2>/dev/null
  done
  [ "$rc" -eq 0 ] && free_slot release
  ok $? "heartbeat file missing/relative, --heartbeat-max without a file or outside 1-900: code 2"
  # Exact limit 900/901 s, the grace period since the slot was acquired, and the default 900 that reaches the holder (an
  # old heartbeat file does not release the slot at once: `hold` may wait up to 15 minutes for a slot).
  touch -d @1000000 "$tmp/old"
  out="$(bash -c 'source "$1"; f="$2"
    _res_heartbeat_ok "$f" 900 1000900 1 && ! _res_heartbeat_ok "$f" 900 1000901 1 &&
      _res_heartbeat_ok "$f" 900 1001800 1000900 && ! _res_heartbeat_ok "$f" 900 1001801 1000900 && echo exact' _ \
    "$self" "$tmp/old" 2>&1)"
  tok="$(bash "$self" hold release --heartbeat-file "$tmp/old" 2>/dev/null)"
  pid="$(sed -n 's/^pid=//p' "$RES_LOCK_DIR/res-release-1.info")"
  sleep 2.5
  bash "$self" held "$tok" && [ "$out" = exact ] && tr '\0' ' ' <"/proc/$pid/cmdline" | grep -q "$tmp/old 900 \$"
  ok $? "exact heartbeat limit 900 s (901 releases), counted at the earliest from the slot, default 900" "$out tok=$tok"
  bash "$self" release "$tok" 2>/dev/null

  # 17. source mode: the slot is held by the shell's fd, released by res_lock_release.
  out="$(bash -c '
    source "$1" || exit 9
    res_lock_acquire release "script" || exit 8
    RES_LOCK_WAIT=0 bash "$1" run release -- true 2>/dev/null && exit 7
    res_lock_acquire release "again" 2>/dev/null && exit 6
    res_lock_release release
    RES_LOCK_WAIT=0 bash "$1" run release -- true 2>/dev/null || exit 5
    echo finished
  ' _ "$self" 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [ "$out" = finished ]
  ok $? "source: res_lock_acquire holds the slot, a second one is refused, res_lock_release frees it" "rc=$rc out=$out"

  # 18. source mode in a `set -euo pipefail` script: slots full -> it still waits and then gives code 3 with a message,
  # instead of exiting in the middle of the function.
  tok="$(bash "$self" hold release --label full 2>/dev/null)"
  out="$(bash -c 'set -euo pipefail; source "$1"; RES_LOCK_WAIT=1 res_lock_acquire release script; echo acquired' _ \
    "$self" 2>&1)"
  rc=$?
  bash "$self" release "$tok" 2>/dev/null
  [ "$rc" -eq 3 ] && [[ "$out" == *"not acquired within 1 seconds"* ]] && [[ "$out" != *acquired$'\n'* ]]
  ok $? "source under set -e: waits, then code 3 with a message" "rc=$rc out=$out"

  # 19-24. Wrong usage: code 2.
  bash "$self" run gpu -- true 2>/dev/null
  [ $? -eq 2 ]
  ok $? "an unknown class is refused with code 2"
  bash "$self" run oe true 2>/dev/null
  [ $? -eq 2 ]
  ok $? "run without -- is refused with code 2"
  bash "$self" release "../../etc/x" 2>/dev/null
  [ $? -eq 2 ]
  ok $? "an invalid token is refused with code 2"
  RES_LOCK_WAIT=abc bash "$self" run oe -- true 2>/dev/null
  [ $? -eq 2 ]
  ok $? "a RES_LOCK_WAIT that is not a number is refused with code 2"
  bash "$self" hold oe --max-seconds 1h 2>/dev/null
  [ $? -eq 2 ]
  ok $? "a --max-seconds that is not an integer is refused with code 2"
  bash "$self" bogus 2>/dev/null
  [ $? -eq 2 ]
  ok $? "an unknown subcommand is refused with code 2"

  # 25. No holder is left and the default lock directory is not touched.
  [ -z "$(ls "$RES_LOCK_DIR" | grep '^hold-.*\.hold$')" ]
  ok $? "no .hold file is left" "$(ls "$RES_LOCK_DIR")"

  # The default lock directory belongs to the main clone, also from a worktree, from outside the repo, and inside a git
  # hook.
  git init -q "$tmp/repo"
  git -C "$tmp/repo" -c user.name=t -c user.email=t@localhost commit -q --allow-empty --no-verify --no-gpg-sign -m test
  git -C "$tmp/repo" worktree add -q --detach "$tmp/wt"
  mkdir -p "$tmp/repo/scripts" "$tmp/wt/scripts" "$tmp/nogit/scripts"
  for out in repo wt nogit; do cp "$self" "$tmp/$out/scripts/res-lock.sh"; done
  dir_of() { (cd / && env -u RES_LOCK_DIR "${@:2}" bash -c '. "$1"; _res_dir' _ "$tmp/$1/scripts/res-lock.sh"); }
  out="$(dir_of repo A=1)"; [ "$out" = "$tmp/repo/target/locks" ]; ok $? "lock directory from outside the repo" "$out"
  out="$(dir_of wt A=1)"; [ "$out" = "$tmp/repo/target/locks" ]; ok $? "lock directory of a worktree" "$out"
  out="$(dir_of wt GIT_DIR=.git GIT_WORK_TREE=.)"; [ "$out" = "$tmp/repo/target/locks" ]
  ok $? "lock directory inside a git hook" "$out"
  out="$(dir_of nogit A=1)"; [ "$out" = "$tmp/nogit/target/locks" ]; ok $? "lock directory without git" "$out"

  echo "res-lock --self-test: $pass passed, $fail failed"
  if [ "$fail" -eq 0 ]; then
    rm -rf "$tmp"
    return 0
  fi
  echo "test directory kept: $tmp"
  return 1
}

_res_main() {
  local sub="${1:-}"
  shift || true
  case "$sub" in
    run) _res_cmd_run "$@" ;;
    hold) _res_cmd_hold "$@" ;;
    release) _res_cmd_release "$@" ;;
    held) _res_cmd_held "$@" ;;
    status) _res_cmd_status ;;
    mem)
      _res_mem
      local rc=$?
      echo "res-lock: $_RES_MEM_MSG" >&2
      return "$rc"
      ;;
    __holder) _res_holder "$@" ;;
    --self-test) _res_self_test ;;
    -h | --help | help) _res_usage; return 0 ;;
    *) _res_usage ;;
  esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -u
  _res_main "$@"
  exit $?
fi
