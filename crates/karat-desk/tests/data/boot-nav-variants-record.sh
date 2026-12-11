#!/usr/bin/env bash
# Rekam varian navigasi boot oracle (rencana M4 S6a N3) ke crates/karat-desk/tests/data/boot-nav-variants.json:
# pernyataan boot-nav-variants.sql (workspace pribadi, modul Private, item hidden, Sidebar tanpa baris, onboarding,
# klaim is_default_module) dijalankan di dalam SATU transaksi oracle yang selalu di-rollback, lalu untuk Administrator,
# user_limited, dan user_perm dipanggil `boot.py:get_module_sidebars`, `build_entity_module_map`, dan
# `sidebar.py:build_canonical_shells` (DeskViews baru, `default_workspace` None) seperti `load_desktop_data`.
# Dibaca uji DB crates/karat-desk/tests/sidebar_db.rs (`varian_sama_dengan_rekaman_oracle`).
#
# Hanya SQL mentah tanpa controller (tidak ada hook, file, atau commit). Sesudah rollback, cache Redis yang mungkin
# terisi baris yang sudah tidak ada dibersihkan: cache dokumen nama research-m4-s6a-* dan kolom `Private` hash
# `sidebar_computed_base`. Skrip memeriksa baris research-m4-s6a-* tidak tersisa dan baris Sidebar Item Workflow
# kembali utuh. Memegang kunci bersama oracle (scripts/harness.sh: oracle_lock_shared, M4-D21 a).
#
#   crates/karat-desk/tests/data/boot-nav-variants-record.sh
#   ORACLE_BACKEND=<container> crates/karat-desk/tests/data/boot-nav-variants-record.sh
set -euo pipefail
cd "$(dirname "$0")/../../../.."

BACKEND="${ORACLE_BACKEND:-karat-oracle-backend-1}"
OUT="crates/karat-desk/tests/data/boot-nav-variants.json"
SQL="crates/karat-desk/tests/data/boot-nav-variants.sql"

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
oracle_lock_shared

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT

docker exec -i -e S6A_SQL="$(base64 -w0 "$SQL")" -w /home/frappe/frappe-bench/sites "$BACKEND" \
  /home/frappe/frappe-bench/env/bin/python -I - >"$tmp" <<'PY'
import base64
import json
import os
import sys

import frappe

USERS = [
    ("administrator", "Administrator"),
    ("user_limited", "user_limited@example.com"),
    ("user_perm", "user_perm@example.com"),
]


def statements(text):
    for line in text.splitlines():
        line = line.strip()
        if line and not line.startswith("--"):
            yield line.rstrip(";")


frappe.init(site="oracle.localhost", sites_path=".")
frappe.connect()
out = {"recorded_from": "oracle v" + frappe.__version__ + ", boot-nav-variants.sql (rollback)", "users": {}}
names = []
try:
    for stmt in statements(base64.b64decode(os.environ["S6A_SQL"]).decode()):
        frappe.db.sql(stmt)
    names = [r[0] for r in frappe.db.sql("select name from `tabWorkspace` where name like 'research-m4-s6a-%%'")]
    names += [r[0] for r in frappe.db.sql("select name from `tabModule Onboarding` where name like 'research-m4-s6a-%%'")]

    from frappe.boot import build_entity_module_map, get_module_sidebars
    from frappe.desk.desk_views import DeskViews
    from frappe.desk.doctype.sidebar.sidebar import build_canonical_shells

    for key, user in USERS:
        frappe.set_user(user)
        if getattr(frappe.local, "request_cache", None) is not None:
            frappe.local.request_cache.clear()
        module_sidebars = get_module_sidebars()
        entity_module = build_entity_module_map(module_sidebars)
        canonical, home = build_canonical_shells(module_sidebars, entity_module, DeskViews(), default_workspace=None)
        out["users"][key] = {
            "user": user,
            "module_sidebars": module_sidebars,
            "entity_module": entity_module,
            "canonical_shell": canonical,
            "home_shell": home,
        }
finally:
    frappe.db.rollback()
    for name in names:
        frappe.clear_document_cache("Workspace", name)
        frappe.clear_document_cache("Module Onboarding", name)
    frappe.clear_document_cache("Module Def", "Private")
    frappe.cache.hdel("sidebar_computed_base", "Private")
    left = frappe.db.sql(
        "select (select count(*) from `tabWorkspace` where name like 'research-m4-s6a-%%')"
        " + (select count(*) from `tabModule Onboarding` where name like 'research-m4-s6a-%%')"
        " + (select count(*) from `tabOnboarding Permission` where name like 'research-m4-s6a-%%')"
        " + (select count(*) from `tabSidebar Item` where name like 'research-m4-s6a-%%')"
        " + (select count(*) from `tabModule Def` where name = 'Private')"
    )[0][0]
    workflow = frappe.db.sql("select count(*) from `tabSidebar Item` where parent = 'Workflow'")[0][0]
    hidden = frappe.db.sql("select count(*) from `tabSidebar Item` where hidden = 1 or is_default_module = 1")[0][0]
    frappe.destroy()
    if left or workflow == 0 or hidden:
        sys.stderr.write(f"rollback tidak bersih: sisa {left}, Workflow {workflow}, hidden/default {hidden}\n")
        sys.exit(1)

json.dump(out, sys.stdout, ensure_ascii=False, indent=1, sort_keys=False, default=str)
sys.stdout.write("\n")
PY
mv "$tmp" "$OUT"
trap - EXIT
python3 -I - "$OUT" <<'PY'
import json
import sys

data = json.load(open(sys.argv[1], encoding="utf-8"))
for key, v in data["users"].items():
    print(f"{key}: {len(v['module_sidebars'])} shell, entity_module {v['entity_module']}, home_shell {v['home_shell']!r}")
PY
