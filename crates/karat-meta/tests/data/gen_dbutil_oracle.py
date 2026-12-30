# Generator of the fixture `dbutil.oracle.json`: results of the oracle's `frappe.db` utilities (database/database.py:
# get_value, get_values, get_values_from_single, get_singles_dict, get_single_value, exists, count, a_row_exists) on
# snapshot v3, which `tests/dbutil_db.rs` compares with `karat_db::query::dbutil` on a private DB restored from the
# same snapshot (FR-DB-6, FR-DB-7, stage M2 S7).
#
# Each case: {"fn", "args", "res" | "err"}. Values are tagged with the Python type (`{"int": 1}`, `{"float": 1.5}`,
# `{"date": "..."}`, `{"datetime": "..."}`, `{"timedelta_us": n}`, `{"dict": [[k, v], ...]}`, `{"list": [...]}`
# for lists and tuples, str as is, None = null). Errors: `{"exc": type(e).__name__, "msg": str(e)}` with the name of
# the oracle DB replaced by `<db>`.
#
# No writes: only SELECT; `frappe.client_cache.set_value`, `frappe.cache.set_value`, `frappe.cache.hset` are made
# no-ops, `value_cache` is emptied for each case, and then a rollback.
#
# Run it from the repo root:
#
#   docker compose -p karat-oracle cp crates/karat-meta/tests/data/gen_dbutil_oracle.py backend:/tmp/gen_dbutil_oracle.py
#   printf 'exec(open("/tmp/gen_dbutil_oracle.py").read(), {})\n' | docker compose -p karat-oracle exec -T \
#     backend bash -lc 'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1' > /tmp/dbutil.out
#   docker compose -p karat-oracle exec -T -u root backend rm -f /tmp/gen_dbutil_oracle.py
#   grep -o '@@DBUTIL@@.*' /tmp/dbutil.out | sed 's/^@@DBUTIL@@//' | python3 -c 'import json, sys; print("[\n"
#     + ",\n".join(json.dumps(json.loads(l), ensure_ascii=False, separators=(",", ":")) for l in sys.stdin)
#     + "\n]")' > crates/karat-meta/tests/data/dbutil.oracle.json
import datetime
import json
from decimal import Decimal

import frappe

frappe.client_cache.set_value = lambda *a, **k: None
frappe.cache.set_value = lambda *a, **k: None
frappe.cache.hset = lambda *a, **k: None
DB = frappe.conf.db_name


def tag(v):
	if v is None:
		return None
	if isinstance(v, bool):
		return {"bool": v}
	if isinstance(v, int):
		return {"int": v}
	if isinstance(v, float):
		return {"float": v}
	if isinstance(v, Decimal):
		return {"decimal": str(v)}
	if isinstance(v, str):
		return v
	if isinstance(v, datetime.datetime):
		return {"datetime": str(v)}
	if isinstance(v, datetime.date):
		return {"date": str(v)}
	if isinstance(v, datetime.timedelta):
		return {"timedelta_us": (v.days * 86400 + v.seconds) * 1000000 + v.microseconds}
	if isinstance(v, dict):
		return {"dict": [[k, tag(x)] for k, x in v.items()]}
	if isinstance(v, list | tuple):
		return {"list": [tag(x) for x in v]}
	return {"repr": repr(v)}


def run(fn, args, call):
	frappe.db.value_cache.clear()
	frappe.local.message_log = []
	out = {"fn": fn, "args": args}
	try:
		out["res"] = tag(call())
	except Exception as e:
		out["err"] = {"exc": type(e).__name__, "msg": str(e).replace(DB, "<db>")}
	print("@@DBUTIL@@" + json.dumps(out, ensure_ascii=False))


def gv(**a):
	args = dict(a)
	dt, filters, fieldname = a.pop("doctype"), a.pop("filters", None), a.pop("fieldname", "name")
	run("get_value", args, lambda: frappe.db.get_value(dt, filters, fieldname, **a))


def gvs(**a):
	args = dict(a)
	dt, filters, fieldname = a.pop("doctype"), a.pop("filters", None), a.pop("fieldname", "name")
	run("get_values", args, lambda: frappe.db.get_values(dt, filters, fieldname, **a))


