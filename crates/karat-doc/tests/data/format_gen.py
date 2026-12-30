# Generator of the golden corpus for `karat_doc::format` and `karat_doc::version::get_diff` (FR-DOC-9, stage S11 M3;
# gaps G6, lifecycle.md 2.16).
#
# Run in the `bench console` of the oracle site as one `exec(base64)`; it only reads the DB (tabCurrency, tabKT Titled,
# meta) and calls pure functions. No document is inserted; the transaction is rolled back at the end:
#
#   B64=$(base64 -w0 crates/karat-doc/tests/data/format_gen.py)
#   docker compose -p karat-oracle exec -T backend bash -c \
#     'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
#     <<<"exec(__import__('base64').b64decode('$B64').decode())" \
#     | grep -o 'FG| .*' | sed 's/^FG| //' | tr -d '\n' > crates/karat-doc/tests/data/format.oracle.json
#
# Content: the real output of the oracle (Python 3.14, frappe v16.63.1, babel 2.18):
# - `utils/formatters.py:format_value(value, df, doc, currency)` for every fieldtype that the Version diff can reach,
#   under several settings profiles (`date_format`, `time_format`, `number_format`, precision, default currency,
#   `hide_currency_symbol`, `use_number_format_from_currency`, `rounding_method`, language). A profile is applied by
#   patching `frappe.locale.get_locale_value`, `frappe.db.get_default`, `frappe.defaults.get_global_default`, and
#   `frappe.get_system_settings`; `frappe.local.field_currency` is emptied for each case.
# - `core/doctype/version/version.py:get_diff(old, new)` for in-memory documents (`frappe.get_doc(dict)`) of KT
#   Validate, KT Simple, and KT Parent: scalar fields, child tables (`added`, `removed`, `row_changed`), the cache
#   `frappe.local.field_currency`, Link titles `show_title_field_in_link`, amend (`_amended_from`).
# - The supporting data that these functions read: rows of tabCurrency and tabKT Titled, the meta of the DocTypes used,
#   the verdict of `babel.core.Locale.parse` for every Language.
#
# Encoding of Python values: None/bool/int/float/str as is, `{"$date": "YYYY-MM-DD"}`,
# `{"$datetime": "YYYY-MM-DD HH:MM:SS.ffffff"}`, `{"$timedelta": microseconds}`, `{"$json": list/dict}`. Results that
# depend on the clock (babel formats `now`/`today` for dates whose `getdate`/`get_datetime` is None) carry
# `"now": [time_before, time_after]` (encoded like the values).

import datetime
import json

import babel
from babel.core import Locale, UnknownLocaleError

import frappe
import frappe.defaults
import frappe.locale
from frappe.core.doctype.version.version import get_diff
from frappe.utils.formatters import format_value

UTC = datetime.UTC
OUT = []


def emit(obj):
	OUT.append(obj)


