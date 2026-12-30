# Generator of the fixture for the tests of the karat-core JSON encoder (D-11, gaps C13).
#
# Run in the oracle backend container (read only, without a site):
#
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench/sites && ../env/bin/python -I -' \
#     < crates/karat-core/tests/data/gen_json_fixtures.py \
#     > crates/karat-core/tests/data/json_fixtures.json
#
# Content: the real output of `frappe.utils.orjson_dumps`, `frappe.as_json`, `json.dumps`, `repr(float)`,
# `frappe.utils.format_timedelta`, the double-encoded `_server_messages` (`utils/response.py:_make_logs_v1`), and
# `frappe.utils.html_utils.clean_html`.

import datetime
import json
import math
import random
import struct
import sys

import orjson

import frappe
from frappe.utils import format_timedelta, orjson_dumps
from frappe.utils.html_utils import clean_html


def bits(x):
	return struct.unpack("<Q", struct.pack("<d", x))[0]


def from_bits(b):
	return struct.unpack("<d", struct.pack("<Q", b))[0]


rng = random.Random(20261207)

floats = [
	0.0, -0.0, 1.0, -1.0, 0.1, 0.5, 2.5, 100.0, 1000.5, 51.0, 12.345678901, 12.3456789012, 3.14159,
	0.30000000000000004, 123456789012.12346, 1e15, 1e16, 1e17, 1e21, 1e22, 1e23, 1.5e300, -1e16,
	1000000000000000.0, 9007199254740992.0, 9007199254740993.0, 99999999999999990.0, 1.2345678901234568e17,
	5e-324, 2.2250738585072014e-308, 1.7976931348623157e308, 0.001, 1e-4, 1e-5, 1e-6, 1e-7, 0.0000123,
	2.5e-5, 123e-20, -1e-6, 4.35, 60.0, 59.9999999, 0.1 + 0.2, 1 / 3, 2 / 3, 1e100, 1e-100,
	float("nan"), float("inf"), float("-inf"),
]
for _ in range(400):
	floats.append(from_bits(rng.getrandbits(64)))
for _ in range(300):
	floats.append(rng.uniform(-1e6, 1e6))
for e in range(-30, 31):
	floats.append(rng.random() * 10.0**e)
	floats.append(-rng.random() * 10.0**e)
	floats.append(10.0**e)


# G1D-3 (review G1): values exactly halfway between two shortest-digit candidates; `repr` (`Python/dtoa.c:_Py_dg_dtoa`
# mode 0) and orjson (ryu) choose the even digit, Rust's `{:e}` rounds up. Made with a separate random generator so that
# the cases above do not shift.
def is_tie(f):
	from decimal import Decimal

	d = Decimal(repr(f))
	exact = Decimal(f)
	step = Decimal((0, (1,), d.as_tuple().exponent))
	return any(
		abs(exact - o) == abs(exact - d) and float(o) == f for o in (d - step, d + step)
	)


tie_rng = random.Random(20261215)
ties = [1893768855040000.25, 1728000000001000.25, -1893768855040000.25]
for _ in range(40):
	n = tie_rng.randrange(2**50, 2**51)
	ties += [n + 0.25, n + 0.75]
assert all(is_tie(abs(f)) for f in ties)
floats += ties

float_cases = []
for f in floats:
	finite = math.isfinite(f)
	float_cases.append(
		{
			"bits": str(bits(f)),
			"orjson": orjson.dumps(f).decode(),
			"repr": repr(f),
			"json_dumps": json.dumps(f),
		}
	)

micros = [
	0, 1, 2, 10, 15, 99, 100, 101, 1000, 10000, 100000, 500000, 999999, 1000000, 5500000, 59999999,
	60000000, 3599999999, 3600000000, 45296000000, 3723500000, -1, -1000000, -3600000000, -5400000000,
	(838 * 3600 + 59 * 60 + 59) * 1000000, -(838 * 3600 + 59 * 60 + 59) * 1000000, (26 * 3600) * 1000000 + 5000010,
	(9 * 3600 + 5 * 60 + 7) * 1000000, 86400000000, 86400000001, -86400000001,
]
for _ in range(400):
	micros.append(rng.randint(-(839 * 3600) * 1000000, (839 * 3600) * 1000000))
