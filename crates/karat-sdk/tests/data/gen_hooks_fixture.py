# Pembangkit fixture hooks.v16.63.1.json (D-12): dump frappe.get_hooks() oracle, gabungan dan per app.
#
# Dijalankan di bench console oracle (baca saja):
#
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1' \
#     < crates/karat-sdk/tests/data/gen_hooks_fixture.py | sed -n 's/^.*@@FIXTURE@@//p' \
#     | python3 -m json.tool --indent 1 --no-ensure-ascii > crates/karat-sdk/tests/data/hooks.v16.63.1.json
#
# Isi: `all` = frappe.get_hooks() (urutan key = inspect.getmembers per app, app sesuai installed_apps),
# `apps.<app>` = frappe.get_hooks(app_name=app). Uji karat-sdk/tests/hooks_oracle.rs membandingkan manifest
# statis Rust dengan file ini, termasuk urutan key.
import json

import frappe

apps = frappe.get_installed_apps()
fixture = {
	"upstream": "v" + frappe.__version__,
	"installed_apps": apps,
	"all": frappe.get_hooks(),
	"apps": {app: frappe.get_hooks(app_name=app) for app in apps},
}
print("@@FIXTURE@@" + json.dumps(fixture, ensure_ascii=False))
