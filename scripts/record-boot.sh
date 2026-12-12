#!/usr/bin/env bash
# Rekam nilai boot oracle untuk key yang masih memakai rekaman ber-guard (docs/stubs.md S-BOOT-14 `__messages`,
# S-BOOT-16 `print_css`, S-BOOT-22 `custom_icons` sampai port Custom Icon) ke
# crates/karat-desk/data/boot-administrator.json, ditambah `timezone_info` sebagai pembanding uji boot::momentjs.
#
# Boot segar Administrator (login lalu GET /desk pertama: LoginManager.login membersihkan cache bootinfo user)
# diambil dari HTML /desk oracle. Nilai key itu sama untuk semua user (M4-D6, docs/m4/boot.md 7.4); guard-nya:
#   - guards.<key>: sha256 keluaran bagian `-- key: <key>` crates/karat-desk/data/boot-guard.sql terhadap DB oracle
#     (mariadb -N -B -r, sama persis dengan yang dihitung Karat saat runtime, karat_desk::boot::snapshot);
#   - sources.<app>/<path>: sha256 source app oracle yang dibaca upstream (print_css: templates/styles/standard.css);
#   - versions dan lang saat rekam (time_zone untuk pembanding timezone_info).
# Karat menolak key itu (D-4) bila guard-nya berbeda. Jalankan ulang setelah fixtures/snapshot.sql.gz atau oracle
# berubah, lalu rebuild Karat (file di-include saat kompilasi). Hanya membaca oracle (login/logout Administrator).
#
#   scripts/record-boot.sh                  oracle di http://127.0.0.1:8020 (Host oracle.localhost)
#   ORACLE_DB=_xxx scripts/record-boot.sh   DB site oracle lain
#   OUT=/tmp/x.json scripts/record-boot.sh  tulis ke file lain (pembanding)
set -euo pipefail
cd "$(dirname "$0")/.."

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
DB="${ORACLE_DB:-_3e181f3821d6dfc2}"
OUT="${OUT:-crates/karat-desk/data/boot-administrator.json}"
GUARD_SQL="crates/karat-desk/data/boot-guard.sql"
BENCH_APPS="/home/frappe/frappe-bench/apps"
# Source app yang dijaga (app<TAB>path relatif modul app), sama dengan snapshot.rs:GUARDS.
SOURCES=("frappe	templates/styles/standard.css")
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar="$work/jar"

# Login dan /desk diulang bila 5xx: login Administrator paralel bisa 500 di oracle (boot.md J1).
ok=0
for _ in 1 2 3 4 5; do
  rm -f "$jar"
  code="$(curl -s -o /dev/null -w '%{http_code}' -c "$jar" -H "Host: $HOST" -H 'Content-Type: application/json' \
    -d '{"usr":"Administrator","pwd":"admin"}' "$URL/api/method/login")"
  if [ "$code" = 200 ]; then
    code="$(curl -s -o "$work/desk.html" -w '%{http_code}' -b "$jar" -c "$jar" -H "Host: $HOST" "$URL/desk")"
    if [ "$code" = 200 ]; then ok=1; break; fi
  fi
  sleep 2
done
[ "$ok" = 1 ] || { echo "gagal login atau GET /desk ke oracle" >&2; exit 1; }

# Logout butuh token CSRF setelah /desk (auth.py:validate_csrf_token); sesi tidak ditinggal di oracle.
token="$(grep -o 'frappe.csrf_token = "[0-9a-f]*"' "$work/desk.html" | cut -d'"' -f2 || true)"
curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -H "X-Frappe-CSRF-Token: $token" \
  -X POST "$URL/api/method/logout" || true

# Satu file SQL per bagian `-- key: <key>`; sha256 keluaran mariadb tiap bagian.
mkdir "$work/guard"
awk -v dir="$work/guard" '
  /^-- key: / { key = substr($0, 9); n++; file = sprintf("%s/%02d", dir, n); print key > (file ".key"); next }
  /^--/ || /^[[:space:]]*$/ { next }
  file != "" { print > (file ".sql") }
' "$GUARD_SQL"
: >"$work/guards.tsv"
for sql in "$work"/guard/*.sql; do
  key="$(cat "${sql%.sql}.key")"
  "${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle -N -B -r "$DB" <"$sql" >"${sql%.sql}.out"
  printf '%s\t%s\n' "$key" "$(sha256sum "${sql%.sql}.out" | cut -d' ' -f1)" >>"$work/guards.tsv"
done
: >"$work/sources.tsv"
for entry in "${SOURCES[@]}"; do
  app="${entry%%	*}"
  rel="${entry#*	}"
  sha="$("${compose[@]}" exec -T backend sha256sum "$BENCH_APPS/$app/$app/$rel" | cut -d' ' -f1)"
  printf '%s/%s\t%s\n' "$app" "$rel" "$sha" >>"$work/sources.tsv"
done

python3 -I - "$work/desk.html" "$work/guards.tsv" "$work/sources.tsv" "$OUT" <<'PY'
import json
import sys

html_path, guards_path, sources_path, out = sys.argv[1:5]
html = open(html_path, encoding="utf-8").read()
start = html.index("frappe.boot = ") + len("frappe.boot = ")
end = html.index(';\n\t\t\tfrappe._messages', start)
boot = json.loads(html[start:end])
if "from_cache" in boot:
    sys.exit("boot dari cache, bukan boot segar")


def tsv(path):
    with open(path, encoding="utf-8") as f:
        return dict(line.rstrip("\n").split("\t", 1) for line in f if line.strip())


# Urutan = urutan key di boot (boot.py: load_translations, add_timezone_info, load_print, custom_icons).
keys = ["__messages", "timezone_info", "print_css", "custom_icons"]
data = {
    "recorded_from": "oracle v" + boot["versions"]["frappe"] + ", boot segar Administrator",
    "guards": tsv(guards_path),
    "sources": tsv(sources_path),
    "user": boot["user"]["name"],
    "versions": boot["versions"],
    "lang": boot["lang"],
    "time_zone": boot["sysdefaults"].get("time_zone"),
    "keys": {k: boot[k] for k in keys},
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{out}: {len(keys)} key, guard {data['guards']}, source {data['sources']}")
PY
