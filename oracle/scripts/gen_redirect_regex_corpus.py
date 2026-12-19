"""Korpus emas regex Python untuk redirect website (M5 S23, U3; pengganti D-4 S-WWW-09 dan S-HTTP-24 (d)).

Dijalankan di container sekali pakai dari image oracle terpatok (bukan oracle hidup):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
        karat-oracle:v16.63.1 -I - < oracle/scripts/gen_redirect_regex_corpus.py \
        > crates/karat-desk/tests/data/redirect_regex_corpus.jsonl

Baris (JSON, kunci terurut):
- `{"k": "c", "p": pola, "r": {"ok": {"groups", "groupindex"}} | {"err": {"exc", "str"}}}`: `re.compile(pola)`.
- `{"k": "s", "p", "t", "x", "r": {"m": bool, "sub": str} | {"err": ...}}`: `re.match(p, x)` lalu `re.sub(p, t, x)`
  seperti `website/path_resolver.py:resolve_redirect`.
- `{"k": "v", "src", "tgt", "r": null | {"exc", "str"}}`: satu baris `website_settings.py:validate_redirects`
  (`source.strip("/ ") + "$"`, `re.compile`, `re.sub(source, target, "")`).
Deterministik (seed tetap).
"""

import json
import random
import re
import sys

SEED = 0x5E23_0909


def err(e):
	return {"exc": type(e).__name__, "str": str(e)}


def compile_row(p):
	try:
		c = re.compile(p)
	except Exception as e:  # noqa: BLE001 - korpus mencatat semua galat
		return {"err": err(e)}
	return {"ok": {"groups": c.groups, "groupindex": dict(c.groupindex)}}


def run(p, t, x):
	try:
		m = re.match(p, x)
		r = re.sub(p, t, x)
	except Exception as e:  # noqa: BLE001
		return {"err": err(e)}
	return {"m": m is not None, "sub": r}


def validate(source, target):
	try:
		source = source.strip("/ ") + "$"
		re.compile(source)
		re.sub(source, target, "")
	except Exception as e:  # noqa: BLE001
		return err(e)
	return None


