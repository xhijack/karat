#!/usr/bin/env bash
# Records the boot navigation corpus of the oracle (M4 plan S6a N3, docs/m4/boot.md sections 2.5-2.6 and 7.7) into
# crates/karat-desk/tests/data/boot-nav_<user>.json: the keys `module_sidebars`, `entity_module`, `canonical_shell`,
# `home_shell`, `code_only_module_heirs`, `app_rail_host`, `dock`, `app_data`, and `studio_apps` of `frappe.boot` in the
# HTML of `GET /desk` (boot.py:get_bootinfo -> load_desktop_data), plus `user.default_workspace` (the input of
# `home_shell`). Read by the DB test crates/karat-desk/tests/sidebar_db.rs and the table test of `nav::shells`.
#
# Administrator and user_perm2 log in with a password (their sessions are logged out at the end), user_limited and
# user_perm use an API token. Everything goes through the API without a browser and without writing documents (M4-D4;
# the four users already have Notification Settings). Holds the shared oracle lock (scripts/harness.sh:
# oracle_lock_shared, M4-D21 a) while it records.
#
#   crates/karat-desk/tests/data/boot-nav-record.sh                  oracle at http://127.0.0.1:8020
#   ORACLE_URL=... ORACLE_HOST=... crates/karat-desk/tests/data/boot-nav-record.sh
#
# After fixture v4 (gate G1) run it again, then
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
cleanup() {
  # Logout needs the CSRF token from /desk (auth.py:validate_csrf_token); no session is left behind on the oracle.
  for u in administrator user_perm2; do
    if [ -f "$work/desk-$u.html" ] && [ -f "$work/jar-$u" ]; then
      token="$(grep -o 'frappe.csrf_token = "[0-9a-f]*"' "$work/desk-$u.html" | cut -d'"' -f2 || true)"
      curl -s -o /dev/null -b "$work/jar-$u" -H "Host: $HOST" -H "X-Frappe-CSRF-Token: $token" \
        -X POST "$URL/api/method/logout" || true
    fi
  done
  rm -rf "$work"
}
trap cleanup EXIT

login() {
  local jar="$work/jar-$1" body="$2" ok=0
  for _ in 1 2 3 4 5; do
    rm -f "$jar"
    code="$(curl -s -o /dev/null -w '%{http_code}' -c "$jar" -H "Host: $HOST" -H 'Content-Type: application/json' \
      -d "$body" "$URL/api/method/login")"
    if [ "$code" = 200 ]; then ok=1; break; fi
    sleep 2
  done
  [ "$ok" = 1 ] || { echo "login of $1 to the oracle failed" >&2; exit 1; }
}
login administrator '{"usr":"Administrator","pwd":"admin"}'
login user_perm2 '{"usr":"user_perm2@example.com","pwd":"Karat#Test1"}'

for user in administrator user_limited user_perm user_perm2; do
  case "$user" in
    administrator | user_perm2) a=(-b "$work/jar-$user") ;;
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
keys = [
    "module_sidebars",
    "entity_module",
    "canonical_shell",
    "home_shell",
    "code_only_module_heirs",
    "app_rail_host",
    "dock",
    "app_data",
    "studio_apps",
]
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
