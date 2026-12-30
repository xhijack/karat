# Generator of the golden corpus for `karat_doc::validators` (FR-DOC-3, stage S10 M3; validation.md 2.3).
#
# Run in the oracle backend container (read only, without a site and without a DB):
#
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench/sites && ../env/bin/python -I - 2>/dev/null' \
#     < crates/karat-doc/tests/data/validators_gen.py \
#     > crates/karat-doc/tests/data/validators.oracle.json
#
# Content: the real output of the oracle interpreter (Python 3.14, frappe v16.63.1):
# - `email.utils.getaddresses([s])` (strict), `frappe.utils.split_emails`, `validate_email_address(s, throw=True)`;
# - `frappe.utils.validate_name`, `validate_phone_number`, `validate_url` (+ `urllib.parse.urlparse`),
#   `is_valid_iban`, each with the result or the message of `frappe.throw`/the exception;
# - character tables: `re` `\w` (str, Unicode), the class `[a-z0-9...]` of `EMAIL_MATCH_PATTERN` with `re.IGNORECASE`,
#   and non-ASCII characters whose NFKC contains `/?#@:` (`urllib.parse._checknetloc`).
#
# The test `crates/karat-doc/tests/validators.rs` compares the Rust port with this JSON and makes sure that the
# character tables in `crates/karat-doc/src/validators.rs` are the same as the tables here.

import json
import re
import sys
import unicodedata
from email.utils import getaddresses
from urllib.parse import urlparse

import frappe
import frappe.utils
from frappe.utils import (
	EMAIL_MATCH_PATTERN,
	PERSON_NAME_PATTERN,
	is_valid_iban,
	split_emails,
	validate_email_address,
	validate_iban,
	validate_name,
	validate_phone_number,
	validate_url,
)

frappe._ = lambda msg, *a, **k: msg


class Thrown(Exception):
	def __init__(self, msg, exc, title):
		self.msg = msg
		self.exc = exc
		self.title = title


def fake_throw(msg, exc=None, title=None, *a, **k):
	name = exc.__name__ if isinstance(exc, type) else type(exc).__name__ if exc else "ValidationError"
	raise Thrown(msg, name, title)


frappe.throw = fake_throw


def run(fn, *args):
	try:
		return {"ok": fn(*args)}
	except Thrown as t:
		return {"throw": t.msg, "exc": t.exc, "title": t.title}
	except Exception as e:  # noqa: BLE001
		return {"error": type(e).__name__, "message": str(e)}


