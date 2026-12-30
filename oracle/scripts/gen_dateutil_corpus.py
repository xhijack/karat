"""Generator of the golden corpus of python-dateutil 2.9.0.post0 (`dateutil.parser.parse`) and of the Frappe date/time
wrappers for Karat (S23, U3: S-META-09, S-QUERY-05, S-DOC-15; docs/m5/plan.md section 3.2 S23).

Pure computation (no site, no DB, no network), so it runs in a throw-away container of the pinned oracle image, not in
the live oracle container (plan section 9 "Oracle, Redis, port, DB, disk, docker"):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_dateutil_corpus.py \
      > crates/karat-core/tests/data/dateutil_corpus.jsonl

Upstream paths that `crates/karat-core/src/dateutil/` replicates:

- `dateutil/parser/_parser.py:parser.parse` (`_timelex`, `parserinfo`, `_ymd.resolve_ymd`, `_parse`,
  `_parse_numeric_token`, `_build_naive`, `_build_tzaware`) through `DEFAULTPARSER`, without `tzinfos`, `fuzzy` off;
- the wrappers in `frappe/utils/data.py`: `getdate` (with and without `parse_day_first`), `get_datetime`,
  `get_timedelta`, `to_timedelta`, `get_time`, and `convert_type_for_between_filters`.

Values that depend on the time of the process are pinned so that the corpus can be generated again identically:

- `default` of `parser.parse` (by default `datetime.now()` at midnight) is given explicitly per line (`default`); for
  the Frappe wrappers `DEFAULTPARSER.parse` is wrapped so that `default=None` becomes `FRAPPE_DEFAULT`;
- `parserinfo._year`/`_century` (the year of `time.localtime()` at import, used by `convertyear` for two-digit years)
  are pinned to 2026/2000 (column `year`);
- `time.tzname` of this container is `('UTC', 'UTC')` (printed in the `meta` line), the same as in the live oracle
  container without `TZ`.

Each JSON line:

- `{"kind": "meta", ...}`: library and Python versions.
- `{"kind": "parse", "s": text, "dayfirst": bool, "default": "YYYY-MM-DDTHH:MM:SS", "year": 2026, "r": result}`;
- `{"kind": "frappe", "fn": name, "s": text, "r": result}` with `default` `FRAPPE_DEFAULT`.

`r` = `{"ok": value}` or `{"exc": class name, "mod": module, "args": [str(a)...], "str": str(e)}` (`str` only if it
differs from a one-element `args`). A datetime value is
`{"dt": "YYYY-MM-DDTHH:MM:SS.ffffff", "tz": null | ["local"] | ["utc"] | ["offset", seconds, name]}`; date `{"date":
"YYYY-MM-DD"}`; time `{"time": "HH:MM:SS.ffffff", "tz": ...}`; timedelta `{"td": microseconds}`; None `{"none": true}`.
`frappe.throw` is replaced by a marker (`exc` `Throw`, `str` = the message) so that no site is needed.
"""

import datetime
import decimal
import json
import random
import string
import sys
import time
import warnings

import dateutil
from dateutil import tz
from dateutil.parser import _parser as dup

import frappe
import frappe.utils.data as fdata

warnings.simplefilter("ignore")

SEED = 0xDA7E0721
YEAR = 2026
INFO = dup.DEFAULTPARSER.info
INFO._year = YEAR
INFO._century = YEAR // 100 * 100

FRAPPE_DEFAULT = datetime.datetime(2026, 12, 19)
DEFAULTS = [
	datetime.datetime(2026, 12, 19),
	datetime.datetime(2026, 1, 31),
	datetime.datetime(2024, 2, 29),
]

_orig_parse = dup.DEFAULTPARSER.parse


def _fixed_parse(timestr, default=None, **kwargs):
	return _orig_parse(timestr, default=default or FRAPPE_DEFAULT, **kwargs)


dup.DEFAULTPARSER.parse = _fixed_parse


class Throw(Exception):
	pass


def _throw(msg, exc=None, title=None, *args, **kwargs):
	raise Throw(msg)


