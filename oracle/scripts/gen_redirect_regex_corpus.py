"""Golden corpus of Python regexes for website redirects (M5 S23, U3; replaces D-4 S-WWW-09 and S-HTTP-24 (d)).

Run in a throw-away container of the pinned oracle image (not the live oracle):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
        karat-oracle:v16.63.1 -I - < oracle/scripts/gen_redirect_regex_corpus.py \
        > crates/karat-desk/tests/data/redirect_regex_corpus.jsonl

Rows (JSON, sorted keys):
- `{"k": "c", "p": pattern, "r": {"ok": {"groups", "groupindex"}} | {"err": {"exc", "str"}}}`: `re.compile(pattern)`.
- `{"k": "s", "p", "t", "x", "r": {"m": bool, "sub": str} | {"err": ...}}`: `re.match(p, x)` then `re.sub(p, t, x)`
  as in `website/path_resolver.py:resolve_redirect`.
- `{"k": "v", "src", "tgt", "r": null | {"exc", "str"}}`: one row of `website_settings.py:validate_redirects`
  (`source.strip("/ ") + "$"`, `re.compile`, `re.sub(source, target, "")`).
- (G4-fix-j, K-M5-68 (2)) `{"k": "g", "p", "x", "r": {"g": [[start, end] | null, ...] | null} | {"err": ...}}`:
  `re.match(p, x).span(i)` of every group (character offsets), for repeats whose content can be empty and IGNORECASE.
- `{"k": "ci-domain", "d": [cp, ...]}` then `{"k": "ci", "f": "(?i)" | "(?ai)", "c": cp, "m": [cp, ...]}`: for every
  letter `c` with case (`_sre.unicode_iscased`), the members of the domain (letters with case, their lower case, and
  `_casefix._EXTRA_CASES`) that `re.fullmatch(f + re.escape(chr(c)))` accepts.
Deterministic (fixed seed; the G4-fix-j part uses its own RNG after the S23 rows, so the old rows do not change).

Mode `g5b` (first argument; G4-fix-j wave 5b, K-M5-85) writes only the family VW-1 (capture groups in a lookaround,
empty groups that are referred to, and content that can be empty with min 1..3 in unbounded repeats), counted
possessive repeats, and VW-2 (local ASCII/UNICODE flags with a category class at the start of the pattern), which are
appended to the end of the corpus (time limit inside the container):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint timeout \
        karat-oracle:v16.63.1 -s KILL 900 ../env/bin/python -I - g5b < oracle/scripts/gen_redirect_regex_corpus.py \
        >> crates/karat-desk/tests/data/redirect_regex_corpus.jsonl

Mode `case-table` (first argument) writes `crates/karat-core/src/pyre_case.rs` (case folding of `sre`):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
        karat-oracle:v16.63.1 -I - case-table < oracle/scripts/gen_redirect_regex_corpus.py \
        > crates/karat-core/src/pyre_case.rs
"""

import hashlib
import json
import random
import re
import sys
import unicodedata

SEED = 0x5E23_0909


def err(e):
	return {"exc": type(e).__name__, "str": str(e)}


