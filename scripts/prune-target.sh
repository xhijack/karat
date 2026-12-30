#!/usr/bin/env bash
# Disk guard for target/. Free space is measured on the partition that holds target/ (K-M6-5): since /home moved to its
# own partition (18 Dec 2026), the free space of the root disk has nothing to do with target/ any more.
#
# Cargo 1.100 (build-dir layout) keeps one hash directory per compilation unit in target/debug/build/<crate>/<hash>/
# and never deletes stale hashes. The workspace crates (karat-*) get a new hash every time the dependency graph
# or their features change, so hundreds of directories can pile up in a day (12 GB on 7 Dec 2026).
#
#   scripts/prune-target.sh            prune only if free disk space < PRUNE_MIN_GB (default 6)
#   FORCE=1 scripts/prune-target.sh    prune now
#
# Steps: (1) delete target/debug/incremental (and target/ciopt/incremental if it exists); (2) for every
# target/{debug,ciopt}/build/karat-*/ keep the PRUNE_KEEP newest hashes (mtime), delete the rest; (3) if free space is
# still < PRUNE_HARD_GB (default 3) and no other cargo/rustc process runs, `cargo clean --profile ciopt` first (the O2b
# profile of scripts/ci.sh full, rebuilt in the background during the self-check; G2-fix-c), then
# `cargo clean --profile dev` if that is not enough (target/ci and other files in target/ stay). A unit that was deleted
# but is still in use is just compiled again.
set -euo pipefail
cd "$(dirname "$0")/.."

MIN_GB="${PRUNE_MIN_GB:-6}"
HARD_GB="${PRUNE_HARD_GB:-3}"
KEEP="${PRUNE_KEEP:-12}"
FORCE="${FORCE:-0}"

mkdir -p target
free_gb() { df -BG --output=avail target | tail -1 | tr -dc '0-9'; }

before="$(free_gb)"
if [ "$FORCE" != 1 ] && [ "$before" -ge "$MIN_GB" ]; then
  exit 0
fi

rm -rf target/debug/incremental target/ciopt/incremental

for prof in debug ciopt; do
  [ -d "target/$prof/build" ] || continue
  for d in "target/$prof/build"/karat-*/; do
    [ -d "$d" ] || continue
    # ls -t: newest first; drop everything after the first KEEP.
    ls -1t "$d" | tail -n +"$((KEEP + 1))" | while read -r h; do
      rm -rf "${d}${h}"
    done
  done
done

after="$(free_gb)"
if [ "$after" -lt "$HARD_GB" ]; then
  if pgrep -u "$(id -u)" -x cargo >/dev/null || pgrep -u "$(id -u)" -x rustc >/dev/null; then
    echo "prune-target: ${after} GB free < ${HARD_GB} GB, but another cargo/rustc is running; no cargo clean" >&2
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
echo "prune-target: free disk ${before} GB -> ${after} GB" >&2
