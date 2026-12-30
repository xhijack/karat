#!/usr/bin/env bash
# Record the oracle's Desk navigation corpus (plan M4 S5a N0, docs/m4/boot.md section 8) to
# crates/karat-desk/tests/data/:
#
#   perm_deskviews_<user>.json  the DeskViews keys of boot (`page_info`, `allowed_reports`, `workspaces`, `dashboards`)
#                               from the HTML of `GET /desk` (boot.py:get_bootinfo -> DeskViews().build_entities())
#   desktop_page_<user>.json    `frappe.desk.desktop.get_desktop_page` per workspace in tabWorkspace (including those
#                               the user cannot see): {workspace: {"status": HTTP code, "body": JSON response}}
#
# for Administrator (password login), user_limited, and user_perm (API tokens). Everything goes through the API, without
# a browser: `get_desktop_page` only reads (`@frappe.read_only`), while opening a workspace with charts in a browser
# writes Dashboard Settings and `last_synced_on` (M4-D4 b). Read by the DB test crates/karat-desk/tests/nav_db.rs.
#
#   scripts/record-nav-corpus.sh                  oracle at http://127.0.0.1:8020 (Host oracle.localhost)
#   ORACLE_DB=_xxx scripts/record-nav-corpus.sh   DB of another oracle site
#
# Holds the oracle shared lock (scripts/harness.sh:oracle_lock_shared, M4-D21 a) while recording.
set -euo pipefail
cd "$(dirname "$0")/.."

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
DB="${ORACLE_DB:-_3e181f3821d6dfc2}"
OUT="crates/karat-desk/tests/data"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
oracle_lock_shared

work="$(mktemp -d)"
jar="$work/jar"
cleanup() {
  # Logout needs the CSRF token after /desk (auth.py:validate_csrf_token); no session is left behind on the oracle.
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
[ "$ok" = 1 ] || { echo "Administrator login on the oracle failed" >&2; exit 1; }

"${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle -N -B -r "$DB" \
  -e "SELECT name, IFNULL(title, ''), public FROM tabWorkspace ORDER BY name" >"$work/workspaces.tsv"

for user in administrator user_limited user_perm; do
  case "$user" in
    administrator) a=(-b "$jar") ;;
    user_limited) a=(-H 'Authorization: token ktlimitedkey001:ktlimitedsec001') ;;
    user_perm) a=(-H 'Authorization: token ktpermkey000001:ktpermsec000001') ;;
  esac
  code="$(curl -s -o "$work/desk-$user.html" -w '%{http_code}' "${a[@]}" -H "Host: $HOST" "$URL/desk")"
  [ "$code" = 200 ] || { echo "GET /desk $user: HTTP $code" >&2; exit 1; }
  : >"$work/pages-$user.jsonl"
  while IFS=$'\t' read -r name title public; do
    page="$(python3 -I -c 'import json,sys; print(json.dumps({"name": sys.argv[1], "title": sys.argv[2], "public": int(sys.argv[3])}))' \
      "$name" "$title" "$public")"
    code="$(curl -s -o "$work/page.json" -w '%{http_code}' "${a[@]}" -H "Host: $HOST" -H 'Accept: application/json' \
      -G --data-urlencode "page=$page" "$URL/api/method/frappe.desk.desktop.get_desktop_page")"
    python3 -I -c 'import json,sys; print(json.dumps({"name": sys.argv[1], "status": int(sys.argv[2]), "body": json.load(open(sys.argv[3]))}))' \
      "$name" "$code" "$work/page.json" >>"$work/pages-$user.jsonl"
  done <"$work/workspaces.tsv"
  python3 -I - "$work/desk-$user.html" "$work/pages-$user.jsonl" "$OUT" "$user" <<'PY'
import json
import sys

html_path, pages_path, out, user = sys.argv[1:5]
html = open(html_path, encoding="utf-8").read()
start = html.index("frappe.boot = ") + len("frappe.boot = ")
end = html.index(";\n\t\t\tfrappe._messages", start)
boot = json.loads(html[start:end])
keys = ["page_info", "allowed_reports", "workspaces", "dashboards"]
data = {
    "recorded_from": "oracle v" + boot["versions"]["frappe"] + ", GET /desk " + boot["user"]["name"],
    "user": boot["user"]["name"],
    "keys": {k: boot[k] for k in keys},
}
with open(f"{out}/perm_deskviews_{user}.json", "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1, sort_keys=False)
    f.write("\n")
pages = {}
for line in open(pages_path, encoding="utf-8"):
    row = json.loads(line)
    body = row["body"]
    # Only the parts that are compared: the result (`message`) and the error type; the traceback and message ids vary.
    keep = {k: body[k] for k in ("message", "exc_type") if k in body}
    pages[row["name"]] = {"status": row["status"], "body": keep}
with open(f"{out}/desktop_page_{user}.json", "w", encoding="utf-8") as f:
    json.dump({"user": boot["user"]["name"], "pages": pages}, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{user}: {len(keys)} DeskViews keys, {len(pages)} workspaces")
PY
done