EMAILS = [
	"a@b.co",
	"A <a@b.co>",
	"a@b.co, c@d.co",
	'"Doe, J" <j@x.co>',
	"a@b.co,,",
	"a@b",
	"a@b.co;c@d.co",
	"a..b@x.co",
	"x@y.z\nw@v.u",
	"<b>a</b>@x.com",
	"Administrator",
	"not-an-email",
	"bukan-email",
	"",
	" ",
	"a@b.co ",
	" a@b.co",
	"John Smith <john@example.com>",
	"John <john@example.com>, Jane <jane@example.com>",
	"alice@example.com <bob@example.com>",
	"a@b.co (comment)",
	"(comment) a@b.co",
	"a(b@c.co",
	"a)b@c.co",
	"\"quoted\"@x.co",
	"\"q,uoted\"@x.co",
	"a@[1.2.3.4]",
	"a@[1.2.3.4",
	"a@b@c.co",
	"group: a@b.co, c@d.co;",
	"undisclosed-recipients:;",
	"undisclosed-recipient@x.co",
	"a.@x.co",
	".a@x.co",
	"a@-x.co",
	"a@x-.co",
	"a@x.c",
	"a@x.co.",
	"A@X.CO",
	"İ@x.co",
	"ı@x.co",
	"ſ@x.co",
	"K@x.co",
	"é@x.co",
	"a@é.co",
	"a@x.co\r\nb@y.co",
	"a@x.co\tb@y.co",
	"a@x.co b@y.co",
	"a b@x.co",
	"<a@x.co>",
	"<a@x.co",
	"a@x.co>",
	"Name <>",
	"<>",
	"@x.co",
	"a@",
	"a@.co",
	"a@x..co",
	"a+b@x.co",
	"a_b@x.co",
	"a'b@x.co",
	"a!#$%&*/=?^`{|}~-@x.co",
	"a@x.co,b@y.co,",
	",a@x.co",
	"a@x.co,,b@y.co",
	"\"a\\\"b\" <a@x.co>",
	"\"unterminated <a@x.co>",
	"<b>Name</b> <a@x.co>",
	"&lt; <a@x.co>",
	"a@localhost",
	"a@x.co\\",
	"=?utf-8?q?x?= <a@x.co>",
	"a@x.co (x) (y)",
	"((nested)) a@x.co",
	"a@x.co;",
	"a@x.co:",
	"a:b@x.co",
	"\u200ba@x.co",
	"\ufeffa@x.co",
	"a@x.co\u00a0",
	"x@y.z w@v.u",
	"x@y.z, w@v",
	"1@2.34",
	"a@x.123",
	"a@x.co\x00",
	"a@b.co, \"x, y\" <c@d.co>, e@f.gh",
	"\"x\" <a@x.co> \"y\"",
	"a@x.co <b@x.co>",
	"Joe Q. Public <john.q.public@example.com>",
	"Mary Smith <@node.test:mary@example.net>",
	"a@[IPv6:::1]",
	"a@x.co\n",
	"\na@x.co",
	"a\u00a0b@x.co",
	"\u3000a@x.co",
	"a@x\u00a0.co",
	"\"a\u00a0\" <a@x.co>",
	"a\\@x.co",
	"\\",
	"\"\\",
	"(a\\)b@x.co)",
	"a@b.co,(x",
	"a@(c)b.co",
	"a@b (c.co",
	"<@a:b@c.co>",
	"<a@b@c.co>",
	"Nm <a@x.co> ,b@y.co",
	"g:;",
	"g: a@b.co",
	"a@b.co, g:;",
	"\"\" <a@x.co>",
	"<a@x.co> (c)",
	"a <a@x.co> (c)",
	"a(c)@b.co",
	"a(c).b@x.co",
	"(x)a(c)@b.co(d)",
	"a (c) <b@x.co>",
	"\"a\"(c)@x.co",
]

SPLIT = [
	"a@b.co, c@d.co",
	"a@b.co\nc@d.co",
	'"Doe, J" <j@x.co>, k@x.co',
	'"a,b" "c,d" <e@f.co>',
	'"unbalanced, x@y.co',
	"a@b.co,,c@d.co",
	"\u200b a@b.co \ufeff, c@d.co",
	"a@b.co\t c@d.co\r",
	"  ,  ",
	"",
	'x@y.co, "a" , "b,c"',
]

NAMES = [
	"John Smith",
	"John  Smith",
	"John O'Brien",
	"J0hn",
	"Ann-Marie",
	" lead",
	"lead ",
	"-Ann",
	"'Ann",
	"Ann-",
	"_Ann",
	"Ann_Lee",
	"José Ñúñez",
	"राम",
	"راما",
	"李小龍",
	"Иван Петров",
	"Zoë",
	"e\u0301mile",
	"x²",
	"x½",
	"Ⅻ",
	"a\u203fb",
	"a.b",
	"a,b",
	"a\tb",
	"a\nb",
	"",
	" ",
	"Mc Donald Jr",
	"A B C D",
	"a  b",
	"٣٤",
	"𝔘𝔫𝔦𝔠𝔬𝔡𝔢",
	"ㅋ",
	"a\u00a0b",
	"Ǆ",
	"ǅa",
]

