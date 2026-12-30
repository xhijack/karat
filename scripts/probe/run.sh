#!/usr/bin/env bash
# M6 acceptance 1 inside the probe image, run by scripts/m6-acceptance1.sh with `--network none`: from a new site to the
# first ToDo, without Python, Node, network, Frappe source, and assets on disk.
#
#   /probe/karat, /probe/karat-difftest   the binaries under test (read-only)
#   /out                                  logs, metrics.tsv (`<name><TAB><value>`), and schema.txt (final schema)
#
# Exit 0 = all steps passed.
set -euo pipefail
export PATH="/tripwire:$PATH" TRIPWIRE_LOG=/out/tripwire.log
site=probe.localhost
db=karat_probe
root_pw=probe
admin_pw=Probe-Admin-1
trap 'rc=$?; chmod -R a+rwX /out; exit "$rc"' EXIT
failed() {
  echo "FAILED: $*"
  exit 1
}
metric() { printf '%s\t%s\n' "$1" "$2" >>/out/metrics.tsv; }

MARIADB_ROOT_PASSWORD="$root_pw" docker-entrypoint.sh mariadbd --character-set-server=utf8mb4 \
  --collation-server=utf8mb4_unicode_ci --skip-character-set-client-handshake >/out/mariadb.log 2>&1 &
redis-server --port 6320 --bind 127.0.0.1 --save '' >/out/redis.log 2>&1 &
db_ready() { healthcheck.sh --connect --innodb_initialized >/dev/null 2>&1; }
for _ in $(seq 1 240); do
  if db_ready; then break; fi
  sleep 0.5
done
db_ready || failed "MariaDB is not ready: $(tail -n 5 /out/mariadb.log)"

mkdir -p /work/sites
cd /work
cat >sites/common_site_config.json <<'JSON'
{"db_host": "127.0.0.1", "db_port": 3306, "redis_cache": "redis://127.0.0.1:6320", "redis_queue": "redis://127.0.0.1:6320"}
JSON
export KARAT_SITES=/work/sites

t=$SECONDS
/probe/karat new-site "$site" --db-name "$db" --db-root-password "$root_pw" --admin-password "$admin_pw" \
  --mariadb-user-host-login-scope % </dev/null >/out/new-site.log 2>&1 ||
  failed "new-site: $(tail -n 5 /out/new-site.log)"
metric new_site_s "$((SECONDS - t))"

RUST_LOG=info KARAT_BIND=127.0.0.1:8000 /probe/karat serve >/out/serve.log 2>&1 &
karat=$!
for _ in $(seq 1 120); do
  if (exec 3<>/dev/tcp/127.0.0.1/8000) 2>/dev/null; then break; fi
  kill -0 "$karat" 2>/dev/null || failed "karat serve stopped: $(tail -n 5 /out/serve.log)"
  sleep 0.5
done
for line in '"app files","app":"frappe","source_name":"embedded"' '"Desk assets","source_name":"embedded"'; do
  grep -qF "$line" /out/serve.log || failed "start log without $line"
done

t=$SECONDS
SMOKE_ADMIN_PASSWORD="$admin_pw" /probe/karat-difftest smoke-site --url http://127.0.0.1:8000 --host "$site" ||
  failed "smoke-site"
metric smoke_s "$((SECONDS - t))"
metric rss_peak_mib "$(awk '/^VmHWM:/ { print int($2 / 1024) }' "/proc/$karat/status")"
/probe/karat --site "$site" doctor >/out/doctor.log 2>&1 || failed "doctor code $?: $(tail -n 10 /out/doctor.log)"
kill -TERM "$karat"
wait "$karat" || true
if grep -m 1 -o 'Karat M1:[^"]*' /out/serve.log; then failed "stub called"; fi

/probe/karat-difftest schema --db "$db" --admin-db "mysql://root:$root_pw@127.0.0.1:3306" --out /out/schema.txt ||
  failed "schema dump"
[ ! -e /out/tripwire.log ] || failed "Python or Node was called: $(head -n 3 /out/tripwire.log)"
echo "probe: passed"
