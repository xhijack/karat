#!/usr/bin/env bash
# M6 acceptance 5 (FR-CLI-6, FR-CLI-7; docs/m6/plan.md 2.1 item 5): a project from `karat new` and an app from
# `karat new-app` build outside the repo, then `karat install-app` enables the app on a site. No OE slot; of the live
# oracle only the MariaDB server is used.
#
#   scripts/m6-acceptance5.sh [--ci]
#
# --ci   DB karat_citest_m6a5 (the `scaffold` lane of scripts/ci.sh). Without --ci, SCAFFOLD_DB is required (the DB of
#        the stage, e.g. karat_m6s20). The server uses a free port chosen by the kernel. Its work directory is always
#        <parent>/karat-a5-ci, held by one run through a file lock and emptied at the start, so leftovers of a run that
#        died from SIGKILL do not pile up.
#
# The project uses Karat from a Git clone at HEAD, so uncommitted changes are not tested, and it cannot see `reference/`
# and `var/`. Steps:
#  1. `karat new demo-proj`, rejected if repeated; `karat new-app demo_app` is registered in Cargo.toml and src/main.rs,
#     and becomes a workspace member. `cargo fmt --check` is clean.
#  2. `cargo vendor` with the same dependency versions as the Cargo.lock of this repo, then a release build with
#     `--offline --locked` and the Desk bundle. Without KARAT_DESK_BUNDLE the build stops and names that variable.
#  3. The project binary, run in its directory without KARAT_SITES, KARAT_APPS, and KARAT_ASSETS: `new-site`, `serve`,
#     the app's method is refused, `install-app`, `list-apps`, then the app's method, its DocType list, and the Desk
#     assets are answered with 200, and a new document is saved: a site that is behind its binary (FR-CLI-12) can only
#     be read.
# The DB, its user, the keys in Karat's Redis, and the work directory are removed at the end, also on failure;
# SCAFFOLD_KEEP=1 keeps them (with --ci until the next run).
#
# Env: M6_LOG_DIR (default target/m6-acceptance5/<time>), KARAT_NO_BUILD=1 (use the existing binary), KARAT_BIN (default
# target/debug/karat; only for step 1), KARAT_DESK_BUNDLE (default: made from var/assets), SCAFFOLD_WORK (parent of the
# work directory, ±0.5 GB, default ~/.cache), SCAFFOLD_TARGET_DIR (Cargo target of the project; default in the work
# directory. One that you name yourself is not deleted), KARAT_CIOPT_JOBS (cargo jobs, default 2). The script stops
# before building if the disk of the target or work directory would drop below 15 GB (M6-D24).
# Last output `acceptance-m6:5<TAB>m6-acceptance5<TAB><ok|FAILED><TAB><metric>` (scripts/ci-acceptance-map-m6.tsv).
# Exit 0 = passed, 1 = failed, 2 = wrong usage or missing prerequisite.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "m6-acceptance5: $*" >&2
  exit 2
}
case "${1:-}" in
  --ci) db=karat_citest_m6a5 ;;
  '')
    db="${SCAFFOLD_DB:-}"
    [[ "$db" =~ ^karat_m6[sgrv][0-9]{2}$ ]] || die "invalid SCAFFOLD_DB: '$db' (karat_m6<s|g|r|v>NN), or --ci"
    ;;
  *) die "usage: scripts/m6-acceptance5.sh [--ci]" ;;
esac
site=demo.localhost
karat="$(realpath -m "${KARAT_BIN:-target/debug/karat}")"
log="${M6_LOG_DIR:-target/m6-acceptance5/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$log"
log="$(realpath "$log")"
parent="${SCAFFOLD_WORK:-$HOME/.cache}"
mkdir -p "$parent"

[ -x /usr/bin/time ] || die "/usr/bin/time (GNU time) does not exist"
[ -n "${KARAT_DESK_BUNDLE:-}" ] || [ -f var/assets/assets.json ] || die "var/assets does not exist: make karat-env"
oracle_running || die "the oracle is not running (MariaDB 127.0.0.1:$ORACLE_DB_PORT is needed): make oracle-up"
[ "${KARAT_NO_BUILD:-0}" = 1 ] || cargo build -q -p karat-cli
[ -x "$karat" ] || die "$karat does not exist"
ensure_karat_redis || die "the Karat Redis is not available"

