# Generator of the fixture hooks.v16.63.1.json (D-12): dump of the oracle's frappe.get_hooks(), combined and per app.
#
# Run in the bench console of the oracle (read only):
#
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1' \
#     < crates/karat-sdk/tests/data/gen_hooks_fixture.py | sed -n 's/^.*@@FIXTURE@@//p' \
#     | python3 -m json.tool --indent 1 --no-ensure-ascii > crates/karat-sdk/tests/data/hooks.v16.63.1.json
#
# Content: `all` = frappe.get_hooks() (key order = inspect.getmembers per app, apps in the order of installed_apps),
# `apps.<app>` = frappe.get_hooks(app_name=app). The test karat-sdk/tests/hooks_oracle.rs compares the static Rust
# manifest with this file, including the key order.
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