FIXED = [
	# Galat struktur dan grup.
	"(", ")", "a)", "(?", "(?P", "(?Px", "(?P<", "(?P<>a)", "(?P<1a>a)", "(?P<a-b>x)", "(?P<a>x)(?P<a>y)", "(?P=a)",
	"(?P<a>x)(?P=b)", "(?P<a>(?P=a))", "(?P=)", "(?P<a>x)(?P=a", "(?#abc", "(?#abc)x", "(?<", "(?<x)", "(?<=a", "(?=a",
	"(?!", "(?<!)", "(?<=)", "(?!)", "(?(", "(?()a)", "(?(0)a)", "(?(1)a)", "(a)(?(1)b|c|d)", "(a)(?(1)b|c)",
	"(?(x)a)", "(?P<x>a)(?(x)b)", "(?(99999999999999)a)", "(?(1073741823)a)", "(?(5)a)", "(?(2)a)(b)(c)",
	"(?(a-b)x)", "(?>a", "(?>a)", "(?>a|ab)c", "(?i", "(?i)", "(?L)", "(?au)", "(?ia", "(?i-", "(?i-:a)", "(?-i:a)",
	"(?-a:a)", "(?i-i:a)", "(?q)", "(?-q:a)", "(?i-q:a)", "(?i_)", "(?-)", "(?-i", "(?-i)", "a(?i)", "(?i)(?m)a",
	"(?x)a b # c", "(?x) a | b", "x(?x)", "(?s:.)", "(?a:\\w)", "(?u:\\w)", "(?a)(?u)", "(?a)\\w+", "(?m)^a$",
	"(?s).+", "(?x:a b)c d", "(?-x:a b)", "(?x)[ ]a", "(?x)a\\ b", "(?#c)(?i)a", "a|(?i)b", "(?ms)a", "(?:a",
	# Kelas.
	"[", "[]", "[]a]", "[^]a]", "[a-]", "[-a]", "[z-a]", "[a-\\d]", "[\\d-a]", "[\\w-]", "[a-", "[\\", "[\\q]",
	"[\\8]", "[\\400]", "[\\377]", "[\\x4]", "[\\x41]", "[\\u12]", "[\\U00110000]", "[\\N]", "[\\N{x]", "[\\b]",
	"[\\B]", "[\\A]", "[[]", "[a--b]", "[a&&b]", "[a||b]", "[a~~b]", "[^a]", "[^\\n]", "[\\s\\S]", "[\\W\\d]",
	"[^\\w]", "[é-ü]", "[\\ud800-\\udfff]", "[\\ud7ff-\\ue000]", "[\\x00-\\x1f]", "[a-a]", "[aa]", "[^-]",
	# Kuantor.
	"*", "+a", "?", "a**", "a*?", "a*+", "a*?+", "a++", "a?+", "a{", "a{}", "a{,}", "a{1", "a{1,", "a{2,1}", "a{,3}",
	"a{3}", "a{1,2}?", "a{1,2}+", "a{4294967295}", "a{4294967294}", "a{1,4294967295}", "{1}", "x{1}{2}", "^*", "$+",
	"\\b*", "\\A?", "(?:)*", "(?=a)*", "a|*", "(*)", "a{0}", "a{x}", "a{1,x}", "(?:a|b)*", "(ab)+?",
	# Escape.
	"\\", "a\\", "\\q", "\\8", "\\1", "(a)\\1", "(a)\\2", "(a\\1)", "\\0", "\\01", "\\012", "\\0123", "\\400", "\\377",
	"\\18", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\10", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\11", "\\x", "\\x4g", "\\u004",
	"\\U0010FFFF", "\\U00110000", "\\N", "\\N{", "\\N{}", "\\z", "\\Z", "\\A", "\\$", "\\.", "\\-", "\\/", "\\é",
	"\\ ", "\\a\\f\\v", "\\B", "\\b",
	# Look-behind dan lebar.
	"(?<=a|bc)", "(?<=ab|cd)", "(?<=a*)", "(?<=a{3})", "(a)(?<=\\1)", "(?<=(a)\\1)", "(?<=(a))", "(?<!(?P<x>a)(?P=x))",
	"(?<=\\b)", "(?<=a(?=b))", "(?<=(?P<x>a))(?P=x)", "(?<=a$)", "(?<=\\w)\\d", "(?<!x)y", "(?<=a|b)", "(?<=[ab]c)",
	"(a)(?<=(?(1)b|c))", "(?<=a{1,2})",
	# Baris dan kolom galat.
	"a\nb(", "a\n(", "\n)", "ab\ncd\n[",
	# Pola redirect.
	"app/(.*)$", "apps$", "app$", "blog/(?P<slug>[^/]+)/?$", "old-page$", "(.*)$", "$", "x*", "a|", "|a", "a*?",
	"(a|)+", "^/?docs/(.*)$", "(?:a|b)$", "shop/(\\d+)$", "shop/(\\w+)-(\\d{2,4})$", "(?P<a>x)?(?(a)y|z)$",
	"product\\?id=(\\d+)$", "files/(.+)\\.pdf$", "(.*)/$", ".*$", "^$", "\\bword\\b", "\\Bx\\B", "a\\Z", "a\\z",
	"(?=a)", "a(?!b)", "(a)(b)?", "(?:(a)|b)+", "(a*)+$", "(a|b)*?c", "\\w+", "\\W+", "\\d+", "\\D+", "\\s+",
	"\\S+", "(?a)\\d", "(?a:\\s)", ".", "(?s).", "[^/]+", "(?m)$", "(?m)^", "a$", "a\\n$",
]

PIECES = [
	"a", "b", "x", "/", "-", ".", "\\d", "\\w", "\\s", "\\W", "\\b", "\\B", "^", "$", "|", "(", ")", "(?:", "(?P<n>",
	"(?P=n)", "(?=", "(?!", "(?<=", "(?<!", "(?>", "[", "]", "[^", "*", "+", "?", "*?", "+?", "??", "*+", "{2}",
	"{1,3}", "{,2}", "{", "}", "\\1", "\\2", "(?s)", "(?m)", "(?x)", "(?a)", "(?#c)", "\\x41", "\\u00e9", "\\0", "é",
	" ", "\\n", "\\Z", "\\A", "\\q", "(?(1)a|b)", "a-z", "\\.", "_",
]
STRINGS = [
	"", "a", "b", "ab", "aab", "app", "app/", "app/kt-simple", "app/x\n", "apps", "blog/a/b", "blog/a", "old-page",
	"old-page\n", "a\nb", "aaa", "abxd", "baac", "é", "x y", "_", "a1", "\u203f", "e\u0301", "\u0661\u0662", "\x1c",
	"\u0085", "\u00a0", "\u2160", "\u00bd", "\u00b2", "\u200d", "x\n", "\n", "A", "shop/12", "shop/ab-2026",
	"files/a.pdf", "docs/", "/docs/x", "product?id=7",
]
STRING_CHARS = "ab/x-_.é1\n Z\u203f"
TEMPLATES = ["<\\g<0>>", "/x/\\1", "-"]
TEMPLATE_ERRORS = [
	"\\g<0>", "\\g<slug>", "\\g<1>", "\\g<-1>", "\\g<a b>", "\\g<", "\\g<x", "\\g", "\\gx", "\\1", "\\9", "\\10",
	"\\00", "\\08", "\\377", "\\400", "\\q", "\\n\\t", "\\/", "\\-", "a\\", "\\\\", "\\g<99999999999>",
	"\\g<1073741823>", "\\g<01>", "\\é", "\\0\\012", "\\12", "\\g<é>", "x\n\\q",
]
VALIDATE = [
	("/old-page/", "/new"), ("/blog/(.*)", "/news/\\1"), (" (", "x"), (None, "x"), (5, "x"), (1.5, "x"), (True, "x"),
	("a", None), ("a", 5), ("a", True), ("a", 1.5), ("a", [1]), ("a", {"x": 1}), ("(?P<n>a)", "\\g<m>"), ("a\\", "x"),
	("\\", "x"), ("/", "\\1"), ("", ""), ("(a)", "\\2"), ("/a b/", "c d"), ("[", "x"), ("x", "a\\"), ("(?i)A", "\\0"),
	("a{2,1}", "x"), ("(?<=a*)b", "x"), ("a\nb(", "x"), ("(?P<x>a)", "\\g<x>"), ("((a)", "x"), ("app/(.*)", "/desk/\\1"),
	("/ x /", "/y"), ("a", "\\g<1>"), ("(?(1)a)", "x"), ("\\N{EM DASH}", "x"), ("(?P<é>a)", "x"),
]


