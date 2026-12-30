#!/usr/bin/env bash
# Build the Desk files of the pinned Frappe with Node alone: no bench, no Python, no database, no Redis.
#
#   scripts/build-desk-bundle.sh <output>            # needs Node 24 or newer, Yarn 1, git, rsync, and bc
#   scripts/build-desk-bundle.sh --docker <output>   # Node and Yarn come from the image node:24
#
# <output> is the KARAT_DESK_BUNDLE artifact, the same as that of `scripts/vendor-upstream.sh --desk-bundle`, without
# the translation catalogues (assets/locale), which Karat does not read.
#
# The steps are those of `bench build --app frappe` (frappe/commands/utils.py:build) in the same order:
# frappe/bundler.py:bundle, build_framework_islands, and build_page_islands (the `after_app_build` hook).
#
# The files have the same content as those of a bench. Only the hash in the name of a bundle with CSS differs from build to
# build, in a bench too: its source map names a random temporary directory (@frappe/esbuild-plugin-postcss2).
#
# FRAPPE_REPO  where to fetch Frappe from (default: GitHub); the commit is always the one in UPSTREAM.md
# BUILD_DIR    working directory, about 5 GB (default: target/desk-build); this script never deletes it
# DOCKER_ARGS  extra arguments for `docker run`, for example a memory limit
set -euo pipefail
from=$PWD
cd "$(dirname "$0")/.."

die() { echo "build-desk-bundle: $*" >&2; exit 1; }

# The Node part. It runs in the bench-like directory $1, on this machine or in the container.
node_steps() {
  local bench=$1 app=$1/apps/frappe
  [ "$(node -p 'process.versions.node.split(".")[0]')" -ge 24 ] || die "Node 24 or newer is needed, this is $(node -v)"
  case $(yarn --version) in 1.*) ;; *) die "Yarn 1 is needed: npm install -g yarn" ;; esac
  export NODE_OPTIONS=${NODE_OPTIONS:---max_old_space_size=4096} CI=1
  cd "$app"
  yarn install --frozen-lockfile --non-interactive
  # bundler.py:make_asset_dirs. Relative links, because the container sees the directory under another path.
  ln -sfn ../../apps/frappe/frappe/public "$bench/sites/assets/frappe"
  ln -sfn ../../node_modules "$app/frappe/public/node_modules"
  yarn run production --apps frappe --run-build-command
  node ui/vite/island/build-framework.js --production
  node ui/vite/island/build-pages.js --production
}

if [ "${1:-}" = --node-steps ]; then node_steps "$2"; exit; fi

docker=
if [ "${1:-}" = --docker ]; then docker=1; shift; fi
[ $# -eq 1 ] || die "usage: scripts/build-desk-bundle.sh [--docker] <output>"
out=$1
[[ $out = /* ]] || out=$from/$out # relative to the directory of the caller
[ ! -e "$out" ] || die "$out already exists"
need=(git rsync bc sha256sum)
if [ -n "$docker" ]; then need+=(docker); else need+=(node yarn); fi
for tool in "${need[@]}"; do command -v "$tool" >/dev/null || die "$tool is not installed"; done

read -r tag sha < <(sed -n 's/^| frappe | `\([^`]*\)` | `\([0-9a-f]*\)` |$/\1 \2/p' UPSTREAM.md) || die "UPSTREAM.md has no frappe line"
bench=${BUILD_DIR:-target/desk-build}
mkdir -p "$bench"
bench=$(cd "$bench" && pwd -P)

app=$bench/apps/frappe
if [ "$(git -C "$app" rev-parse HEAD 2>/dev/null)" != "$sha" ]; then
  [ ! -e "$app" ] || die "$app is not at $tag; use an empty BUILD_DIR"
  echo "== Frappe $tag ($sha)"
  mkdir -p "$app"
  git -C "$app" init --quiet
  git -C "$app" fetch --quiet --depth 1 "${FRAPPE_REPO:-https://github.com/frappe/frappe}" "$sha"
  git -C "$app" -c advice.detachedHead=false checkout --quiet FETCH_HEAD
fi
mkdir -p "$bench/sites/assets"
echo frappe >"$bench/sites/apps.txt"
# studio/frontend reads socketio_port at build time.
echo '{"socketio_port": 9000}' >"$bench/sites/common_site_config.json"

echo "== build"
if [ -n "$docker" ]; then
  inside=/home/frappe/frappe-bench # the path in Frappe's own images
  # shellcheck disable=SC2086
  docker run --rm --init --user "$(id -u):$(id -g)" -e HOME=$inside -v "$bench:$inside" \
    -v "$PWD/scripts/build-desk-bundle.sh:/build-desk-bundle.sh:ro" ${DOCKER_ARGS:-} \
    node:24 bash /build-desk-bundle.sh --node-steps $inside
else
  bash "$PWD/scripts/build-desk-bundle.sh" --node-steps "$bench"
fi

echo "== bundle"
scripts/vendor-upstream.sh --desk-bundle "$bench/sites/assets" "$out"
