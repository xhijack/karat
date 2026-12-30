#!/usr/bin/env bash
# M6 acceptance 6 (SPEC.md:575; docs/m6/plan.md 2.1 item 6): a new binary that brings one patch and one new field is
# installed, then `karat migrate --all-sites` completes two sites without data loss. Nothing of the live oracle except
# its MariaDB server. Failure variants: crates/karat-cli/tests/release.rs.
#
#   scripts/m6-acceptance6.sh [--ci | --build]
#
# --ci     DBs karat_citest_a6a and karat_citest_a6b (the `release` lane of scripts/ci.sh). Without arguments, A6_DB is
#          required (the DB prefix of the stage, e.g. karat_m6s18): <prefix>_a6a and <prefix>_a6b. Karat uses a free
#          port chosen by the kernel.
# --build  only build both binaries (stage_release of scripts/ci.sh, before `--ci` with KARAT_NO_BUILD=1).
#
# The two binaries are examples/karat_release_probe versions 0.1.0 and 0.2.0 (feature `release-v2`). Steps:
#  1. v1: `new-site` and `install-app` on two sites, then data over HTTP: 24 Probe Note with children, one submitted,
#     one attachment, ToDo, Comment, and a User with roles. Administrator opens Desk, so its `last_known_versions` is
#     that of v1.
#  2. v1 stops; record the row count and CHECKSUM of every table, the content of the probe tables, the settings
#     (Singles), the roles of every user, and the site files.
#  3. v2 `serve`: both sites are held (GET 200, POST 503 InReadOnlyMode, scheduler off), also in Desk
#     (e2e/tests/desk-maintenance.spec.ts).
#  4. v2 `migrate --all-sites`: exit 0, one new backup per site, and the patch runs on both.
#  5. The second recording is compared with the first one (compare below), then the same server serves both sites
#     without a restart: /desk 200 with the session from v1, scheduler active, and POST 200.
#  6. The second `migrate --all-sites` runs no patch at all; its duration is recorded.
# The DBs, their users, the keys in Karat's Redis, and the work directory are removed at the end, also on failure;
# A6_KEEP=1 keeps them.
#
# Env: M6_LOG_DIR (default target/m6-acceptance6/<time>), KARAT_NO_BUILD=1 (use the existing binaries), A6_V1 and A6_V2
# (default <target>/debug/karat-release-v1 and -v2), A6_E2E=0 (without Playwright; the result is not proof of
# acceptance). Playwright report: release.json in the parent of M6_LOG_DIR, that is the <logdir>/<step>.json read by
# `ci-stats.py acceptance-m6`.
# Last output `acceptance-m6:6<TAB>m6-acceptance6<TAB><ok|FAILED><TAB><metric>` (scripts/ci-acceptance-map-m6.tsv).
# Exit 0 = passed, 1 = failed, 2 = wrong usage or missing prerequisite.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "m6-acceptance6: $*" >&2
  exit 2
}
target="${CARGO_TARGET_DIR:-target}/debug"
v1="${A6_V1:-$target/karat-release-v1}"
v2="${A6_V2:-$target/karat-release-v2}"
# Both versions have the same name in target/, so each one is copied before the next one is built.
build() {
  cargo build -q -p karat_release_probe
  cp -f "$target/karat-release-probe" "$v1"
  cargo build -q -p karat_release_probe --features release-v2
  cp -f "$target/karat-release-probe" "$v2"
}
case "${1:-}" in
  --ci) base=karat_citest ;;
  --build)
    build
    exit 0
    ;;
  '')
    base="${A6_DB:-}"
    [[ "$base" =~ ^karat_m6(s|g|r|v)[0-9]{2}$ ]] || die "invalid A6_DB: '$base' (karat_m6<s|g|r|v>NN), or --ci"
    ;;
  *) die "usage: scripts/m6-acceptance6.sh [--ci | --build]" ;;
esac
sites=(one.localhost two.localhost)
declare -A db=([one.localhost]="${base}_a6a" [two.localhost]="${base}_a6b")
patch=karat_release_probe.patches.v0_2.fill_priority
root_pw="$ORACLE_DB_ROOT_PASSWORD"
log="${M6_LOG_DIR:-target/m6-acceptance6/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$log"
log="$(cd "$log" && pwd)"

oracle_running || die "the oracle is not running (MariaDB 127.0.0.1:$ORACLE_DB_PORT is needed): make oracle-up"
[ "${KARAT_NO_BUILD:-0}" = 1 ] || build
[ -x "$v1" ] && [ -x "$v2" ] || die "$v1 or $v2 does not exist (scripts/m6-acceptance6.sh --build)"
ensure_karat_redis || die "the Karat Redis is not available"