def compile_row(p):
	try:
		c = re.compile(p)
	except Exception as e:  # noqa: BLE001 - the corpus records every error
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
	# Errors of structure and groups.
	"(", ")", "a)", "(?", "(?P", "(?Px", "(?P<", "(?P<>a)", "(?P<1a>a)", "(?P<a-b>x)", "(?P<a>x)(?P<a>y)", "(?P=a)",
	"(?P<a>x)(?P=b)", "(?P<a>(?P=a))", "(?P=)", "(?P<a>x)(?P=a", "(?#abc", "(?#abc)x", "(?<", "(?<x)", "(?<=a", "(?=a",
	"(?!", "(?<!)", "(?<=)", "(?!)", "(?(", "(?()a)", "(?(0)a)", "(?(1)a)", "(a)(?(1)b|c|d)", "(a)(?(1)b|c)",
	"(?(x)a)", "(?P<x>a)(?(x)b)", "(?(99999999999999)a)", "(?(1073741823)a)", "(?(5)a)", "(?(2)a)(b)(c)",
	"(?(a-b)x)", "(?>a", "(?>a)", "(?>a|ab)c", "(?i", "(?i)", "(?L)", "(?au)", "(?ia", "(?i-", "(?i-:a)", "(?-i:a)",
	"(?-a:a)", "(?i-i:a)", "(?q)", "(?-q:a)", "(?i-q:a)", "(?i_)", "(?-)", "(?-i", "(?-i)", "a(?i)", "(?i)(?m)a",
	"(?x)a b # c", "(?x) a | b", "x(?x)", "(?s:.)", "(?a:\\w)", "(?u:\\w)", "(?a)(?u)", "(?a)\\w+", "(?m)^a$",
	"(?s).+", "(?x:a b)c d", "(?-x:a b)", "(?x)[ ]a", "(?x)a\\ b", "(?#c)(?i)a", "a|(?i)b", "(?ms)a", "(?:a",
	# Classes.
	"[", "[]", "[]a]", "[^]a]", "[a-]", "[-a]", "[z-a]", "[a-\\d]", "[\\d-a]", "[\\w-]", "[a-", "[\\", "[\\q]",
	"[\\8]", "[\\400]", "[\\377]", "[\\x4]", "[\\x41]", "[\\u12]", "[\\U00110000]", "[\\N]", "[\\N{x]", "[\\b]",
	"[\\B]", "[\\A]", "[[]", "[a--b]", "[a&&b]", "[a||b]", "[a~~b]", "[^a]", "[^\\n]", "[\\s\\S]", "[\\W\\d]",
	"[^\\w]", "[é-ü]", "[\\ud800-\\udfff]", "[\\ud7ff-\\ue000]", "[\\x00-\\x1f]", "[a-a]", "[aa]", "[^-]",
	# Quantifiers.
	"*", "+a", "?", "a**", "a*?", "a*+", "a*?+", "a++", "a?+", "a{", "a{}", "a{,}", "a{1", "a{1,", "a{2,1}", "a{,3}",
	"a{3}", "a{1,2}?", "a{1,2}+", "a{4294967295}", "a{4294967294}", "a{1,4294967295}", "{1}", "x{1}{2}", "^*", "$+",
	"\\b*", "\\A?", "(?:)*", "(?=a)*", "a|*", "(*)", "a{0}", "a{x}", "a{1,x}", "(?:a|b)*", "(ab)+?",
	# Escape.
	"\\", "a\\", "\\q", "\\8", "\\1", "(a)\\1", "(a)\\2", "(a\\1)", "\\0", "\\01", "\\012", "\\0123", "\\400", "\\377",
	"\\18", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\10", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\11", "\\x", "\\x4g", "\\u004",
	"\\U0010FFFF", "\\U00110000", "\\N", "\\N{", "\\N{}", "\\z", "\\Z", "\\A", "\\$", "\\.", "\\-", "\\/", "\\é",
	"\\ ", "\\a\\f\\v", "\\B", "\\b",
	# Look-behind and width.
	"(?<=a|bc)", "(?<=ab|cd)", "(?<=a*)", "(?<=a{3})", "(a)(?<=\\1)", "(?<=(a)\\1)", "(?<=(a))", "(?<!(?P<x>a)(?P=x))",
	"(?<=\\b)", "(?<=a(?=b))", "(?<=(?P<x>a))(?P=x)", "(?<=a$)", "(?<=\\w)\\d", "(?<!x)y", "(?<=a|b)", "(?<=[ab]c)",
	"(a)(?<=(?(1)b|c))", "(?<=a{1,2})",
	# Line and column of an error.
	"a\nb(", "a\n(", "\n)", "ab\ncd\n[",
	# Redirect patterns.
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
	"""A balanced pattern (some are still errors, e.g. a non-fixed look-behind or a quantifier after an assertion)."""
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
	g4_rows()
	g5b_rows()


