#!/usr/bin/env bash
# Rekam korpus navigasi boot oracle (rencana M4 S6a N3, docs/m4/boot.md bagian 2.5-2.6 dan 7.7) ke
# crates/karat-desk/tests/data/boot-nav_<user>.json: key `module_sidebars`, `entity_module`, `canonical_shell`,
# `home_shell`, dan `code_only_module_heirs` dari `frappe.boot` HTML `GET /desk` (boot.py:get_bootinfo ->
# load_desktop_data), ditambah `user.default_workspace` (masukan `home_shell`). Dibaca uji DB
# crates/karat-desk/tests/sidebar_db.rs dan uji tabel `nav::shells`.
#
# Administrator login sandi (sesi di-logout di akhir), user_limited dan user_perm memakai token API. Semua lewat API
# tanpa browser dan tanpa menulis dokumen (M4-D4). Memegang kunci bersama oracle (scripts/harness.sh:
# oracle_lock_shared, M4-D21 a) selama merekam.
#
#   crates/karat-desk/tests/data/boot-nav-record.sh                  oracle di http://127.0.0.1:8020
#   ORACLE_URL=... ORACLE_HOST=... crates/karat-desk/tests/data/boot-nav-record.sh
#
# Setelah fixture v4 (gerbang G1) jalankan ulang, lalu
# `KARAT_TEST_SITES=... cargo test -p karat-desk --test sidebar_db`.
set -euo pipefail
cd "$(dirname "$0")/../../../.."

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
OUT="crates/karat-desk/tests/data"

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
oracle_lock_shared

work="$(mktemp -d)"
jar="$work/jar"
cleanup() {
  # Logout butuh token CSRF setelah /desk (auth.py:validate_csrf_token); sesi tidak ditinggal di oracle.
  if [ -f "$work/desk-administrator.html" ]; then
    token="$(grep -o 'frappe.csrf_token = "[0-9a-f]*"' "$work/desk-administrator.html" | cut -d'"' -f2 || true)"
    curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -H "X-Frappe-CSRF-Token: $token" \
      -X POST "$URL/api/method/logout" || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

ok=0
for _ in 1 2 3 4 5; do
  rm -f "$jar"
  code="$(curl -s -o /dev/null -w '%{http_code}' -c "$jar" -H "Host: $HOST" -H 'Content-Type: application/json' \
    -d '{"usr":"Administrator","pwd":"admin"}' "$URL/api/method/login")"
  if [ "$code" = 200 ]; then ok=1; break; fi
  sleep 2
done
[ "$ok" = 1 ] || { echo "gagal login Administrator ke oracle" >&2; exit 1; }

for user in administrator user_limited user_perm; do
  case "$user" in
    administrator) a=(-b "$jar") ;;
    user_limited) a=(-H 'Authorization: token ktlimitedkey001:ktlimitedsec001') ;;
    user_perm) a=(-H 'Authorization: token ktpermkey000001:ktpermsec000001') ;;
  esac
  code="$(curl -s -o "$work/desk-$user.html" -w '%{http_code}' "${a[@]}" -H "Host: $HOST" "$URL/desk")"
  [ "$code" = 200 ] || { echo "GET /desk $user: HTTP $code" >&2; exit 1; }
  python3 -I - "$work/desk-$user.html" "$OUT" "$user" <<'PY'
import json
import sys

html_path, out, user = sys.argv[1:4]
html = open(html_path, encoding="utf-8").read()
start = html.index("frappe.boot = ") + len("frappe.boot = ")
end = html.index(";\n\t\t\tfrappe._messages", start)
boot = json.loads(html[start:end])
keys = ["module_sidebars", "entity_module", "canonical_shell", "home_shell", "code_only_module_heirs"]
data = {
    "recorded_from": "oracle v" + boot["versions"]["frappe"] + ", GET /desk " + boot["user"]["name"],
    "user": boot["user"]["name"],
    "default_workspace": (boot["user"].get("default_workspace") or {}).get("name"),
    "keys": {k: boot[k] for k in keys},
}
with open(f"{out}/boot-nav_{user}.json", "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1, sort_keys=False)
    f.write("\n")
print(f"{user}: {len(boot['module_sidebars'])} shell, home_shell {boot['home_shell']!r}")
PY
done