# drop_dbs: both DBs and all users with the same name (`new-site` creates `<db>`@<host of the root connection>).
drop_dbs() {
  local d users
  for d in "${db[@]}"; do
    users="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP USER IF EXISTS ''', User, '''@''', Host, ''';')
      FROM mysql.user WHERE User = '$d'")" || return 1
    _mariadb_root -e "DROP DATABASE IF EXISTS \`$d\`; $users" || return 1
  done
}
flush_dbs() {
  local d
  for d in "${db[@]}"; do flush_karat_redis "$d" >/dev/null; done
}
work="$(mktemp -d "${TMPDIR:-/tmp}/karat-a6.XXXXXX")"
result=FAILED
metric="stopped before the end (log $log)"
# shellcheck disable=SC2317 # called by the trap
cleanup() {
  local rc=$?
  set +e
  stop_karat
  if [ "${A6_KEEP:-0}" = 1 ]; then
    echo "A6_KEEP=1: DBs ${db[*]} and $work are kept"
  else
    drop_dbs
    flush_dbs
    rm -rf "$work"
  fi
  printf 'acceptance-m6:6\tm6-acceptance6\t%s\t%s\n' "$result" "$metric"
  [ "$result" = ok ] || [ "$rc" != 0 ] || rc=1
  exit "$rc"
}
trap cleanup EXIT
fail=0
failed() {
  echo "FAILED: $*"
  fail=1
}
stop() {
  metric="$1"
  exit 1
}

