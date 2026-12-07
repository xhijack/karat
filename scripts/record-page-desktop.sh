#!/usr/bin/env bash
# Rekam template Jinja page `desktop` hasil render oracle untuk stub S-MISC-02 (docs/stubs.md) ke
# crates/karat-desk/data/page-desktop.json.
#
# `frappe.desk.desk_page.getpage?name=desktop` (core/doctype/page/page.py:Page.load_assets) merender
# desktop.html dan desktop_icons.html dengan Jinja (`DebugUndefined`, escape MarkupSafe) lalu
# `bundler.py:html_to_js_template`. Karat belum punya Jinja yang bug-compatible untuk itu (misc-realtime.md §6.4),
# jadi baris `frappe.templates["<nama>"] = '...';` per file diambil dari respons oracle. Guard yang disimpan:
#   - sha256 file source .html (var/apps, salinan source app oracle);
#   - konteks `desk/page/desktop/desktop.py:get_context` saat rekam: brand_logo, show_search_bar (Administrator),
#     desktop_page, lang.
# Karat menolak stub (D-4) bila guard berbeda. Jalankan ulang setelah oracle atau var/apps berubah, lalu rebuild
# Karat (file di-include saat kompilasi).
#
#   scripts/record-page-desktop.sh                  oracle di http://127.0.0.1:8020 (Host oracle.localhost)
#   ORACLE_DB=_xxx scripts/record-page-desktop.sh   DB site oracle lain
set -euo pipefail
cd "$(dirname "$0")/.."

URL="${ORACLE_URL:-http://127.0.0.1:8020}"
HOST="${ORACLE_HOST:-oracle.localhost}"
DB="${ORACLE_DB:-_3e181f3821d6dfc2}"
OUT="crates/karat-desk/data/page-desktop.json"
SRC="var/apps/frappe/frappe/desk/page/desktop"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)

[ -d "$SRC" ] || { echo "$SRC tidak ada: jalankan scripts/karat-env.sh" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar="$work/jar"

ok=0
for _ in 1 2 3 4 5; do
  rm -f "$jar"
  code="$(curl -s -o /dev/null -w '%{http_code}' -c "$jar" -H "Host: $HOST" -H 'Content-Type: application/json' \
    -d '{"usr":"Administrator","pwd":"admin"}' "$URL/api/method/login")"
  if [ "$code" = 200 ]; then
    code="$(curl -s -o "$work/page.json" -w '%{http_code}' -b "$jar" -H "Host: $HOST" \
      -H 'Accept: application/json' "$URL/api/method/frappe.desk.desk_page.getpage?name=desktop")"
    if [ "$code" = 200 ]; then ok=1; break; fi
  fi
  sleep 2
done
# Tanpa kunjungan /desk sesi belum punya token CSRF, jadi logout POST lolos tanpa header.
curl -s -o /dev/null -b "$jar" -H "Host: $HOST" -X POST "$URL/api/method/logout" || true
[ "$ok" = 1 ] || { echo "gagal login atau getpage desktop ke oracle" >&2; exit 1; }

q() { "${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle -N -B -r "$DB" -e "$1"; }
app_logo="$(q "SELECT IFNULL(value, '') FROM tabSingles WHERE doctype='Navbar Settings' AND field='app_logo'")"
search_bar="$(q "SELECT search_bar FROM tabUser WHERE name='Administrator'")"
desktop_page="$(q "SELECT IFNULL(value, '') FROM tabSingles WHERE doctype='Desktop Settings' AND field='desktop_page'")"
# frappe.local.lang untuk Administrator (translate.py:get_user_lang: User.language, lalu System Settings.language).
lang="$(q "SELECT COALESCE(NULLIF(u.language, ''), (SELECT NULLIF(value, '') FROM tabSingles WHERE doctype='System Settings' AND field='language'), 'en') FROM tabUser u WHERE u.name='Administrator'")"

python3 -I - "$work/page.json" "$SRC" "$OUT" "$app_logo" "$search_bar" "$desktop_page" "$lang" <<'PY'
import hashlib
import json
import sys

page_path, src, out, app_logo, search_bar, desktop_page, lang = sys.argv[1:8]
doc = json.load(open(page_path, encoding="utf-8"))["docs"][0]
script = doc["script"]
templates = {}
# html_to_js_template: frappe.templates["<key>"] = '<isi tanpa newline>';\n, di-prepend per file .html.
while script.startswith('frappe.templates["'):
    line, script = script.split("\n", 1)
    key = line[len('frappe.templates["'):line.index('"]')]
    fname = key + ".html"
    source = open(f"{src}/{fname}", "rb").read()
    templates[fname] = {"source_sha256": hashlib.sha256(source).hexdigest(), "js": line + "\n"}
if not templates:
    sys.exit("script page desktop tanpa frappe.templates")
data = {
    "recorded_from": "oracle getpage?name=desktop, Administrator",
    "context": {
        # desktop.py:get_context: Navbar Settings.app_logo kosong -> hooks app_logo_url[0] frappe.
        "app_logo": app_logo or None,
        "show_search_bar": int(search_bar),
        "desktop_page": desktop_page or None,
        "lang": lang or "en",
    },
    "templates": templates,
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(f"{out}: {', '.join(templates)}")
PY