# --- G4-fix-j (K-M5-68 (2)): IGNORECASE, repeats whose content can be empty, large counted repeats. ----------
# Added after the S23 rows with their own RNG, so the old rows do not change.
SEED_G4 = 0x6A4F_1C68

# Letters with unusual folding in `sre` (`_casefix`, one-way lower case, title case, non-BMP).
CI_CHARS = (
	"aAsSkKiIzZ\u017f\u212a\u0131\u0130\u00b5\u03bc\u039c\u03c3\u03c2\u03a3\u00df\u1e9e\u01c4\u01c5\u01c6"
	"\ufb05\ufb06\u0390\u1fd3\u03b8\u03d1\u03f4\u0398\u2126\u03c9\u1e9b\u1e61\u0432\u1c80\u0442\u1c84\u1c85"
	"\U00010400\U00010428\u00e9\u00c9\u0345\u03b9\u1fbe\u2160\u2170\u24b6\u24d0\u0149\u1f80\u1f88\u0587"
)
CI_ATOMS = [
	"a", "S", "k", "\u017f", "\u212a", "\u0131", "\u0130", "\u00b5", "\u03c3", "\u00df", "\u01c5", "\ufb05",
	"\u0390", "\u03b8", "\u1c84", "\U00010400", "\u2160", "[a-z]", "[A-Z]", "[^a-z]", "[\u017f]", "[\u0131-\u017f]",
	"[\u0100-\u017f]", "[k\u212a]", "[\\w]", "[^\\W]", "[a-z\\d]", "[\U00010400-\U0001044f]", "[a-\U00010450]",
	"[^\U00010428]", "[\u03c3\u03c2]", "[\u1c80-\u1c88]", "[\u2160-\u217f]", "[\u24b6-\u24e9]", "[^\u0130]",
	"[\u00c0-\u00ff]", "\\w", "\\W", ".", "[^s]", "[sk]", "[\u1f80-\u1faf]",
]
CI_FLAGS = ["(?i)", "(?i)", "(?i)", "(?ai)", "", "(?i:", "(?a)(?i:", "(?-i:"]


def ci_pattern(rng):
	body = "".join(rng.choice(CI_ATOMS) + rng.choice(["", "", "+", "*", "?", "{2}"]) for _ in range(rng.randint(1, 4)))
	if rng.random() < 0.3:
		body = "(" + body + ")"
	f = rng.choice(CI_FLAGS)
	if f.endswith(":"):
		return f + body + ")" + rng.choice(["", "x", "\\w"])
	return f + body


def ci_string(rng):
	return "".join(rng.choice(CI_CHARS) for _ in range(rng.randint(0, 5)))


def rep_node(rng, d):
	r = rng.random()
	if d < 3 and r < 0.35:
		k = rng.choice(["g", "g", "n", "alt"])
		if k == "alt":
			body = "|".join(rep_seq(rng, d + 1) for _ in range(rng.randint(2, 3)))
			return "(" + body + ")" if rng.random() < 0.6 else "(?:" + body + ")"
		return ("(" if k == "g" else "(?:") + rep_seq(rng, d + 1) + ")"
	return rng.choice(["a", "b", "x"])


def rep_seq(rng, d):
	out = ""
	for _ in range(rng.randint(0 if d else 1, 3)):
		out += rep_node(rng, d) + rng.choice(
			["", "", "*", "+", "?", "*?", "+?", "??", "{2}", "{0,2}", "{1,3}", "{2,}", "*+", "{1,}?"]
		)
	return out


def spans(p, x):
	try:
		m = re.match(p, x)
	except Exception as e:  # noqa: BLE001
		return {"err": err(e)}
	if m is None:
		return {"g": None}
	return {"g": [None if m.span(i) == (-1, -1) else list(m.span(i)) for i in range(m.re.groups + 1)]}