# Always explicit, because the default of `karat::run` is the `sites` directory of the project. An env, not a wrapper
# function, so that the PID of the background `serve` is the PID of the binary.
export KARAT_SITES="$work/sites" KARAT_APPS="$work/apps" KARAT_ASSETS="$PWD/var/assets"
# serve BINARY LOG: `serve` on a free port; its address is in $url.
serve() {
  local addr=
  RUST_LOG=info KARAT_BIND=127.0.0.1:0 KARAT_DB_MAX_CONNECTIONS=4 "$1" serve >"$2" 2>&1 &
  KARAT_PID=$!
  for _ in $(seq 1 120); do
    addr="$(sed -n 's/.*"message":"karat serve","addr":"\([^"]*\)".*/\1/p' "$2" | head -n 1)"
    [ -z "$addr" ] || break
    sleep 0.25
  done
  url="http://$addr"
  [ -n "$addr" ] && wait_ping "$url" "${sites[0]}" || {
    tail -n 20 "$2"
    stop "serve is not ready ($2)"
  }
}

# client COMMAND URL SITE: the HTTP requests of one step. Its session is in $work/<site>.sid. Failure = exit 1 with the
# cause on stdout.
client() {
  WORK="$work" python3 -I - "$@" <<'PY'
import json, os, re, sys, urllib.error, urllib.parse, urllib.request

command, url, site = sys.argv[1:]
sid_file = os.path.join(os.environ["WORK"], site + ".sid")
sid = open(sid_file).read() if os.path.exists(sid_file) else ""
csrf = ""


def request(method, path, data=None, content_type="application/json"):
    """(status, body) of one request; a dict `data` is sent as JSON."""
    global sid
    if isinstance(data, dict):
        data = json.dumps(data).encode()
    headers = {"Host": site, "Accept": "application/json", "Content-Type": content_type}
    if sid:
        headers["Cookie"] = "sid=" + sid
    if csrf:
        headers["X-Frappe-CSRF-Token"] = csrf
    r = urllib.request.Request(url + urllib.parse.quote(path, safe="/?&=%"), data, headers, method=method)
    try:
        response = urllib.request.urlopen(r, timeout=60)
    except urllib.error.HTTPError as e:
        response = e
    for c in response.headers.get_all("Set-Cookie") or []:
        m = re.match(r"sid=([^;]+)", c)
        if m and m.group(1) != "Guest":
            sid = m.group(1)
    return response.status, response.read().decode("utf-8", "replace")


def expect(status, *args):
    code, body = request(*args)
    if code != status:
        raise SystemExit(f"{site}: {args[0]} {args[1]} = {code}, not {status}: {body[:400]}")
    return body


def open_desk():
    global csrf
    m = re.search(r'csrf_token = "([^"]+)"', expect(200, "GET", "/desk"))
    if not m:
        raise SystemExit(f"{site}: /desk without csrf_token")
    csrf = m.group(1)


def create(doctype, **values):
    return json.loads(expect(200, "POST", "/api/resource/" + doctype, values))["data"]["name"]


def scheduler_status():
    body = expect(200, "GET", "/api/method/frappe.utils.scheduler.get_scheduler_status")
    return json.loads(body)["message"]["status"]


if command == "fill":
    expect(200, "POST", "/api/method/login", {"usr": "Administrator", "pwd": os.environ["ADMIN_PW"]})
    open(sid_file, "w").write(sid)
    open_desk()
    names = [
        create("Probe Note", title=f"Note {n}", amount=n,
               items=[{"description": f"row {n}-{i}", "value": n * i} for i in range(1, 4)])
        for n in range(24)
    ]
    expect(200, "PUT", f"/api/resource/Probe Note/{names[12]}", {"docstatus": 1})
    boundary = "a6boundary"
    fields = [("doctype", "Probe Note"), ("docname", names[3]), ("is_private", "1")]
    body = "".join(f'--{boundary}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n' for k, v in fields)
    body += (f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="a6.txt"\r\n'
             f"Content-Type: text/plain\r\n\r\nlampiran {site}\r\n--{boundary}--\r\n")
    expect(200, "POST", "/api/method/upload_file", body.encode(), "multipart/form-data; boundary=" + boundary)
    for n in range(3):
        create("ToDo", description=f"Tugas {n}", reference_type="Probe Note", reference_name=names[n])
    expect(200, "POST", "/api/method/frappe.desk.form.utils.add_comment",
           {"reference_doctype": "Probe Note", "reference_name": names[5], "content": "Komentar",
            "comment_email": "Administrator", "comment_by": "Administrator"})
    create("User", email="a6@example.com", first_name="A6", send_welcome_email=0, roles=[{"role": "Report Manager"}])
    if scheduler_status() != "active":
        raise SystemExit(f"{site}: the scheduler is not active on v1, so the check while held means nothing")
elif command == "held":
    open_desk()
    if not json.loads(expect(200, "GET", "/api/resource/Probe Note?limit_page_length=3"))["data"]:
        raise SystemExit(f"{site}: the Probe Note list is empty")
    body = expect(503, "POST", "/api/resource/ToDo", {"description": "tertahan"})
    if "InReadOnlyMode" not in body:
        raise SystemExit(f"{site}: 503 is not InReadOnlyMode: {body[:400]}")
    if scheduler_status() != "inactive":
        raise SystemExit(f"{site}: the scheduler is active on the held site")
    expect(417, "POST", "/api/method/frappe.utils.scheduler.activate_scheduler", {})
elif command == "open":
    open_desk()
    if scheduler_status() != "active":
        raise SystemExit(f"{site}: still held after the migrate")
    name = create("Probe Note", title="After the release", items=[{"description": "one"}])
    data = json.loads(expect(200, "GET", f"/api/resource/Probe Note/{name}"))["data"]
    if data.get("priority") != "Low":
        raise SystemExit(f"{site}: new field of a new document = {data.get('priority')!r}, not its default")
PY
}

# record SITE FILE (FILE = file name prefix): `<table><TAB><row count><TAB><checksum>` in FILE.tsv, the rows of the
# probe tables with the v1 columns in FILE.probe, and fingerprints of the site files in FILE.files. migrate may write
# tabSingles and `tabHas Role`, so the rows that it did not write are recorded in FILE.settings and FILE.role.
record() {
  local d="${db[$1]}" out="$2" t columns
  _mariadb_root -N -B "$d" -e "SELECT table_name FROM information_schema.tables
    WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' ORDER BY 1" >"$work/tables"
  [ -s "$work/tables" ] || stop "the tables of $d cannot be read"
  sed "s/.*/SELECT '&', COUNT(*) FROM \`&\`;/" "$work/tables" | _mariadb_root -N -B "$d" >"$work/counts"
  sed "s/.*/CHECKSUM TABLE \`&\`;/" "$work/tables" | _mariadb_root -N -B "$d" | sed "s/^$d\.//" >"$work/checksum"
  LC_ALL=C join -t $'\t' <(LC_ALL=C sort "$work/counts") <(LC_ALL=C sort "$work/checksum") >"$out.tsv"
  [ "$(wc -l <"$out.tsv")" = "$(wc -l <"$work/tables")" ] || stop "the recording $out.tsv is incomplete"
  : >"$out.probe"
  for t in 'tabProbe Note' 'tabProbe Note Item'; do
    if [ ! -f "$work/$1.$t" ]; then
      _mariadb_root -N -B "$d" -e "SET SESSION group_concat_max_len = 65535; SELECT GROUP_CONCAT(CONCAT('QUOTE(\`', column_name,
        '\`)') ORDER BY ordinal_position) FROM information_schema.columns
        WHERE table_schema = DATABASE() AND table_name = '$t'" >"$work/$1.$t"
    fi
    columns="$(<"$work/$1.$t")"
    _mariadb_root -N -B "$d" -e "SELECT '$t', $columns FROM \`$t\` ORDER BY name" >>"$out.probe"
  done
  _mariadb_root -N -B "$d" -e "SELECT doctype, field, value FROM tabSingles
    WHERE doctype NOT IN ('Navbar Settings', 'Installed Applications')
      AND NOT (doctype = 'System Settings' AND field IN ('setup_complete', 'modified', 'modified_by'))
    ORDER BY 1, 2, 3" >"$out.settings"
  _mariadb_root -N -B "$d" -e "SELECT parent, role FROM \`tabHas Role\` WHERE parenttype = 'User'
    ORDER BY 1, 2" >"$out.role"
  (cd "$work/sites/$1" && find public private/files -type f -exec sha256sum {} + | LC_ALL=C sort -k 2) >"$out.files"
}

