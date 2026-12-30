# Generator of the fixture `cast.oracle.json`: the oracle's `frappe.utils.data.cast(fieldtype, value)` for Property
# Setter values (text or None), compared with `karat_meta::cast::cast` in `tests/cast_oracle.rs`
# (docs/m2/meta.md 2.1). Pure function: it touches neither the DB nor Redis.
#
# Run it from the repo root:
#
#   docker compose -p karat-oracle cp crates/karat-meta/tests/data/gen_cast_cases.py backend:/tmp/gen_cast_cases.py
#   printf 'exec(open("/tmp/gen_cast_cases.py").read(), {})\n' | docker compose -p karat-oracle exec -T \
#     backend bash -lc 'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1'
#   docker compose -p karat-oracle exec -T -u root backend rm -f /tmp/gen_cast_cases.py
#
# then copy the content of the line `@@CAST@@<json>` to crates/karat-meta/tests/data/cast.oracle.json.
#
# Results are encoded as `{"t": <type>, "v": <value>}`: float/int/str as is, date/datetime ISO, timedelta in
# microseconds, None `null`, exception `{"t": "error", "v": <class name>}`.
import datetime
import json

import frappe
from frappe.utils.data import cast

FIELDTYPES = [
	"Currency",
	"Float",
	"Percent",
	"Int",
	"Check",
	"Data",
	"Text",
	"Small Text",
	"Long Text",
	"Text Editor",
	"Select",
	"Link",
	"Dynamic Link",
	"Date",
	"Datetime",
	"Time",
	"Code",
	"JSON",
	"Rating",
	"Duration",
	"Long Int",
	"Password",
	"Read Only",
	"Table",
	"",
]
VALUES = [
	None,
	"",
	"0",
	"1",
	"-3",
	"5.7",
	" 12 ",
	"1,000.5",
	"1e3",
	"true",
	"True",
	"false",
	"abc",
	"[1]",
	"2026-12-07",
	"2026-12-07 01:02:03.5",
	"2026-12-07 01:02",
	"1:30:00",
	"23:59:59.000001",
	"0:0:0",
]


def enc(v):
	if v is None:
		return {"t": "none", "v": None}
	if isinstance(v, bool):
		return {"t": "bool", "v": v}
	if isinstance(v, int):
		return {"t": "int", "v": v}
	if isinstance(v, float):
		return {"t": "float", "v": v}
	if isinstance(v, str):
		return {"t": "str", "v": v}
	if isinstance(v, datetime.datetime):
		return {"t": "datetime", "v": v.isoformat(sep=" ")}
	if isinstance(v, datetime.date):
		return {"t": "date", "v": v.isoformat()}
	if isinstance(v, datetime.timedelta):
		return {"t": "timedelta", "v": v // datetime.timedelta(microseconds=1)}
	return {"t": type(v).__name__, "v": repr(v)}


cases = []
for ft in FIELDTYPES:
	for val in VALUES:
		try:
			out = enc(cast(ft, val))
		except Exception as e:
			out = {"t": "error", "v": type(e).__name__}
		frappe.local.message_log = []
		cases.append({"fieldtype": ft, "value": val, "out": out})
print("@@CAST@@" + json.dumps(cases))