PHONES = [
	"+62 812-3456",
	"(021) 555",
	"abc",
	"123456789012345678901",
	"12345678901234567890",
	"+1 (555) 123-4567 #12",
	"08123456789",
	"  0812  ",
	"*#06#",
	"1_2,3.4",
	"",
	"١٢٣",
	"+62812345678x",
	"0812\n",
]

URLS = [
	"https://x",
	"/path",
	"mailto:x",
	"ftp:",
	"http://",
	"example.com",
	"https://example.com/a?b=c#d",
	"http:;x",
	"http:/;x",
	"http://[::1]/",
	"http://[::1/",
	"http://::1]/",
	"http://[1.2.3.4]/",
	"http://[v1.x]/",
	"http://[vz.x]/",
	"http://[::1]x/",
	"http://[::1]:80/",
	"http://a@[::1]/",
	"http://b[::1]/",
	"http://[fe80::1%25eth0]/",
	"http://[fe80::1%eth0]/",
	"http://[::ffff:1.2.3.4]/",
	"http://[01.2.3.4]/",
	"http://[1:2:3:4:5:6:7:8:9]/",
	"1http://x",
	"h ttp://x",
	"\x00https://x",
	" https://x",
	"https ://x",
	"HTTPS://X",
	"a:b",
	"a:",
	":b",
	"//host",
	"//",
	"?q",
	"#f",
	"https:#f",
	"https:?q",
	"x:/",
	"x+y-z.w:p",
	"é:x",
	"http://\u2100/",
	"http://ex\u2100ample.com/",
	"http://\uff0f/",
	"http://e\u0301x.com/",
	"http://exa\tmple.com/",
	"javascript:alert(1)",
	"data:text/html,x",
	"tel:+62",
	"https://user:pass@host:8080/p;params?q#f",
	"",
	"http://[::]/",
	"http://[::1%]/",
	"http://[::1%a%b]/",
	"http://[1::2::3]/",
	"http://[1:2:3:4:5:6:7:8]/",
	"http://[1:2:3:4:5:6:7::]/",
	"http://[::1:2:3:4:5:6:7]/",
	"http://[1:2:3:4:5:6:7:8::]/",
	"http://[:1::]/",
	"http://[1::]/",
	"http://[12345::]/",
	"http://[g::1]/",
	"http://[::1.2.3.4]/",
	"http://[::1.2.3.04]/",
	"http://[::1.2.3.256]/",
	"http://[::1.2.3]/",
	"http://[0:0:0:0:0:0:1.2.3.4]/",
	"http://[0:0:0:0:0:0:0:1.2.3.4]/",
	"http://[1:2:3:4:5:6:1.2.3.4]/",
	"http://[::١]/",
	"http://[V1A.b]/",
	"http://[v.b]/",
	"http://[v1.]/",
	"http://[x]@host/",
	"http://[::1]@[::2]/",
	"http://a]b[c/",
	"http://u@[::1]:x/",
	"http://[::1]:/",
	"http://[::1]]/",
	"http://[[::1]/",
	"sftp:a;b",
	"x:a;b",
	"http:a/b;c/d;e",
	"http:/a;b/c",
	"mailto:a@b;c",
	"\u2100:x",
	"//\u00e9x/",
	"http://\ufe55/",
	"http://a\uff1ab/",
]

IBANS = [
	"DE89 3704 0044 0532 0130 00",
	"DE89370400440532013000",
	"de89370400440532013000",
	"DE00 0000",
	"GB82 WEST 1234 5698 7654 32",
	"GB82WEST12345698765432",
	"NL91ABNA0417164300",
	"",
	"1",
	"XX",
	"DE89-3704-0044-0532-0130-00",
	"DE89_3704_0044_0532_0130_00",
	"DE89370400440532013000 ",
	"\tDE89370400440532013000",
	"DE893704004405320130٠٠",
	"ẞE89370400440532013000",
	"ÉE89370400440532013000",
	"+DE89370400440532013000",
	"89DE370400440532013000",
	"DE8937040044053201300",
	"AB_1",
	"1_0",
	"0000001",
	"ABCD-5",
	"ABCD 98",
	"ßE89370400440532013000",
	"DE89\u00a0370400440532013000",
	"\x1c\x1c\x1c\x1c1",
	"1\x1c",
	"ab\u00a0\u00a01",
	"DE89 3704 0044 0532 0130 00 ",
	"0" * 4300 + "1",
	"0" * 4301 + "1",
	"AA" + "0" * 4296 + "1",
	"AA" + "0" * 4297 + "1",
]