# compare BEFORE.tsv AFTER.tsv: row counts never go down, and tables outside the list of allowed writes do not change.
# The list: the writes of a migrate without changes (docs/m6/migrate.md 2.3), the sync of one DocType, and the patch.
compare() {
  python3 -I - "$@" <<'PY'
import sys

ALLOWED = {
    # `sync_for`: a Workspace without `modified` is imported again together with its children.
    "tabWorkspace", "tabWorkspace Shortcut", "tabWorkspace Link", "tabHas Role",
    # `sync_standard_items`, `update_versions`, and System Settings.
    "tabNavbar Item", "tabInstalled Application", "tabSingles",
    # The DocType that changes, the patch, and the data that the patch fills in.
    "tabDocType", "tabDocField", "tabDocPerm", "tabPatch Log", "tabProbe Note",
}


def read(path):
    rows = (r.rstrip("\n").split("\t") for r in open(path, encoding="utf-8"))
    return {t: (int(n), c) for t, n, c in rows}


before, after = (read(p) for p in sys.argv[1:3])
errors = [f"table {t} is gone" for t in before if t not in after]
errors += [f"table {t} is new" for t in after if t not in before]
for t in before.keys() & after.keys():
    (n0, c0), (n1, c1) = before[t], after[t]
    if n1 < n0:
        errors.append(f"{t}: {n0} rows became {n1}")
    elif c0 != c1 and t not in ALLOWED:
        errors.append(f"{t}: content changed ({n0} -> {n1} rows)")
if before["tabProbe Note"][1] == after["tabProbe Note"][1]:
    errors.append("tabProbe Note did not change, so the patch wrote nothing")
print("\n".join(sorted(errors)))
sys.exit(bool(errors))
PY
}

start=$SECONDS
drop_dbs
flush_dbs
mkdir -p "$work/sites"
redis=redis://127.0.0.1:6320
printf '{"db_host": "127.0.0.1", "db_port": %s, "redis_cache": "%s", "redis_queue": "%s"}\n' \
  "$ORACLE_DB_PORT" "$redis" "$redis" >"$work/sites/common_site_config.json"
ADMIN_PW="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
export ADMIN_PW

for site in "${sites[@]}"; do
  echo "v1 new-site $site (${db[$site]})"
  {
    "$v1" new-site "$site" --db-name "${db[$site]}" --db-root-password "$root_pw" --admin-password "$ADMIN_PW" \
      --mariadb-user-host-login-scope % </dev/null &&
      "$v1" --site "$site" install-app karat_release_probe &&
      "$v1" --site "$site" enable-scheduler
  } >"$log/install-$site.log" 2>&1 || {
    tail -n 20 "$log/install-$site.log"
    stop "install of $site failed"
  }
  # Without this Desk opens the setup wizard, and Administrator never gets to the ToDo.
  _mariadb_root "${db[$site]}" -e "UPDATE \`tabInstalled Application\` SET is_setup_complete = 1"
done
serve "$v1" "$log/serve-v1.log"
for site in "${sites[@]}"; do
  client fill "$url" "$site" || stop "data of $site was not filled in"
done
stop_karat
for site in "${sites[@]}"; do record "$site" "$log/before-$site"; done
initial="$log/before-${sites[0]}"
[ "$(grep -c '^tabProbe Note	' "$initial.probe")" = 24 ] && grep -q '^a6@example.com	Report Manager$' "$initial.role" &&
  grep -q '^System Settings	enable_scheduler	1$' "$initial.settings" || stop "the initial data is incomplete"
prepared=$((SECONDS - start))

