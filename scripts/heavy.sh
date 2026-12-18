#!/usr/bin/env bash
# Jalankan perintah berat (cargo build/test/clippy, make check, scripts/ci.sh, difftest, Playwright, karat serve/worker)
# di scope systemd --user terpisah dengan batas memori, supaya systemd-oomd membatasi atau membunuh perintah itu, bukan
# seluruh sesi pengguna (editor, agen). Perintah berat dari semua agen di clone ini juga dijalankan bergiliran lewat
# kunci bersama target/locks/heavy.lock (worktree target/wt-* memakai kunci clone utama).
#
# Pakai:  scripts/heavy.sh <perintah> [arg...]
#         HEAVY_NOLOCK=1 scripts/heavy.sh target/debug/karat serve ... &   # proses hidup lama: tanpa kunci giliran
# Variabel: HEAVY_HIGH (bawaan 7G), HEAVY_MAX (9G), HEAVY_LOCK_WAIT detik (5400), CARGO_BUILD_JOBS (bawaan 2).
# Tanpa systemd --user (CI kontainer, mesin lain) perintah dijalankan langsung dengan kunci giliran yang sama.
# Panggilan bersarang (HEAVY_HELD=1 dari pemanggil luar) langsung exec tanpa kunci dan scope baru.
set -euo pipefail
[ "$#" -ge 1 ] || { echo "pakai: heavy.sh <perintah> [arg...]" >&2; exit 2; }
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
if [ "${HEAVY_HELD:-}" = 1 ]; then
  exec "$@"
fi
if [ "${HEAVY_NOLOCK:-}" != 1 ]; then
  common="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
  if [ -n "$common" ]; then
    lockdir="$(dirname "$common")/target/locks"
  else
    lockdir="${TMPDIR:-/tmp}"
  fi
  mkdir -p "$lockdir"
  lock="$lockdir/heavy.lock"
  exec 9>>"$lock"
  if ! flock -n 9; then
    echo "heavy.sh: menunggu giliran; pemegang kunci $lock: $(cat "$lock.owner" 2>/dev/null || echo '?')" >&2
    if ! flock -w "${HEAVY_LOCK_WAIT:-5400}" 9; then
      echo "heavy.sh: PERINGATAN: kunci tidak didapat dalam ${HEAVY_LOCK_WAIT:-5400} dtk; jalan tanpa giliran" >&2
    fi
  fi
  printf 'pid %s sejak %s: %s\n' "$$" "$(date '+%F %T')" "$*" >"$lock.owner" 2>/dev/null || true
fi
export HEAVY_HELD=1
if command -v systemd-run >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; then
  exec systemd-run --user --scope --quiet --collect \
    -p MemoryHigh="${HEAVY_HIGH:-7G}" -p MemoryMax="${HEAVY_MAX:-9G}" -- "$@"
fi
exec "$@"
