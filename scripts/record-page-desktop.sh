#!/usr/bin/env bash
# Rekam korpus uji render Jinja page `desktop` (FR-DESK-6, S5a N6; dulu rekaman stub S-MISC-02) ke
# crates/karat-desk/tests/data/desktop_page_jinja.json. Hanya membaca oracle.
#
# Karat merender desktop.html dan desktop_icons.html sendiri (crates/karat-desk/src/misc/desk_page.rs: port
# `desk/page/desktop/desktop.py:get_context` dan `utils/jinja.py:render_template` lewat minijinja). Korpus ini
# menjadi acuan uji unit `misc::desk_page::tests`:
#   - `templates`: source kedua template dari var/apps (salinan source app oracle) beserta sha256;
#   - `getpage`: per user (Administrator lewat sesi, user_limited dan user_perm lewat token API) konteks
#     `get_context` dari DB oracle (Navbar Settings.app_logo -> hook app_logo_url, User.search_bar,
#     Desktop Settings.desktop_page, bahasa) dan baris `frappe.templates["<nama>"] = '...';` hasil
#     `frappe.desk.desk_page.getpage?name=desktop` oracle (`bundler.py:html_to_js_template`);
#   - `jinja2`: kasus konteks sintetis (logo dengan karakter HTML, search_bar 0/None, Desktop Icons dengan
#     `desktop_layout` str dan `{}`, kamus `_()`) dirender Jinja2 oracle (`SandboxedEnvironment`,
#     `undefined=DebugUndefined`, `|e` MarkupSafe) di container backend, tanpa menulis apa pun.
# Jalankan ulang setelah oracle atau var/apps berubah (G1 menjalankannya setelah fixture v4).
#
#   scripts/record-page-desktop.sh                  oracle di http://127.0.0.1:8020 (Host oracle.localhost)
#   ORACLE_DB=_xxx scripts/record-page-desktop.sh   DB site oracle lain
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

[ -d "$SRC" ] || { echo "$SRC tidak ada: jalankan scripts/karat-env.sh" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar="$work/jar"

get_page() { # get_page <file> <args curl auth...>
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
# Tanpa kunjungan /desk sesi belum punya token CSRF, jadi logout POST lolos tanpa header.
curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -X POST "$URL/api/method/logout" || true
[ "$ok" = 1 ] || { echo "gagal login atau getpage desktop Administrator ke oracle" >&2; exit 1; }
for u in "user_limited@example.com ktlimitedkey001:ktlimitedsec001" "user_perm@example.com ktpermkey000001:ktpermsec000001"; do
  set -- $u
  code="$(get_page "$work/$1.json" -H "Authorization: token $2")"
  [ "$code" = 200 ] || { echo "getpage desktop $1: HTTP $code" >&2; exit 1; }
done

q() { "${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle -N -B -r "$DB" -e "$1"; }
app_logo="$(q "SELECT IFNULL(value, '') FROM tabSingles WHERE doctype='Navbar Settings' AND field='app_logo'")"
desktop_page="$(q "SELECT IFNULL(value, '') FROM tabSingles WHERE doctype='Desktop Settings' AND field='desktop_page'")"
# Per user: User.search_bar (NULL -> \N) dan frappe.local.lang (translate.py:get_user_lang: User.language, lalu
# System Settings.language, lalu en).
q "SELECT name, IFNULL(search_bar, 'None'), COALESCE(NULLIF(language, ''), (SELECT NULLIF(value, '') FROM tabSingles
   WHERE doctype='System Settings' AND field='language'), 'en') FROM tabUser
   WHERE name IN ('Administrator', 'user_limited@example.com', 'user_perm@example.com')" > "$work/users.tsv"
translations="$(q "SELECT COUNT(*) FROM tabTranslation")"

# Kasus sintetis dirender Jinja2 oracle (hanya komputasi, tanpa DB): template dan kasus lewat stdin.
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
        "name": "logo dengan karakter HTML",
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
        "name": "desktop icons layout kosong",
        "context": {"brand_logo": logo, "show_search_bar": 0, "desktop_layout": {}},
    },
    {
        "name": "terjemahan user en",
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
        # utils/translations.py:_ untuk kamus tr (bahasa en): kunci msg.strip(), nilai falsy diabaikan.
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
    # html_to_js_template: frappe.templates["<key>"] = '<isi tanpa newline>';\n, di-prepend per file .html.
    while script.startswith('frappe.templates["'):
        line, script = script.split("\n", 1)
        key = line[len('frappe.templates["'):line.index('"]')]
        js[key + ".html"] = line + "\n"
    if set(js) != set(templates):
        sys.exit(f"getpage desktop {user}: template {sorted(js)}")
    search_bar, lang = users[user]
    getpage.append({
        "user": user,
        # desktop.py:get_context: Navbar Settings.app_logo kosong -> hooks app_logo_url[0] frappe.
        "context": {
            "brand_logo": app_logo or "/assets/frappe/images/frappe-framework-logo.svg",
            "show_search_bar": search_bar,
        },
        "desktop_page": desktop_page or None,
        "lang": lang,
        "js": js,
    })

data = {
    "recorded_from": "oracle getpage?name=desktop (Administrator, user_limited, user_perm) dan Jinja2 container backend",
    "translation_rows": int(translations),
    "templates": templates,
    "getpage": getpage,
    "jinja2": json.load(open(f"{work}/jinja2-out.json", encoding="utf-8")),
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{out}: {len(getpage)} user, {len(data['jinja2'])} kasus Jinja2")
PY
