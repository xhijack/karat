#!/usr/bin/env bash
# Measurement of NFR-8 (SPEC.md:467 "Seratus site dilayani satu proses tanpa restart"; docs/m6/plan.md U19, E-29 item
# 2): one `karat serve` serves N sites on a throwaway MariaDB. The result is data, not a gate: there is no threshold for
# speed or memory. Exit 1 only if the measurement itself is invalid (a site does not answer, site data got mixed up, or
# the process stopped) or if DB connections stay open while nobody uses them (K-M7-2).
#
#   scripts/nfr8.sh [--sites N] [--seconds D] [--ci]
#   scripts/nfr8.sh --self-test     without a container, DB, Redis, or binary
#
# --sites N     number of sites, 2 to 200 (default 100). `--sites 3` to test this script
# --seconds D   length of each load phase (default 30)
# --ci          the `nfr8` step in `scripts/ci.sh nightly`: 10 sites, 10 seconds of load, and fewer DB connections than
#               the pools ask for (`--max-connections=24` unless NFR8_DB_ARGS is set), so that requests are refused one
#
# Steps:
#  1. MariaDB in a container with `docker run --rm --network none`, used through a unix socket. Its datadir is a new
#     folder target/nfr8-db/<time>, which must be on /home and ext4. The container stops by itself after NFR8_TIMEOUT
#     seconds.
#  2. The first site comes from `karat new-site`. The other sites are copies of its dump, each with its own DB, user,
#     and one marker ToDo that holds the site name.
#  3. `karat serve` on a port chosen by the kernel, with the default pool. The last site is put in place only after the
#     server is up.
#  4. Client: login and first request per site, then the ToDo list in turn on all sites, then the same load on one site
#     for comparison. Every response must contain the marker of its own site. A session of one site is rejected by
#     another site.
#  5. Idle for 60 seconds, then memory, open files, and DB connections are recorded. After IDLE_CHECK_S seconds or more
#     the pools must have closed their connections (`karat_core::db_pool::IDLE_TIMEOUT`).
# The datadir, the work directory, and the Redis keys `karat_nfr8_*` are removed at the end, also on failure.
#
# Refused before the start (exit 2) if /home would drop below 21 GB after the data is created, or if memory does not
# meet scripts/res-lock.sh. Do not run it together with the CI, a bench, or a compilation: they affect the numbers.
#
# Env: KARAT_BIN (default target/debug/karat; use the release binary for official numbers), M6_LOG_DIR (default
# target/nfr8/<time>), NFR8_TIMEOUT (default 7200), NFR8_IDLE_S (default 60), NFR8_CLIENTS (default 8), NFR8_DB_ARGS
# (extra mariadbd arguments, e.g. `--table-definition-cache=40000`; recorded in the results). Results: <log>/nfr8.tsv
# (`<metric><TAB><value><TAB><unit>`), also printed.
set -euo pipefail
cd "$(dirname "$0")/.."