def random_pattern(rng):
	return "".join(rng.choice(PIECES) for _ in range(rng.randint(1, 7)))


ATOMS = ["a", "b", "x", "/", "-", ".", "\\d", "\\w", "\\s", "\\W", "[ab]", "[^/]", "[a-x\\d]", "é", "\\.", "_", "\\n"]
ASSERTS = ["^", "$", "\\b", "\\B", "\\A", "\\Z"]
QUANTS = ["", "", "", "*", "+", "?", "*?", "+?", "??", "{2}", "{1,3}", "{,2}", "*+", "{1,}?"]
GROUPS = ["(", "(?:", "(?P<g{n}>", "(?>", "(?=", "(?!", "(?<=", "(?<!", "(?s:", "(?m:", "(?a:"]


def well_formed(rng, depth=0):
	"""Pola seimbang (sebagian masih galat, mis. look-behind tak tetap atau kuantor sesudah asersi)."""
	alts = []
	for _ in range(rng.choice([1, 1, 1, 2, 3])):
		seq = ""
		for _ in range(rng.randint(0 if depth else 1, 4)):
			r = rng.random()
			if r < 0.15 and depth < 3:
				g = rng.choice(GROUPS).replace("{n}", str(rng.randint(0, 99)))
				seq += g + well_formed(rng, depth + 1) + ")"
			elif r < 0.25:
				seq += rng.choice(ASSERTS)
				continue
			elif r < 0.3:
				seq += rng.choice(["\\1", "(?P=g1)"])
			else:
				seq += rng.choice(ATOMS)
			seq += rng.choice(QUANTS)
		alts.append(seq)
	return "|".join(alts)


def random_string(rng):
	return "".join(rng.choice(STRING_CHARS) for _ in range(rng.randint(0, 8)))


def emit(row):
	sys.stdout.write(json.dumps(row, sort_keys=True, ensure_ascii=False) + "\n")


def main():
	rng = random.Random(SEED)
	emit({"k": "meta", "python": sys.version.split()[0]})
	patterns = list(FIXED) + [random_pattern(rng) for _ in range(2000)] + [well_formed(rng) for _ in range(2500)] + ["(" * 120 + ")" * 120, "(" * 600 + ")" * 600]
	seen = set()
	for p in patterns:
		if p in seen:
			continue
		seen.add(p)
		c = compile_row(p)
		emit({"k": "c", "p": p, "r": c})
		if "ok" not in c:
			continue
		strings = STRINGS if p in FIXED else [random_string(rng) for _ in range(3)] + [rng.choice(STRINGS)]
		for x in strings:
			t = rng.choice(TEMPLATES) if c["ok"]["groups"] else rng.choice(["<\\g<0>>", "-", ""])
			emit({"k": "s", "p": p, "t": t, "x": x, "r": run(p, t, x)})
	for p in ["(?P<slug>a)(b)$", "$", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)"]:
		for t in TEMPLATE_ERRORS:
			emit({"k": "s", "p": p, "t": t, "x": "ab", "r": run(p, t, "ab")})
	for src, tgt in VALIDATE:
		emit({"k": "v", "src": src, "tgt": tgt, "r": validate(src, tgt)})


main()
