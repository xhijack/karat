#!/usr/bin/env bash
# Record the test corpus for the Jinja render of the page `desktop` (FR-DESK-6, S5a N6; formerly the recording of stub
# S-MISC-02) to crates/karat-desk/tests/data/desktop_page_jinja.json. Only reads the oracle.
#
# Karat renders desktop.html and desktop_icons.html itself (crates/karat-desk/src/misc/desk_page.rs: port of
# `desk/page/desktop/desktop.py:get_context` and `utils/jinja.py:render_template` through minijinja). This corpus is
# the reference for the unit tests `misc::desk_page::tests`:
#   - `templates`: the source of both templates from var/apps (copy of the oracle's app source) with their sha256;
#   - `getpage`: per user (Administrator through a session, user_limited and user_perm through API tokens) the context
#     of `get_context` from the oracle DB (Navbar Settings.app_logo -> hook app_logo_url, User.search_bar, Desktop
#     Settings.desktop_page, language) and the line `frappe.templates["<name>"] = '...';` from the oracle's
#     `frappe.desk.desk_page.getpage?name=desktop` (`bundler.py:html_to_js_template`);
#   - `jinja2`: synthetic context cases (logo with HTML characters, search_bar 0/None, Desktop Icons with
#     `desktop_layout` as str and `{}`, `_()` dictionary) rendered by the oracle's Jinja2 (`SandboxedEnvironment`,
#     `undefined=DebugUndefined`, `|e` MarkupSafe) in the backend container, without writing anything.
# Run it again after the oracle or var/apps changes (G1 runs it after fixture v4).
#
#   scripts/record-page-desktop.sh                  oracle at http://127.0.0.1:8020 (Host oracle.localhost)
#   ORACLE_DB=_xxx scripts/record-page-desktop.sh   DB of another oracle site
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh
oracle_lock_shared

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
DB="${ORACLE_DB:-_3e181f3821d6dfc2}"
BACKEND="${ORACLE_BACKEND:-karat-oracle-backend-1}"
OUT="crates/karat-desk/tests/data/desktop_page_jinja.json"
SRC="var/apps/frappe/frappe/desk/page/desktop"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)

[ -d "$SRC" ] || { echo "$SRC does not exist: run scripts/karat-env.sh" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar="$work/jar"

get_page() { # get_page <file> <curl auth arguments...>
  local out="$1"; shift
  curl -s -o "$out" -w '%{http_code}' "$@" -H "Host: $HOST" -H 'Accept: application/json' \
    "$URL/api/method/frappe.desk.desk_page.getpage?name=desktop"
}

ok=0
for _ in 1 2 3 4 5; do
  rm -f "$jar"
  code="$(curl -s -o /dev/null -w '%{http_code}' -c "$jar" -H "Host: $HOST" -H 'Content-Type: application/json' \
    -d '{"usr":"Administrator","pwd":"admin"}' "$URL/api/method/login")"
  if [ "$code" = 200 ] && [ "$(get_page "$work/Administrator.json" -b "$jar")" = 200 ]; then ok=1; break; fi
  sleep 2
done
# Without a visit to /desk the session has no CSRF token yet, so the logout POST goes through without the header.
curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -X POST "$URL/api/method/logout" || true
[ "$ok" = 1 ] || { echo "login or getpage desktop of Administrator on the oracle failed" >&2; exit 1; }
for u in "user_limited@example.com ktlimitedkey001:ktlimitedsec001" "user_perm@example.com ktpermkey000001:ktpermsec000001"; do
  set -- $u
  code="$(get_page "$work/$1.json" -H "Authorization: token $2")"
  [ "$code" = 200 ] || { echo "getpage desktop $1: HTTP $code" >&2; exit 1; }
done

q() { "${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle -N -B -r "$DB" -e "$1"; }
app_logo="$(q "SELECT IFNULL(value, '') FROM tabSingles WHERE doctype='Navbar Settings' AND field='app_logo'")"
desktop_page="$(q "SELECT IFNULL(value, '') FROM tabSingles WHERE doctype='Desktop Settings' AND field='desktop_page'")"
# Per user: User.search_bar (NULL -> \N) and frappe.local.lang (translate.py:get_user_lang: User.language, then
# System Settings.language, then en).
q "SELECT name, IFNULL(search_bar, 'None'), COALESCE(NULLIF(language, ''), (SELECT NULLIF(value, '') FROM tabSingles
   WHERE doctype='System Settings' AND field='language'), 'en') FROM tabUser
   WHERE name IN ('Administrator', 'user_limited@example.com', 'user_perm@example.com')" > "$work/users.tsv"
translations="$(q "SELECT COUNT(*) FROM tabTranslation")"