def safe(p, strings):
	"""Skips patterns whose backtracking explodes in `sre` (random generator)."""
	import signal

	def alarm(*_):
		raise TimeoutError

	signal.signal(signal.SIGALRM, alarm)
	signal.setitimer(signal.ITIMER_REAL, 0.2)
	try:
		for x in strings:
			re.match(p, x)
			re.sub(p, "-", x)
		return True
	except TimeoutError:
		return False
	except Exception:  # noqa: BLE001 - the error is recorded by the corpus row
		return True
	finally:
		signal.setitimer(signal.ITIMER_REAL, 0)


def g4_rows():
	rng = random.Random(SEED_G4)
	# Repeats whose content can be empty (`(a*)*foo`, `blog/(x|)+`) and their controls.
	fixed = [
		"(a*)*foo", "blog/(x|)+", "(x|)+", "(|x)+", "(a*)+", "(a*?)*b", "(?:|x|b)*x", "(?:x|)*", "((a)|b)*",
		"(a|)*?c", "(?:(a)|)+?b", "(a?)*+", "(x|){0,3}", "(?:x|){2,}", "(a*){2,}b", "(b*?){1,3}a*?a+", "((x)?)*y",
		"(?:a*b*)*c", "(a??)*b+", "(x||a)*bx*?",
	]
	pats = fixed + [rep_seq(rng, 0) for _ in range(900)]
	seen = set()
	for p in pats:
		for q in (p, p.strip("/ ") + "$"):
			if q in seen or compile_row(q).get("err"):
				continue
			strings = ["", "x", "aafoo", "blog/x", "blog/xx", "bxx", "aab"] if p in fixed else [
				"".join(rng.choice("abx") for _ in range(rng.randint(0, 5))) for _ in range(4)
			]
			if not safe(q, strings):
				continue
			seen.add(q)
			for x in strings:
				emit({"k": "g", "p": q, "x": x, "r": spans(q, x)})
				t = rng.choice(["<\\g<0>>", "/x/\\1", "-"]) if re.compile(q).groups else "<\\g<0>>"
				emit({"k": "s", "p": q, "t": t, "x": x, "r": run(q, t, x)})
	# IGNORECASE.
	fixed_ci = [
		"(?i)old-page$", "(?i)OLD-PAGE$", "(?i)blog/(.*)$", "(?i)stra\u00dfe$", "(?i)\u017f$", "(?i)s$", "(?i)k$",
		"(?i)\u212a$", "(?i)i$", "(?i)\u0131$", "(?i)\u0130$", "(?i)[a-z]+$", "(?i)[^a-z]+$", "(?ai)k$",
		"(?ai)[a-z]+$", "(?i:a)b$", "(?i)a(?-i:b)$", "(?i)(a)\\1$", "(?i)[\u0100-\u017f]+$",
	]
	for p in fixed_ci:
		for x in ["old-page", "OLD-PAGE", "Old-Page", "login", "blog/A", "STRASSE", "stra\u00dfe", "s", "S",
				"\u017f", "k", "K", "\u212a", "i", "I", "\u0131", "\u0130", "abc", "ABC", "\u0100\u017f", "ab", "aB",
				"aa", "aA"]:
			emit({"k": "s", "p": p, "t": "<\\g<0>>", "x": x, "r": run(p, "<\\g<0>>", x)})
			emit({"k": "g", "p": p, "x": x, "r": spans(p, x)})
	for _ in range(1500):
		p = ci_pattern(rng)
		c = compile_row(p)
		emit({"k": "c", "p": p, "r": c})
		if "ok" not in c:
			continue
		for _ in range(4):
			x = ci_string(rng)
			emit({"k": "g", "p": p, "x": x, "r": spans(p, x)})
	# Complete IGNORECASE literals: for every letter `c` with case, the domain characters that match `(?i)c$`.
	import _sre
	from re import _casefix

	cased = [cp for cp in range(0x110000) if _sre.unicode_iscased(cp)]
	domain = sorted(
		set(cased)
		| {_sre.unicode_tolower(cp) for cp in cased}
		| {k for v in _casefix._EXTRA_CASES.values() for k in v}
	)
	emit({"k": "ci-domain", "d": domain})
	chars = [chr(d) for d in domain]
	for cp in cased:
		for flags in ("(?i)", "(?ai)") if cp < 0x80 else ("(?i)",):
			r = re.compile(flags + re.escape(chr(cp)))
			emit({"k": "ci", "f": flags, "c": cp, "m": [domain[i] for i, ch in enumerate(chars) if r.fullmatch(ch)]})
	# Large counted repeats (K-M5-68 (2): the size limit).
	big = ["s/[\\w.-]{1,255}", "slug/[\\w-]{1,500}", "(?i)slug/[a-z0-9-]{1,500}", "x/\\w{300}", "a{4294967294}"]
	for src in big:
		emit({"k": "v", "src": src, "tgt": "/new", "r": validate(src, "/new")})
		p = src.strip("/ ") + "$"
		for x in ["s/abc-def.ghi", "s/" + "a" * 255, "s/" + "a" * 256, "slug/x-y", "slug/" + "\u00e9" * 500,
				"slug/" + "a" * 501, "SLUG/AB-C", "x/" + "z" * 300, "a"]:
			emit({"k": "s", "p": p, "t": "/n/\\g<0>", "x": x, "r": run(p, "/n/\\g<0>", x)})
	# Patterns that `optimize` of `fancy-regex` rewrites without regard for lazy quantifiers and the priorities of `sre`.
	opt = [
		"(x+?)*", "(x+?)*$", "(x+?)*?$", "(x+?)+$", "(?:x+(?:,x+)?)*", "(?:x+(?:,x+)?)*$", "x+(a?)??x*", "x*a??x*",
		"x*(a)??x*$", "(?:[a-z]+(?:-[a-z]+)?)*$", "blog/(?:[a-z]+(?:-[a-z]+)?)*/?$", "((?:ab|a)+)*c", "(x*)*?y",
	]
	for p in opt:
		for x in ["xx", "x,x,x", "xbx", "xxa", "xxax", "abc-de", "blog/ab-cd-ef", "blog/ab-cd/", "abac", "xxy", ""]:
			emit({"k": "g", "p": p, "x": x, "r": spans(p, x)})
			t = "/x/\\1" if re.compile(p).groups else "<\\g<0>>"
			emit({"k": "s", "p": p, "t": t, "x": x, "r": run(p, t, x)})


