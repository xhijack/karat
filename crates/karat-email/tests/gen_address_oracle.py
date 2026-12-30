# Generator of the golden for `mime::formataddr`, `mime::parse_addr` and `karat_doc::validators::parseaddr`
# (`tests/data/address.oracle.json`): the real output of `email.utils.{formataddr,parseaddr}` and
# `frappe.utils.parse_addr` in the oracle interpreter, without a site or network.
#
#   docker run --rm -i --network none --entrypoint bash karat-oracle:v16.63.1 -c \
#     'cd /home/frappe/frappe-bench/sites && timeout -s KILL 120 ../env/bin/python -' \
#     < crates/karat-email/tests/gen_address_oracle.py > crates/karat-email/tests/data/address.oracle.json
import json
from email.utils import formataddr, parseaddr

from frappe.utils import parse_addr

NAMES = [
	"", "Nama", "Nama Biasa", "Dr. X", "Koma, Nama", 'A "B" C', "a\\b", "O'Neil", "(x)", "a@b.co", "[x]", "a:b;c", "Näma", "中文", "é, ü",
	'é "x"', "Näma É Panjang Sekali", "=?utf-8?q?x?=", "é=_?", "  a  b ", "A\tB", "é" * 60, "x" * 150, "A\r\nBcc: z@x.co", "é\r\nBcc: z@x.co", "a\nb", " ", "\U0001f600",
]
TEXTS = [
	"", "a@example.com", "Nama <a@example.com>", '"Koma, Nama" <a@example.com>', '"N \\"x\\"" <a@example.com>', "Näma É <a@example.com>", "中文 <a@example.com>",
	"<a@example.com>", "a@b", "rusak", "a@", "@b.co", "a@b.c", "a@bc.de", "a@b.co <c@d.ef>", "x a@example.com y", "ab a@b.co <c@d.ef>",
	"a@example.com, b@example.com", "A <a@example.com>, B <b@example.com>", "rusak, b@example.com", "a@example.com,", ", a@example.com", "o'neil@x.co,", "o'neil@x.co",
	"o'neil@x.co, b@x.co", "root@localhost,", "a@b.co (komentar)", "(komentar) a@b.co", "a@b.co (x, y)", "a(b@c.de", "[a]@b.co", "a@[127.0.0.1]", "A.B <A@Example.COM>",
	"a+b_c.d@ex-ample.co.id", "Nama a@example.com", "Nama <a@example.com", "Nama a@example.com>", "a@ä.co", "ä@b.co", "a b@c.de", "a..b@c.de", ".a@b.co", "grup: a@b.co, c@d.ef;",
	"Nama\r\n <a@example.com>", "a@example.com\r\nBcc: z@x.co", "A\r\nBcc: z@x.co <x@example.com>", "a@exam\r\nple.com", "a@example.com\n", "\ta@example.com ",
	"KT/Sink_1 <a@example.com>", "a@example.com <a@example.com>", "a@b.co a@b.co", "' a' <a@b.co>", "ĀɏǏ <a@b.co>", "a@b.co\u2028c@d.ef", "a@b.co-", "a@b.co.",
	"a@b.co)", "(a@b.co", '"(" <a@b.co>', "a@example.com <b@example.com>", '"a, b" <a@b.co>, c@d.ef', "<@r.co:a@b.co>", "<a@b.co> x", ",", "()",
]


def attempt(fn, *a):
	try:
		return fn(*a)
	except Exception as e:
		return {"error": type(e).__name__}


print(
	json.dumps(
		{
			"formataddr": [[n, attempt(formataddr, (n, "a@example.com"))] for n in NAMES],
			"parseaddr": [[t, attempt(parseaddr, t)] for t in TEXTS],
			"parse_addr": [[t, attempt(parse_addr, t)] for t in TEXTS],
		},
		indent="\t",
	)
)
