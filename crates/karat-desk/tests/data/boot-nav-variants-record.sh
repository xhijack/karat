#!/usr/bin/env bash
# Records boot navigation variants of the oracle (M4 plan S6a N3) into
# crates/karat-desk/tests/data/boot-nav-variants.json: the statements of boot-nav-variants.sql (private workspaces,
# module Private, hidden items, a Sidebar without rows, onboarding, is_default_module claims) run inside ONE oracle
# transaction that is always rolled back, and then for Administrator, user_limited, and user_perm it calls
# `boot.py:get_module_sidebars`, `build_entity_module_map`, and `sidebar.py:build_canonical_shells` (new DeskViews,
# `default_workspace` None) as `load_desktop_data` does. Read by the DB test crates/karat-desk/tests/sidebar_db.rs
# (`variants_match_oracle_recording`).
#
# Only raw SQL without controllers (no hooks, files, or commits). After the rollback, the Redis caches that may hold
# rows that no longer exist are cleared: the document cache of the names research-m4-s6a-* and the column `Private` of
# the hash `sidebar_computed_base`. The script checks that the row counts touched by the variant SQL
# (research-m4-s6a-*, module Private, Custom Sidebar, Sidebar Item, hidden/is_default_module) are the same before and
# after the rollback. Holds the shared oracle lock (scripts/harness.sh: oracle_lock_shared, M4-D21 a). After fixture v4
# (G1) run it again: the variant SQL deletes the Custom Sidebar layer first, so the recording can still be compared
# before S6b N4.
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


def state():
    """Row counts that the variant SQL touches; they must be the same before and after the rollback."""
    return frappe.db.sql(
        "select (select count(*) from `tabWorkspace` where name like 'research-m4-s6a-%%'),"
        " (select count(*) from `tabModule Onboarding` where name like 'research-m4-s6a-%%'),"
        " (select count(*) from `tabOnboarding Permission` where name like 'research-m4-s6a-%%'),"
        " (select count(*) from `tabSidebar Item` where name like 'research-m4-s6a-%%'),"
        " (select count(*) from `tabModule Def` where name = 'Private'),"
        " (select count(*) from `tabCustom Sidebar`),"
        " (select count(*) from `tabSidebar Item` where parenttype = 'Custom Sidebar'),"
        " (select count(*) from `tabSidebar Item` where parenttype = 'Sidebar'),"
        " (select count(*) from `tabSidebar Item` where hidden = 1 or is_default_module = 1)"
    )[0]


frappe.init(site="oracle.localhost", sites_path=".")
frappe.connect()
out = {"recorded_from": "oracle v" + frappe.__version__ + ", boot-nav-variants.sql (rollback)", "users": {}}
names = []
before = state()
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
    after = state()
    frappe.destroy()
    # The module `Private` already exists in fixture v4 (seed_v4_navigation), so only research-m4-s6a-* rows must be 0.
    if after != before or any(before[:4]):
        sys.stderr.write(f"rollback is not clean: before {before}, after {after}\n")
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