HOME_RESERVE_MB=$((21 * 1024))
# estimate_mb N: the data of N sites. 44 MB per new site DB and 46 MB per snapshot DB (measured 24 Dec 2026), plus the
# redo log, undo, ibdata1, and the `mysql` DB.
estimate_mb() { echo $(($1 * 48 + 700)); }
# disk_enough FREE_MB N
disk_enough() { [ "$1" -ge $((HOME_RESERVE_MB + $(estimate_mb "$2"))) ]; }
site_name() { printf 's%03d.localhost' "$1"; }
site_db() { printf 'karat_nfr8_%03d' "$1"; }
# A pool looks every 10 seconds for connections that were idle for 10 seconds.
IDLE_CHECK_S=25
# idle_ok IDLE_SECONDS CONNECTIONS: the one connection is the client that asks.
idle_ok() { [ "$1" -lt "$IDLE_CHECK_S" ] || [ "$2" -le 1 ]; }
die() {
  echo "nfr8: $*" >&2
  exit 2
}
# client self-test | client measure ...: HTTP load and the check of its responses.
client() {
  python3 -I - "$@" <<'CLIENT'
import argparse
import http.client
import json
import os
import sys
import threading
import time
import urllib.parse

LIST = "/api/resource/ToDo?" + urllib.parse.urlencode({"fields": '["name","description"]'})


def site_name(i):
    return f"s{i:03d}.localhost"


def percentile(xs, p):
    """Nearest-rank percentile; `xs` is not empty."""
    xs = sorted(xs)
    return xs[max(0, -(-len(xs) * p // 100) - 1)]


class Client:
    """One keep-alive connection; `Host` selects the site."""

    def __init__(self, addr):
        self.addr = addr
        self.conn = None

    def request(self, site, path, sid=None, form=None):
        """(status, body, Set-Cookie headers, seconds). A dropped connection = status 0."""
        head = {"Host": site, "Accept": "application/json"}
        if sid:
            head["Cookie"] = f"sid={sid}"
        data = None
        if form:
            data = urllib.parse.urlencode(form)
            head["Content-Type"] = "application/x-www-form-urlencoded"
        t = time.perf_counter()
        try:
            if self.conn is None:
                self.conn = http.client.HTTPConnection(self.addr, timeout=60)
            self.conn.request("POST" if form else "GET", path, body=data, headers=head)
            r = self.conn.getresponse()
            content = r.read()
            return r.status, content, r.headers.get_all("Set-Cookie") or [], time.perf_counter() - t
        except (OSError, http.client.HTTPException) as e:
            self.conn = None
            return 0, str(e).encode(), [], time.perf_counter() - t


def is_own(status, body, site):
    """The ToDo list response contains only the marker of `site`."""
    if status != 200:
        return False
    try:
        rows = json.loads(body)["data"]
        return [r["description"] for r in rows if r["name"] == "penanda"] == [site]
    except (ValueError, KeyError, TypeError):
        return False


def login(c, site, password):
    status, body, cookies, secs = c.request(site, "/api/method/login", form={"usr": "Administrator", "pwd": password})
    sid = next((x.split(";")[0][4:] for x in cookies if x.startswith("sid=")), None)
    if status != 200 or not sid or sid == "Guest":
        return None, f"{site}: login {status} {body[:200]!r}", secs
    return sid, None, secs


def load(addr, sessions, seconds, clients, wrong):
    """The ToDo list in turn on all `sessions` [(site, sid)]: (count, [seconds per request], wall seconds)."""
    lock, turn, durations, end = threading.Lock(), [0], [], time.perf_counter() + seconds

    def work():
        c, own = Client(addr), []
        while time.perf_counter() < end:
            with lock:
                i = turn[0]
                turn[0] += 1
            site, sid = sessions[i % len(sessions)]
            status, body, _, secs = c.request(site, LIST, sid)
            own.append(secs)
            if not is_own(status, body, site):
                with lock:
                    wrong.append(f"{site}: ToDo list {status} {body[:200]!r}")
        with lock:
            durations.extend(own)

    t = time.perf_counter()
    ts = [threading.Thread(target=work) for _ in range(clients)]
    for x in ts:
        x.start()
    for x in ts:
        x.join()
    return len(durations), durations, time.perf_counter() - t


def rss(pid):
    try:
        with open(f"/proc/{pid}/status", encoding="ascii", errors="replace") as f:
            return next((int(x.split()[1]) for x in f if x.startswith("VmRSS")), 0)
    except OSError:
        return 0


def measure(a, password, out=print):
    """Print the result rows; return the list of errors that make the measurement invalid."""
    wrong, sessions, logins, firsts, c = [], [], [], [], Client(a.addr)

    def record(name, value, unit):
        out(f"{name}\t{value}\t{unit}")

    record("vmrss_start", rss(a.pid), "kB before the first request")
    points = {1, 10, 25, 50, 100, a.sites}
    for i in range(1, a.sites + 1):
        site = site_name(i)
        if i == a.sites and a.held:
            status, _, _, _ = c.request(site, "/api/method/ping")
            if status == 200:
                wrong.append(f"{site}: answered before it was put in place")
            os.rename(os.path.join(a.held, site), os.path.join(a.to, site))
        sid, error, secs = login(c, site, password)
        if error:
            wrong.append(error)
            continue
        logins.append(secs)
        status, body, _, secs = c.request(site, LIST, sid)
        firsts.append(secs)
        if not is_own(status, body, site):
            wrong.append(f"{site}: first list {status} {body[:200]!r}")
        sessions.append((site, sid))
        if i in points:
            record(f"vmrss_{i}_site", rss(a.pid), "kB")
    for name, xs in (("first_login", logins), ("first_list", firsts)):
        if xs:
            record(f"{name}_p50", round(percentile(xs, 50) * 1000, 1), "ms per site")
            record(f"{name}_max", round(max(xs) * 1000, 1), "ms per site")
    rejected = 0
    for (_, sid), (site, _) in zip(sessions, sessions[1:] + sessions[:1]):
        status, body, _, _ = c.request(site, LIST, sid)
        if status in (401, 403) and len(sessions) > 1:
            rejected += 1
        else:
            wrong.append(f"{site}: session of another site got {status} {body[:200]!r}")
    record("cross_sessions_rejected", rejected, f"of {len(sessions)} sites")
    if sessions:
        for name, targets in (("round_robin", sessions), ("one_site", sessions[:1])):
            load(a.addr, targets, a.warmup, a.clients, wrong)
            count, durations, wall = load(a.addr, targets, a.seconds, a.clients, wrong)
            if not durations:
                wrong.append(f"{name}: no request finished")
                continue
            record(f"{name}_rps", round(count / wall, 1), f"requests per second, {a.clients} clients")
            record(f"{name}_p50", round(percentile(durations, 50) * 1000, 2), "ms")
            record(f"{name}_p99", round(percentile(durations, 99) * 1000, 2), "ms")
    record("vmrss_load", rss(a.pid), "kB after the load")
    record("wrong_answers", len(wrong), "requests")
    return wrong


def self_test():
    """Fake server: a marker per Host, a session per site. Every defect must show up as an error."""
    import socketserver
    import tempfile
    from http.server import BaseHTTPRequestHandler

    class Server(socketserver.ThreadingTCPServer):
        allow_reuse_address, daemon_threads, defect, root = True, True, "", ""

    class Fake(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def answer(self, status, body, cookie=None):
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Length", str(len(data)))
            if cookie:
                self.send_header("Set-Cookie", f"sid={cookie}; Path=/; HttpOnly")
            self.end_headers()
            self.wfile.write(data)

        def do_POST(self):
            form = urllib.parse.parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
            site = self.headers["Host"]
            if not os.path.isdir(os.path.join(self.server.root, site)):
                return self.answer(404, {})
            if form["pwd"] != ["secret"] or self.server.defect == "login" and site == site_name(2):
                return self.answer(401, {})
            self.answer(200, {"message": "Logged In"}, f"session-{site}")

        def do_GET(self):
            site, defect = self.headers["Host"], self.server.defect
            if not os.path.isdir(os.path.join(self.server.root, site)):
                return self.answer(200 if defect == "ghost" else 404, {})
            if self.headers.get("Cookie") != f"sid=session-{site}" and defect != "session":
                return self.answer(403, {})
            swap = defect == "swap" and site == site_name(3)
            self.answer(200, {"data": [{"name": "penanda", "description": site_name(1) if swap else site}]})

        def log_message(self, *_):
            pass

    failed = 0

    def check(name, ok):
        nonlocal failed
        if not ok:
            failed += 1
            print(f"  FAILED: client: {name}", file=sys.stderr)

    check("percentile", (percentile([3, 1, 2], 50), percentile(range(1, 101), 99), percentile([7], 99)) == (2, 99, 7))
    for defect, message in (("", None), ("swap", "s003.localhost: first list"),
                            ("session", "session of another site got 200"), ("login", "s002.localhost: login 401"),
                            ("ghost", "answered before it was put in place")):
        with tempfile.TemporaryDirectory(prefix="nfr8.") as d, Server(("127.0.0.1", 0), Fake) as srv:
            for i in (1, 2):
                os.makedirs(os.path.join(d, "sites", site_name(i)))
            os.makedirs(os.path.join(d, "held", site_name(3)))
            srv.defect, srv.root = defect, os.path.join(d, "sites")
            threading.Thread(target=srv.serve_forever, args=(0.05,), daemon=True).start()
            a = argparse.Namespace(addr="127.0.0.1:%d" % srv.server_address[1], pid=os.getpid(), sites=3, seconds=0.1,
                                   warmup=0.02, clients=2, held=os.path.join(d, "held"), to=srv.root)
            lines = []
            wrong = measure(a, "secret", lines.append)
            srv.shutdown()
        check(f"defect {defect or '-'}: {wrong[:2]}",
              not wrong if message is None else any(message in s for s in wrong))
        values = dict(x.split("\t")[:2] for x in lines)
        check(f"result rows with defect {defect or '-'}",
              {"round_robin_rps", "one_site_p99", "vmrss_3_site"} <= set(values) and
              (int(values["wrong_answers"]) == 0) == (message is None))
    check("server down", Client("127.0.0.1:9").request(site_name(1), "/")[0] == 0)
    return 1 if failed else 0


def main(argv):
    if argv[:1] == ["self-test"]:
        return self_test()
    p = argparse.ArgumentParser(prog="nfr8.sh measure")
    p.add_argument("command", choices=("measure",))
    p.add_argument("--addr", required=True)
    p.add_argument("--pid", type=int, required=True)
    p.add_argument("--sites", type=int, required=True)
    p.add_argument("--seconds", type=float, required=True)
    p.add_argument("--clients", type=int, required=True)
    p.add_argument("--warmup", type=float, default=1, help="seconds of load before each phase that are not counted")
    p.add_argument("--held")
    p.add_argument("--to")
    wrong = measure(p.parse_args(argv), os.environ["ADMIN_PASSWORD"])
    for s in wrong[:10]:
        print(f"WRONG: {s}", file=sys.stderr)
    return 1 if wrong else 0


sys.exit(main(sys.argv[1:]))
CLIENT
}

self_test() {
  local pass=0 fail=0
  check() {
    local what="$1"
    shift
    if "$@"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $what" >&2; fi
  }
  not() { ! "$@"; }
  rejected() { # MESSAGE ARG...
    local out rc=0 want="$1"
    shift
    out="$(bash scripts/nfr8.sh "$@" 2>&1)" || rc=$?
    [ "$rc" = 2 ] && grep -qF -- "$want" <<<"$out"
  }
  check "estimate for 100 sites" [ "$(estimate_mb 100)" = 5500 ]
  check "disk just enough" disk_enough $((21504 + 844)) 3
  check "disk short by 1 MB" not disk_enough $((21504 + 843)) 3
  check "idle: only the client that asks" idle_ok 60 1
  check "idle: a connection stayed open" not idle_ok 60 2
  check "idle: too early to tell" idle_ok 24 19
  check "site name" [ "$(site_name 7) $(site_db 100)" = "s007.localhost karat_nfr8_100" ]
  check "one site rejected" rejected "--sites must be 2 to 200" --sites 1
  check "count that is not a number rejected" rejected "--sites must be 2 to 200" --sites many
  check "201 sites rejected" rejected "--sites must be 2 to 200" --sites 201
  check "zero length rejected" rejected "--seconds must" --seconds 0
  check "unknown argument rejected" rejected "unknown argument" --delete
  # The container stops through SHUTDOWN or its own time limit.
  check "no docker stop, rm, or kill" not grep -qE '^[^#]*docker +(stop|rm|kill)( |$)' scripts/nfr8.sh
  check "the DB client ignores ~/.my.cnf" not grep -qE '^[^#]*[^_a-z.]mysql +(-[^-]|--[^n])' scripts/nfr8.sh
  check "client" client self-test
  echo "nfr8 --self-test: $pass passed, $fail failed"
  [ "$fail" = 0 ]
}

n=100 seconds=30
while [ $# -gt 0 ]; do
  case "$1" in
    --self-test) self_test; exit ;;
    --ci) n=10 seconds=10 NFR8_DB_ARGS="${NFR8_DB_ARGS:---max-connections=24}"; shift ;;
    --sites) n="${2:-}"; shift 2 || die "--sites needs a value" ;;
    --seconds) seconds="${2:-}"; shift 2 || die "--seconds needs a value" ;;
    *) die "unknown argument: $1" ;;
  esac