serve "$v2" "$log/serve-v2.log"
for site in "${sites[@]}"; do client held "$url" "$site" || failed "$site is not held"; done
if [ "${A6_E2E:-1}" = 1 ]; then
  # Outside the CI a Playwright run holds the host slot; lane steps of ci.sh take no slot (see the header of ci.sh).
  slot=()
  [ "$base" = karat_citest ] || slot=(../scripts/res-lock.sh run playwright --label "$base" --)
  (cd e2e && TARGET=karat KARAT_URL="${url/127.0.0.1/${sites[0]}}" E2E_HELD_SID="$(<"$work/${sites[0]}.sid")" \
    E2E_JSON_REPORT="$(dirname "$log")/release.json" "${slot[@]}" \
    npx playwright test --project=desk --output "$log/playwright" tests/desk-maintenance.spec.ts) ||
    failed "desk-maintenance.spec.ts"
else
  failed "A6_E2E=0: Desk of the held site was not checked"
fi

t0=$SECONDS
"$v2" migrate --all-sites >"$log/migrate.log" 2>&1 || {
  tail -n 40 "$log/migrate.log"
  stop "migrate --all-sites failed"
}
took=$((SECONDS - t0))
# Record before the first request: a session whose cache was just dropped is written again to tabSessions and tabUser
# (frappe/sessions.py: Session.update).
for site in "${sites[@]}"; do
  d="${db[$site]}"
  before="$log/before-$site" after="$log/after-$site"
  record "$site" "$after"
  compare "$before.tsv" "$after.tsv" || failed "$site: data changed"
  cmp "$before.probe" "$after.probe" || failed "$site: old columns of Probe Note changed"
  cmp "$before.settings" "$after.settings" || failed "$site: settings changed"
  cmp "$before.role" "$after.role" || failed "$site: user roles changed"
  cmp "$before.files" "$after.files" || failed "$site: site files changed"
  [ -s "$before.files" ] || failed "$site: the attachment was not recorded"
  grep -q "^Executing $patch in $site " "$log/migrate.log" || failed "$site: the patch did not run"
  got="$(_mariadb_root -N -B "$d" -e "SELECT
    (SELECT COUNT(*) FROM \`tabProbe Note\` WHERE priority = IF(amount >= 10, 'High', 'Low')),
    (SELECT COUNT(*) FROM \`tabPatch Log\` WHERE patch = '$patch' AND skipped = 0),
    (SELECT app_version FROM \`tabInstalled Application\` WHERE app_name = 'karat_release_probe')" | tr '\t' ' ')"
  [ "$got" = "24 1 0.2.0" ] || failed "$site: filled notes, Patch Log, version = $got, not 24 1 0.2.0"
  backups=("$work/sites/$site/private/backups/"*-database.sql.gz)
  [ "${#backups[@]}" = 1 ] && [ -s "${backups[0]}" ] || failed "$site: backup = ${backups[*]}, not one file"
  leftover="$(cd "$work/sites/$site" && { grep -oE '"(maintenance_mode|pause_scheduler)"' site_config.json || true
    ls migrate_* 2>/dev/null || true; } | tr '\n' ' ')"
  [ -z "$leftover" ] || failed "$site: left behind: $leftover"
  client open "$url" "$site" || failed "$site is not open again"
done
stop_karat

t0=$SECONDS
"$v2" migrate --all-sites >"$log/migrate-again.log" 2>&1 || failed "the second migrate --all-sites failed"
again=$((SECONDS - t0))
# Patch lines (migrate/patches.rs), not "Executing `after_migrate` hooks...".
grep -E '^Executing .+ in .+ \(' "$log/migrate-again.log" && failed "the second migrate ran a patch"
# The only ERROR lines allowed come from writes that are indeed refused in step 3: the POST ToDo here and savedocs in
# the Desk spec.
refused='"fields":\{("message":"database error","error":"error returned from database: 1792 \(25006\)'
refused+='|"message":"exception","exc_type":"InReadOnlyMode").*"span":\{"method":"POST",'
refused+='"path":"/api/(resource/ToDo|method/frappe\.desk\.form\.save\.savedocs)"'
for f in serve-v1 serve-v2 migrate migrate-again; do
  other="$(grep -E 'Karat M1:|"level":"ERROR"' "$log/$f.log" | grep -vE "$refused" | head -n 3)" || true
  [ -z "$other" ] || failed "$f.log contains a stub or ERROR: $other"
done

metric="two sites, $(wc -l <"$log/before-${sites[0]}.tsv") tables per site,"
metric+=" migrate $took s, without changes $again s, data preparation $prepared s, total $((SECONDS - start)) s"
[ "$fail" = 0 ] || exit 1
result=ok