frappe.throw = _throw
frappe._ = lambda s, *a, **k: s


def tzenc(t):
	if t is None:
		return None
	if isinstance(t, tz.tzlocal):
		return ["local"]
	if isinstance(t, tz.tzutc):
		return ["utc"]
	if isinstance(t, tz.tzoffset):
		return ["offset", int(t._offset.total_seconds()), t._name]
	return ["other", repr(t)]


def enc(v):
	if v is None:
		return {"none": True}
	if isinstance(v, datetime.datetime):
		return {"dt": v.replace(tzinfo=None).isoformat(timespec="microseconds"), "tz": tzenc(v.tzinfo)}
	if isinstance(v, datetime.date):
		return {"date": v.isoformat()}
	if isinstance(v, datetime.time):
		return {"time": v.replace(tzinfo=None).isoformat(timespec="microseconds"), "tz": tzenc(v.tzinfo)}
	if isinstance(v, datetime.timedelta):
		return {"td": (v.days * 86400 + v.seconds) * 1000000 + v.microseconds}
	return {"other": repr(v)}


def run(fn):
	try:
		return {"ok": enc(fn())}
	except Exception as e:  # noqa: BLE001 - the corpus records every error class
		out = {"exc": type(e).__name__, "mod": type(e).__module__, "args": [str(a) for a in e.args]}
		if [str(e)] != out["args"]:
			out["str"] = str(e)
		return out


