# Pembangkit fixture `bundle.<DocType>.oracle.json`: keluaran orjson `get_meta_bundle(doctype)` oracle, sama dengan
# `docs` respons `frappe.desk.form.load.getdoctype` (tanpa user_settings, jadi tidak menulis cache Redis).
# Jalankan (baca saja) dari root repo:
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
#     < crates/karat-meta/tests/data/gen_bundle_fixtures.py
# lalu salin tiap baris `@@BUNDLE@@[nama, json]` ke crates/karat-meta/tests/data/bundle.<nama_>.oracle.json.
import json

from frappe.desk.form.load import get_meta_bundle
from frappe.utils.data import orjson_dumps
from frappe.utils.response import json_handler

for name in ("KT Simple", "Page", "KT Parent", "DocShare", "User Type", "Web Page"):
    print("@@BUNDLE@@" + json.dumps([name, orjson_dumps(get_meta_bundle(name), default=json_handler)]))
