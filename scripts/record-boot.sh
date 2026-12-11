#!/usr/bin/env bash
# Rekam nilai boot oracle untuk stub S-BOOT-01..16 (docs/stubs.md) ke crates/karat-desk/data/boot-administrator.json.
#
# Boot segar Administrator (login lalu GET /desk pertama: LoginManager.login membersihkan cache bootinfo user)
# diambil dari HTML /desk oracle; hanya key stub yang disimpan, beserta nilai guard:
#   - guard_sha256: sha256 keluaran crates/karat-desk/data/boot-guard.sql terhadap DB oracle (mariadb -N -B -r,
#     sama persis dengan yang dihitung Karat saat runtime, karat_desk::boot::snapshot);
#   - versions, lang, time_zone (sysdefaults) dan user saat rekam.
# Karat menolak stub (D-4) bila guard DB-nya berbeda. Jalankan ulang setelah fixtures/snapshot.sql.gz atau
# oracle berubah, lalu rebuild Karat (file di-include saat kompilasi).
#
#   scripts/record-boot.sh                  oracle di http://127.0.0.1:8020 (Host oracle.localhost)
#   ORACLE_DB=_xxx scripts/record-boot.sh   DB site oracle lain
set -euo pipefail
cd "$(dirname "$0")/.."

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
DB="${ORACLE_DB:-_3e181f3821d6dfc2}"
OUT="crates/karat-desk/data/boot-administrator.json"
GUARD_SQL="crates/karat-desk/data/boot-guard.sql"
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

"${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle -N -B -r "$DB" <"$GUARD_SQL" >"$work/guard.txt"
guard="$(sha256sum "$work/guard.txt" | cut -d' ' -f1)"

python3 -I - "$work/desk.html" "$guard" "$OUT" <<'PY'
import json
import sys

html_path, guard, out = sys.argv[1:4]
html = open(html_path, encoding="utf-8").read()
start = html.index("frappe.boot = ") + len("frappe.boot = ")
end = html.index(';\n\t\t\tfrappe._messages', start)
boot = json.loads(html[start:end])
if "from_cache" in boot:
    sys.exit("boot dari cache, bukan boot segar")
keys = [
    "page_info", "allowed_reports", "workspaces", "dashboards", "app_rail_host", "dock",
    "module_sidebars", "entity_module", "canonical_shell", "home_shell", "app_data", "studio_apps",
    "code_only_module_heirs", "__messages", "timezone_info", "print_css", "custom_icons",
]
data = {
    "recorded_from": "oracle v" + boot["versions"]["frappe"] + ", boot segar Administrator",
    "guard_sha256": guard,
    "user": boot["user"]["name"],
    "versions": boot["versions"],
    "lang": boot["lang"],
    "time_zone": boot["sysdefaults"].get("time_zone"),
    "keys": {k: boot[k] for k in keys},
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{out}: {len(keys)} key, guard {guard}")
PY

# Logout butuh token CSRF setelah /desk (auth.py:validate_csrf_token); sesi tidak ditinggal di oracle.
token="$(grep -o 'frappe.csrf_token = "[0-9a-f]*"' "$work/desk.html" | cut -d'"' -f2 || true)"
curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -H "X-Frappe-CSRF-Token: $token" \
  -X POST "$URL/api/method/logout" || true