FIXED = [
	# ISO forms and their variants
	"2026-12-07",
	"2026-12-07 10:00",
	"2026-12-07T10:00:00.123456",
	"2026-12-07 10:00:00.1234567",
	"20261207",
	"20261207T1030",
	"20261207T103045",
	"20261207T103045.5",
	"2026-12-07T10:00:00Z",
	"2026-12-07T10:00:00z",
	"2026-12-07 10:00:00+05:30",
	"2026-12-07 10:00:00-0800",
	"2026-12-07 10:00 +05",
	"2026-12-07 10:00 +5",
	"2026-12-07 10:00 +123",
	"2026-12-07 10:00 +12345",
	"2026-12-07 10:00 -03 (BRST)",
	"2026-12-07 10:00 -03 (BR)",
	" 2026-12-07 ",
	"2026-12-07\t10:00",
	"2026-12-07\n",
	"2026\x00-12-07",
	"2026-W01",
	"2026W1",
	"2026W1é",
	"2026W€",
	"2026W1é 10:00",
	"2026-01-01 1é1",
	"２０２６-０１-０１",
	"١٢/٠١/٢٠٢٦",
	"²",
	"2026-01-0²",
	"2026-12-07 10:00 UTC",
	"2026-12-07 10:00 GMT",
	"2026-12-07 10:00 GMT+3",
	"2026-12-07 10:00 UTC-0530",
	"2026-12-07 10:00 EST",
	"2026-12-07 10:00 PST",
	"2026-12-07 10:00 ABCDE",
	"2026-12-07 10:00 ABCDEF",
	"2026-12-07 10:00 Z",
	"10:00 z",
	"10:00 +0000",
	"10:00 -00:00",
	"10:00 +24:00",
	"10:00 +99:99",
	"10:00 + 05",
	"10:00+05:30",
	# Month and day names
	"Dec 7 2026",
	"7 Dec 2026",
	"December 7, 2026",
	"Dec-7-2026",
	"7-Dec-2026",
	"2026-Dec-07",
	"Dec/07/2026",
	"07/Dec/2026",
	"Sept 1 2026",
	"sep 1",
	"SEPT. 1, 2026",
	"Dec",
	"Dec 2026",
	"2026 Dec",
	"Dec 7",
	"7 Dec",
	"Dec 32",
	"Feb 29",
	"Feb 29 2025",
	"Feb 30 2024",
	"7th of December 2026",
	"December of 2026",
	"Dec of 26",
	"Dec of xx",
	"1st",
	"2nd Jan",
	"3rd",
	"4th",
	"Jan-2026",
	"Jan-Feb",
	"Jan 1 Feb",
	"Monday",
	"Mon",
	"Mon Dec 7 2026",
	"Fri",
	"Sunday 10am",
	"Saturday, December 7, 2026 10:00 PM",
	"Tue 2026",
	"Wed 12/31/9999",
	"Fri 9999-12",
	"Sat Dec 9999",
	"Sep.20.2009",
	"Dec.7.2026",
	"a.b.c",
	"jan.feb",
	"x",
	# Numbers
	"01-12-2026",
	"12/01/2026",
	"01.12.2026",
	"1/2/3",
	"1/2",
	"13/2",
	"2/13",
	"99-01-01",
	"13-01-01",
	"01-13-01",
	"01-01-99",
	"32-01-01",
	"01-32-01",
	"1-2-3-4",
	"1",
	"12",
	"31",
	"32",
	"100",
	"999",
	"2026",
	"260101",
	"123456",
	"12345",
	"1234567",
	"123456.5",
	"20261207103045",
	"202612071030",
	"2026120710",
	"0",
	"00",
	"000",
	"0000",
	"00000000",
	"0000-00-00",
	"0001-01-01",
	"2026-13-01",
	"2026-02-30",
	"2026-00-10",
	"9999-12-31",
	"10000-01-01",
	"99999999",
	"99999999999999999999",
	"2026-01-01 99999999999:00",
	"2026-01-01 2147483648:00",
	"2026-01-01 2147483647:00",
	"10:" + "1" * 30,
	"1" * 30 + ":00",
	"1" * 29 + ".5h",
	"0." + "9" * 40 + "h",
	"5.7",
	"-3",
	" 12 ",
	"1,000.5",
	"1e3",
	"12.5",
	"12.30.45",
	"1.2.3",
	"2026.12.07",
	"1,5",
	"12,5",
	"12,5,6",
	# Times
	"1:30",
	"10:00",
	"10:00:00",
	"10:00:00.5",
	"0:0:0",
	"25:00",
	"24:00",
	"23:59:60",
	"10:61",
	"1:30:00",
	"23:59:59.000001",
	"1:30 PM",
	"1:30 pm",
	"1:30PM",
	"12 am",
	"12pm",
	"12 a.m.",
	"13pm",
	"0am",
	"am",
	"PM 10",
	"10 Dec PM",
	"10h",
	"10h30m",
	"10h30m15s",
	"10 h",
	"10 hours 5 minutes",
	"1.5h",
	"1.25 hours",
	"30m",
	"45s",
	"45.123s",
	"1.5m",
	"h10",
	"10:30.5",
	"10.5:30",
	"10:30:15,5",
	"10:30:15.1234567",
	"10:30:1.2.3",
	"10:30:x",
	"10:x",
	"T10:00",
	"T",
	"at",
	"on",
	"and",
	"t10",
	"1 day, 10:00:00",
	"2 days, 1:02:03.5",
	"-1 day, 23:00:00",
	"36:00:00",
	"100:00:00",
	"10:00:00 day",
	# `parse_timedelta` (float, Unicode regex `\\d`, float/overflow errors) through get_timedelta/get_time
	"- days, 1:2:3",
	"--1 day, 1:2:3",
	"1-1 day, 10:00:00",
	"1000000000 days, 0:0:0",
	"999999999 days, 23:59:59",
	"-1000000000 days, 0:0:0",
	"1 day, 1:2:3.4.5",
	"1 day, 1:2:3+4",
	"1 day, 99999999999999999999:0:0",
	"1 day, 0:0:0.0000015",
	"1 day, 0:0:0.0000005",
	"1 days, 0:0:0.0000025",
	"1 dayss, 1:2:3",
	"1 day,1:2:3",
	"25:00:00",
	"24:00:00.5",
	"\u0661 day, \u0661:\u0662:\u0663",
	"\u0661\u0660:\u0660\u0660",
	"100000:00:00",
	"9" * 400 + ":0:0",
	"-5 days, 1:00:00",
	"3652059 days, 0:0:0",
	"3652058 days, 23:59:59",
	# Oddities of `date.fromisoformat` in 3.14 (the rest of the text is not checked) and huge zone offsets
	"20261207xx",
	"2026120712",
	"2026W011",
	"2026-W011",
	"2026W01",
	"2026-W01",
	"2026-W01-1",
	"2026-12-07T24:00",
	"2026-12-07 24:00:00",
	"10:00 +99999999999:00",
	"10:00 +9999999999999999999999:00",
	"10:00 -2400000000:00",
	"10:00 +25:00",
	"10:00 GMT+3",
	"10:00 UTC-5",
	"2026-12-07T10:00:00+05:30:15.5",
	"2026-12-07T10:00:00+00:00:00.5",
	"2026-12-07T10:00:00-05:30:15.5",
	"2026-12-07T10:00:00+23:59:59.999999",
	"10:00+05:30:15.5",
	"10:00+00:00:00.5",
	"10:00-23:59:59.999999",
	# Non-ASCII separators in `datetime.fromisoformat` (`_sanitize_isoformat_str`)
	"2026-01-01\u00e910:00",
	"2026-01-01\u20ac10:00",
	"20260101\u00e91000",
	"2026W01\u00e91000",
	"2026W011\u00e91000",
	"2026-01-01\u00e9",
	"2026-01-01\u00e9\u00e910:00",
	"2026-01-0\u00e9 10:00",
	"2026-01-01\u00e910\u00e900",
	# Words and errors
	"",
	" ",
	"  ",
	"abc",
	"today",
	"now",
	"inf",
	"nan",
	"Infinity",
	"NaN",
	"-inf",
	"true",
	"True",
	"[1]",
	"2026-12-07xyz",
	"26-12-07",
	"2026-12-07 25:00",
	"5.7.",
	"1:30:00.1234567",
	"Dec 7 2026 10:00:00 AM EST",
	"2026-12-07 10:00 (UTC)",
	"10:00 MST7MDT",
	"Thu, 01 Jan 1970 00:00:00 GMT",
	"Tue, 7 Dec 2026 10:00:00 +0700",
	"2026-12-07T10:00:00.000+07:00",
	"12/7/26",
	"12/7/76",
	"12/7/77",
	"7/12/2026 10:00",
	"2026/12/07",
	"2026/12",
	"12/2026",
	"2026-12",
	"12-2026",
	"'26",
	"Dec '26",
	"Dec 7 '26",
]