S = "KT Simple"
SEED = "kt-simple-seed-1"
# get_value: name, list of fields, as_dict, "*", filter list (explicit order and meta order), empty filter list, missing
# row, missing column (with and without ignore), missing table (ignore), invalid DocType (ignore).
gv(doctype=S, filters=SEED, fieldname="title")
gv(doctype=S, filters=SEED, fieldname=["title", "qty", "rate"])
gv(doctype=S, filters=SEED, fieldname=["title", "qty"], as_dict=True)
gv(doctype=S, filters=SEED, fieldname="title", as_dict=True)
gv(doctype=S, filters={"name": SEED}, fieldname="*")
gv(doctype=S, filters=[["name", "like", "kt-m2-00%"]], fieldname="name", order_by="name asc")
gv(doctype=S, filters=[["name", "like", "kt-m2-00%"]], fieldname=["name", "status"], order_by="name desc")
gv(doctype=S, filters=[["name", "like", "kt-m2-00%"], None], fieldname="name")
gv(doctype=S, filters=[None], fieldname="name")
gv(doctype=S, filters={"status": "Open", "name": ["like", "kt-m2-%"]}, fieldname="name", order_by="name asc")
gv(doctype=S, filters="nope", fieldname="title")
gv(doctype=S, filters=SEED, fieldname="nope")
gv(doctype=S, filters=SEED, fieldname="nope", ignore=True)
gv(doctype="Nope DT", filters="x", fieldname="name", ignore=True)
gv(doctype="KT.Simple", filters="x", fieldname="name", ignore=True)
gv(doctype=S, filters=SEED, fieldname="name", pluck=True)
gv(doctype=S, filters=SEED, fieldname="qty", pluck=True)
gv(doctype=S, filters=None, fieldname="name")
gv(doctype="KT Types", filters={"name": ["like", "ktt-00%"]}, fieldname=["name", "posting_dt", "start_time", "pct"], order_by="name asc")
gv(doctype="DocType", filters="KT Simple", fieldname=["module", "istable"])
# Single: without a filter, list of fields (tuple), "*" (None bug), "*" as_dict, filter = DocType name, filter dict (an
# ordinary query on tabKT Single -> 1146).
gv(doctype="KT Single", filters=None, fieldname="company_name")
gv(doctype="KT Single", filters=None, fieldname=["company_name", "max_items", "nope"])
gv(doctype="KT Single", filters=None, fieldname=["rate", "start_date"], as_dict=True)
gv(doctype="KT Single", filters=None, fieldname="*")
gv(doctype="KT Single", filters=None, fieldname="*", as_dict=True)
gv(doctype="KT Single", filters="KT Single", fieldname="rate")
gv(doctype="KT Single", filters={"enabled": 1}, fieldname="company_name")
gv(doctype="KT Single", filters=None, fieldname="modified")
gv(doctype="KT Single", filters=None, fieldname="enabled", pluck=True)
gvs(doctype=S, filters=[["name", "like", "kt-m2-00%"]], fieldname="name", order_by="name asc", pluck=True)
gvs(doctype=S, filters=[["name", "like", "kt-m2-00%"]], fieldname=["name"], order_by="name asc", distinct=True)
gvs(doctype=S, filters=SEED, fieldname=["name", "title"], as_dict=True, update={"x": 1})
gvs(doctype="KT Single", filters=None, fieldname=["company_name"], update={"x": 1}, as_dict=True)


# get_values_from_single directly (used by frappe.client.get_value for a Single).
def gvfs(fields, filters, as_dict=False):
	run(
		"get_values_from_single",
		{"fields": fields, "filters": filters, "doctype": "KT Single", "as_dict": as_dict},
		lambda: frappe.db.get_values_from_single(fields, filters, "KT Single", as_dict=as_dict),
	)


gvfs(["company_name", "rate", "start_date", "enabled", "max_items"], None)
gvfs(["company_name", "rate"], None, True)
gvfs(["max_items", "nope", "docstatus", "idx", "creation"], None, True)
gvfs(["max_items", "nope", "docstatus", "creation"], None)
gvfs(["company_name"], {"enabled": 1})
gvfs(["company_name"], {"enabled": "1"})
gvfs(["company_name"], {"enabled": True, "rate": 1234.5})
gvfs(["company_name", "nope"], {"enabled": 1}, True)
gvfs(["company_name"], {"nope": None})
gvfs("*", None)
gvfs("*", None, True)

for dt in ["KT Single", "System Settings", "Nope DT"]:
	for cast in [False, True]:
		run(
			"get_singles_dict",
			{"doctype": dt, "cast": cast},
			lambda dt=dt, cast=cast: frappe.db.get_singles_dict(dt, cast=cast),
		)

for dt, f in [
	("KT Single", "rate"),
	("KT Single", "start_date"),
	("KT Single", "enabled"),
	("KT Single", "company_name"),
	("KT Single", "max_items"),
	("KT Single", "modified"),
	("KT Single", "creation"),
	("KT Single", "docstatus"),
	("KT Single", "owner"),
	("KT Single", "nope"),
	("System Settings", "time_zone"),
	("System Settings", "first_day_of_the_week"),
	("System Settings", "session_expiry"),
	("Nope DT", "x"),
]:
	run("get_single_value", {"doctype": dt, "fieldname": f}, lambda dt=dt, f=f: frappe.db.get_single_value(dt, f))

for dt, dn in [
	(S, SEED),
	(S, SEED.upper()),
	(S, "nope"),
	("KT Single", "KT Single"),
	("Nope DT", "x"),
	(S, {"title": "nope-title"}),
	({"doctype": S, "name": SEED}, None),
	(S, [["name", "like", "kt-m2-01%"]]),
	("DocType", "DocType"),
]:
	run("exists", {"dt": dt, "dn": dn}, lambda dt=dt, dn=dn: frappe.db.exists(dt, dn))

for filters, distinct in [
	([["name", "like", "kt-m2-%"]], True),
	({"status": "Open", "name": ["like", "kt-m2-%"]}, True),
	([["name", "like", "kt-m2-%"]], False),
	({"name": ["like", "ktt-%"]}, True),
]:
	dt = "KT Types" if "ktt" in json.dumps(filters) else S
	run(
		"count",
		{"doctype": dt, "filters": filters, "distinct": distinct},
		lambda dt=dt, filters=filters, distinct=distinct: frappe.db.count(dt, filters, distinct=distinct),
	)

for dt in [S, "KT Single", "Nope DT"]:
	run("a_row_exists", {"doctype": dt}, lambda dt=dt: bool(frappe.db.a_row_exists(dt)))

frappe.db.rollback()