done
[[ "$n" =~ ^[0-9]{1,3}$ ]] && [ "$((10#$n))" -ge 2 ] && [ "$((10#$n))" -le 200 ] || die "--sites must be 2 to 200: '$n'"
n=$((10#$n))
[[ "$seconds" =~ ^[1-9][0-9]{0,3}$ ]] || die "--seconds must be a positive number: '$seconds'"
limit="${NFR8_TIMEOUT:-7200}" idle="${NFR8_IDLE_S:-60}" clients="${NFR8_CLIENTS:-8}"
for v in "$limit" "$idle" "$clients"; do [[ "$v" =~ ^[1-9][0-9]*$ ]] || die "not a positive number: '$v'"; done

# --- prerequisites ----------------------------------------------------------------------------------------------------
# shellcheck source=scripts/harness.sh
source scripts/harness.sh
karat="${KARAT_BIN:-target/debug/karat}"
[ -x "$karat" ] || die "$karat does not exist"
[ -d var/assets ] || die "var/assets does not exist: make karat-env"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
parent="$PWD/target/nfr8-db"
mkdir -p "$parent"
exec {lock}>"$parent/lock"
flock -n "$lock" || die "another measurement is running ($parent/lock)"
read -r fs mount free < <(df -BM --output=fstype,target,avail "$parent" | tail -n 1)
[ "$fs" = ext4 ] && [ "$mount" = /home ] || die "the datadir must be on /home (ext4): $parent is on $mount ($fs)"
disk_enough "${free%M}" "$n" ||
  die "/home has ${free%M} MB free; $n sites need $(estimate_mb "$n") MB and $HOME_RESERVE_MB MB must stay free"
scripts/res-lock.sh mem || die "memory does not meet scripts/res-lock.sh"
ensure_karat_redis || die "the Karat Redis is not available"

log="${M6_LOG_DIR:-target/nfr8/$stamp}"
mkdir -p "$log"
log="$(realpath "$log")"
work="$parent/$stamp"
mkdir "$work" "$work"/{data,run,sites,apps,held}
sock="$work/run/mysqld.sock"
container="karat-m6-nfr8-$$"
root_pw="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
admin_pw="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
# --no-defaults: a password in ~/.my.cnf wins over MYSQL_PWD.
sql() { MYSQL_PWD="$root_pw" mysql --no-defaults --protocol=socket -S "$sock" -uroot -N -B "$@"; }
in_container() { MYSQL_PWD="$root_pw" docker exec -i -e MYSQL_PWD "$container" "$@"; }

db_pid=
# shellcheck disable=SC2317 # called by the trap
cleanup() {
  local rc=$? i
  set +e
  stop_karat
  if [ -n "$db_pid" ]; then
    sql -e SHUTDOWN 2>/dev/null
    for i in $(seq 1 120); do kill -0 "$db_pid" 2>/dev/null || break; sleep 0.5; done
  fi
  for ((i = 1; i <= n; i++)); do flush_karat_redis "$(site_db "$i")" >/dev/null; done
  if [ -n "$db_pid" ] && kill -0 "$db_pid" 2>/dev/null; then
    echo "WARNING: $container is still alive; it stops by itself $limit s after its start. Delete $work after that" >&2
    rc=1
  else
    rm -rf "$work"
  fi
  exit "$rc"
}
trap cleanup EXIT

# --- throwaway MariaDB ------------------------------------------------------------------------------------------------
# Disk writes are relaxed (no flush per commit) only to speed up the copies; what is measured is reads.
read -r -a db_args <<<"${NFR8_DB_ARGS:-}"
MARIADB_ROOT_PASSWORD="$root_pw" docker run --rm --name "$container" --network none --user "$(id -u):$(id -g)" \
  --memory 3g --memory-swap 3g --ulimit nofile=65536:65536 -e MARIADB_ROOT_PASSWORD -e MARIADB_ROOT_HOST=localhost \
  -v "$work/data:/var/lib/mysql" -v "$work/run:/run/mysqld" --entrypoint timeout mariadb:11.8 -s KILL "$limit" \
  docker-entrypoint.sh mariadbd --character-set-server=utf8mb4 --collation-server=utf8mb4_unicode_ci \
  --skip-character-set-client-handshake --max-connections=400 --innodb-buffer-pool-size=512M \
  --innodb-flush-log-at-trx-commit=0 --innodb-doublewrite=OFF "${db_args[@]}" </dev/null >"$log/mariadb.log" 2>&1 {lock}>&- &
db_pid=$!
# The entrypoint starts a temporary server on the same socket; the one after this line is the real server.
ready=0
for _ in $(seq 1 240); do
  kill -0 "$db_pid" 2>/dev/null || break
  if grep -qs 'MariaDB init process done' "$log/mariadb.log" && sql -e 'SELECT 1' >/dev/null 2>&1; then ready=1; break; fi
  sleep 0.5
done
[ "$ready" = 1 ] || { tail -n 20 "$log/mariadb.log" >&2; echo "FAILED: MariaDB is not ready" >&2; exit 1; }

# --- site ---------------------------------------------------------------------------------------------------------------
karat_env=(env -u KARAT_DB_MAX_CONNECTIONS -u FRAPPE_DB_NAME -u FRAPPE_DB_HOST -u FRAPPE_DB_PORT -u FRAPPE_DB_SOCKET
  KARAT_SITES="$work/sites" KARAT_APPS="$work/apps" KARAT_ASSETS="$PWD/var/assets" KARAT_JOBS_BACKEND=redis)
python3 -I - "$work/sites/common_site_config.json" "$KARAT_REDIS_URL" "$sock" <<'PY'
import json, sys
json.dump({"db_socket": sys.argv[3], "redis_cache": sys.argv[2], "redis_queue": sys.argv[2]}, open(sys.argv[1], "w"))
PY
t0=$SECONDS
"${karat_env[@]}" "$karat" new-site "$(site_name 1)" --db-name "$(site_db 1)" --db-root-password "$root_pw" \
  --admin-password "$admin_pw" </dev/null >"$log/new-site.log" 2>&1 {lock}>&- ||
  { tail -n 20 "$log/new-site.log" >&2; echo "FAILED: karat new-site" >&2; exit 1; }
t_new=$((SECONDS - t0))
in_container mariadb-dump -uroot --single-transaction "$(site_db 1)" >"$work/source.sql"
t0=$SECONDS
tables() { sql -e "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1'"; }
origin="$(tables "$(site_db 1)")"
for ((i = 1; i <= n; i++)); do
  db="$(site_db "$i")" s="$(site_name "$i")"
  if [ "$i" -gt 1 ]; then
    cp -r "$work/sites/$(site_name 1)" "$work/sites/$s"
    pw="$(python3 -I - "$work/sites/$s/site_config.json" "$db" <<'PY'
import json, sys
path, db = sys.argv[1:]
conf = json.load(open(path))
conf.update(db_name=db, db_user=db)
json.dump(conf, open(path, "w"), indent=1)
print(conf["db_password"])
PY
)"
    sql -e "CREATE DATABASE \`$db\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
      CREATE USER '$db'@'localhost' IDENTIFIED BY '$pw'; GRANT ALL PRIVILEGES ON \`$db\`.* TO '$db'@'localhost'"
    in_container mariadb -uroot "$db" <"$work/source.sql"
    [ "$(tables "$db")" = "$origin" ] ||
      { echo "FAILED: the tables of $db are not the same as the first site ($origin)" >&2; exit 1; }
  fi
  sql "$db" -e "INSERT INTO tabToDo (name, creation, modified, owner, modified_by, docstatus, idx, status, priority, description)
    VALUES ('penanda', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 0, 'Open', 'Medium', '$s')"
done
rm -f "$work/source.sql"
t_copy=$((SECONDS - t0))
data_mb="$(du -sm "$work/data" | cut -f1)"

# --- server and client ------------------------------------------------------------------------------------------------
mv "$work/sites/$(site_name "$n")" "$work/held/"
"${karat_env[@]}" RUST_LOG=info KARAT_BIND=127.0.0.1:0 "$karat" serve >"$log/serve.log" 2>&1 {lock}>&- &
KARAT_PID=$!
addr=
for _ in $(seq 1 120); do
  addr="$(sed -n 's/.*"message":"karat serve","addr":"\([^"]*\)".*/\1/p' "$log/serve.log" | head -n 1)"
  [ -z "$addr" ] || break
  kill -0 "$KARAT_PID" 2>/dev/null || break
  sleep 0.25
done
[ -n "$addr" ] || { tail -n 20 "$log/serve.log" >&2; echo "FAILED: karat serve is not ready" >&2; exit 1; }
{
  printf 'site\t%s\tcount\n' "$n"
  printf 'binary\t%s\t%s\n' "$(sha256sum <"$karat" | cut -c1-12)" "$karat, $(stat -Lc %s "$karat") byte"
  printf 'rev\t%s\tgit\n' "$(git rev-parse --short HEAD)"
  printf 'mariadbd\t%s\textra arguments\n' "${NFR8_DB_ARGS:--}"
  for v in table_definition_cache table_open_cache innodb_buffer_pool_size max_connections; do
    printf 'mariadb.%s\t%s\tvariable\n' "$v" "$(sql -e "SELECT @@global.$v")"
  done
  printf 'new_site\t%s\tseconds\ncopy\t%s\tseconds for %s sites\n' "$t_new" "$t_copy" "$((n - 1))"
  printf 'datadir\t%s\tMB (%s tables and sequences per site)\n' "$data_mb" "$origin"
} >"$log/nfr8.tsv"
rc=0
ADMIN_PASSWORD="$admin_pw" client measure --addr "$addr" --pid "$KARAT_PID" --sites "$n" --seconds "$seconds" \
  --clients "$clients" --held "$work/held" --to "$work/sites" >>"$log/nfr8.tsv" || rc=1
status() { sql -e "SELECT VARIABLE_VALUE FROM information_schema.GLOBAL_STATUS WHERE VARIABLE_NAME = '$1'"; }
printf 'db_connections_peak\t%s\tconnections\n' "$(status MAX_USED_CONNECTIONS)" >>"$log/nfr8.tsv"
sleep "$idle"
if kill -0 "$KARAT_PID" 2>/dev/null; then
  {
    awk '/^VmRSS/ { printf "vmrss_idle\t%d\tkB after the idle time\n", $2 }
      /^VmHWM/ { printf "vmhwm\t%d\tkB\n", $2 }
      /^Threads/ { printf "thread\t%d\tcount\n", $2 }' "/proc/$KARAT_PID/status"
    printf 'open_files\t%s\tcount\n' "$(find "/proc/$KARAT_PID/fd" -mindepth 1 | wc -l)"
    open="$(status THREADS_CONNECTED)"
    printf 'db_connections_idle\t%s\tconnections\n' "$open"
    printf 'tables_opened\t%s\ttimes since MariaDB started\n' "$(status OPENED_TABLES)"
  } >>"$log/nfr8.tsv"
  idle_ok "$idle" "$open" || { echo "FAILED: $open DB connections are open after $idle idle seconds" >&2; rc=1; }
else
  echo "FAILED: karat serve stopped by itself" >&2
  rc=1
fi
errors="$(grep -c '"level":"ERROR"' "$log/serve.log" || true)"
printf 'log_error\t%s\tERROR lines in the serve log\n' "$errors" >>"$log/nfr8.tsv"
cat "$log/nfr8.tsv"
echo "nfr8: $n sites, $([ "$rc" = 0 ] && echo VALID || echo INVALID), $SECONDS s ($log/nfr8.tsv)"
exit "$rc"