FRAGMENTS = (
	["", " ", "  ", "-", "/", ".", ",", ":", "T", "+", "'", ";", "(", ")", "\t", "\x00"]
	+ ["1", "7", "9", "12", "13", "24", "31", "32", "59", "60", "99", "100", "123", "0", "00", "07"]
	+ ["2026", "1999", "0001", "9999", "10000", "20261207", "261207", "103045", "1030", "123456789012"]
	+ ["1.5", "10.25", "0.000001", "4.30.21", "12,5"]
	+ ["Jan", "Feb", "Mar", "December", "Sept", "sep", "MAY", "jun"]
	+ ["Mon", "Tuesday", "sun", "FRI"]
	+ ["am", "pm", "AM", "P", "a", "a.m."]
	+ ["UTC", "GMT", "Z", "z", "EST", "WIB", "ABCDEF"]
	+ ["of", "at", "on", "and", "st", "nd", "rd", "th", "ad", "m", "t"]
	+ ["h", "hour", "minutes", "s", "seconds"]
	+ ["x", "abc", "é", "€", "２", "²", "inf", "nan", "day", "days"]
)


def random_cases(rng, n):
	out = []
	for _ in range(n):
		k = rng.randint(1, 7)
		out.append("".join(rng.choice(FRAGMENTS) for _ in range(k)))
	return out