def enc(v):
	if v is None or isinstance(v, bool | int | str):
		return v
	if isinstance(v, float):
		return v
	if isinstance(v, datetime.datetime):
		d = {"$datetime": v.replace(tzinfo=None).isoformat(" ", "microseconds")}
		if v.tzinfo is not None:
			d["offset"] = int(v.utcoffset().total_seconds())
		return d
	if isinstance(v, datetime.date):
		return {"$date": v.isoformat()}
	if isinstance(v, datetime.timedelta):
		return {"$timedelta": v // datetime.timedelta(microseconds=1)}
	if isinstance(v, datetime.time):
		return {"$time": v.isoformat()}
	if isinstance(v, dict | list):
		return {"$json": v}
	return {"$repr": repr(v), "$type": type(v).__name__}


SITE = {
	"lang": "en",
	"date_format": "dd-mm-yyyy",
	"time_format": "HH:mm:ss",
	"number_format": "#.###,##",
	"currency": "IDR",
	"currency_precision": "",
	"float_precision": "3",
	"hide_currency_symbol": None,
	"use_number_format_from_currency": 0,
	"rounding_method": "Banker's Rounding",
}

PROFILES = {"site": {}}
for f in ["yyyy-mm-dd", "dd/mm/yyyy", "dd.mm.yyyy", "mm/dd/yyyy", "mm-dd-yyyy"]:
	PROFILES["d:" + f] = {"date_format": f}
PROFILES["t:HH:mm"] = {"time_format": "HH:mm"}
for f in [
	"#,###.##",
	"# ###.##",
	"# ###,##",
	"#'###.##",
	"#, ###.##",
	"#,##,###.##",
	"#,###.###",
	"#.###",
	"#,###",
	"#.########",
	"#_###.##",
]:
	PROFILES["n:" + f] = {"number_format": f}
for p in ["0", "3", "5"]:
	PROFILES["cp:" + p] = {"currency_precision": p}
for p in ["2", "6", ""]:
	PROFILES["fp:" + p] = {"float_precision": p}
PROFILES["hide:1"] = {"hide_currency_symbol": "1"}
PROFILES["hide:Yes"] = {"hide_currency_symbol": "Yes"}
PROFILES["ufc"] = {"use_number_format_from_currency": 1}
PROFILES["ufc+cp3"] = {"use_number_format_from_currency": 1, "currency_precision": "3"}
PROFILES["cur:USD"] = {"currency": "USD"}
PROFILES["cur:JPY+ufc"] = {"currency": "JPY", "use_number_format_from_currency": 1}
PROFILES["cur:BHD"] = {"currency": "BHD"}
PROFILES["cur:none"] = {"currency": None}
PROFILES["cur:XYZ"] = {"currency": "XYZ"}
PROFILES["r:commercial"] = {"rounding_method": "Commercial Rounding"}
PROFILES["r:legacy"] = {"rounding_method": "Banker's Rounding (legacy)"}
PROFILES["lang:de"] = {"lang": "de"}
PROFILES["lang:zh-TW"] = {"lang": "zh-TW"}
for f in [
	"d-M-yy",
	"ddd-MM-yyyy",
	"dd 'de' MM yyyy",
	"yyyy/M/d",
	"MMM d, y",
	"dd%mm%yyyy",
	"y-MM-dd",
	"yyyyy.MM.dd",
	"u-D",
	"dd 'it''s' MM",
	"YYYY-mm-dd",
	"dd-mm-yyyy G",
	"ggg",
	"Q/qq yyyy",
]:
	PROFILES["d:" + f] = {"date_format": f}
for f in ["H:m:s", "hh:mm a", "HHH:mm", "HH:mm:ss.SSS", "kk:mm", "KK:mm", "h:mm", "HH:mm:ss A", "HH 'h' mm"]:
	PROFILES["t:" + f] = {"time_format": f}

_orig_get_system_settings = frappe.get_system_settings
CURRENT = dict(SITE)


def apply(profile):
	CURRENT.clear()
	CURRENT.update(SITE)
	CURRENT.update(PROFILES[profile])
	frappe.local.lang = CURRENT["lang"]
	frappe.local.user_date_format = None
	frappe.local.user_time_format = None
	frappe.local.field_currency = None


def fake_locale_value(key, language=None):
	return CURRENT.get(key)


def fake_get_default(key, parent="__default"):
	if key in ("currency", "currency_precision", "float_precision", "date_format", "time_format", "number_format"):
		return CURRENT.get(key)
	return None


def fake_global_default(key, *a, **k):
	if key == "hide_currency_symbol":
		return CURRENT.get("hide_currency_symbol")
	return None


def fake_system_settings(key, *a, **k):
	if key in ("use_number_format_from_currency", "rounding_method"):
		return CURRENT.get(key)
	return _orig_get_system_settings(key, *a, **k)


frappe.locale.get_locale_value = fake_locale_value
frappe.db.get_default = fake_get_default
frappe.defaults.get_global_default = fake_global_default
frappe.get_system_settings = fake_system_settings


def run_format(profile, fieldtype, value, df_extra=None, doc=None, currency=None):
	apply(profile)
	df = frappe._dict(fieldtype=fieldtype, fieldname="f", **(df_extra or {}))
	case = {"p": profile, "ft": fieldtype, "v": enc(value)}
	if df_extra:
		case["df"] = df_extra
	if doc is not None:
		case["doc"] = dump_doc(doc)
	if currency is not None:
		case["cur"] = currency
	before = datetime.datetime.now(UTC).replace(tzinfo=None)
	today_before = datetime.date.today()
	try:
		out = format_value(value, df, doc, currency=currency)
		after = datetime.datetime.now(UTC).replace(tzinfo=None)
		today_after = datetime.date.today()
		case["out"] = enc(out)
		if fieldtype in ("Date", "Datetime") and value:
			# babel formats `now` (naive UTC) or `date.today()` if getdate/get_datetime returns None; the time of the
			# call is recorded so that the Rust test can use the same time.
			parse = frappe.utils.getdate if fieldtype == "Date" else frappe.utils.get_datetime
			try:
				parsed = parse(value)
			except Exception:
				parsed = False
			if parsed is None:
				if fieldtype == "Date":
					case["now"] = [enc(today_before), enc(today_after)]
				else:
					case["now"] = [enc(before), enc(after)]
	except Exception as e:
		case["err"] = [type(e).__name__, str(e)]
	emit({"kind": "format", **case})


PRIVATE = ("_amended_from", "__unsaved", "__islocal", "__link_titles", "absolute_value")


def dump_doc(d):
	cols = set(d.meta.get_valid_columns())
	out = {k: enc(v) for k, v in d.__dict__.items() if k in cols or k in PRIVATE}
	out["doctype"] = d.doctype
	for df in d.meta.get_table_fields():
		out[df.fieldname] = [dump_doc(r) for r in d.get(df.fieldname)]
	return out


def make_doc(doctype, values):
	d = frappe.get_doc({"doctype": doctype, **values})
	return d


# --- format_value ---------------------------------------------------------------------------------------------

DATE_VALUES = [
	datetime.date(2026, 12, 1),
	datetime.date(2026, 1, 5),
	datetime.datetime(2026, 12, 1, 10, 0, 0),
	"2026-12-01",
	"20261201",
	"2026-12-01 10:00:00",
	"2026-12-01T10:00:00",
	"01-12-2026",
	"",
	None,
	0,
	5,
	"0001-01-01",
	datetime.date(1, 1, 1),
	datetime.date(999, 3, 4),
	datetime.timedelta(hours=1),
	1.5,
	["x"],
]
DATETIME_VALUES = [
	datetime.datetime(2026, 12, 1, 10, 0, 0),
	datetime.datetime(2026, 12, 1, 23, 59, 58, 999999),
	datetime.datetime(2026, 12, 1, 0, 0, 0),
	datetime.date(2026, 12, 1),
	"2026-12-01 10:00:00",
	"2026-12-01T10:00:00",
	"2026-12-01 10:00:00.5",
	"2026-12-01 10:00:00.123456",
	"2026-12-01",
	"2026-12-01 10:00",
	"2026-12-01 13:05:09",
	"2026-12-01T10:00:00+07:00",
	"2026-12-01T10:00:00Z",
	"1 Dec 2026 10:00",
	"",
	None,
	0,
	5,
	"0001-01-01 00:00:00",
	datetime.timedelta(hours=1),
	datetime.timedelta(0),
	["x"],
	{"a": 1},
]
TIME_VALUES = [
	datetime.timedelta(hours=10),
	datetime.timedelta(hours=10, minutes=5, seconds=7, microseconds=5),
	datetime.timedelta(hours=13, minutes=1),
	datetime.timedelta(hours=25, minutes=1),
	datetime.timedelta(days=-1, hours=23),
	datetime.timedelta(0),
	datetime.timedelta(seconds=1),
	"10:00:00",
	"10:00",
	"10",
	"1000",
	"100000",
	"10:00:00.5",
	"23:59:59.999999",
	"1:05",
	"10:5",
	"25:00:00",
	"abc",
	"10:00:00+07:00",
	"",
	None,
	datetime.datetime(2026, 12, 1, 10, 30),
	0,
	3600,
	datetime.date(2026, 12, 1),
	"T10:00",
	"10:00:00Z",
	"10:00:00.",
	"10:00:00.1234567",
	"10:00:60",
	"24:00:00",
]
DURATION_VALUES = [0, 1, 59, 60, 3600, 3661, 86400, 90061, 864000, -3700, "3700", 3.7, "abc", None, "", 0.4]
MONEY_VALUES = [
	0,
	0.0,
	1000.5,
	-1234567.891,
	12.345678,
	1.005,
	2.675,
	0.125,
	"1234.5",
	"1,234.5",
	"abc",
	None,
	"",
	123456789012.345,
	0.001,
	-0.004,
	1e16,
	5,
	42.0,
	1.5,
	1.2345,
]
FLOAT_VALUES = MONEY_VALUES + ["1.50", "5.000", "7", 7.25, 1.23456789]
INT_VALUES = ["7", 3.9, "abc", "", None, True, False, 12345678901234, "1e3", -5, 0, "0"]
PERCENT_VALUES = [12.345, "50", 0, None, 33.335, 1e-7, -2.5, 100, "x"]
TEXT_VALUES = ["a\nb", "<p>x</p>\ny", "<br>", "plain", "line1\r\nline2", 5, True, None, "", 1.5, {"a": 1}, ["x"]]

for v in DATE_VALUES:
	run_format("site", "Date", v)
for v in DATETIME_VALUES:
	run_format("site", "Datetime", v)
for v in TIME_VALUES:
	run_format("site", "Time", v)
for v in DURATION_VALUES:
	run_format("site", "Duration", v)
	run_format("site", "Duration", v, {"hide_days": 1})

DATE_PROFILES = [p for p in PROFILES if p.startswith("d:") or p.startswith("lang:")]
TIME_PROFILES = [p for p in PROFILES if p.startswith("t:") or p.startswith("lang:")]
for p in DATE_PROFILES:
	for v in [datetime.date(2026, 12, 1), datetime.date(2026, 3, 9), datetime.date(5, 1, 2), "2026-12-01"]:
		run_format(p, "Date", v)
	for v in [datetime.datetime(2026, 12, 1, 9, 5, 7), "2026-03-09 13:00:00"]:
		run_format(p, "Datetime", v)
for p in TIME_PROFILES:
	for v in [
		datetime.timedelta(hours=9, minutes=5, seconds=7),
		datetime.timedelta(hours=13, minutes=0, seconds=0, microseconds=123456),
		datetime.timedelta(0, 1),
		datetime.timedelta(hours=12),
		"00:30:00",
	]:
		run_format(p, "Time", v)
	for v in [datetime.datetime(2026, 12, 1, 0, 5, 7), datetime.datetime(2026, 12, 1, 12, 0, 0, 500000)]:
		run_format(p, "Datetime", v)

CURRENCY_DOCS = [
	None,
	{"currency": "USD"},
	{"currency": "EUR"},
	{"currency": "JPY"},
	{"currency": "BHD"},
	{"currency": "XYZ"},
	{"currency": "usd"},
	{"currency": ""},
	{"currency": "INR", "absolute_value": 1},
	{"currency": "CHF", "name": "research-s11-cur"},
]
NUM_PROFILES = [p for p in PROFILES if p.split(":")[0] in ("n", "cp", "fp", "hide", "ufc", "ufc+cp3", "cur", "r")]
for p in ["site", *NUM_PROFILES]:
	values = MONEY_VALUES if p == "site" else [0, 1000.5, -1234567.891, 1.005, 2.675, "1234.5", 1.2345, 5, 0.001]
	for v in values:
		run_format(p, "Currency", v)
		run_format(p, "Float", v)
	for v in [1000.5, 1.2345, 2.675]:
		run_format(p, "Currency", v, {"options": "currency"}, make_doc("KT Validate", {"currency": "USD"}))
		run_format(p, "Currency", v, {"options": "currency"}, make_doc("KT Validate", {"currency": "JPY"}))
		run_format(p, "Currency", v, {"options": "currency"}, make_doc("KT Validate", {"currency": "BHD"}))
		run_format(p, "Float", v, {"options": "currency"}, make_doc("KT Validate", {"currency": "JPY"}))
		run_format(p, "Currency", v, {"precision": "4"})
		run_format(p, "Float", v, {"precision": "1"})
		run_format(p, "Percent", v)

for v in MONEY_VALUES:
	for dv in CURRENCY_DOCS:
		doc = make_doc("KT Validate", dv) if dv is not None else None
		run_format("site", "Currency", v, {"options": "currency"}, doc)
	run_format("site", "Currency", v, None, None, "USD")
	run_format("site", "Currency", v, {"precision": "0"})
	run_format("site", "Currency", v, {"precision": "3"})
	run_format("site", "Currency", v, {"print_hide_if_no_value": 1})
	run_format("site", "Currency", v, {"options": "Company:company:default_currency"}, make_doc("KT Validate", {}))
for v in FLOAT_VALUES:
	run_format("site", "Float", v)
	run_format("site", "Float", v, {"precision": "2"})
	run_format("site", "Float", v, {"precision": "0"})
	run_format("site", "Float", v, {"options": "currency"}, make_doc("KT Validate", {"currency": "USD"}))
	run_format("site", "Float", v, {"options": "currency"}, make_doc("KT Validate", {}))
	run_format("site", "Float", v, {"print_hide_if_no_value": 1})
for v in INT_VALUES:
	run_format("site", "Int", v)
	run_format("site", "Int", v, {"print_hide_if_no_value": 1})
for v in PERCENT_VALUES:
	run_format("site", "Percent", v)
	run_format("site", "Percent", v, {"print_hide_if_no_value": 1})
	run_format("r:commercial", "Percent", v)
for ft in ("Text", "Small Text", "Long Text"):
	for v in TEXT_VALUES:
		run_format("site", ft, v)
for ft in ("Data", "Select", "Check", "Code", "HTML Editor", "Text Editor", "Rating", "Phone", "Autocomplete"):
	for v in ["x", "Low", 5, 1, 0, None, "", 1.5, {"a": 1}]:
		run_format("site", ft, v)

LINK_DOCS = [
	None,
	{},
	{"__link_titles": {"KT Titled::kt-titled-1": "Titled One", "DocType::User": "Pengguna"}},
	{"__link_titles": {"KT Titled::5": "Lima"}},
	{"__link_titles": {"KT Titled::kt-titled-1": None}},
	{"__link_titles": {"KT Titled::kt-titled-1": 7}},
	{"__link_titles": "x"},
	{"__link_titles": ["x"]},
	{"__link_titles": {}},
]
for v in ["kt-titled-1", "", None, 5, "User"]:
	for dv in LINK_DOCS:
		doc = make_doc("KT Types", dv) if dv is not None else None
		run_format("site", "Link", v, {"options": "KT Titled"}, doc)
		run_format("site", "Link", v, {}, doc)
		run_format("site", "Dynamic Link", v, {"options": "ref_doctype", "parent": "KT Types"}, doc)
		run_format("site", "Dynamic Link", v, {"options": "ref_doctype"}, doc)
		run_format("site", "Dynamic Link", v, {"options": "nope", "parent": "KT Types"}, doc)


# --- get_diff -------------------------------------------------------------------------------------------------


def row(name, idx, **kv):
	return {"name": name, "idx": idx, **kv}


def run_diff(label, doctype, old_values, new_values, profile="site", new_flags=None):
	apply(profile)
	old = make_doc(doctype, old_values)
	new = make_doc(doctype, new_values)
	for k, v in (new_flags or {}).items():
		setattr(new.flags, k, v)
	case = {"label": label, "p": profile, "doctype": doctype}

	case["old"] = dump_doc(old)
	case["new"] = dump_doc(new)
	if new_flags:
		case["flags"] = {k: enc(v) for k, v in new_flags.items()}
	try:
		diff = get_diff(old, new)
		case["out"] = None if diff is None else frappe.as_json(diff, indent=None, separators=(",", ":"))
	except Exception as e:
		case["err"] = [type(e).__name__, str(e)]
	emit({"kind": "diff", **case})


BASE = {
	"name": "research-s11-d1",
	"docstatus": 0,
	"title": "research-s11-a",
	"posting_date": datetime.date(2026, 12, 1),
	"posting_dt": datetime.datetime(2026, 12, 1, 10, 0, 0),
	"start_time": datetime.timedelta(hours=10),
	"duration": 3700,
	"rate": 12.5,
	"currency": "USD",
	"price": 1000.5,
	"ratio": 1.234,
	"qty": 2.5,
	"big_count": 7,
	"priority": "Low",
	"markdown": "# hi",
	"titled": "kt-titled-1",
	"requested_by": "Administrator",
	"raw_html": "a\nb",
	"remarks": None,
	"code": None,
	"items": [row("row-aaaa1", 1, item="r1", qty=1, rate=2.0), row("row-aaaa2", 2, item="r2", qty=3, rate=0.0)],
	"tags": [row("tag-aaaa1", 1, simple="kt-simple-seed-1")],
	"fixed_tags": [],
}


NEW_SAME_TEXT = {
	**{k: v for k, v in BASE.items()},
	"posting_date": "2026-12-01",
	"posting_dt": "2026-12-01 10:00:00",
	"start_time": "10:00:00",
	"duration": "3700",
	"rate": "12.5",
	"qty": "2.5",
}
run_diff("no_changes", "KT Validate", BASE, BASE)
run_diff("same_text", "KT Validate", BASE, NEW_SAME_TEXT)
run_diff(
	"scalars",
	"KT Validate",
	BASE,
	{
		**BASE,
		"posting_dt": "2026-12-02 11:30:15",
		"start_time": "11:00",
		"duration": 90061,
		"rate": 99,
		"currency": "EUR",
		"price": 2500.25,
		"ratio": 5,
		"qty": 3,
		"big_count": 8,
		"priority": "High",
		"markdown": "# ho",
		"titled": "kt-titled-2",
		"raw_html": "<p>x</p>",
		"posting_date": "2026-12-03",
		"remarks": "baru\nbaris",
	},
)
run_diff(
	"cleared",
	"KT Validate",
	BASE,
	{**BASE, "titled": "", "posting_dt": None, "start_time": None, "posting_date": "", "price": 0, "rate": None},
)
run_diff("from_empty", "KT Validate", {**BASE, "titled": None, "price": 0}, {**BASE, "titled": "kt-titled-3", "price": 5})
run_diff("title_missing", "KT Validate", BASE, {**BASE, "titled": "kt-titled-x"})
run_diff("currency_empty", "KT Validate", BASE, {**BASE, "currency": "", "price": 7})
run_diff("currency_only", "KT Validate", BASE, {**BASE, "currency": "JPY"})
run_diff("currency_from_zero", "KT Validate", {**BASE, "price": 0}, {**BASE, "currency": "JPY", "price": 1234.5})
run_diff("name_docstatus", "KT Validate", BASE, {**BASE, "name": "research-s11-d2", "docstatus": 1})
run_diff(
	"child_full",
	"KT Validate",
	BASE,
	{
		**BASE,
		"items": [
			row("row-aaaa1", 1, item="r1", qty=5, rate=3.5),
			row("row-bbbb3", 2, item="r3", qty=9, __unsaved=1),
		],
		"tags": [row("tag-aaaa1", 1, simple="kt-simple-seed-2")],
	},
)
run_diff(
	"child_order",
	"KT Validate",
	BASE,
	{**BASE, "items": [row("row-aaaa2", 1, item="r2", qty=3, rate=0.0), row("row-aaaa1", 2, item="r1b", qty=1, rate=2)]},
)
run_diff("child_add_only", "KT Validate", {**BASE, "items": []}, {**BASE, "items": [row("row-cccc1", 1, item="n", note="x\ny")]})
run_diff("child_delete_all", "KT Validate", BASE, {**BASE, "items": [], "tags": []})
run_diff("child_without_name", "KT Validate", BASE, {**BASE, "items": [*BASE["items"], {"item": "tanpa-nama", "idx": 3}]})
run_diff(
	"child_parent_currency",
	"KT Validate",
	{**BASE, "items": [row("row-aaaa1", 1, item="r1", rate=2.0)]},
	{**BASE, "currency": "EUR", "items": [row("row-aaaa1", 1, item="r1", rate=2.5)]},
)
run_diff(
	"amend",
	"KT Validate",
	{**BASE, "docstatus": 2},
	{
		**BASE,
		"name": "research-s11-d1-1",
		"amended_from": "research-s11-d1",
		"docstatus": 0,
		"items": [
			{**row("row-new01", 1, item="r1", qty=1, rate=2.0), "_amended_from": "row-aaaa1"},
			{**row("row-new02", 2, item="r2", qty=4, rate=0.0), "_amended_from": "row-aaaa2"},
		],
		"tags": [{**row("tag-new01", 1, simple="kt-simple-seed-1"), "_amended_from": "tag-aaaa1"}],
	},
)
run_diff(
	"amend_without_marker",
	"KT Validate",
	{**BASE, "docstatus": 2},
	{
		**BASE,
		"name": "research-s11-d1-1",
		"amended_from": "research-s11-d1",
		"docstatus": 0,
		"items": [row("row-new01", 1, item="r1", qty=1, rate=2.0)],
	},
)
run_diff(
	"amend_other_source",
	"KT Validate",
	{**BASE, "docstatus": 2},
	{
		**BASE,
		"name": "research-s11-d1-1",
		"amended_from": "research-s11-zz",
		"items": [{**row("row-new01", 1, item="r1", qty=1, rate=2.0), "_amended_from": "row-aaaa1"}],
	},
)
run_diff("flags", "KT Validate", BASE, {**BASE, "title": "x"}, new_flags={"via_data_import": "imp-1", "updater_reference": {"doctype": "X", "docname": "y"}})
run_diff("unicode", "KT Validate", BASE, {**BASE, "title": "ééé ☃ \U0001f600"})
run_diff("ufc_cache", "KT Validate", BASE, {**BASE, "currency": "JPY", "price": 1234.5}, profile="ufc")
run_diff("ufc_cache_bhd", "KT Validate", BASE, {**BASE, "currency": "BHD", "price": 1234.5678}, profile="ufc")
for p in ["d:mm/dd/yyyy", "t:HH:mm", "n:#,###.##", "cur:USD", "cp:3", "lang:de"]:
	run_diff("profile", "KT Validate", BASE, {**BASE, "posting_dt": "2026-12-02 11:30:15", "start_time": "11:00", "rate": 99, "price": 5, "qty": 3}, profile=p)

KS = {
	"name": "research-s11-s1",
	"docstatus": 0,
	"title": "research-s11-ks",
	"qty": 5,
	"rate": 12.345678,
	"amount": 0.0,
	"status": "Open",
	"posting_date": None,
	"user": None,
	"notes": None,
}
run_diff(
	"kt_simple",
	"KT Simple",
	KS,
	{**KS, "title": "x", "qty": "7", "rate": 1000.5, "amount": 42, "status": "Closed", "posting_date": "2026-12-07", "user": "Administrator", "notes": "<p>a</p>"},
)
run_diff("kt_simple_zero", "KT Simple", KS, {**KS, "qty": 0, "rate": 0, "amount": "0"})
KP = {"name": "research-s11-p1", "docstatus": 0, "title": "p", "total": 5.0, "items": [row("kc-1", 1, item="a", qty=1.0, rate=0.0), row("kc-2", 2, item="b", qty=3.0, rate=4.0)]}
run_diff(
	"kt_parent",
	"KT Parent",
	KP,
	{**KP, "total": 6, "items": [row("kc-1", 1, item="a", qty=7, rate=0), row("kc-3", 2, item="c", qty=5, __unsaved=1)]},
)

# --- data pendukung ---------------------------------------------------------------------------------------------

frappe.local.lang = "en"
langs = []
for n in frappe.get_all("Language", pluck="name", order_by="name"):
	try:
		Locale.parse(n.replace("-", "_"))
		langs.append([n, True])
	except (UnknownLocaleError, ValueError):
		langs.append([n, False])
currencies = frappe.db.sql(
	"select name, symbol, symbol_on_right, fraction_units, number_format from tabCurrency order by name", as_dict=True
)
titled = frappe.db.sql("select name, title from `tabKT Titled` order by name", as_dict=True)


def meta_dump(dt):
	m = frappe.get_meta(dt)
	keys = (
		"fieldname",
		"fieldtype",
		"options",
		"precision",
		"hide_days",
		"is_virtual",
		"label",
		"parent",
		"print_hide_if_no_value",
		"reqd",
		"default",
		"length",
		"no_copy",
	)
	return {
		"name": dt,
		"attrs": {
			k: m.get(k)
			for k in ("title_field", "show_title_field_in_link", "istable", "issingle", "track_changes", "is_submittable", "autoname")
		},
		"fields": [{k: f.get(k) for k in keys if f.get(k) not in (None, "", 0)} for f in m.fields],
	}


metas = [
	meta_dump(dt)
	for dt in ("KT Validate", "KT Validate Row", "KT Validate Tag", "KT Simple", "KT Parent", "KT Child", "KT Titled", "KT Types")
]
emit(
	{
		"kind": "data",
		"babel": babel.__version__,
		"languages": langs,
		"currencies": [{k: enc(v) for k, v in c.items()} for c in currencies],
		"titled": titled,
		"metas": metas,
		"site": SITE,
		"profiles": PROFILES,
		"today_is_utc": datetime.date.today() == datetime.datetime.now(UTC).date(),
	}
)

frappe.db.rollback()
payload = json.dumps({"cases": OUT}, ensure_ascii=True, sort_keys=False, default=str)
# One line per chunk so that the IPython wrapper does not cut it; the caller puts it together again.
for i in range(0, len(payload), 4000):
	print("FG| " + payload[i : i + 4000])