# --- G4-fix-j wave 5b (K-M5-85, review-g4 section 6: VW-1, VW-2): two families after the G4-fix-j rows with their own
# RNG, so the old rows do not change. The mode `g5b` (first argument) writes only these families (appended to the end of
# the existing corpus); `main()` writes them too, after `g4_rows()`.
SEED_G5B = 0x6A4F_5B85

# VW-1: a capture group inside a lookaround (lookahead and lookbehind) in a repeat whose content can be empty, plus an
# empty group referred to by `\N`/`(?(N)..)`; the quantifiers `+`, `+?`, `{1,}`, `{2,}`, `{1,}?` (required), `*`, `*?`,
# `?`, `{0,}` (not required), and the possessive `++`, `{2,}+`, `*+`.
LA_BODIES = [
	"(?:(?=({c}))|{y})", "(?:(?<=({c}))|{y})", "(?:{y}|(?=({c})))", "((?=({c})){{2}}|{y})", "(?:(?=({c})){{2}}|{y})",
	"(?:(?=(?:({c})))|{y})", "(?:(?!({c}))|{y})", "(?:(?=(?P<n>{c}))|{y})", "(?:(?=({c}{c}))|{y}{y})", "(?:(?=({c}))|)",
	"(?:(?<=({c})){y}|{y})", "(?:(?=({c}))(?=({c}))|{y})",
]
REF_BODIES = ["(?:(^)|{y})", "(?:()|{y})", "(?:(\\b)|{y})", "((?:)|{y})", "(?:(a?)|{y})"]
REF_TAILS = ["\\1", "(?(1)|z)", "(?(1){y}|)", "\\1{y}*"]
LA_QUANTS = ["+", "+?", "{1,}", "{2,}", "{1,}?", "{2,}?", "*", "*?", "?", "{0,}", "++", "{2,}+", "*+", "{3,}"]
LA_CHARS = ["a", ".", "[ab]", "\\w", "x", "b"]
LA_ITEMS = [".", "a", "b", "[a-z]", "\\w", "x"]
LA_PREFIX = ["", "", "app/", "x", "(a)", "a"]
LA_STRINGS = "abx/"

