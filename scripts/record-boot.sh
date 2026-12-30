#!/usr/bin/env bash
# Record `__messages` and `timezone_info` of the oracle's boot to crates/karat-desk/data/boot-administrator.json: the
# reference for the tests of karat_desk::search::translate and boot::momentjs. A fresh Administrator boot (login, then
# the first GET /desk: LoginManager.login clears the user's bootinfo cache) is taken from the HTML of the oracle's
# /desk. Only reads the oracle (login/logout of Administrator). Run it again after the oracle changes.
#
#   scripts/record-boot.sh                  oracle at http://127.0.0.1:8020 (Host oracle.localhost)
#   OUT=/tmp/x.json scripts/record-boot.sh  write to another file (for comparison)
set -euo pipefail
cd "$(dirname "$0")/.."

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
OUT="${OUT:-crates/karat-desk/data/boot-administrator.json}"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar="$work/jar"

# Login and /desk are repeated on 5xx: parallel Administrator logins can give 500 on the oracle (boot.md J1).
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
[ "$ok" = 1 ] || { echo "login or GET /desk on the oracle failed" >&2; exit 1; }

# Logout needs the CSRF token after /desk (auth.py:validate_csrf_token); no session is left behind on the oracle.
token="$(grep -o 'frappe.csrf_token = "[0-9a-f]*"' "$work/desk.html" | cut -d'"' -f2 || true)"
curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -H "X-Frappe-CSRF-Token: $token" \
  -X POST "$URL/api/method/logout" || true

python3 -I - "$work/desk.html" "$OUT" <<'PY'
import json
import sys

html_path, out = sys.argv[1:3]
html = open(html_path, encoding="utf-8").read()
start = html.index("frappe.boot = ") + len("frappe.boot = ")
end = html.index(';\n\t\t\tfrappe._messages', start)
boot = json.loads(html[start:end])
if "from_cache" in boot:
    sys.exit("the boot comes from the cache, not a fresh boot")
data = {
    "recorded_from": "oracle v" + boot["versions"]["frappe"] + ", fresh boot of Administrator",
    "user": boot["user"]["name"],
    "frappe_version": boot["versions"]["frappe"],
    "lang": boot["lang"],
    "time_zone": boot["sysdefaults"].get("time_zone"),
    # Order = the order of the keys in boot (boot.py: load_translations, add_timezone_info).
    "keys": {k: boot[k] for k in ["__messages", "timezone_info"]},
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{out}: {len(data['keys'])} keys")
PY
