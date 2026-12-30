#!/usr/bin/env bash
# The `karat` release binary with embedded Desk assets (feature `desk-bundle`, FR-CLI-15) for M6 acceptance 1: the last
# line of stdout is its path.
#
#   scripts/probe/bundle.sh
#
# The bundle artifact is made once per tag from var/assets (scripts/karat-env.sh) in target/desk-bundle/<tag>, together
# with PROVENANCE.tsv, and is matched against var/assets again every time. Its binary is copied to
# target/desk-bundle/karat, so that a `target/release/karat` built without that feature is not mistaken for it.
#
# Env:
#   KARAT_BUNDLE_BIN  use this binary as it is (dropped by scripts/ci.sh)
#   M6_BUNDLE_RC      (scripts/ci.sh) do not build: wait for the result of the `build` step in this file
#   KARAT_CIOPT_JOBS  number of cargo jobs (default 2)
# Exit 0 = binary ready, 1 = build failed, 2 = missing prerequisite.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"
out=target/desk-bundle

die() {
  echo "bundle: $*" >&2
  exit 2
}
if [ -n "${KARAT_BUNDLE_BIN:-}" ]; then
  [ -x "$KARAT_BUNDLE_BIN" ] || die "KARAT_BUNDLE_BIN $KARAT_BUNDLE_BIN does not exist"
  realpath "$KARAT_BUNDLE_BIN"
  exit 0
fi
if [ -n "${M6_BUNDLE_RC:-}" ]; then
  until [ -s "$M6_BUNDLE_RC" ]; do
    if [ -e "$(dirname "$M6_BUNDLE_RC")/build.done" ] && [ ! -s "$M6_BUNDLE_RC" ]; then
      echo "bundle: the build step ended without a bundled binary" >&2
      exit 1
    fi
    sleep 1
  done
  [ "$(cat "$M6_BUNDLE_RC")" = 0 ] || { echo "bundle: the build of the bundled binary failed" >&2; exit 1; }
  realpath "$out/karat"
  exit 0
fi

[ -f var/assets/assets.json ] && [ -f var/.assets-tag ] ||
  die "var/assets does not exist: make upstream (Frappe source), make oracle-up, then make karat-env"
dir="$PWD/$out/$(tr -c 'A-Za-z0-9.+-' _ <var/.assets-tag | sed 's/_*$//')"
if [ ! -d "$dir" ]; then
  rm -rf "$dir.tmp"
  mkdir -p "$out"
  scripts/vendor-upstream.sh --desk-bundle var/assets "$dir.tmp"
  python3 -I scripts/gen-notices.py --provenance "$dir.tmp"
  mv "$dir.tmp" "$dir"
fi
(cd var/assets && sha256sum --quiet --strict -c "$dir/MANIFEST.sha256") ||
  die "$dir is not from the current var/assets: remove that directory and run again"
KARAT_DESK_BUNDLE="$dir" nice -n 19 cargo build -q --release -j "${KARAT_CIOPT_JOBS:-2}" -p karat-cli \
  --features desk-bundle >&2 || exit 1
cp "${CARGO_TARGET_DIR:-target}/release/karat" "$out/karat.tmp"
mv "$out/karat.tmp" "$out/karat"
realpath "$out/karat"