def table_ranges(pred, limit=0x110000):
	ranges = []
	start = None
	for cp in range(limit):
		ok = pred(chr(cp))
		if ok and start is None:
			start = cp
		elif not ok and start is not None:
			ranges.append([start, cp - 1])
			start = None
	if start is not None:
		ranges.append([start, limit - 1])
	return ranges


WORD = re.compile(r"\w")
EMAIL_ATOM = re.compile(r"[a-z0-9!#$%&'*+/=?^_`{|}~-]", re.IGNORECASE)
EMAIL_ALNUM = re.compile(r"[a-z0-9]", re.IGNORECASE)


def nfkc_dangerous(c):
	if c.isascii():
		return False
	n = unicodedata.normalize("NFKC", c)
	return any(x in n for x in "/?#@:")


def url_parts(u):
	try:
		p = urlparse(u)
		return {"scheme": p.scheme, "netloc": p.netloc, "path": p.path, "params": p.params}
	except Exception as e:  # noqa: BLE001
		return {"error": type(e).__name__, "message": str(e)}


out = {
	"python": sys.version.split()[0],
	"unicode": unicodedata.unidata_version,
	"email_match_pattern": EMAIL_MATCH_PATTERN.pattern,
	"person_name_pattern": PERSON_NAME_PATTERN.pattern,
	"getaddresses": [{"in": s, "out": [list(t) for t in getaddresses([s])]} for s in EMAILS],
	"email_match": [{"in": s, "match": bool(EMAIL_MATCH_PATTERN.match(s))} for s in EMAILS],
	"validate_email_address": [{"in": s, **run(validate_email_address, s, True)} for s in EMAILS],
	"split_emails": [{"in": s, "out": split_emails(s)} for s in SPLIT + EMAILS],
	"validate_name": [{"in": s, **run(validate_name, s, True)} for s in NAMES],
	"validate_phone_number": [{"in": s, **run(validate_phone_number, s, True)} for s in PHONES],
	"urlparse": [{"in": s, **url_parts(s)} for s in URLS],
	"validate_url": [{"in": s, **run(validate_url, s, True)} for s in URLS],
	"is_valid_iban": [{"in": s, **run(is_valid_iban, s)} for s in IBANS],
	"validate_iban": [{"in": s, **run(validate_iban, s, True)} for s in IBANS],
	"word_ranges": table_ranges(lambda c: bool(WORD.fullmatch(c))),
	"email_atom_non_ascii": [cp for cp in range(0x80, 0x110000) if EMAIL_ATOM.fullmatch(chr(cp))],
	"email_alnum_non_ascii": [cp for cp in range(0x80, 0x110000) if EMAIL_ALNUM.fullmatch(chr(cp))],
	"nfkc_netloc_danger": table_ranges(nfkc_dangerous),
	# Sanity: canonical NFKC composition never swallows `/?#@:` (a prediction per character is enough).
	"nfkc_compose_danger": [
		cp
		for cp in range(0x110000)
		if unicodedata.decomposition(chr(cp))
		and not unicodedata.decomposition(chr(cp)).startswith("<")
		and chr(int(unicodedata.decomposition(chr(cp)).split()[0], 16)) in "/?#@:"
	],
}

json.dump(out, sys.stdout, ensure_ascii=False, indent=1)
sys.stdout.write("\n")