# The synthetic cases are rendered by the oracle's Jinja2 (computation only, no DB): templates and cases through stdin.
python3 -I - "$SRC" > "$work/jinja2-in.json" <<'PY'
import json
import sys

src = sys.argv[1]
templates = {f: open(f"{src}/{f}", encoding="utf-8").read() for f in ("desktop.html", "desktop_icons.html")}
logo = "/assets/frappe/images/frappe-framework-logo.svg"
cases = [
    {"name": "apps search_bar 1", "context": {"brand_logo": logo, "show_search_bar": 1}},
    {"name": "apps search_bar 0", "context": {"brand_logo": logo, "show_search_bar": 0}},
    {"name": "apps search_bar None", "context": {"brand_logo": logo, "show_search_bar": None}},
    {
        "name": "logo with HTML characters",
        "context": {"brand_logo": "/files/a&b\"<c>'d.png", "show_search_bar": 1},
    },
    {
        "name": "desktop icons layout str",
        "context": {
            "brand_logo": logo,
            "show_search_bar": 1,
            "desktop_layout": "{\"Apps\": [\"x<y\", \"a&b\", 'q']}",
        },
    },
    {
        "name": "desktop icons layout empty",
        "context": {"brand_logo": logo, "show_search_bar": 0, "desktop_layout": {}},
    },
    {
        "name": "translations of user en",
        "context": {"brand_logo": logo, "show_search_bar": 1},
        "translations": {"Save": "Simpan", "Search": "Cari <b>", "Desktop": ""},
    },
]
json.dump({"templates": templates, "cases": cases}, sys.stdout)
PY
docker exec -i "$BACKEND" /home/frappe/frappe-bench/env/bin/python -I -c '
import json
import sys

from jinja2 import DebugUndefined
from jinja2.sandbox import SandboxedEnvironment

data = json.load(sys.stdin)
for case in data["cases"]:
    tr = case.get("translations", {})

    def _(msg, lang=None, context=None, tr=tr):
        # utils/translations.py:_ for the tr dictionary (language en): key msg.strip(), falsy values are ignored.
        return tr.get(str(msg).strip()) or msg

    env = SandboxedEnvironment(undefined=DebugUndefined)
    env.globals["_"] = _
    case["out"] = {f: env.from_string(t).render(case["context"]) for f, t in data["templates"].items()}
json.dump(data["cases"], sys.stdout)
' < "$work/jinja2-in.json" > "$work/jinja2-out.json"

python3 -I - "$work" "$SRC" "$OUT" "$app_logo" "$desktop_page" "$translations" <<'PY'
import hashlib
import json
import sys

work, src, out, app_logo, desktop_page, translations = sys.argv[1:7]
templates = {}
for fname in ("desktop.html", "desktop_icons.html"):
    raw = open(f"{src}/{fname}", "rb").read()
    templates[fname] = {"source_sha256": hashlib.sha256(raw).hexdigest(), "source": raw.decode("utf-8")}

users = {}
for line in open(f"{work}/users.tsv", encoding="utf-8"):
    name, search_bar, lang = line.rstrip("\n").split("\t")
    users[name] = (None if search_bar == "None" else int(search_bar), lang)

getpage = []
for user in ("Administrator", "user_limited@example.com", "user_perm@example.com"):
    script = json.load(open(f"{work}/{user}.json", encoding="utf-8"))["docs"][0]["script"]
    js = {}
    # html_to_js_template: frappe.templates["<key>"] = '<content without newlines>';\n, prepended per .html file.
    while script.startswith('frappe.templates["'):
        line, script = script.split("\n", 1)
        key = line[len('frappe.templates["'):line.index('"]')]
        js[key + ".html"] = line + "\n"
    if set(js) != set(templates):
        sys.exit(f"getpage desktop {user}: template {sorted(js)}")
    search_bar, lang = users[user]
    getpage.append({
        "user": user,
        # desktop.py:get_context: Navbar Settings.app_logo empty -> hooks app_logo_url[0] of frappe.
        "context": {
            "brand_logo": app_logo or "/assets/frappe/images/frappe-framework-logo.svg",
            "show_search_bar": search_bar,
        },
        "desktop_page": desktop_page or None,
        "lang": lang,
        "js": js,
    })

data = {
    "recorded_from": "oracle getpage?name=desktop (Administrator, user_limited, user_perm) and Jinja2 of the backend container",
    "translation_rows": int(translations),
    "templates": templates,
    "getpage": getpage,
    "jinja2": json.load(open(f"{work}/jinja2-out.json", encoding="utf-8")),
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{out}: {len(getpage)} users, {len(data['jinja2'])} Jinja2 cases")
PY