# VW-2: a class with a category at the start of the pattern inside a local ASCII/UNICODE flag that differs from the
# global flag (`_compile_info` prefix charset), also after branches that `_parser` merges into `IN` or that share a
# prefix, and their controls (not the first element, a repeat, the same flag).
LF_GLOBAL = ["", "", "(?a)", "(?i)", "(?ai)"]
LF_LOCAL = ["(?a:", "(?u:", "(?a:(?:", "((?a:", "(?:(?a:", "(?a-i:", "(?ai:", "(?i:"]
LF_CLASS = [
	"\\W", "\\w", "\\S", "\\s", "\\D", "\\d", "[^\\w]", "[^\\W]", "[\\Wz]", "[\\w-]", "[^\\d\\s]", "[\\D]",
	"\\W|y", "\\Wx|\\Wy", "\\w|-", "[\\W]|é", "\\W\\d|x", "[^a]", "é|\\W",
]
LF_TAIL = ["x", "", "x+", "\\w", ".", "-"]
LF_SUFFIX = ["", "", "+", "*", "?", "{2}"]
LF_STRINGS = ["éx", "\xa0x", "\u0663x", "-x", "ex", "é", "zx", "yx", "xx", "\u212ax", " x", "_x", "ßé", "\u0663", "ééx",
	"a-x", "\u2028x", "x\u00e9x"]

# VW-1 continued (K-M5-85): unbounded repeats whose content can be empty, with and without a group, min 1..3.
EM_X = ["^", "x?", "x|", "\\b", "", "a*", "y?", "\\B", "$"]
EM_Y = [".", "x", "a", "[a-z]", "ab", "xy", "\\w"]
EM_BODIES = ["(?:({x})|{y})", "(?:{y}|({x}))", "(?:({x})|{y}|z)", "(?:({x}){y}|{y})", "(?:(?:{x})|{y})",
	"(?:{y}|(?:{x}))", "(?:(?:{x}){y}|{y})", "(?:{x}|{y}|z)"]
EM_QUANTS = ["+", "{2,}", "{3,}", "+?", "{2,}?", "{2,}+", "++"]
EM_TAILS = ["$", "", "y", "a$", "x$", "b"]
EM_STRINGS = ["x", "xa", "xxy", "axa", "abab", "xyxy", "ayb", "xx", "aab", "y", "xab", "ba"]


