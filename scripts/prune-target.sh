#!/usr/bin/env bash
# Penjaga disk untuk target/ (disk root server dev dipakai bersama layanan produksi).
#
# Cargo 1.100 (layout build-dir) menyimpan satu direktori hash per unit kompilasi di target/debug/build/<crate>/<hash>/
# dan tidak pernah menghapus hash basi. Crate workspace (karat-*) mendapat hash baru setiap kali graf dependency
# atau fiturnya berubah, sehingga dalam sehari bisa menumpuk ratusan direktori (12 GB pada 7 Des 2026).
#
#   scripts/prune-target.sh            pangkas hanya bila sisa disk < PRUNE_MIN_GB (default 6)
#   FORCE=1 scripts/prune-target.sh    pangkas sekarang
#
# Langkah: (1) hapus target/debug/incremental (dan target/ciopt/incremental bila ada); (2) untuk setiap
# target/{debug,ciopt}/build/karat-*/ simpan PRUNE_KEEP hash terbaru (mtime), hapus sisanya; (3) bila sisa masih <
# PRUNE_HARD_GB (default 3) dan tidak ada proses cargo/rustc lain, `cargo clean --profile ciopt` lebih dulu (profil O2b
# scripts/ci.sh full, dibangun ulang di latar selama self-check; G2-fix-c), lalu `cargo clean --profile dev` bila masih
# kurang (target/ci dan berkas lain di target/ tetap). Unit yang terhapus tetapi masih dipakai cukup dikompilasi ulang.
set -euo pipefail
cd "$(dirname "$0")/.."

MIN_GB="${PRUNE_MIN_GB:-6}"
HARD_GB="${PRUNE_HARD_GB:-3}"
KEEP="${PRUNE_KEEP:-12}"
FORCE="${FORCE:-0}"

free_gb() { df -BG --output=avail / | tail -1 | tr -dc '0-9'; }

before="$(free_gb)"
if [ "$FORCE" != 1 ] && [ "$before" -ge "$MIN_GB" ]; then
  exit 0
fi

rm -rf target/debug/incremental target/ciopt/incremental

for prof in debug ciopt; do
  [ -d "target/$prof/build" ] || continue
  for d in "target/$prof/build"/karat-*/; do
    [ -d "$d" ] || continue
    # ls -t: terbaru dulu; buang semua setelah KEEP pertama.
    ls -1t "$d" | tail -n +"$((KEEP + 1))" | while read -r h; do
      rm -rf "${d}${h}"
    done
  done
done

after="$(free_gb)"
if [ "$after" -lt "$HARD_GB" ]; then
  if pgrep -u "$(id -u)" -x cargo >/dev/null || pgrep -u "$(id -u)" -x rustc >/dev/null; then
    echo "prune-target: sisa ${after} GB < ${HARD_GB} GB, tetapi cargo/rustc lain sedang jalan; tidak cargo clean" >&2
  else
    if [ -d target/ciopt ]; then
      PATH="$HOME/.cargo/bin:$PATH" cargo clean --profile ciopt >/dev/null 2>&1 || true
      after="$(free_gb)"
    fi
    if [ "$after" -lt "$HARD_GB" ]; then
      PATH="$HOME/.cargo/bin:$PATH" cargo clean --profile dev >/dev/null 2>&1 || true
      after="$(free_gb)"
    fi
  fi
fi
echo "prune-target: sisa disk ${before} GB -> ${after} GB" >&2