def structured_cases(rng, n):
	"""Plausible date/time shapes with random values (they succeed more often than free combinations)."""
	months = ["Jan", "February", "mar", "Apr", "May", "June", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
	out = []
	for _ in range(n):
		y = rng.choice([rng.randint(0, 99), rng.randint(1900, 2100), rng.randint(1, 9999)])
		m = rng.randint(0, 13)
		d = rng.randint(0, 32)
		hh = rng.randint(0, 25)
		mm = rng.randint(0, 61)
		ss = rng.randint(0, 61)
		sep = rng.choice(["-", "/", ".", " "])
		form = rng.randint(0, 9)
		if form == 0:
			s = f"{y:04d}{sep}{m:02d}{sep}{d:02d}"
		elif form == 1:
			s = f"{d}{sep}{m}{sep}{y}"
		elif form == 2:
			s = f"{months[(m - 1) % 12]} {d} {y}"
		elif form == 3:
			s = f"{d} {months[(m - 1) % 12]} {y}"
		elif form == 4:
			s = f"{y:04d}-{m:02d}-{d:02d} {hh}:{mm:02d}:{ss:02d}"
		elif form == 5:
			s = f"{hh}:{mm:02d}" + rng.choice(["", f":{ss:02d}", f":{ss:02d}.{rng.randint(0, 999999)}"])
		elif form == 6:
			s = f"{hh % 13}:{mm:02d} " + rng.choice(["AM", "PM", "am", "pm", "a", "p"])
		elif form == 7:
			s = f"{y:04d}{m:02d}{d:02d}T{hh:02d}{mm:02d}" + rng.choice(["", f"{ss:02d}"])
		elif form == 8:
			s = f"{m}/{d}" + rng.choice(["", f"/{y % 100:02d}", f"/{y}"])
		else:
			off = rng.choice(["+0700", "-05:00", "Z", "UTC", "GMT+2", "EST", "+5", "-1130"])
			s = f"{y:04d}-{m:02d}-{d:02d}T{hh:02d}:{mm:02d}:{ss:02d} {off}"
		if rng.random() < 0.15:
			s = rng.choice(["Mon ", "Fri, ", "Sunday "]) + s
		out.append(s)
	return out


def frappe_cases():
	def between(s):
		return fdata.convert_type_for_between_filters(s, set_time=datetime.time())

	return [
		("getdate", lambda s: fdata.getdate(s)),
		("getdate_dayfirst", lambda s: fdata.getdate(s, parse_day_first=True)),
		("get_datetime", lambda s: fdata.get_datetime(s)),
		("get_timedelta", lambda s: fdata.get_timedelta(s)),
		("to_timedelta", lambda s: fdata.to_timedelta(s)),
		("get_time", lambda s: fdata.get_time(s)),
		("between", between),
	]


def main():
	rng = random.Random(SEED)
	w = sys.stdout.write
	w(
		json.dumps(
			{
				"kind": "meta",
				"dateutil": dateutil.__version__,
				"python": sys.version.split()[0],
				"tzname": list(time.tzname),
				"year": YEAR,
				"frappe_default": FRAPPE_DEFAULT.isoformat(),
			},
			ensure_ascii=False,
		)
		+ "\n"
	)
	texts = FIXED + structured_cases(rng, 1200) + random_cases(rng, 1500)
	seen = set()
	uniq = []
	for s in texts:
		if s not in seen:
			seen.add(s)
			uniq.append(s)
	for i, s in enumerate(uniq):
		defaults = DEFAULTS if i < len(FIXED) else [DEFAULTS[i % len(DEFAULTS)]]
		for default in defaults:
			for dayfirst in (False, True):
				r = run(lambda: _orig_parse(s, default=default, dayfirst=dayfirst))
				w(
					json.dumps(
						{
							"kind": "parse",
							"s": s,
							"dayfirst": dayfirst,
							"default": default.isoformat(),
							"year": YEAR,
							"r": r,
						},
						ensure_ascii=False,
					)
					+ "\n"
				)
	for s in uniq[: len(FIXED) + 500]:
		for name, fn in frappe_cases():
			w(json.dumps({"kind": "frappe", "fn": name, "s": s, "r": run(lambda: fn(s))}, ensure_ascii=False) + "\n")


if __name__ == "__main__":
	decimal.getcontext()  # default context (precision 28) as in the oracle process
	main()