def g5b_rows():
	rng = random.Random(SEED_G5B)
	seen = set()

	def rows_for(q, strings, tmpl):
		if q in seen or compile_row(q).get("err") or not safe(q, strings):
			return
		seen.add(q)
		for x in strings:
			emit({"k": "g", "p": q, "x": x, "r": spans(q, x)})
			t = rng.choice(tmpl) if re.compile(q).groups else "<\\g<0>>"
			emit({"k": "s", "p": q, "t": t, "x": x, "r": run(q, t, x)})

	la_fixed = [
		"(?:(?=(.))|.)+", "(?:(?=(.)){2}|.)+", "((?=(.)){2}|.)+", "x(?:(?<=(x))|.)+", "app/(?:(?=([a-z]+))|.)+",
		"(?:(?=(.))|.)*", "(?:(?=(.))|.)+?", "(?:(?=(.))|.){1,}", "(?:(?=(.))|.){2,}", "(?:(?=(.))|.)++",
		"(?:(^)|.)+\\1", "(?:(^)|.)+(?(1)|z)", "(?:()|x)+\\1", "(?:(^)|.)*\\1", "(?:(^)|.)++\\1", "(?:(^)|.)+",
		"blog/(x|)+", "(?=(.))+", "(?:(?=(a))|(?=(.)))+", "(?:a|ab){2}+c", "(?:a|ab){2,}+c", "(?:x|xy){2,}+",
		"(a|ab){2,3}+", "(?:a|ab)++c", "(?:ab|a){2}+c", "((?:a|ab){2}+)c",
	]
	fixed_strings = ["", "x", "xa", "abc", "app/foo", "xab", "abac", "aac", "ababc", "xyx", "xxy", "blog/xx", "aab"]
	for p in la_fixed:
		for q in (p, p.strip("/ ") + "$"):
			rows_for(q, fixed_strings, ["/x/\\1", "<\\g<0>>", "/y/\\1/\\2"])
	for _ in range(700):
		if rng.random() < 0.7:
			body = rng.choice(LA_BODIES).format(c=rng.choice(LA_CHARS), y=rng.choice(LA_ITEMS))
			tail = rng.choice(["", "", "x", "\\1", "(?(1)a|)"])
		else:
			y = rng.choice(LA_ITEMS)
			body = rng.choice(REF_BODIES).format(y=y)
			tail = rng.choice(REF_TAILS).format(y=y)
		p = rng.choice(LA_PREFIX) + body + rng.choice(LA_QUANTS) + tail
		strings = ["".join(rng.choice(LA_STRINGS) for _ in range(rng.randint(0, 5))) for _ in range(4)]
		for q in (p, p.strip("/ ") + "$"):
			rows_for(q, strings, ["/x/\\1", "<\\g<0>>", "/y/\\1"])
	lf_fixed = [
		"(?a:\\W)x", "(?a)(?u:\\w)x", "(?a)(?u:\\W)x", "(?a:\\w)x", "(?a:[^\\w])x", "(?a:[^\\W])x", "(?a:\\W|y)x",
		"(?a:\\Wx|\\Wy)", "((?a:\\W))x", "(?:(?a:\\W))x", "(?a:(?:\\W))x", "(?a:\\S)x", "(?a:\\D)x", "(?a)(?u:\\d)x",
		"(?a)(?u:\\s)x", "(?a:[\\Wz])x", "(?a:\\W)*x", "(?i)(?a:\\W)x", "(?a:\\W)", "(?a:)\\Wx", "x(?a:\\W)",
		"(?a:\\W\\d|x)y", "(?>(?a:\\W))x", "(?a:\\W)+x", "(?a:\\W){2}",
	]
	for p in lf_fixed:
		for q in (p, p.strip("/ ") + "$"):
			rows_for(q, LF_STRINGS, ["/new", "<\\g<0>>"])
	for _ in range(600):
		local = rng.choice(LF_LOCAL)
		close = ")" * local.count("(")
		p = rng.choice(LF_GLOBAL) + local + rng.choice(LF_CLASS) + close + rng.choice(LF_SUFFIX) + rng.choice(LF_TAIL)
		strings = [rng.choice(LF_STRINGS) for _ in range(5)]
		for q in (p, p.strip("/ ") + "$"):
			rows_for(q, strings, ["/new", "<\\g<0>>", "/n/\\1"])
	for _ in range(500):
		body = rng.choice(EM_BODIES).format(x=rng.choice(EM_X), y=rng.choice(EM_Y))
		p = body + rng.choice(EM_QUANTS) + rng.choice(EM_TAILS)
		rows_for(p, rng.sample(EM_STRINGS, 4), ["<\\1>", "<\\g<0>>"])