# drop_db: the DB and all users with the same name (`new-site` creates `<db>`@<host of the root connection>).
drop_db() {
  local users
  users="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP USER IF EXISTS ''', User, '''@''', Host, ''';')
    FROM mysql.user WHERE User = '$db'")" || return 1
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`; $users"
}
if [ "${1:-}" = --ci ]; then
  work="$parent/karat-a5-ci"
  exec {work_fd}>"$work.lock"
  flock -n "$work_fd" || die "$work is in use by another run (lock $work.lock)"
  rm -rf "$work"
  mkdir "$work"
else
  work="$(mktemp -d "$parent/karat-a5.XXXXXX")"
fi
work="$(realpath "$work")"
proj="$work/demo-proj"
target="$(realpath -m "${SCAFFOLD_TARGET_DIR:-$work/target}")"
bin="$target/release/karat"
result=FAILED
metric="stopped before the end (log $log)"
# shellcheck disable=SC2317 # called by the trap
cleanup() {
  local rc=$?
  set +e
  stop_karat
  if [ "${SCAFFOLD_KEEP:-0}" = 1 ]; then
    echo "SCAFFOLD_KEEP=1: DB $db and $work are kept"
  else
    drop_db
    flush_karat_redis "$db" >/dev/null
    rm -rf "$work"
  fi
  printf 'acceptance-m6:5\tm6-acceptance5\t%s\t%s\n' "$result" "$metric"
  [ "$result" = ok ] || [ "$rc" != 0 ] || rc=1
  exit "$rc"
}
trap cleanup EXIT
fail=0
failed() {
  echo "FAILED: $*"
  fail=1
}
# stop MESSAGE FILE: the next steps mean nothing without this step.
stop() {
  tail -n 30 "$2"
  metric="$1 (log $log)"
  exit 1
}
start=$SECONDS

# --- 1. karat new, karat new-app ----------------------------------------------------------------------------------
rev="$(git rev-parse HEAD)"
[ -z "$(git status --porcelain --untracked-files=no)" ] || echo "note: uncommitted changes are not tested"
git init -q --bare -b main "$work/karat.git"
git -C "$work/karat.git" fetch -q "$PWD" HEAD:refs/heads/main
new=("$karat" new demo-proj --karat-git "file://$work/karat.git" --karat-rev "$rev")
(cd "$work" && "${new[@]}") >"$log/new.log" 2>&1 || stop "karat new failed" "$log/new.log"
sums() { (cd "$proj" && find . -type f -print0 | sort -z | xargs -0 sha256sum); }
sums >"$work/before"
rc=0
(cd "$work" && "${new[@]}") >"$log/new-again.log" 2>&1 || rc=$?
[ "$rc" = 2 ] && sums | cmp -s "$work/before" - || failed "second karat new: code $rc, or the project changed"
(cd "$proj" && "$karat" new-app demo_app) >"$log/new-app.log" 2>&1 || stop "karat new-app failed" "$log/new-app.log"
cat "$log/new.log" "$log/new-app.log"

# Cargo of the project: without the user's ~/.cargo/git, which would keep this temporary clone forever.
real_cargo_home="${CARGO_HOME:-$HOME/.cargo}"
mkdir -p "$real_cargo_home/registry" "$work/cargo-home"
ln -s "$(realpath "$real_cargo_home/registry")" "$work/cargo-home/registry"
jobs="${KARAT_CIOPT_JOBS:-2}"
# in_proj [VAR=value...] COMMAND...: in the project directory, with the environment of a new user.
user=(env -C "$proj" -u KARAT_SITES -u KARAT_APPS -u KARAT_ASSETS -u KARAT_DESK_BUNDLE -u KARAT_UPSTREAM_DIR
  CARGO_HOME="$work/cargo-home" CARGO_TARGET_DIR="$target" CARGO_BUILD_JOBS="$jobs")
in_proj() { "${user[@]}" "$@"; }
members="$(in_proj cargo metadata --no-deps --offline --format-version=1 |
  python3 -I -c 'import json, sys; print(*sorted(p["name"] for p in json.load(sys.stdin)["packages"]))')"
[ "$members" = "demo-proj demo_app" ] || failed "workspace members: '$members'"
grep -qx ' *&demo_app::App,' "$proj/src/main.rs" || failed "demo_app is not registered in src/main.rs"
in_proj cargo fmt --all --check || failed "cargo fmt --check on the new project"

# --- 2. vendor and build ------------------------------------------------------------------------------------------
mkdir "$proj/.cargo"
in_proj cargo vendor >"$proj/.cargo/config.toml" 2>"$log/vendor.log" || stop "cargo vendor failed" "$log/vendor.log"
# The Cargo.lock template is useful only if Cargo does not choose other versions.
crates() {
  python3 -I - "$1" <<'PY'
import re, sys
for block in open(sys.argv[1]).read().split("[[package]]")[1:]:
    field = dict(re.findall(r'^(\w+) = "(.*)"$', block, re.M))
    if field.get("source", "").startswith("registry+"):
        print(field["name"], field["version"])
PY
}
crates Cargo.lock | sort >"$work/lock-repo"
crates "$proj/Cargo.lock" | sort >"$work/lock-project"
new_versions="$(comm -13 "$work/lock-repo" "$work/lock-project" | paste -sd,)"
[ -z "$new_versions" ] ||
  failed "project dependency versions that are not in the Cargo.lock of the repo: $new_versions"

bundle="${KARAT_DESK_BUNDLE:-}"
if [ -z "$bundle" ]; then
  bundle="$work/desk-bundle"
  scripts/vendor-upstream.sh --desk-bundle var/assets "$bundle"
fi
bundle="$(realpath "$bundle")"
# M6-D24: DISK_MIN_GB must be left after the build. The release target of the project is assumed to be at most
# SCAFFOLD_TARGET_GB. Both are in harness.sh, because the early guard of ci.sh full checks the same condition.
mkdir -p "$target"
free_gb() { df -P -B1G -- "$1" | awk 'NR == 2 { print $4 }'; }
needed=$((DISK_MIN_GB + SCAFFOLD_TARGET_GB))
if [ "$(free_gb "$target")" -lt "$needed" ] || [ "$(free_gb "$work")" -lt "$DISK_MIN_GB" ]; then
  metric="not built: needs $needed GB free for $target ($(free_gb "$target") GB)"
  metric+=" and $DISK_MIN_GB GB for $work ($(free_gb "$work") GB)"
  echo "$metric" >&2
  exit 2
fi
echo "cargo build --release ($jobs jobs, target $target)"
t0=$SECONDS
in_proj KARAT_DESK_BUNDLE="$bundle" /usr/bin/time -f '%M' -o "$work/rss" nice -n 19 \
  cargo build --release --offline --locked >"$log/build.log" 2>&1 || stop "project build failed" "$log/build.log"
build=$((SECONDS - t0))
# GNU time: the largest RSS of one process (rustc or the linker), not the sum of concurrent processes.
rss=$(($(tail -n 1 "$work/rss") / 1024))
size=$(($(stat -c %s "$bin") / 1000000))
target_mb=$(du -sm "$target" | cut -f1)
echo "build $build s, RSS of the largest process $rss MiB, binary $size MB, target $target_mb MiB"

# --- 3. site and app ----------------------------------------------------------------------------------------------
drop_db
flush_karat_redis "$db" >/dev/null
python3 -I - "$proj/sites/common_site_config.json" "$ORACLE_DB_PORT" <<'PY'
import json, sys
path, port = sys.argv[1:]
conf = json.load(open(path))
ours = {"db_host": "127.0.0.1", "db_port": int(port), "redis_cache": "redis://127.0.0.1:6320",
        "redis_queue": "redis://127.0.0.1:6320"}
if conf.keys() != ours.keys():
    sys.exit(f"the content of the common_site_config.json template changed: {sorted(conf)}")
json.dump(ours, open(path, "w"))
PY
admin_pw="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
in_proj "$bin" new-site "$site" --set-default --db-name "$db" --db-root-password "$ORACLE_DB_ROOT_PASSWORD" \
  --admin-password "$admin_pw" --mariadb-user-host-login-scope % </dev/null >"$log/new-site.log" 2>&1 ||
  stop "karat new-site failed" "$log/new-site.log"
[ -f "$proj/sites/$site/site_config.json" ] || failed "the site was not created in the sites/ of the project"
rc=0
in_proj KARAT_SITES="$work/empty" "$bin" --site "$site" list-apps >"$log/sites-other.log" 2>&1 || rc=$?
[ "$rc" != 0 ] || failed "KARAT_SITES does not win over the sites/ of the project"

"${user[@]}" RUST_LOG=info KARAT_BIND=127.0.0.1:0 "$bin" serve >"$log/serve.log" 2>&1 &
KARAT_PID=$!
addr=
for _ in $(seq 1 120); do
  addr="$(sed -n 's/.*"message":"karat serve","addr":"\([^"]*\)".*/\1/p' "$log/serve.log" | head -n 1)"
  [ -z "$addr" ] || break
  sleep 0.25
done
[ -n "$addr" ] && wait_ping "http://$addr" "$site" || stop "karat serve is not ready" "$log/serve.log"
# get NAME PATH ARG...: the response body to $work/NAME; prints the HTTP code.
get() {
  local name="$1" path="$2"
  shift 2
  curl -sS -m 60 -b "$work/jar" -c "$work/jar" -H "Host: $site" -o "$work/$name" -w '%{http_code}' "$@" "http://$addr$path"
}
code="$(printf 'usr=Administrator&pwd=%s' "$admin_pw" | get login /api/method/login --data-binary @-)"
[ "$code" = 200 ] || failed "login Administrator: $code $(head -c 300 "$work/login")"

hello='/api/method/demo_app.api.hello?name=Karat'
code="$(get before-install "$hello")"
[ "$code" != 200 ] && grep -q 'App demo_app is not installed' "$work/before-install" ||
  failed "app method before install-app: $code $(head -c 300 "$work/before-install")"
in_proj "$bin" --site "$site" install-app demo_app </dev/null >"$log/install-app.log" 2>&1 ||
  stop "karat install-app failed" "$log/install-app.log"
in_proj "$bin" --site "$site" list-apps >"$log/list-apps.log" 2>"$log/list-apps.err" || failed "karat list-apps"
grep -q '^demo_app  *0\.1\.0' "$log/list-apps.log" ||
  failed "list-apps without demo_app 0.1.0: $(cat "$log/list-apps.log")"

code="$(get hello "$hello")"
[ "$code" = 200 ] && grep -q '"message": *"Hello, Karat"' "$work/hello" ||
  failed "app method: $code $(head -c 300 "$work/hello")"
code="$(get list '/api/resource/Demo%20App%20Note')"
[ "$code" = 200 ] && grep -q '"data": *\[\]' "$work/list" ||
  failed "app DocType list: $code $(head -c 300 "$work/list")"
code="$(get create '/api/resource/Demo%20App%20Note' -H 'Content-Type: application/json' --data '{"title": "Satu"}')"
[ "$code" = 200 ] && grep -q '"title": *"Satu"' "$work/create" ||
  failed "new document: $code $(head -c 300 "$work/create") $(grep -m 1 'site held' "$log/serve.log")"
asset="$(python3 -I -c 'import json, sys; print(json.load(sys.stdin)["desk.bundle.js"])' <"$bundle/assets/assets.json")"
code="$(get desk.js "$asset")"
[ "$code" = 200 ] && cmp -s "$work/desk.js" "$bundle$asset" ||
  failed "$asset: $code, or its content differs from the bundle"
stop_karat

# After a successful build, so that the build time above stays a cold build time.
rc=0
in_proj cargo build --release --offline --locked >"$log/without-bundle.log" 2>&1 || rc=$?
[ "$rc" != 0 ] && grep -q 'KARAT_DESK_BUNDLE=' "$log/without-bundle.log" ||
  failed "build without KARAT_DESK_BUNDLE: code $rc, or its message does not name that variable"

metric="project and app built in $build s ($jobs jobs, RSS of the largest process $rss MiB, binary $size MB,"
metric+=" target $target_mb MiB), app active after install-app, total $((SECONDS - start)) s"
[ "$fail" = 0 ] || exit 1
result=ok
