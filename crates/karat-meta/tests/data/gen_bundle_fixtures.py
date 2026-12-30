# Generator of the fixtures `bundle.<DocType>.oracle.json`: the orjson output of the oracle's
# `get_meta_bundle(doctype)`, the same as `docs` in the response of `frappe.desk.form.load.getdoctype` (without
# user_settings, so it does not write the Redis cache). Run it (read only) from the repo root:
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
#     < crates/karat-meta/tests/data/gen_bundle_fixtures.py
# then copy every line `@@BUNDLE@@[name, json]` to crates/karat-meta/tests/data/bundle.<name_>.oracle.json.
import json

from frappe.desk.form.load import get_meta_bundle
from frappe.utils.data import orjson_dumps
from frappe.utils.response import json_handler

for name in ("KT Simple", "Page", "KT Parent", "DocShare", "User Type", "Web Page"):
    print("@@BUNDLE@@" + json.dumps([name, orjson_dumps(get_meta_bundle(name), default=json_handler)]))