def case_runs(pairs):
	"""Sorted pairs (cp, value) -> runs (start, end, step, delta): cp = start + k*step, value = cp + delta."""
	runs = []
	for cp, v in pairs:
		d = v - cp
		if runs:
			s, e, st, dd = runs[-1]
			step = cp - e
			if dd == d and ((st == 0 and step in (1, 2)) or (st and step == st)):
				runs[-1] = (s, cp, step, dd)
				continue
		runs.append((cp, cp, 0, d))
	return runs


def case_table():
	"""The case folding table of `sre` for `crates/karat-core/src/pyre_case.rs` (K-M5-68 (2), `(?i)`).

	`_sre.unicode_tolower` (= `_PyUnicode_ToLowercase`), upper case `_PyUnicode_ToUppercase` (the first letter of
	`str.upper()`, checked through `_sre.unicode_iscased`), and `re._casefix._EXTRA_CASES`."""
	import _sre
	from re import _casefix

	lower, upper = [], []
	for cp in range(0x110000):
		lo = _sre.unicode_tolower(cp)
		up = cp if 0xD800 <= cp <= 0xDFFF else ord(chr(cp).upper()[0])
		# Assumptions of the port: case folding is idempotent, BMP stays BMP, `iscased` = changed by lower/upper.
		assert _sre.unicode_tolower(lo) == lo, hex(cp)
		assert (cp > 0xFFFF) == (lo > 0xFFFF), hex(cp)
		assert _sre.unicode_iscased(cp) == (lo != cp or up != cp), hex(cp)
		if lo != cp:
			lower.append((cp, lo))
		if up != cp:
			upper.append((cp, up))
	digest = hashlib.sha256(json.dumps([lower, upper]).encode()).hexdigest()

	def rows(name, doc, runs):
		out = [
			f"/// {doc}: {len(runs)} runs (start, end, step, delta).",
			f"pub(super) const {name}: &[(u32, u32, u32, i32)] = &[",
		]
		line = "   "
		for s, e, st, d in runs:
			item = f" (0x{s:X}, 0x{e:X}, {st}, {d}),"
			if len(line) + len(item) > 116:
				out.append(line)
				line = "   "
			line += item
		out.append(line)
		out.append("];")
		return out

	extra = sorted(_casefix._EXTRA_CASES.items())
	lines = [
		"// @generated oracle/scripts/gen_redirect_regex_corpus.py case-table: do NOT edit by hand.",
		f"// Python {sys.version.split()[0]}, Unicode {unicodedata.unidata_version} (karat-oracle:v16.63.1, container sandbox).",
		f"// sha256 json [lower, upper] (pairs cp, value): {digest}",
		"",
		f"/// Pairs of `_sre.unicode_tolower` that change the letter: {len(lower)} code points.",
		*rows("LOWER", "`_PyUnicode_ToLowercase`", case_runs(lower)),
		"",
		f"/// Pairs of `_PyUnicode_ToUppercase` (the first letter of `str.upper()`) that change the letter: "
		f"{len(upper)} code points.",
		*rows("UPPER", "`_PyUnicode_ToUppercase`", case_runs(upper)),
		"",
		f"/// `re._casefix._EXTRA_CASES`: {len(extra)} entries.",
		"pub(super) const EXTRA_CASES: &[(u32, &[u32])] = &[",
	]
	for k, v in extra:
		lines.append(f"    (0x{k:X}, &[{', '.join(f'0x{x:X}' for x in v)}]),")
	lines.append("];")
	sys.stdout.write("\n".join(lines) + "\n")


if len(sys.argv) > 1 and sys.argv[1] == "case-table":
	case_table()
elif len(sys.argv) > 1 and sys.argv[1] == "g5b":
	g5b_rows()
else:
	main()