for _ in range(200):
	micros.append(rng.randint(0, 120) * 1000000 + rng.randint(0, 999999))
for _ in range(100):
	micros.append(rng.randint(-120, 120) * 1000000 + rng.choice([1, 2, 5, 10, 12, 50, 99, 100, 120, 999]))

timedelta_cases = [[m, format_timedelta(datetime.timedelta(microseconds=m))] for m in micros]

values = [
	{},
	[],
	{"a": {}, "b": [], "c": [[]], "d": [{}]},
	{"z": 1, "a": [1, 2.5, {"y": None, "x": True}], "M": False, "_": 0},
	{"B": 1, "a": 2, "_b": 3, "Z": 4, "é": 5, "中": 6, "😀": 7, "": 8, "a b": 9, "A": 10},
	{"s": "é ü 中文 😀 ß"},
	{"s": "\"quote\" \\ / \n\t\r\b\f \x00 \x01 \x1f \x7f \x80     ﻿"},
	{"n": [0, -1, 1, 2**53, 2**63 - 1, -(2**63), 2**64 - 1]},
	{"f": [0.0, -0.0, 1.5, 1e16, 1e-5, 1e-6, 1e-7, 1e22, 123456789.123, 0.1, 1000.5, 5e-324]},
	["x", 1, None, True, False, {"k": "v"}],
	{"nested": {"deep": {"deeper": {"list": [1, {"a": [2, 3]}, "x"]}}}},
	{"message": "Saved", "as_table": False, "title": "Message", "indicator": "green", "alert": 1},
	{"added": [], "changed": [["qty", "3", "5"]], "data_import": None, "removed": [], "row_changed": [], "updater_reference": None},
	"just a string é",
	12.5,
	None,
	True,
]

value_cases = []
for v in values:
	value_cases.append(
		{
			"input": json.dumps(v),
			"orjson_dumps": orjson_dumps(v),
			"as_json_compact": frappe.as_json(v, indent=None, separators=(",", ":")),
			"as_json": frappe.as_json(v),
			"py_json_dumps": json.dumps(v),
		}
	)

message_logs = [
	[{"message": "Saved", "as_table": False, "title": "Message", "indicator": "green", "alert": 1}],
	[
		{"message": "App foo is not installed", "as_table": False, "title": "Message", "indicator": "red", "raise_exception": 1, "__frappe_exc_id": "abc"},
		{"message": "Gagal: é \"q\" \\ 中文", "as_table": False, "title": "Message"},
	],
]
server_messages_cases = [
	{"input": json.dumps(log), "server_messages": orjson.dumps([orjson.dumps(d).decode() for d in log]).decode()}
	for log in message_logs
]

clean_html_inputs = [
	"Saved",
	"a & b",
	"x < y",
	"x > y",
	"it's \"quoted\"",
	"<p>ok</p>",
	"<script>alert(1)</script>tail",
	"No module named 'frappe.nope'",
	"Failed to get method for command <b>x</b> with 'x'",
	"<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>frappe.utils.data.now</strong> is not whitelisted.</div>",
	"a &amp; b",
	"Karat M1: fitur",
	"é ü 中文",
	"line1\nline2",
]
clean_html_cases = [[s, clean_html(s)] for s in clean_html_inputs]

out = {
	"generated_by": "crates/karat-core/tests/data/gen_json_fixtures.py",
	"python": sys.version.split()[0],
	"orjson": orjson.__version__,
	"frappe": frappe.__version__,
	"floats": float_cases,
	"timedelta": timedelta_cases,
	"values": value_cases,
	"server_messages": server_messages_cases,
	"clean_html": clean_html_cases,
}
sys.stdout.write(json.dumps(out, indent=1))
sys.stdout.write("\n")
