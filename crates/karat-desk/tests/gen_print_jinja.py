# Generator of random templates for the print engine (M6 S14, K-M6-101): the real output of Jinja2 with the `get_jenv()`
# environment of Frappe v16.63.1, without a site, DB, Redis or network.
#
#   docker run --rm -i --network none --memory 1g --entrypoint bash karat-oracle:v16.63.1 -c \
#     'cd /home/frappe/frappe-bench/sites && timeout -s KILL 280 ../env/bin/python - write 20261225 300' \
#     < crates/karat-desk/tests/gen_print_jinja.py > crates/karat-desk/tests/data/print_jinja_random.json
#
# The arguments are the seed and the number of templates. The same test reads a large corpus through
# `KARAT_JINJA_CORPUS=<path>`. With the argument `render`, templates are read from stdin
# (`{"files": {...}, "templates": [...]}`) and not generated. With the argument `python`, the output is
# `tests/data/python_format.json`: `format`, `%`, `title`, `sum` and `round` of Python for `src/print/py.rs`.
#
# Templates are built from a typed grammar so that most of them render successfully. Parentheses are sometimes left out
# on purpose, so operator precedence is tested too. The key `coverage` counts templates by the kind of Jinja2 node they
# contain, and by the pair of places where one name is set and read (K-M6-102 e).
import json
import random
import sys

# Context values. Those that are not JSON are written `{"$": kind, "v": content}`; the Rust test reads them from the
# same file.
CONTEXT = {
	"n": None,
	"t": True,
	"f": False,
	"i": 7,
	"z": 0,
	"neg": -3,
	"big": 1234567,
	"tie": 1250,
	"fl": 1.0,
	"f2": 0.1,
	"price": 1234.565,
	"tiny": 1e-7,
	"huge": 1e20,
	"e": "",
	"s": "a<b>&\"'",
	"person": "budi o'brien pt.maju/jaya",
	"u": "Müller ÄHRE",
	"jp": "日本 café",
	"digits": "12.50",
	"multi": "satu\ndua ",
	"l": [1, "x", None, 2.0, {"a": 1}],
	"li": [3, 1, 2],
	"ls": ["b", "A", "ähre", "Äpfel"],
	"lf": [0.1, 0.2, 0.3],
	"ln": [1, None],
	"empty": [],
	"tp": {"$": "tuple", "v": [1, "x"]},
	"d": {"k": None, "z": [True], "person": "x", "a b": 2, "items": 5},
	"dk": {"$": "_dict", "v": {"person": "Sari", "qty": 2, "items": [1, 2], "note": None}},
	"rows": [
		{"item": "Kertas", "qty": 2, "rate": 10.1, "group": "A"},
		{"item": "tinta <1>", "qty": 0, "rate": 20.2, "group": "B"},
		{"item": "Map", "qty": 5, "rate": 30.3, "group": None},
	],
	"dt": {"$": "date", "v": "2026-02-03"},
	"dt2": {"$": "date", "v": "2026-12-25"},
	"dtm": {"$": "datetime", "v": "2026-02-03 04:05:06"},
	"dtu": {"$": "datetime", "v": "2026-02-03 04:05:06.000120"},
	"td": {"$": "timedelta", "v": 25749},
}

# `doc` and `row` in a Print Format: a made-up DocType with one child table.
DOC = {
	"doctype": "Test Invoice",
	"name": "INV-0001",
	"title": "Faktur <1>",
	"qty": 7,
	"total": 60.6,
	"date": {"$": "date", "v": "2026-02-03"},
	"note": None,
	"items": [
		{"name": "r1", "idx": 1, "item": "Kertas", "qty": 2, "rate": 10.1, "note": None},
		{"name": "r2", "idx": 2, "item": "Tinta & Map", "qty": 0, "rate": 20.2, "note": "ß"},
	],
	"empty": [],
}

VARS = {
	"none": ["n"],
	"bool": ["t", "f"],
	"int": ["i", "z", "neg", "big", "tie"],
	"float": ["fl", "f2", "price", "tiny", "huge"],
	"str": ["e", "s", "person", "u", "jp", "digits", "multi"],
	"date": ["dt", "dt2", "dtm", "dtu", "td"],
	"ints": ["li"],
	"strs": ["ls"],
	"list": ["l", "li", "ls", "lf", "ln", "empty", "tp", "rows"],
	"dict": ["d", "dk"],
	"rows": ["rows", "doc.items"],
	"row": ["rows[0]", "doc.items[0]", "rows[-1]"],
	"undef": ["nope", "unset"],
	"obj": ["doc"],
}


class Node:
	"""A piece of source. `kind`: `e` expression, `s` statement, `t` other; used by the shrinker."""

	__slots__ = ("kind", "parts", "prec")

	def __init__(self, kind, *parts, prec=12):
		self.kind, self.parts, self.prec = kind, parts, prec

	def __str__(self):
		return "".join(map(str, self.parts))


def leaf(text, prec=12):
	return Node("e", text, prec=prec)


class Generator:
	def __init__(self, seed):
		self.r = random.Random(seed)
		self.names = []  # names that the template has set at some point: (name, type)
		self.loops = 0
		self.macros = []
		self.files = []
		self.loose = False
		self.serial = 0

	def pick(self, *options):
		return self.r.choice(options)

	def chance(self, p):
		return self.r.random() < p

	# --- Expressions ---

	def op(self, prec, *parts):
		"""Operator: a weaker operand usually gets parentheses, sometimes deliberately not."""
		done = []
		for part in parts:
			if isinstance(part, tuple):
				node, need = part
				wrap = self.chance(0.04) if node.prec >= need else not self.loose
				node = Node("e", "(", node, ")") if wrap else node
				done.append(node)
			else:
				done.append(part)
		return Node("e", *done, prec=prec)

	def binary(self, a, symbol, b, prec):
		space = self.pick(" ", " ", " ", "") if not symbol.isalpha() and " " not in symbol else " "
		return self.op(prec, (a, prec), space, symbol, space, (b, prec + 1))

	def filter(self, e, name, *args):
		if args and self.chance(0.03):
			args = [leaf("none")]
		rest = ["("] if args else []
		for i, arg in enumerate(args):
			rest += [", "] if i else []
			rest += [arg]
		rest += [")"] if args else []
		return self.op(11, (e, 11), self.pick("|", "|", "|", " | "), name, *rest)

	def method(self, e, name, *args):
		rest = []
		for i, arg in enumerate(args):
			rest += [", "] if i else []
			rest += [arg]
		return self.op(12, (e, 12), ".", name, "(", *rest, ")")

	def known(self, kind):
		"""A name that the template has set at some point, including one that is already out of scope."""
		names = [n for n, k in self.names if k == kind or kind == "any"]
		return leaf(self.r.choice(names)) if names else None

	def text(self):
		return leaf(
			self.pick(
				"'x'", "'A'", "''", '"IDR"', "'<b>'", "'a b'", "'é'", '"it\'s"', "'a\\nb'", "'ab' 'c'", "'\\u00e4'", "'x'", "' x '",
				"'1'", "'7'", "'%'", "'{'",
			)
		)

	def number(self):
		return leaf(self.pick("0", "1", "2", "3", "5", "7", "10", "12", "1", "2", "0x1f", "1_000"))

	def expr(self, kind="any", depth=2):
		if self.chance(0.05):
			kind = "any"
		if kind == "any":
			kinds = ["int", "float", "str", "bool", "list", "dict", "none", "undef", "date", "rows", "row", "ints", "strs", "obj"]
			kind = self.r.choices(kinds, [16, 10, 24, 16, 8, 4, 3, 5, 5, 2, 2, 4, 4, 1])[0]
		if self.chance(0.3) and (found := self.known(kind)):
			return found
		if depth <= 0 or self.chance(0.12):
			return self.simple(kind)
		return getattr(self, "e_" + kind)(depth - 1)

	def simple(self, kind):
		if kind == "int" and self.chance(0.6):
			return self.number()
		if kind == "float" and self.chance(0.4):
			return leaf(self.pick("1.5", "0.5", "2.0", "2.675", "1e3", "0.1"))
		if kind == "str" and self.chance(0.6):
			return self.text()
		if kind == "bool" and self.chance(0.6):
			return leaf(self.pick("true", "false", "True", "False"))
		if kind == "none" and self.chance(0.7):
			return leaf(self.pick("none", "None"))
		if kind == "ints" and self.chance(0.4):
			return leaf(self.pick("[1, 2, 3]", "[3, 1]", "(1, 2)", "[]"))
		if kind == "strs" and self.chance(0.4):
			return leaf(self.pick("['a', 'b']", "['x', 'X', 'é']", "('a',)"))
		if kind == "int" and self.loops and self.chance(0.4):
			return leaf(self.pick("loop.index", "loop.index0", "loop.length", "loop.revindex", "loop.revindex0", "loop.depth"))
		if kind == "bool" and self.loops:
			return leaf(self.pick("loop.first", "loop.last"))
		return leaf(self.r.choice(VARS[kind]))

	def condition(self, e, d, kind):
		other = self.expr(kind, d)
		if self.chance(0.12):
			return self.op(0, (e, 1), " if ", (self.expr("bool", d), 1))
		return self.op(0, (e, 1), " if ", (self.expr("bool", d), 1), " else ", (other, 0))

	def shared(self, kind, d):
		"""Forms that exist for every type."""
		how = self.r.randrange(6)
		e = self.expr(kind, d)
		if how == 0:
			return self.condition(e, d, kind)
		if how == 1:
			return self.binary(e, self.pick("or", "and"), self.expr(kind, d), self.pick(1, 2))
		if how == 2:
			return self.filter(self.expr("undef", d) if self.chance(0.4) else e, self.pick("default", "d"), self.expr(kind, d))
		if how == 3:
			return self.filter(e, "default", self.expr(kind, d), self.pick("true", "boolean=true", "false"))
		if how == 4:
			return self.op(12, (Node("e", "[", e, ", ", self.expr(kind, d), "]"), 12), "[", self.pick("0", "1", "-1"), "]")
		if self.macros and kind == "str":
			return self.call_macro(d)
		return self.op(12, "(", e, ")")

	def e_none(self, d):
		return self.pick(lambda: leaf("doc.note"), lambda: leaf("d.k"), lambda: leaf("dk.nope"), lambda: self.shared("none", d))()

	def e_undef(self, d):
		return self.pick(
			lambda: leaf("d.nope"),
			lambda: leaf("d['nope']"),
			lambda: leaf("li[9]"),
			lambda: leaf("nope"),
			lambda: self.filter(leaf("empty"), self.pick("first", "last")),
			lambda: self.shared("undef", d),
		)()

	def e_int(self, d):
		def num():
			return self.expr("int", d)

		return self.r.choices(
			[
				lambda: self.binary(num(), self.pick("+", "-"), num(), 5),
				lambda: self.binary(num(), self.pick("*", "//", "%"), num(), 7),
				lambda: self.op(9, (num(), 9), "**", (leaf(self.pick("2", "3", "0", "-1"), 11), 10)),
				lambda: self.op(11, "-", (num(), 12)),
				lambda: self.filter(self.expr(self.pick("list", "str", "dict", "rows", "strs"), d), self.pick("length", "count", "len")),
				lambda: self.filter(self.expr(self.pick("float", "str", "int", "bool", "none"), d), "int"),
				lambda: self.filter(num(), self.pick("abs", "round", "sum", "int", "float")),
				lambda: self.filter(num(), "round", leaf(self.pick("-1", "-2", "-3", "0", "2"))),
				lambda: self.filter(self.expr("ints", d), self.pick("sum", "first", "last", "max", "min")),
				lambda: self.method(self.expr("str", d), self.pick("count", "find", "index"), self.text()),
				lambda: self.method(self.expr("list", d), self.pick("count", "index"), self.expr("any", 0)),
				lambda: leaf(self.pick("doc.qty", "doc['qty']", "dk.qty", "rows[0].qty", "doc.items[1].qty", "doc.get('qty')")),
				lambda: self.filter(leaf(self.pick("rows", "doc.items")), "sum", leaf("attribute='qty'")),
				lambda: self.op(12, "frappe.utils.cint(", self.expr("any", d), ")"),
				lambda: self.shared("int", d),
			],
			[10, 8, 2, 3, 6, 4, 4, 4, 5, 2, 2, 6, 2, 1, 12],
		)[0]()

	def e_float(self, d):
		def num():
			return self.expr("float", d)

		return self.r.choices(
			[
				lambda: self.binary(num(), self.pick("+", "-"), self.expr(self.pick("int", "float"), d), 5),
				lambda: self.binary(num(), self.pick("*", "/", "//", "%"), self.expr(self.pick("int", "float"), d), 7),
				lambda: self.binary(self.expr("int", d), "/", self.expr("int", d), 7),
				lambda: self.op(11, "-", (num(), 12)),
				lambda: self.filter(num(), "round", *([leaf(self.pick("0", "1", "2", "3", "-2"))] if self.chance(0.8) else [])),
				lambda: self.filter(self.expr(self.pick("int", "str", "float"), d), self.pick("float", "flt")),
				lambda: self.filter(num(), "abs"),
				lambda: self.filter(leaf(self.pick("lf", "[10.1, 20.2, 30.3]", "[1.5, 2]")), self.pick("sum", "max", "min", "first")),
				lambda: self.filter(leaf(self.pick("rows", "doc.items")), "sum", leaf("attribute='rate'")),
				lambda: self.filter(self.filter(leaf(self.pick("rows", "doc.items")), "map", leaf("attribute='rate'")), "sum"),
				lambda: leaf(self.pick("doc.total", "rows[0].rate", "doc.items[0].rate")),
				lambda: self.op(12, "frappe.utils.flt(", self.expr(self.pick("float", "str", "int", "none"), d), ")"),
				lambda: self.shared("float", d),
			],
			[8, 6, 4, 2, 8, 4, 2, 5, 3, 2, 5, 2, 10],
		)[0]()

	def e_str(self, d):
		def text():
			return self.expr("str", d)

		def anything():
			return self.expr(self.pick("int", "float", "str", "none", "date", "bool"), d)

		return self.r.choices(
			[
				lambda: self.binary(text(), "~", anything(), 6),
				lambda: self.binary(self.binary(anything(), "~", text(), 6), "~", anything(), 6),
				lambda: self.binary(text(), "+", text(), 5),
				lambda: self.binary(text(), "*", leaf(self.pick("2", "3", "0")), 7),
				lambda: self.filter(text(), self.pick("upper", "lower", "title", "capitalize", "trim", "string", "str", "urlencode")),
				lambda: self.filter(text(), self.pick("e", "escape", "safe")),
				lambda: self.filter(text(), "replace", self.text(), text()),
				lambda: self.filter(self.expr("any", d), "string"),
				lambda: self.method(text(), self.pick("upper", "lower", "title", "capitalize", "strip", "lstrip", "rstrip")),
				lambda: self.method(text(), "replace", self.text(), text()),
				lambda: self.op(12, (text(), 12), self.pick("[0]", "[-1]", "[1:]", "[:3]", "[1:4]", "[::2]", "[:-1]", "[1:][:2]", "[::-1]", "[-3:-1]")),
				lambda: self.filter(self.expr(self.pick("list", "strs", "ints"), d), "join", *([self.text()] if self.chance(0.8) else [])),
				lambda: self.method(self.text(), "join", self.expr("strs", d)),
				lambda: self.filter(self.expr("strs", d), self.pick("first", "last", "max", "min")),
				lambda: self.op(7, leaf(self.pick("'%s'", "'%s: %s'", "'%.2f'", "'%d'", "'%05d'")), " % ", (self.expr(self.pick("int", "float", "str"), d), 10)),
				lambda: self.filter(leaf(self.pick("'%s'", "'%s'", "'%.2f'", "'%05d'")), "format", self.expr(self.pick("int", "float", "str"), d)),
				lambda: self.method(
					leaf(self.pick("'{}'", "'{0}-{1}'", "'{:.2f}'", "'{:,}'", "'{:,.2f}'", "'{:>8}'", "'{:<8}|'", "'{:05d}'", "'{:.4}'", "'{:^9}|'")),
					"format", anything(), *([anything()] if self.chance(0.3) else []),
				),
				lambda: self.method(leaf("'{a}{b}'"), "format", Node("t", "a=", anything()), Node("t", "b=", anything())),
				lambda: leaf(self.pick("doc.title", "doc['title']", "doc.name", "doc.doctype", "dk.person", "rows[1].item", "doc.items[1].item", "doc.get('title', 'x')", "d['person']", "d.get('person')", "d.get('zz', 'x')")),
				lambda: self.op(12, "_(", text(), ")"),
				self.date_text,
				lambda: self.filter(text(), self.pick("striptags", "center(9)", "truncate(5)", "wordcount", "indent", "urlencode", "reverse", "markdown", "tojson", "json", "format(1)", "forceescape")),
				lambda: self.shared("str", d),
			],
			[10, 3, 4, 2, 8, 6, 3, 4, 5, 3, 6, 6, 2, 3, 3, 1, 5, 1, 8, 2, 3, 2, 14],
		)[0]()

	def date_text(self):
		"""`frappe.utils.formatdate`. Texts whose date depends on today are not used."""
		value = self.pick("doc.date", "dt", "dt2", "dtm", "'2026-02-03'", "'2026-12-25 04:05'", "'25-12-2026'", "'Dec 5, 2026'", "''", "n", "nope", "doc.note", "'bukan tanggal'")
		form = self.pick("dd-MM-yyyy", "dd MMMM yyyy", "dd MMM yyyy", "dd/MM/yyyy", "dd-mm-yyyy", "d MMM yy", "EEEE, d MMMM y", "yyyy", "MMMM", "YYYY-MM-DD", "MMMMM", "QQQ yyyy", "")
		return leaf(f"frappe.utils.{self.pick('formatdate', 'formatdate', 'format_date')}({value}{self.pick('', f', {form!r}', f', {form!r}', f', {form!r}')})")

	def test(self, d):
		single = ["defined", "undefined", "none", "string", "number", "mapping", "sequence", "iterable", "integer", "float", "boolean", "true", "false", "odd", "even", "lower", "upper", "escaped", "callable"]
		if self.chance(0.65):
			name = Node("t", self.r.choice(single))
		else:
			value = self.expr("any", min(d, 1))
			argument = self.op(12, (value, 12))
			form = self.pick("divisibleby", "eq", "equalto", "ne", "lt", "ge", "gt", "in", "sameas", "==")
			if form == "==":
				form = "eq"
			if form == "in":
				argument = self.op(12, (self.expr("list", min(d, 1)), 12))
			elif form == "divisibleby":
				argument = leaf(self.pick("2", "3", "7"))
			spaced = argument.prec == 12 and not str(argument).startswith(("(", "[", "{", "-"))
			name = Node("t", form, " ", argument) if spaced and self.chance(0.4) else Node("t", form, "(", argument, ")")
		return self.op(10, (self.expr("any", d), 11), self.pick(" is ", " is ", " is not "), name)

	def e_bool(self, d):
		def compare():
			kind = self.pick("int", "float", "str", "int", "date", "any", "list")
			other = self.pick("int", "float") if kind in ("int", "float") else kind
			symbol = self.pick("==", "!=", "<", "<=", ">", ">=", "==")
			return self.binary(self.expr(kind, d), symbol, self.expr(other, d), 4)

		def member():
			kind = self.pick("strs", "ints", "str", "list", "dict")
			inner = {"strs": "str", "ints": "int", "str": "str", "list": "any", "dict": "str"}[kind]
			return self.binary(self.expr(inner, d), self.pick("in", "in", "not in"), self.expr(kind, d), 4)

		def chain():
			parts = [(self.expr("int", d), 5)]
			for _ in range(2):
				parts += [self.pick(" < ", " <= ", " == ", " != ", " > "), (self.expr("int", d), 5)]
			return self.op(4, *parts)

		return self.r.choices(
			[
				compare,
				member,
				chain,
				lambda: self.op(3, "not ", (self.expr(self.pick("bool", "bool", "any"), d), 3)),
				lambda: self.binary(self.expr("bool", d), "and", self.expr("bool", d), 2),
				lambda: self.binary(self.expr("bool", d), "or", self.expr("bool", d), 1),
				lambda: self.test(d),
				lambda: self.method(self.expr("str", d), self.pick("startswith", "endswith"), self.text()),
				lambda: self.method(self.expr("str", d), self.pick("isdigit", "isalpha", "isupper", "islower", "isspace", "isalnum")),
				lambda: self.shared("bool", d),
			],
			[14, 8, 2, 6, 4, 4, 12, 2, 1, 6],
		)[0]()

	def e_list(self, d):
		def items():
			return self.expr(self.pick("list", "ints", "strs"), d)

		def seq():
			return self.expr(self.pick("rows", "rows", "list"), d)

		attribute = self.pick("'qty'", "'item'", "'rate'", "'group'", "'note'", "'nope'")
		return self.r.choices(
			[
				lambda: Node("e", "[", self.expr("any", d), ", ", self.expr("any", d), "]"),
				lambda: self.op(12, (items(), 12), self.pick("[1:]", "[:2]", "[::-1]", "[0:1]", "[i:]", "[:z]", "[-2:]", "[2:0:-1]")),
				lambda: self.filter(items(), self.pick("list", "sort", "reverse", "unique", "slice(2)", "batch(2)", "map", "tojson")),
				lambda: self.filter(items(), "sort", leaf(self.pick("reverse=true", "case_sensitive=true", "true"))),
				lambda: self.filter(seq(), "sort", leaf(f"attribute={attribute}")),
				lambda: self.filter(self.filter(seq(), "map", leaf(f"attribute={attribute}" + self.pick("", "", ", default='-'"))), "list"),
				lambda: self.filter(self.filter(items(), "map", leaf(self.pick("'upper'", "'string'", "'int'", "'length'", "'e'", "'default', 'x'", "'round', 1"))), "list"),
				lambda: self.filter(self.filter(seq(), self.pick("selectattr", "rejectattr"), leaf(attribute + self.pick("", "", ", 'eq', 2", ", 'gt', 1", ", 'none'", ", 'in', [2, 5]", ", 'equalto', 'Map'"))), self.pick("list", "list", "first", "length", "map(attribute='item')")),
				lambda: self.filter(self.filter(items(), self.pick("select", "reject"), *([leaf(self.pick("'string'", "'odd'", "'none'", "'in', [1, 'x']", "'defined'", "'gt', 1"))] if self.chance(0.7) else [])), "list"),
				lambda: self.filter(self.filter(items(), "batch", leaf(self.pick("2", "2, '-'", "1"))), "list"),
				lambda: self.filter(self.method(self.expr("dict", d), self.pick("items", "keys", "values")), self.pick("list", "sort", "first", "length", "last")),
				lambda: self.method(self.expr("str", d), self.pick("split", "splitlines"), *([self.text()] if self.chance(0.6) else [])),
				lambda: self.binary(items(), "+", items(), 5),
				lambda: self.binary(items(), "*", leaf(self.pick("0", "2")), 7),
				lambda: self.op(11, "range(", self.pick("3", "1, 4", "0, 9, 4", "li|length", "z"), ")", self.pick("|list", "|list", "")),
				lambda: self.shared("list", d),
			],
			[6, 6, 6, 3, 4, 6, 6, 8, 5, 3, 4, 3, 3, 1, 3, 8],
		)[0]()

	def e_ints(self, d):
		return self.pick(
			lambda: Node("e", "[", self.expr("int", d), ", ", self.expr("int", d), ", ", self.expr(self.pick("int", "float"), d), "]"),
			lambda: self.filter(self.expr("ints", d), self.pick("list", "sort")),
			lambda: self.shared("ints", d),
			lambda: self.op(12, (self.expr("ints", d), 12), self.pick("[1:]", "[:2]")),
		)()

	def e_strs(self, d):
		return self.pick(
			lambda: Node("e", "[", self.expr("str", d), ", ", self.expr("str", d), "]"),
			lambda: self.filter(self.expr("strs", d), self.pick("list", "sort")),
			lambda: self.filter(self.filter(self.expr("strs", d), "map", leaf(self.pick("'upper'", "'lower'", "'title'", "'trim'"))), "list"),
			lambda: self.shared("strs", d),
			lambda: self.op(12, (self.expr("strs", d), 12), self.pick("[1:]", "[:2]")),
		)()

	def e_dict(self, d):
		return self.pick(
			lambda: Node("e", "{'a': ", self.expr("any", d), ", 'b': ", self.expr("any", d), "}"),
			lambda: self.op(12, "dict(a=", self.expr("any", d), ")"),
			lambda: leaf(self.pick("rows[0]", "l[4]", "d", "dk", "{}")),
			lambda: self.shared("dict", d),
		)()

	def e_date(self, d):
		return self.pick(
			lambda: leaf("doc.date"),
			lambda: leaf(f"frappe.utils.getdate({self.pick('doc.date', 'dt2', 'dtm', repr('2026-02-03'), repr('25-12-2026'), repr('bukan tanggal'))})"),
			lambda: leaf(self.pick("dt.strftime('%d-%m-%Y')", "dt.year", "dtm.date()", "dt.isoformat()", "td.days")),
			lambda: self.binary(leaf(self.pick("dt2", "dtm", "td")), "-", leaf(self.pick("dt", "dtm", "td")), 5),
			lambda: self.shared("date", d),
		)()

	def e_rows(self, d):
		return self.pick(
			lambda: self.op(11, leaf(self.pick("rows", "doc.items", "doc['items']", "doc.get('items')")), self.pick("", "[1:]", "[:1]", "|list")),
			lambda: self.shared("rows", d),
		)()

	def e_row(self, d):
		return self.pick(
			lambda: self.op(12, (self.expr("rows", d), 12), self.pick("[0]", "[-1]", "[9]")),
			lambda: self.filter(self.expr("rows", d), self.pick("first", "last")),
			lambda: self.shared("row", d),
		)()

	def e_obj(self, d):
		return self.pick(
			lambda: leaf("doc"),
			lambda: leaf(self.pick("doc.items[0].parent_doc", "namespace(a=1)", "loop", "range(3)", "li|map('string')", "d.items()", "d.keys()"), 11),
			lambda: self.shared("obj", d),
		)()

	# --- Statements ---

	def tag(self, *parts):
		opening = self.r.choices(["{%", "{%-", "{%+"], [14, 3, 1])[0]
		closing = self.r.choices(["%}", "-%}", "+%}"], [14, 3, 1])[0]
		return Node("t", opening, " ", *parts, " ", closing)

	def end(self, name):
		return self.tag("end" + name)

	def raw(self):
		return Node("s", self.pick(" ", "\n", "x", " \n  ", "Total: ", "<td>", "{ ", "}", "|", "é", "{# c #}", "{#- c -#}", "\t", "{% raw %}{{ x }}{% endraw %}", "%", "#"))

	def emit(self, e=None):
		e = e or self.expr("any", self.pick(1, 2, 2, 3))
		if self.chance(0.02):
			e = Node("e", e, ", ", self.expr("any", 1))
		opening, closing = self.r.choices([("{{ ", " }}"), ("{{- ", " }}"), ("{{ ", " -}}"), ("{{", "}}")], [14, 1, 1, 1])[0]
		if closing == "}}" and str(e).endswith("}"):
			closing = " }}"
		if opening == "{{" and str(e).startswith(("{", "-", "+")):
			opening = "{{ "
		return Node("s", opening, e, closing)

	def variable(self, kind):
		name = self.pick("x", "y", "q", "person", "i", "total", "label")
		self.names.append((name, kind))
		return name

	def body(self, depth):
		return Node("t", *[self.stmt(depth) for _ in range(self.pick(1, 1, 2, 2, 3))])

	def use(self):
		"""Read a name that was set at some point, wherever that was."""
		if not self.names:
			return self.emit()
		name, kind = self.r.choice(self.names)
		return self.emit(leaf(name) if self.chance(0.7) else None)

	def stmt(self, depth):
		if depth <= 0:
			return self.r.choices([self.emit, self.raw, self.use, self.s_set], [6, 2, 4, 2])[0]()
		choices = [
			(self.emit, 26), (self.raw, 8), (self.use, 14), (self.s_set, 14),
			(lambda: self.s_set_block(depth - 1), 3), (lambda: self.s_if(depth - 1), 12), (lambda: self.s_for(depth - 1), 14),
			(lambda: self.s_with(depth - 1), 4), (lambda: self.s_macro(depth - 1), 6), (lambda: self.s_call(depth - 1), 3),
			(lambda: self.s_filter(depth - 1), 2), (self.s_include, 4), (self.s_import, 2), (lambda: self.s_block(depth - 1), 1),
			(self.s_namespace, 2), (lambda: self.s_autoescape(depth - 1), 1), (self.s_append, 1), (self.s_common, 6),
		]
		return self.r.choices([c for c, _ in choices], [w for _, w in choices])[0]()

	def s_common(self):
		"""Patterns common in Print Formats; the test report counts them separately."""
		return Node("s", self.r.choice(COMMON))

	def s_set(self):
		if self.chance(0.08):
			value = Node("e", self.expr("int", 1), ", ", self.expr("str", 1))
			names = self.variable("int"), self.variable("str")
			return Node("s", self.tag("set ", names[0], ", ", names[1], " = ", value))
		kind = self.pick("int", "str", "float", "bool", "list", "any", "ints", "strs", "rows")
		value = self.expr(kind, self.pick(1, 2))
		return Node("s", self.tag("set ", self.variable(kind), self.pick(" = ", " = ", "="), value))

	def s_set_block(self, depth):
		body = self.body(depth)
		return Node("s", self.tag("set ", self.variable("str"), self.pick("", "", " | upper", " | trim")), body, self.end("set"))

	def s_if(self, depth):
		parts = [self.tag("if ", self.expr(self.pick("bool", "bool", "any"), 2)), self.body(depth)]
		if self.chance(0.25):
			parts += [self.tag("elif ", self.expr("bool", 1)), self.body(depth)]
		if self.chance(0.4):
			parts += [self.tag("else"), self.body(depth)]
		return Node("s", *parts, self.end("if"))

	def s_for(self, depth):
		mark = len(self.names)
		if self.chance(0.12):
			target, over = "k, v", leaf(self.pick("d.items()", "[(1, 'a'), (2, 'b')]", "dk.items()", "{'a': 1}.items()", "l|batch(2)", "rows|groupby('qty')", "doc.items|groupby('item')"))
			self.names += [("k", "str"), ("v", "any")]
		else:
			kind, inner = self.pick(("ints", "int"), ("strs", "str"), ("rows", "row"), ("rows", "row"), ("list", "any"), ("str", "str"), ("undef", "any"))
			over = self.expr(kind, self.pick(0, 1, 2))
			target = "r" if inner == "row" else self.pick("x", "c", "q", "person")
			self.names.append((target, inner))
			if inner == "row":
				self.names += [("r.qty", "int"), ("r.item", "str"), ("r.rate", "float"), ("r['item']", "str"), ("r.nope", "undef")]
		parts = ["for ", target, " in ", over]
		if self.chance(0.12):
			parts += [" if ", self.op(1, (self.expr("bool", 1) if self.chance(0.5) else leaf(target.split(",")[0]), 1))]
		if self.chance(0.03):
			parts += [" recursive"]
		header = self.tag(*parts)
		self.loops += 1
		body = self.body(depth)
		self.loops -= 1
		tail = [self.tag("else"), self.body(depth)] if self.chance(0.15) else []
		if self.chance(0.7):
			del self.names[mark:]
		return Node("s", header, body, *tail, self.end("for"))

	def s_with(self, depth):
		mark = len(self.names)
		parts = []
		for i in range(self.pick(1, 1, 2, 0)):
			value = self.expr("any", 1)
			parts += [", " if i else " ", self.variable("any"), "=", value]
		body = self.body(depth)
		if self.chance(0.7):
			del self.names[mark:]
		return Node("s", self.tag("with", *parts), body, self.end("with"))

	def s_macro(self, depth):
		name = f"m{len(self.macros)}"
		mark = len(self.names)
		params, parts = [], []
		for param in self.pick([], ["x"], ["x", "p"], ["p", "label"]):
			parts += [", "] if params else []
			optional = self.chance(0.4) or (params and params[-1][1])
			params.append((param, optional))
			parts += [param, "=", self.expr("any", 1)] if optional else [param]
			self.names.append((param, "any"))
		loops, self.loops = self.loops, 0
		body = self.body(depth)
		if self.chance(0.15):
			body = Node("t", body, "{{ caller() if caller else '-' }}")
		self.loops = loops
		if self.chance(0.7):
			del self.names[mark:]
		self.macros.append((name, params))
		tail = [Node("s", "{{ ", self.call_macro(1), " }}")] if self.chance(0.8) else []
		return Node("s", self.tag("macro ", name, "(", *parts, ")"), body, self.end("macro"), *tail)

	def arguments(self, params, d):
		parts = []
		for param, _optional in params[: self.pick(0, 1, 2, 2)]:
			parts += [", "] if parts else []
			parts += [param + "="] if self.chance(0.25) or any(p.endswith("=") for p in parts if isinstance(p, str)) else []
			parts += [self.expr("any", d)]
		return parts

	def call_macro(self, d):
		name, params = self.r.choice(self.macros)
		return Node("e", name, "(", *self.arguments(params, min(d, 1)), ")")

	def s_call(self, depth):
		if not self.macros:
			return Node("s", self.s_wrapper(), self.s_call(depth))
		return Node("s", self.tag("call ", self.call_macro(1)), self.body(depth), self.end("call"))

	def s_wrapper(self):
		self.macros.append(("wrap", [("x", True)]))
		return Node("s", "{% macro wrap(x=1) %}<{{ caller() }}{{ x }}>{% endmacro %}")

	def s_filter(self, depth):
		name = self.pick("upper", "lower", "trim", "title", "e", "replace('a', 'b')", "replace('a', x)", "capitalize", "length")
		return Node("s", self.tag("filter ", name), self.body(depth), self.end("filter"))

	def s_include(self):
		if not self.files:
			return self.emit()
		name = f"'{self.r.choice(self.files)}'"
		form = self.r.choices([name, f"{name} ignore missing", f"['test/missing.html', {name}]", f"{name} without context", f"{name} with context", "'test/missing.html' ignore missing"], [12, 1, 1, 1, 1, 1])[0]
		return Node("s", self.tag("include ", form))

	def s_import(self):
		if not self.files:
			return self.emit()
		form, use = self.pick(
			("import 'test/macro.html' as mm", "{{ mm.greet(person) }}"),
			("import 'test/macro.html' as mm", "{{ mm.y }}"),
			("from 'test/macro.html' import greet", "{{ greet('a') }}"),
			("from 'test/embed.html' import embed with context", "{{ embed(i) }}"),
			("from 'test/embed.html' import embed", "{{ embed(i) }}"),
			("from 'test/two_macros.html' import cell, row_", "{{ cell(person) }}{{ row_(i, 'x') }}"),
			("import 'test/two_macros.html' as two", "{{ two.cell(person, b=two.y) }}{{ two.dirty() }}"),
			("from 'test/macro.html' import greet as hi, y with context", "{{ hi(y) }}"),
		)
		return Node("s", self.tag(form), use)

	def s_block(self, depth):
		return Node("s", self.tag("block body"), self.body(depth), self.end("block"))

	def s_namespace(self):
		values = leaf(self.pick("li", "doc.items", "lf", "rows"))
		each = "r" if str(values) in ("li", "lf") else self.pick("r.qty", "r.rate")
		return Node("s", "{% set ns = namespace(total=0) %}{% for r in ", values, " %}{% set ns.total = ns.total + ", each, " %}{% endfor %}{{ ns.total }}")

	def s_append(self):
		return Node("s", "{% set _ = ", self.pick("li", "ls", "empty"), ".append(", self.expr("any", 0), ") %}{{ ", self.pick("li", "ls", "empty"), " }}")

	def s_autoescape(self, depth):
		return Node("s", self.tag("autoescape ", self.pick("true", "false")), self.body(depth), self.end("autoescape"))

	def place(self, kind, *inner):
		"""`inner` inside one kind of block."""
		inner = Node("t", *inner)
		self.serial += 1
		n = self.serial
		wrap = {
			"top": lambda: [inner],
			"if": lambda: ["{% if ", self.pick("t", "t", "f"), " %}", inner, "{% endif %}"],
			"elif": lambda: ["{% if ", self.pick("f", "f", "t"), " %}-{% elif ", self.pick("i", "i", "z"), " %}", inner, self.pick("", "{% else %}+"), "{% endif %}"],
			"else": lambda: ["{% if ", self.pick("f", "f", "t"), " %}-{% else %}", inner, "{% endif %}"],
			"for": lambda: ["{% for c in li %}", inner, "{% endfor %}"],
			"for-else": lambda: ["{% for c in ", self.pick("empty", "empty", "li"), " %}-{% else %}", inner, "{% endfor %}"],
			"with": lambda: ["{% with ", self.pick("", "q=1"), " %}", inner, "{% endwith %}"],
			"set-block": lambda: [f"{{% set zz{n} %}}", inner, f"{{% endset %}}{{{{ zz{n} }}}}"],
			"filter": lambda: ["{% filter ", self.pick("upper", "trim"), " %}", inner, "{% endfilter %}"],
			"autoescape": lambda: ["{% autoescape ", self.pick("false", "false", "false", "true"), " %}", inner, "{% endautoescape %}"],
			"macro": lambda: [f"{{% macro mm{n}(q=2) %}}", inner, f"{{% endmacro %}}{{{{ mm{n}() }}}}"],
			"call": lambda: [f"{{% macro cc{n}() %}}[{{{{ caller() }}}}]{{% endmacro %}}{{% call cc{n}() %}}", inner, "{% endcall %}"],
			"block": lambda: [f"{{% block b{n} %}}", inner, "{% endblock %}"],
		}
		return Node("s", *wrap[kind]())

	def s_scoped(self):
		"""One name that is set and read in two or three scopes, in every order."""
		name = self.pick("x", "y", "person", "i")

		def write():
			v = str(self.r.randrange(10, 99))
			how = self.r.randrange(12)
			if how == 0:
				return Node("s", f"{{% set {name} %}}{v}{{% endset %}}")
			if how == 1:
				return Node("s", f"{{% set {name} = {name}|default(1) ~ {v} %}}")
			if how == 2:
				return Node("s", f"{{% set q, {name} = 1, {v} %}}")
			if how == 3:
				return Node("s", f"{{% if {self.pick('t', 'f')} %}}{{% set {name} = {v} %}}{{% endif %}}")
			return Node("s", f"{{% set {name} = {v} %}}")

		def read():
			return Node("s", self.pick(f"{{{{ {name} }}}}", f"{{{{ {name} }}}}", f"{{{{ {name}|default('U') }}}}", f"{{% if {name} is defined %}}ada{{% endif %}}", f"{{% for c in li if c != {name} %}}{{{{ c }}}}{{% endfor %}}"))

		def reads():
			how = self.r.randrange(10)
			if how == 0:
				return Node("s", "{% include 'test/read.html' %}")
			if how == 1:
				form = self.pick("import 'test/read_macro.html' as bb", "from 'test/read_macro.html' import read") + self.pick("", " with context", " without context")
				return Node("s", "{% ", form, " %}", "{{ bb.read() }}" if " as " in form else "{{ read() }}")
			if how == 2:
				return Node("s", "{% include 'test/set_names.html' %}", read())
			if how == 3:
				return Node("s", "{% from 'test/set_names.html' import ", name, self.pick("", " with context"), " %}", read())
			return read()

		def some():
			parts = [self.pick(write, reads)() for _ in range(self.pick(1, 2, 2))]
			if self.chance(0.65):
				parts.insert(self.r.randrange(len(parts) + 1), self.place(self.r.choice(PLACES), *[self.pick(write, reads, reads)() for _ in range(self.pick(1, 2))]))
			return parts

		outer = [self.place(self.r.choice(PLACES), *some()) for _ in range(self.pick(1, 2, 2))]
		self.r.shuffle(outer)
		return Node("s", *(some() if self.chance(0.5) else []), *outer, *(some() if self.chance(0.5) else []))

	def s_lazy(self):
		"""A `for` filter that reads a `namespace` that is changed in the loop body."""
		self.serial += 1
		ns = f"n{self.serial}"
		rows, group = self.pick(("rows", "r.group"), ("doc.items", "r.item"), ("[1, 1, 2, 2, 1]", "r"), ("ls", "r|lower"))
		test = self.pick(f"{group} != {ns}.seen", f"{ns}.seen != {group}", f"{group} not in {ns}.all", f"{ns}.n < 2", f"not {ns}.seen")
		change = self.pick(f"{{% set {ns}.seen = {group} %}}", f"{{% set {ns}.all = {ns}.all + [{group}] %}}", f"{{% set {ns}.n = {ns}.n + 1 %}}")
		where = self.pick("for", "if")
		if where == "for":
			body = Node("t", f"{{% for r in {rows} if {test} %}}", change, "{{ ", group, " }};{% endfor %}")
		else:
			body = Node("t", f"{{% for r in {rows} %}}{{% if {test} %}}", change, "{{ ", group, " }};{% endif %}{% endfor %}")
		return Node("s", f"{{% set {ns} = namespace(seen='', all=[], n=0) %}}", body, self.pick("", f"{{{{ {ns}.n }}}}{{{{ {ns}.all|length }}}}", f"{{% if {ns} %}}ns{{% endif %}}"))

	def pair(self):
		"""One operation on one value from [`VALUES`]: every pair has equal weight, whether or not the types fit."""
		a, b = self.pick(*VALUES), self.pick(*VALUES)
		source = self.pick(
			lambda: f"{a}|{self.pick(*FILTERS)}",
			lambda: f"{a}|{self.pick(*FILTERS)}|{self.pick(*FILTERS)}",
			lambda: f"{a} is {self.pick(*TESTS)}",
			lambda: f"{a}{self.pick(*PARTS)}",
			lambda: f"{a} {self.pick(*OPERATORS)} {b}",
			lambda: self.pick(*CALLS).replace("@", a),
			lambda: self.pick(*CALLS).replace("@", a),
		)()
		return Node("s", self.pick("{{ @ }}", "{{ @ }}", "{{ @ }}", "{% if @ %}y{% endif %}", "{% for x in @ %}[{{ x }}]{% else %}k{% endfor %}", "{% set q = @ %}{{ q }}").replace("@", source))

	def scope(self, v, depth):
		"""Statements that only read and set `v`, in nested scopes."""

		def read():
			return self.pick(f"{{{{ {v} }}}}", f"{{{{ {v} }}}}", f"{{{{ {v} is defined }}}}", f"{{{{ {v}|default('U') }}}}", f"{{% if {v} %}}y{{% endif %}}")

		def write():
			self.serial += 1
			return self.pick(*[f"{{% set {v} = {self.serial} %}}"] * 4, f"{{% set {v} %}}{self.serial}{{% endset %}}", f"{{% set {v}, zz = {self.serial}, 0 %}}", f"{{% set {v} = {v}|default('D') ~ {self.serial} %}}", f"{{% from 'test/set_names.html' import person as {v} %}}")

		if depth == 0 or self.chance(0.25):
			return Node("s", read() if self.chance(0.6) else write())
		self.serial += 1
		n, flag = self.serial, self.pick("t", "f", "f")
		inner = [self.scope(v, depth - 1) for _ in range(self.pick(1, 1, 2, 2, 3))]
		other = self.scope(v, depth - 1)
		return Node("s", *self.pick(
			(f"{{% if {flag} %}}", *inner, "{% endif %}"),
			(f"{{% if {flag} %}}", *inner, "{% endif %}"),
			(f"{{% if {flag} %}}", *inner, "{% else %}", other, "{% endif %}"),
			(f"{{% if {flag} %}}", *inner, "{% elif t %}", other, "{% endif %}"),
			("{% with %}", *inner, "{% endwith %}"),
			(f"{{% with {v} = {n} %}}", *inner, "{% endwith %}"),
			(f"{{% for r{n} in [1, 2] %}}", *inner, "{% endfor %}"),
			(f"{{% for {v} in [{n}] %}}", *inner, "{% endfor %}"),
			(f"{{% for r{n} in [1] if {v} != 9 %}}", *inner, "{% endfor %}"),
			(f"{{% for r{n} in [] %}}", *inner, "{% else %}", other, "{% endfor %}"),
			(f"{{% macro m{n}({self.pick('', '', 'p=1', f'{v}=3', f'p={v}')}) %}}", *inner, "{% endmacro %}", other, f"{{{{ m{n}() }}}}"),
			(f"{{% macro c{n}() %}}", other, "<{{ caller() }}>{% endmacro %}", f"{{% call c{n}() %}}", *inner, "{% endcall %}"),
			(f"{{% set z{n} %}}", *inner, f"{{% endset %}}{{{{ z{n} }}}}"),
			("{% filter upper %}", *inner, "{% endfilter %}"),
			("{% include 'test/read.html' %}",),
		))

	def template(self):
		self.names, self.macros, self.loops = [], [], 0
		if self.chance(0.15):
			return Node("t", *[self.pair() for _ in range(self.pick(1, 1, 2))])
		if self.chance(0.2):
			v = self.pick("person", "person", "person", "y", "i")
			return Node("t", *[self.scope(v, self.pick(1, 1, 2, 2, 3)) for _ in range(self.pick(1, 2, 2, 3))], *[self.scope(v, 0) for _ in range(self.pick(0, 1, 2))])
		self.loose = self.chance(0.4)
		if self.chance(0.4):
			return Node("t", *[self.r.choices([self.s_scoped, self.s_lazy, self.emit], [10, 1, 1])[0]() for _ in range(self.pick(1, 1, 2, 2))])
		return Node("t", *[self.stmt(self.pick(0, 1, 1, 2, 3)) for _ in range(self.pick(1, 1, 2, 2, 3, 4))])


# For [`Generator.pair`].
VALUES = [
	*("n", "t", "f", "i", "z", "neg", "big", "fl", "f2", "tiny", "huge", "(huge * price)", "2.5", "1.5", "e", "s", "person", "u", "digits", "multi", "'3'", "'%s'", "'{0}'", "' ab c '", "(s|e)", "(e|safe)"),
	*("dt", "dtm", "dtu", "td", "dt.year", "td.days", "l", "li", "ls", "ln", "empty", "tp", "rows", "(li|sort)", "[nope]", "[dt]", "[s|e]", "(nope,)", "[(1, 2)]", "li[1:]", "((1, 2)[:1])"),
	*("d", "dk", "{}", "dict(a=1)", "{'k': s|e}", "doc.items", "doc.items[1:]", "doc.items[0]", "doc", "doc.note", "doc.nope", "doc.date", "nope", "(1 if f)", "dk.nope", "d.nope"),
	*("range(3)", "(li|map('string'))", "(li|select('odd'))", "(ls|unique)", "(li|batch(2))", "(rows|groupby('group'))", "(rows|groupby('qty')|first)", "namespace(a=1)", "frappe", "frappe.session", "frappe.utils", "_", "range"),
]
FILTERS = [
	*("abs", "count", "d", "default", "first", "float", "flt", "int", "join", "last", "len", "length", "list", "max", "min", "round", "sort", "str", "string", "sum", "title", "batch", "unique", "capitalize", "e", "escape", "format", "lower", "map", "reject", "select", "trim", "upper", "urlencode", "safe"),
	*("d('x')", "d('x', true)", "float(1)", "groupby('qty')", "groupby('item', default='z')", "join(',')", "join(', ', 'item')", "max(attribute='qty')", "replace('a', 'x')", "replace('', '-')", "round(1)", "round(-1)", "round(-5)", "sort(true)", "sort(attribute='qty')", "sort(case_sensitive=true)", "sum('qty')", "batch(2, '-')|list", "unique(attribute='group')|list", "trim('a')", "trim(none)"),
	*("map('upper')|list", "map(attribute='item')|list", "map(attribute='item', default='z')|join(',')", "map('int')|sum", "map('e')|list", "map('first')|list", "map('round', 1)|list", "select('defined')|list", "select('gt', 1)|list", "select('in', [1, 'x'])|list", "reject('none')|list", "selectattr('qty', 'gt', 1)|map(attribute='item')|list", "selectattr(none)|list|length", "rejectattr('group', 'none')|list|length", "format(1)", "format(dt)", "format(nope)", "format(s|e)"),
]
TESTS = ["boolean", "false", "float", "integer", "iterable", "mapping", "none", "number", "string", "true", "defined", "escaped", "even", "lower", "odd", "sequence", "undefined", "upper", "divisibleby 2", "divisibleby 0", "eq 1", "ne 'x'", "gt 0", "in [1, 2]", "in 'abc'", "in d", "lt 'x'", "not none", "not iterable"]
PARTS = [
	*(".x", ".person", ".qty", ".items", ".year", ".days", ".idx", ".0", "['person']", "['items']", "[0]", "[-1]", "[9]", "[none]", "[true]", "[1.0]", "[nope]", "[:1]", "[1:]", "[::-1]", "[-2:]", "[none:2]", "[li]", "[dt]"),
	*(".get('person')", ".get('x', 'y')", ".get(none)", ".get(li)", ".get(d)", ".items()|list", ".keys()|list", ".upper()", ".strip('a')", ".title()", ".split()", ".split(',')", ".split(' ', 1)", ".replace('a', 'b')", ".startswith('a')", ".find('a')", ".count('a')", ".count(1)", ".join(ls)", ".join(li)", ".format(1)", ".isdigit()", ".strftime('%d-%m-%Y')"),
]
OPERATORS = ["+", "-", "*", "/", "//", "%", "~", "==", "!=", "<", "<=", ">", ">=", "in", "not in", "and", "or"]
CALLS = [
	*("[@]", "(@,)", "{'a': @}", "{@: 1}", "{(@, 1): 1}", "not @", "-@", "'x' if @ else 'y'", "(@ if t else 1)|string", "_(@)", "dict(a=@)", "namespace(a=@).a", "frappe.utils.cint(@)", "frappe.utils.flt(@)", "frappe.utils.getdate(@)", "frappe.utils.formatdate(@)", "frappe.utils.format_date(@, 'dd MMMM yyyy')", "frappe.utils.format_date(dt, @)", "guess_mimetype(@)", "resolve_class(@)", "resolve_class([@])", "resolve_class({'a': @})", "frappe.render_template('{{ q }}', {'q': @})", "frappe.render_template('{{ q }}', @)"),
	*("doc.get(@)", "doc.get('x', @)", "d.get(@)", "doc[@]", "d[@]", "li[@]", "li[@:]", "s[:@]", "s[@]", "'a,b'.split(@)", "'a b'.replace(' ', @)", "'-'.join(@)", "'-'.join([@])", "s.startswith(@)", "person.strip(@)", "li.count(@)"),
	*("'{0}'.format(@)", "'{:.2f}'.format(@)", "'{:,}'.format(@)", "'{:>5}'.format(@)", "'{0!r}'.format(@)", "'{a}'.format(a=@)", "'%s' % @", "'%d' % @", "'%.2f' % @", "'%5s' % (@,)", "'%s-%s' % (@, @)", "'%r'|format(@)", "'%05d'|format(@)", "dt.strftime(@)"),
	*("ls|join(@)", "person|replace('a', @)", "nope|default(@)", "n|default('x', @)", "2.345|round(@)", "li|batch(2, @)|list", "rows|sort(attribute=@)|length", "li|sort(reverse=@)", "li|sum(start=@)", "rows|sum(@)", "rows|groupby(@)|length", "rows|map(attribute=@)|list", "rows|map(attribute='z', default=@)|list", "ls|map(@)|list", "li|select(@)|list", "li|select('gt', @)|list", "rows|selectattr(@)|list|length", "rows|selectattr('qty', 'eq', @)|list|length", "person|trim(@)", "nope|float(@)", "1 is eq(@)", "'a' is in(@)", "1 in @"),
]

PLACES = ["top", "if", "elif", "else", "for", "for-else", "with", "set-block", "filter", "autoescape", "macro", "call", "block"]

# Patterns common in Print Formats and Email Templates. The corpus has all of them one by one at the front, and
# `s_common` spreads them over the random templates.
COMMON = [
	"{{ rows|selectattr('qty', 'gt', 1)|map(attribute='item')|list }}",
	"{{ doc.items|selectattr('qty')|map(attribute='rate')|sum }}",
	"{{ rows|rejectattr('group', 'none')|map(attribute='item')|join(', ') }}",
	"{{ doc.items|selectattr('qty')|list|length }}",
	"{{ rows|selectattr('item', 'equalto', 'Map')|first }}",
	"{{ doc.items|map(attribute='qty')|sum }}",
	"{{ doc.items|map(attribute='item')|unique|list }}",
	"{{ rows|sum(attribute='rate') }}",
	"{{ rows|sum(attribute='rate')|round(2) }}",
	"{{ doc.items|length }}",
	"{{ ls|map('upper')|join('-') }}",
	"{{ rows|sort(attribute='item')|map(attribute='item')|join }}",
	"{% for g in rows|groupby('qty') %}{{ g.grouper }}:{{ g.list|length }}{% endfor %}",
	"{% for r in doc.items %}<tr><td>{{ loop.index }}</td><td>{{ r.item }}</td><td>{{ r.qty * r.rate }}</td></tr>{% endfor %}",
	"{% for r in doc.items if r.qty %}{{ r.item }}{% if not loop.last %}, {% endif %}{% endfor %}",
	"{% for r in doc.items %}{{ loop.cycle('a', 'b') }}{% else %}kosong{% endfor %}",
	"{% for r in doc.items[:1] %}{{ r.item|e }}{% endfor %}",
	"{% for r in doc.empty %}{{ r }}{% else %}kosong{% endfor %}",
	"{% for k, v in d.items() %}{{ k }}={{ v }};{% endfor %}",
	"{% set total = namespace(v=0) %}{% for r in doc.items %}{% set total.v = total.v + r.qty * r.rate %}{% endfor %}{{ total.v }}",
	"{% set names = [] %}{% for r in doc.items %}{% if names.append(r.item) %}{% endif %}{% endfor %}{{ names|join(', ') }}",
	"{% macro head(label, value='-') %}<b>{{ label }}</b>: {{ value }}{% endmacro %}{{ head('Nama', doc.title) }}{{ head('Kota') }}",
	"{% macro row_(r) %}<td>{{ r.item }}</td>{% endmacro %}{% for r in doc.items %}{{ row_(r) }}{% endfor %}",
	"{% if doc.note %}{{ doc.note }}{% elif doc.title %}{{ doc.title|upper }}{% else %}-{% endif %}",
	"{% if doc.qty > 5 and doc.title %}ya{% endif %}{% if not doc.note %}tidak{% endif %}",
	"{% if doc.title and 'Faktur' in doc.title %}faktur{% endif %}",
	"{% set x = doc.note or '-' %}{{ x }}",
	"{{ doc.note or '' }}{{ doc.title or '' }}",
	"{{ doc.title|default('-') }}{{ nope|default('-') }}{{ doc.note|default('-', true) }}",
	"{{ doc.date }}{{ doc.total }}{{ doc.qty }}",
	"{{ '{:,.2f}'.format(doc.total) }}",
	"{{ '%.2f' % doc.total }}",
	"{{ '%0.2f'|format(doc.total) }}",
	"{{ '%s - %s' % (doc.name, doc.title) }}",
	"{{ doc.date.strftime('%d-%m-%Y') }}",
	"{{ frappe.utils.formatdate(doc.date, 'dd-MM-yyyy') }}",
	"{{ frappe.utils.formatdate(doc.date, 'dd MMMM yyyy') }}",
	"{{ frappe.utils.formatdate(doc.date) }}{{ frappe.utils.formatdate(doc.note) }}",
	"{{ doc.title ~ ' / ' ~ doc.name }}",
	"{{ doc.title + ' (' + doc.name + ')' }}",
	"{{ doc.total|round(1) }}{{ doc.total|int }}",
	"{{ doc.name.split('-')[1] }}{{ doc.title[:3] }}{{ doc.name|replace('-', '/') }}",
	"{{ _('Total') }}: {{ doc.total }}",
	"{{ 'Asli' if doc.qty == 7 else 'Salinan' }}",
	"{% include 'test/body.html' %}",
	"{% set x %}<b>{{ doc.title }}</b>{% endset %}{{ x }}",
	"{%- for r in doc.items -%} {{ r.idx }} {%- endfor -%}",
	"{{ person|title }}{{ u|lower }}{{ s|e }}",
	"{{ 'x' if n }}{{ 'y' if t }}{{ '<b>' ~ ('z' if f) ~ '</b>' }}",
	"{% set ns = namespace(all=[]) %}{% for r in doc.items %}{% set ns.all = ns.all + [r.item] %}{% endfor %}{{ ns.all|join(', ') }}{{ ns.all|length }}",
	"{% from 'test/two_macros.html' import cell %}{{ cell(doc.title) }}",
	"{% macro td(body) %}<td>{{ body }}</td>{% endmacro %}{% macro tr(r) %}<tr>{{ td(r.item) }}{{ td(r.qty) }}</tr>{% endmacro %}{% for r in doc.items %}{{ tr(r) }}{% endfor %}",
	"{% set heading = 'Nota' %}{% if doc.qty > 5 %}{% set heading = 'Faktur' %}{% elif doc.qty %}{% set heading = heading ~ '!' %}{% endif %}{{ heading }}",
]

# Forms whose meaning once differed in minijinja; always in the corpus, after [`COMMON`].
KNOWN = [
	"{% set x = 'Faktur' %}{% macro m() %}{% set x = x|default('Invoice') %}{{ x }}{% endmacro %}{{ m() }}",
	"{% set x = 'EUR' %}{% macro m() %}{% set x = x or 'IDR' %}{{ x }}{% endmacro %}{{ m() }}",
	"{% set x = 'A' %}{% macro m() %}{% with x = x ~ 'B' %}{{ x }}{% endwith %}{% endmacro %}{{ m() }}",
	"{% set p = '-' %}{% macro m() %}{% filter replace('/', p) %}a/b{% endfilter %}{% endmacro %}{{ m() }}",
	"{% macro m() %}{{ x }}{% endmacro %}{% set x = 1 %}{{ m() }}{% set x = 2 %}{{ m() }}",
	"{% set p = 'luar' %}{% macro m(p='a', q=p) %}{{ q }}{% endmacro %}{{ m() }}",
	"{% set x = 1 %}{% for r in empty %}{% else %}{% set x = 2 %}{% endfor %}{{ x }}",
	"{% set x = 1 %}{% set y %}{% set x = 2 %}{{ x }}{% endset %}{{ x }}{{ y }}",
	"{% set x = 1 %}{% filter upper %}{% set x = 'a' %}{{ x }}{% endfilter %}{{ x }}",
	"{% set x = 1 %}{% autoescape false %}{% set x = 2 %}{% endautoescape %}{{ x }}",
	"{% set q = 1 %}{% macro m(rows) %}{{ rows[q:q+2] }}{% endmacro %}{{ m([1, 2, 3, 4]) }}",
	"{% macro w() %}{{ caller() }}{% endmacro %}{% for r in [{'d': 'abcd'}] %}{% call w() %}{{ r.d[:3] }}{% endcall %}{% endfor %}",
	"{% set x = 1 %}{% with x = 2, y = x %}{{ y }}{% endwith %}",
	"{% for x in [1, 2] %}{% block body %}{{ x }}{% endblock %}{% endfor %}",
	"{% with x = 1 %}{% block body %}{{ x }}{% endblock %}{% endwith %}",
	"{% set x = 1 %}{% include 'test/body.html' without context %}",
	"{% set x = 1 %}{% import 'test/macro.html' as mm %}{{ mm.greet('a') }}",
	"{% for x in [1, [2]] recursive %}{{ x if x is number else loop(x) }}{% endfor %}",
	"{{ 'a\\/b' }}",
	"{{ '\\U0001F600' }}",
	"{{ '\\N{BULLET}' }}",
	"{{ 'a\\\nb' }}",
	"{{ " + " ~ ".join(["person"] * 60) + " }}",
	"{{ 5 is in [5, 6, 7][1:] }}",
	"{{ (([0.1] * 10)|sum, [10**16, 1, -10**16, 0.1]|sum) }}",
	"{{ 1234567|round(-3) }} {{ 1250|round(-2) }} {{ 1350|round(-2) }}",
	"{{ \"o'brien 3abc\".title() }}",
	"{{ (rows|selectattr('qty'))[0] }}",
	"{{ d.values()[0] }}",
	"{{ li[1.0] }}",
	"{{ li[true] }}",
	"{{ ['x', 'y'].count('x'|e) }}",
	"{{ dk['zz'] }}{{ dk.zz }}{{ dk.get('zz', 1) }}{{ 'zz' in dk }}",
	"{{ n|join }}",
	"{{ n|list }}",
	"{{ n|sum }}",
	"{{ n|sort }}",
	"{{ li|select|last }}",
	"{{ d.nope|float }}",
	"{{ ['MÜNZ', 'Müller']|sort }}",
	"{{ '{:<8}|'.format('Café') }}",
	"{{ '{:.4}'.format(1234.5) }}",
	"{{ li is sameas li }}",
	"{{ person|e + '<br>' }}",
	"{% if n > 5 %}x{% endif %}",
	"{% for r in li %}{{ loop }}{% endfor %}",
	"{{ namespace(a=1) }}",
	"{{ doc.items[0] == doc.items[0] }}{{ doc.items[0] == doc.items[1] }}{{ doc == doc }}",
	"{% if d.items %}method{% endif %}{% if i.real %}7{% endif %}",
	"{% if d['__class__'] %}x{% endif %}{% if dt['year'] %}tahun{% endif %}",
	"{% set ns = namespace(seen='') %}{% for r in rows if r.group != ns.seen %}{% set ns.seen = r.group %}{{ r.item }};{% endfor %}",
	"{% for j in [1] %}{{ person|default('U') }}{% endfor %}{% set person = 2 %}",
	"{% macro m() %}{{ person|default('U') }}{% endmacro %}{{ m() }}{% set person = 2 %}{{ m() }}",
	"{% macro m() %}{{ x|default('U') }}{% endmacro %}{{ m() }}{% set x = 2 %}{{ m() }}",
	"{% set person %}{{ person }}{% endset %}{{ person }}",
	"{% import 'test/read_macro.html' as k %}{{ k.read() }}{% import 'test/read_macro.html' as k with context %}{{ k.read() }}",
	"{% set y = 'LUAR' %}{% from 'test/macro.html' import absent, y %}{{ y }}",
	"{% set absent = 'LUAR' %}{% from 'test/macro.html' import absent %}{{ absent|default('U') }}",
	"{% block a %}{% set x = 'a' %}{% block k %}[{{ x }}]{% endblock %}{% endblock %}",
	"{% set z %}{% set x = 1 %}{% block k %}{{ x }}{% endblock %}{% endset %}{{ z }}",
	"{% block t %}{{ i|default('U') }}{% endblock %}{% for i in [1] %}{{ self.t() }}{% endfor %}",
	"{{ i is number - 1 }}",
	"{% if i is gt -1 %}y{% endif %}",
	"{% if n is none -1 %}y{% endif %}",
	"{{ [1, 2]|join(none) }}",
	"{{ 1.26|round(none) }}",
	"{{ range(3, none)|list }}",
	"{{ range(4/2)|list }}",
	"{{ '-' * 2.0 }}{{ (range(2) + [9])|list }}",
	"{% macro td(v='-') %}{% if v %}{{ v }}{% endif %}{% endmacro %}{{ td('x' if f) }}|{{ td(d.y) }}|{{ td(empty|first) }}|{{ td() }}|{{ td(v=d.y) }}",
	"{% macro a(v) %}{{ b(v) }}{% endmacro %}{% macro b(w='-') %}{{ w|default('U') }}{% endmacro %}{{ a() }}{{ a(1) }}",
	"{% set ns = namespace() %}{% for x in [1, 2, 3] %}{% set ns.l = loop %}{% endfor %}{{ ns.l.index }}|{{ ns.l.last }}",
	"{% set ns = namespace() %}{% if ns %}ada{% else %}kosong{% endif %}",
	"{% set ns = namespace() %}{% autoescape true %}{% set ns.v %}<b>{% endset %}{% endautoescape %}{{ ns.v|e }}|{{ ns.v is escaped }}",
	"{% for r in [1, 2] %}{{ loop.changed(1) }}{{ loop.changed('a'|e) }}{% endfor %}",
	"{% for r in li %}{% include 'test/loop.html' %}{% endfor %}",
	"{% if d.values %}y{% else %}t{% endif %}{% if li.count %}y{% endif %}{{ d['values'] is defined }}",
	"{{ {'a': 1}.values()[0]|default('U') }}{{ li[1.0] is defined }}",
	"{{ 3265489493843034890 / 871 }}",
	"{{ (-8) ** (1 / 3) }}",
	"{{ 10.0 ** 400 }}",
	"{{ -7 // 2 }}{{ 7 // -2 }}{{ 7 % -2 }}{{ -7.5 // 2 }}{{ 7.5 % -2 }}{{ 2 ** -1 }}{{ 7 / 2 }}{{ 6 / 2 }}{{ true + 1 }}",
	"{{ (9223372036854775806 + 1) == 9223372036854775808.0 }}",
	"{{ 0123 }}",
	"{{ 1.e5 }}",
	"{{ 1__0 }}",
	"{{ li.01 }}",
	"{{ n is defined is true }}",
	"{{ n +}} b",
	"{% raw +%} x{% endraw %}",
	"{% raw %}a{%\u00a0endraw %}b{% raw %}c{% endraw %}",
	"{{ i -}}\u001f b",
	"{{ '\\x+5' }}",
	"{% macro m(p, p) %}{% endmacro %}x",
	"{% macro m(q=1) %}{{ q }}{% endmacro %}{{ m(q=1, q=2) }}",
	"{% for p, in [[1]] %}{{ p }}{% endfor %}",
	"{% for in in [5] %}{{ in }}{% endfor %}",
	"{% from 'test/macro.html' import greet, %}x",
	"{% import 'test/macro.html' as 'k' %}x",
	"{% for x in [] %}{{ x|absent }}{% endfor %}x",
	"{% if ''|karat_absent('zz') %}{% else %}{{ -7 % 4 }}{% endif %}",
	"{{ (huge * price)|round(-2) }}",
	"{{ 1.7e308|round(-308) }}",
	"{{ li['x':] }}",
	"{{ li[:d.nope] }}",
	"{% from 'test/macro.html' import y %}{{ karat_module is defined }}",
	"{% macro w() %}{% call v() %}{{ caller() }}{% endcall %}{% endmacro %}{% macro v() %}<{{ caller() }}>{% endmacro %}{% call w() %}x{% endcall %}",
	"a{#",
	"a{% raw %}",
	"{% if s == 'x'\u00a0%}y{% endif %}",
	"{{ 'a' '\\777' }}",
	"{{ (1, 2)[:1] }}{{ (1,) + (2,) }}{{ [1] * 2 }}{{ 'ab' * 2 }}{{ 2 * 'ab' }}{{ 'ab' * -1 }}",
	"{% for g in rows|groupby('group') %}{{ g[0] }}{{ g|length }}{% endfor %}",
	"{% if [] + [] %}x{% endif %}{% if {}.items() %}x{% endif %}{% if range(0) %}x{% endif %}",
	"{{ range(3) is sequence }}{{ true is number }}{{ 1.0 is odd }}",
	"{% for g in rows|groupby('qty') %}{{ g }}{% endfor %}",
	# Sample Email Templates (`crates/karat-email/tests/gen_email_oracle.py`) with the context names used here.
	"{{ l }} {{ i }} {{ n }}",
	"{{ s }} {{ s|e }} {{ l|e }} {{ n|escape }}",
	"{{ missing }}{% if missing %}x{% endif %}{{ missing or 'y' }}",
	"{% for x in missing %}x{% endfor %}{{ missing is defined }}",
	"{{ _('Halo {0}').format(i) }}",
	"{{ 'a\nb'.splitlines()|length }}\r\n",
	"debug: {{ debug }}",
	"{{ missing|default('x') }}{{ missing|d }}{{ missing|d(i) }}",
	"{{ n|default('x') }} {{ n|default('x', true) }}",
	"{{ e|default('x', boolean=True) }}{{ e|default('x') }}",
	"{{ i|default('x') }}{{ missing|default(default_value='x') }}",
	"{{ missing|default(none) }} {{ missing|default(default_value=none) }}",
	"{{ [missing, 'a'] }}",
	"{{ {1: 'a', 'b': [1.0, 'x\\'y'], (1,): []} }}",
	"{{ [[], {}, (), (1,), (1, 'b')] }} {{ (1, 2) }}",
	"{{ 1.0 }} {{ 1e20 }} {{ -0.5 }}",
	"{{ n|int }} {{ l|int }} {{ missing|int }} {{ true|int }} {{ 3.9|int }}",
	"{% for x in ['12', '3.7', '', 'abc', ' 4 ', '-7'] %}{{ x|int }} {% endfor %}",
	"{{ ['12', 'x']|map('int')|list }}",
	"{% include 'missing/file.html' ignore missing %}x",
	"{% if missing.person is defined %}x{% endif %}",
	"{% from 'test/two_macros.html' import cell, row_ %}{{ cell(person) }}{{ row_(1, 2) }}",
	"{% import 'test/two_macros.html' as two %}{{ two.dirty() }}",
	"{% set y = 'LUAR' %}{% import 'test/two_macros.html' as two %}{{ two.row_(1, 2) }}{{ two.y }}",
	"{% set x = 1 %}{% macro m() %}{% include 'test/read.html' %}{% endmacro %}{{ m() }}{% set x = 2 %}{{ m() }}",
	"{% macro m(x) %}{% set y = 3 %}{% include 'test/read.html' %}{% endmacro %}{% set person = 4 %}{{ m(1) }}",
	"{{ (9223372036854775806 + 1) == 9223372036854775808.0 }}{{ 9007199254740993 == 9007199254740992.0 }}{{ 2 > 1.5 }}{{ -1 > -1.5 }}{{ true == 1.0 }}{{ 0.5 < true }}",
	"{{ huge|int }}{{ '1e20'|int }}{{ frappe.utils.cint(huge) }}",
	"{{ 9223372036854775807|int }}{{ (9223372036854775807 + 5)|int }}",
	"{% block t %}{{ i|default('U') }}{% endblock %}{% for i in [1] %}{{ self.t() }}{% endfor %}",
	"{% for p, in [[1]] %}{{ p }}{% endfor %}",
	"{% filter length %}abc{% endfilter %}",
	"{% filter length|string %}abc{% endfilter %}{% filter e %}<{% endfilter %}",
	"{{ dt.strftime('%d-%m-%Y %b %B %a %A %y %j %p %I %H:%M:%S %f %%') }}",
	"{{ dtm.strftime('%d/%m/%Y %I:%M %p') }}{{ dtu.strftime('é %f') }}{{ dt.strftime('') }}",
	"{{ dt.strftime('%-d') }}",
	"{{ td.strftime('%d') }}",
	"{% from 'test/embed.html' import embed with context %}{% set x = 1 %}{{ embed(2) }}",
	"{% set x = 1 %}{% from 'test/embed.html' import embed with context %}{{ embed(2) }}",
	"{% from 'test/embed.html' import embed %}{{ embed(2) }}",
	"{% from 'test/embed.html' import embed with context %}{{ embed(1) }}{{ embed(2) }}",
	"{{ [1] in d }}",
	"{{ (1, 2) in d }}{{ 'k' in d }}{{ dt in d }}",
	"{{ 1 is not number is lower }}",
	"{% if doc.meta.is_submittable and doc.docstatus == 0 %}DRAF{% endif %}{{ doc.items[0].meta.is_submittable }}",
	"{{ doc.items[0].item if doc.items and doc.items[0].item else '' }}{% if doc.empty and doc.empty[0].item %}x{% endif %}",
	"{{ doc.items|sum(attribute='rate') }}{{ (doc.total or 0) - (doc.note or 0) }}{{ doc.get('nope') or '-' }}",
	"{% if f %}{% set n.a.b = 1 %}{% endif %}x",
	"{% do range(3) %}x",
	"{% from 'test/macro.html' import %}x",
	"{% from 'test/macro.html' import with context %}x",
	"{% macro none() %}x{% endmacro %}y",
	"{% for r in [1, 2] %}{% if r == 1 %}{% macro m() %}{{ r }}{% endmacro %}{% endif %}{{ m() if m is defined else '-' }}{% else %}x{% endfor %}",
	"{{ dk|e }}",
	"{{ dk|safe }}",
	"{{ [dk]|e }}{{ dk|string|e }}{{ d|e }}{{ d|safe }}",
	"{{ frappe.session.user }}{{ frappe.session['user'] }}",
	"{{ frappe.session }}",
	"{{ frappe.session|length }}{{ 'user' in frappe.session }}",
	"{{ frappe is mapping }}",
	"{{ nope|urlencode }}",
	"{{ {li: 1} }}",
	"{{ {(1, 'x'): 1}[(1, 'x')] }}{{ {i: 1, s: 2} }}",
	"{{ {(li, 1): 1} }}",
	"{{ d.get(li) }}",
	"{{ doc.get(li) }}",
	"{{ doc.get(i) }}{{ doc.idx }}",
	"{{ guess_mimetype(person) }}",
	"{{ resolve_class([i]) }}",
	"{{ resolve_class(['a', none, false, {'b': 1, 'c': 0}]) }}",
	"{{ '{0!r}'.format(s|e) }}",
	"{{ '%r'|format(s|e) }}{{ '%s'|format(s|e) }}",
	"{% include dt ignore missing %}",
	"{% include d ignore missing %}",
	"{% include ['missing/file.html', 'test/body.html'] %}",
	"{{ person|trim(d.nope) }}",
	"{{ frappe.render_template('{{ q }}', {'q': d.nope}) }}",
	"{{ {'a': nope} == {'k': 1} }}{{ {'a': nope} == {'a': unset} }}{{ {'a': 1} == {'a': 1.0} }}",
	"{{ {'a': d.nope} == {'a': d.nope} }}{{ {'a': d.nope} == {'k': 1} }}",
	"{{ resolve_class(d.nope) }}",
	"{{ resolve_class(['a', d.nope]) }}",
	"{{ frappe.render_template('{{ q }}', d.nope) }}",
	"{{ doc.items|selectattr(none)|list|length }}",
	"{{ dk is escaped }}{{ d is escaped }}",
	"{% filter replace('a', x) %}abc{% set x = 'z' %}{% endfilter %}",
	"{% set x = 'z' %}{% filter replace('a', x) %}abc{% endfilter %}",
	"{% if f %}{% with %}{{ person }}{% endwith %}{% endif %}{% with %}{{ person }}{% endwith %}{% set person = 49 %}",
	"{% if f %}{% with %}{{ person }}{% endwith %}{% endif %}{% with %}{{ person }}{% endwith %}",
	"{% if t %}{% with %}{{ person }}{% endwith %}{% set person = 1 %}{% else %}{% set person = 2 %}{% endif %}{{ person }}",
	"{% if doc.date <= frappe.utils.getdate('2026-02-03') %}lewat{% endif %}{{ frappe.utils.getdate(dtm) == dt }}",
	"{{ frappe.utils.format_date('2026-02-03', 'dd MMM yyyy') }}|{{ frappe.utils.formatdate('25-12-2026', 'd/M/yy') }}|{{ frappe.utils.formatdate('0001-01-01') is string }}",
	"{{ frappe.utils.formatdate('bukan tanggal') }}",
	"{{ frappe.utils.getdate('2026-02') }}",
	"{{ frappe.utils.getdate('2026-02-03 04:05:06') }}{{ frappe.utils.formatdate('3/2/2026') }}",
	"{{ frappe.utils.formatdate(dt, 7) }}",
	"{{ frappe.utils.today() }}|{{ frappe.utils.nowdate() }}|{{ frappe.utils.now_datetime() }}",
	"{{ frappe.utils.getdate() }}|{{ frappe.utils.getdate(none) }}|{{ frappe.utils.now_datetime().strftime('%d') }}",
	"{{ frappe.utils.getdate(frappe.utils.today()) == frappe.utils.getdate() }}",
]


def pool(g):
	"""Templates for `include`: later ones may include earlier ones, up to three levels deep."""
	files = {
		"test/macro.html": "{% macro greet(n) %}hai {{ n }}{{ x }}{% endmacro %}{% set y = 5 %}",
		"test/body.html": "isi{{ x }}{{ person }}",
		"test/set.html": "{% set x = 'dalam' %}{{ x }}",
		"test/loop.html": "{{ loop.index if loop is defined else '-' }}",
		"test/read.html": "{{ x }}{{ y|default('U') }}{{ person }}{{ i }}",
		"test/embed.html": "{% macro embed(q) %}{% set y = q %}{% include 'test/read.html' %}{% endmacro %}",
		"test/two_macros.html": "{% macro cell(a, b='-') %}<{{ a }}{{ b }}>{% endmacro %}{% macro row_(a, c) %}{{ cell(a) }}{{ cell(c, y) }}{% endmacro %}{% macro dirty() %}{{ person }}{{ y }}{% endmacro %}{% set y = 5 %}",
		"test/read_macro.html": "{% macro read() %}{{ x }}{{ y|default('U') }}{{ person|default('U') }}{{ i|default('U') }}{% endmacro %}",
		"test/set_names.html": "{% set x = 71 %}{% set y = 72 %}{% set person = 73 %}{% set i = 74 %}",
	}
	for level in range(3):
		g.files = list(files)[1:]
		files.update({f"test/{level}{i}.html": str(g.template()) for i in range(6)})
	g.files = list(files)[1:]
	return files


def build(seed, count):
	g = Generator(seed)
	files = pool(g)
	found = {source: Node("s", source) for source in COMMON + KNOWN}
	while len(found) < count:
		node = g.template()
		found.setdefault(str(node), node)
	return files, found


# --- Jinja2 ---


def values(v):
	"""Python values of [`CONTEXT`]."""
	import datetime

	import frappe

	if isinstance(v, list):
		return [values(x) for x in v]
	if not isinstance(v, dict):
		return v
	if "$" not in v:
		return {k: values(x) for k, x in v.items()}
	inner = v["v"]
	return {
		"tuple": lambda: tuple(values(inner)),
		"_dict": lambda: frappe._dict(values(inner)),
		"date": lambda: datetime.date.fromisoformat(inner),
		"datetime": lambda: datetime.datetime.fromisoformat(inner),
		"timedelta": lambda: datetime.timedelta(seconds=inner),
	}[v["$"]]()


def oracle(files, templates):
	"""Render every template; `None` = an error, or a result that contains a memory address."""
	import os
	import re
	import resource
	import signal
	import tempfile
	from types import SimpleNamespace

	bench, site = "/home/frappe/frappe-bench", "oracle.localhost"
	sites = tempfile.mkdtemp() + "/sites"
	os.makedirs(f"{sites}/{site}/logs")
	os.makedirs(f"{sites}/../logs")
	os.chdir(sites)
	for path, text in {f"{site}/site_config.json": '{"db_name": "x", "db_type": "mariadb"}', "common_site_config.json": "{}", "apps.txt": "frappe\n"}.items():
		with open(path, "w") as f:
			f.write(text)

	import frappe

	frappe.init(site, sites_path=sites)
	hooks = {"jinja": {"methods": ["frappe.utils.jinja_globals"], "filters": ["frappe.utils.data.global_date_format", "frappe.utils.markdown", "frappe.website.utils.abs_url"]}}
	frappe.get_hooks = lambda hook=None, default=None, app_name=None: hooks.get(hook, [] if default is None else default)

	class DB:
		def get_global(self, key, *a):
			return '["frappe"]' if key == "installed_apps" else None

		def __getattr__(self, name):
			return lambda *a, **k: None

	frappe.local.db = DB()
	frappe.local.lang = "en"
	frappe.local.session = frappe._dict(user="Administrator", data=frappe._dict())
	import frappe.locale
	import frappe.translate

	frappe.locale.get_locale_value = lambda *a, **k: None
	frappe.translate.get_all_translations = lambda lang: {}
	from frappe.model.document import Document
	import datetime

	import frappe.utils.data

	# The clock of `Snapshot::for_test`.
	now = datetime.datetime(2026, 2, 3, 4, 5, 6)
	frappe.utils.now_datetime = frappe.utils.data.now_datetime = lambda: now
	from frappe.utils.jinja import get_jenv
	from jinja2 import ChoiceLoader, DictLoader

	tables = {"Test Invoice": {"items": "Test Row", "empty": "Test Row"}, "Test Row": {}}

	class Doc(Document):
		@property
		def meta(self):
			children = tables[self.doctype]
			columns = [k for k in (DOC if children else DOC["items"][0]) if k not in children]
			return SimpleNamespace(_table_doctypes=children, _non_computed_table_doctypes=children, is_submittable=int(bool(children)), get_valid_columns=lambda: columns, get_table_fields=lambda *a, **k: [])

	frappe.controllers[site] = {name: Doc for name in tables}
	env = get_jenv()
	env = env.overlay(loader=ChoiceLoader([DictLoader(files), env.loader]))
	resource.setrlimit(resource.RLIMIT_AS, (3 << 30, 3 << 30))
	signal.signal(signal.SIGALRM, lambda *a: (_ for _ in ()).throw(TimeoutError()))
	results = []
	for source in templates:
		context = values(CONTEXT)
		context["doc"] = Doc(values(DOC))
		signal.alarm(2)
		try:
			out, error = env.from_string(source).render(context), None
			if re.search(r" at 0x[0-9a-f]+", out, re.IGNORECASE):
				out, error = None, "memory address"
		except Exception as e:
			out, error = None, f"{type(e).__name__}: {e}"[:160]
		signal.alarm(0)
		results.append((out, error))
	return results, coverage(env, files, templates)


def coverage(env, files, templates):
	"""Number of templates by kind of node, and by `<place where set> <place where read>` of one name."""
	from collections import Counter

	from jinja2 import nodes

	def walk(node, place, found):
		if place not in ("include", "import"):
			found["nodes"].add(type(node).__name__)

		def each(items, where):
			for item in items:
				walk(item, where if place not in ("include", "import") else place, found)

		def value(name):
			found["nodes"].add(name)

		if isinstance(node, nodes.Name):
			(found["reads"] if node.ctx == "load" else found["sets"]).add((node.name, place))
		elif isinstance(node, nodes.NSRef):
			found["sets"].add((f"{node.name}.{node.attr}", place))
		elif isinstance(node, nodes.Getattr) and isinstance(node.node, nodes.Name):
			found["reads"].add((f"{node.node.name}.{node.attr}", place))
			each([node.node], place)
		elif isinstance(node, nodes.If):
			each([node.test], place)
			each(node.body, "if")
			for branch in node.elif_:
				value("elif")
				each([branch.test], "elif")
				each(branch.body, "elif")
			each(node.else_, "else")
		elif isinstance(node, nodes.For):
			each([node.iter], place)
			each([node.target, *node.body], "for")
			if node.test:
				value("for if")
				each([node.test], "for-if")
			each(node.else_, "for-else")
		elif isinstance(node, nodes.With):
			each(node.values, place)
			each([*node.targets, *node.body], "with")
		elif isinstance(node, nodes.Macro):
			found["sets"].add((node.name, place))
			each([*node.args, *node.defaults, *node.body], "macro")
		elif isinstance(node, nodes.CallBlock):
			each([node.call], place)
			each([*node.args, *node.defaults, *node.body], "call")
		elif isinstance(node, nodes.FilterBlock):
			each([node.filter], place)
			each(node.body, "filter")
		elif isinstance(node, nodes.AssignBlock):
			each([node.target, *([node.filter] if node.filter else [])], place)
			each(node.body, "set-block")
		elif isinstance(node, nodes.ScopedEvalContextModifier):
			value(f"autoescape {node.options[0].value.as_const()}")
			each(node.body, "autoescape")
		elif isinstance(node, nodes.Block):
			each(node.body, "block")
		elif isinstance(node, (nodes.Include, nodes.Import, nodes.FromImport)):
			kind = "include" if isinstance(node, nodes.Include) else "import"
			value(f"{kind} {'with' if node.with_context else 'without'} context")
			name = node.template.as_const() if isinstance(node.template, nodes.Const) else None
			if name in files and place not in ("include", "import"):
				walk(env.parse(files[name]), kind, found)
			if kind == "import":
				names = [node.target] if isinstance(node, nodes.Import) else [n if isinstance(n, str) else n[1] for n in node.names]
				found["sets"].update((name, place) for name in names)
			each([node.template], place)
		else:
			if isinstance(node, nodes.CondExpr) and node.expr2 is None:
				value("if without else")
			if isinstance(node, (nodes.Filter, nodes.Test)):
				value(f"{type(node).__name__.lower()} {node.name}")
				if any(isinstance(a, nodes.Const) and a.value is None for a in node.args):
					value("argument None")
			if isinstance(node, (nodes.BinExpr, nodes.UnaryExpr, nodes.Operand)):
				value(f"operator {getattr(node, 'operator', None) or node.op}")
			each(node.iter_child_nodes(), place)

	total, pairs = Counter(), Counter()
	for source in templates:
		found = {"nodes": set(), "reads": set(), "sets": set()}
		try:
			walk(env.parse(source), "top", found)
		except Exception:
			continue
		total.update(found["nodes"])
		reads = found["reads"]
		pairs.update({f"{at} {to}" for name, at in found["sets"] for other, to in reads if other == name})
	return {"nodes": dict(sorted(total.items())), "pairs": dict(sorted(pairs.items()))}


def python():
	"""Reference values of the built-in functions; `None` = Python raises an error."""

	def call(f, *args, **kwargs):
		try:
			return f(*args, **kwargs)
		except Exception:
			return None

	def big(v):
		return str(v) if isinstance(v, int) and abs(v) >= 2**63 else v

	numbers = [0, 7, -3, 1234567, 1.5, -0.5, 1234.565, 1e20, 1e-7, 2.0]
	specs = ["", "d", ".2f", ",", ",.2f", ">8", "<8", "^9", "08", "+", "05d", "08.2f", "x", "#x", "o", "b", ".3g", "g", ".2e", "%", ".1%", "*^9", "=+9", "0>5", ".2", "_", "010,", "s", ".1s", "-.0f", " d"]
	percents = ["%s", "%d", "%.2f", "%5.1f|", "%-6d|", "%06d", "%+d", "% d", "%e", "%g", "%r", "%.3s", "%5s|", "%-5s|", "%%", "%i%%", "%s-%s", "x", "%x", "%f", "%05.1f", "%-05d|", "%"]
	args = [(7,), (-3,), (1234.565,), ("Café",), (2.0,), ("a", "b"), ()]
	methods = [
		("{}-{}", (1, "a"), {}), ("{1}{0}", (1, 2.5), {}), ("{a}{b!r}", (), {"a": "x", "b": "y"}), ("{{{}}}", (3,), {}), ("{} {0}", (1,), {}), ("{", (), {}),
		("}", (), {}), ("{}", (), {}), ("{0:>4}|{x:.1f}", (5,), {"x": 2.25}), ("{!s:>5}", (1.0,), {}), ("a}}b", (), {}), ("{x}", (), {}),
	]
	texts = ["o'brien pt.maju/jaya", "J.K. ROWLING", "3abc d4e", "ßa éa", "", "ΑΣ ΑΣΑ", "ǆ", "ÄHRE über", "a_b-c"]
	sums = [[], [1, 2], [0.1, 0.2, 0.3], [10.1, 20.2, 30.3], [1, 0.1, 0.2], [0.1, 1, 0.2, 10**16, -(10**16)], [2**60] * 8, [1.5, 2], [0.1] * 10]
	rounds = [1234567, 1234, 1250, -1250, 1350, -1350, 7, -3, 0, 1234.565, 2.675, 2.5, -0.5, 0.5, 1250.0]
	return {
		"format": [[v, spec, call(format, v, spec)] for v in [*numbers, "x", "Café"] for spec in specs],
		"percent": [[f, a, call(lambda f=f, a=a: f % a)] for f in percents for a in args],
		"method": [[f, a, k, call(f.format, *a, **k)] for f, a, k in methods],
		"title": [[s, s.title(), s.capitalize()] for s in texts],
		"sum": [[v, big(sum(v))] for v in sums],
		"round": [[v, n, round(v, n)] for v in rounds for n in [-5, -3, -2, -1, 0, 1, 2]],
	}


def main(mode, *args):
	out = sys.stdout
	if mode == "python":
		print(json.dumps(python(), ensure_ascii=False, separators=(",", ":")).replace('],["', '],\n["'), file=out)
		return
	sys.stdout = sys.stderr
	if mode == "write":
		seed, count = map(int, args)
		files, found = build(seed, count)
		templates = list(found)
	else:
		data = json.load(sys.stdin)
		seed, files, templates = None, data["files"], data["templates"]
	cases = []
	results, counts = oracle(files, templates)
	for source, (result, error) in zip(templates, results, strict=True):
		# Running out of memory or time, or a large result, is not a matter for this comparison.
		if mode == "write" and (str(error).startswith(("MemoryError", "TimeoutError")) or len(result or "") > 20_000):
			continue
		cases.append([source, result] if error is None else [source, None, error])
	data = {"seed": seed, "context": CONTEXT, "doc": DOC, "common": len(COMMON), "coverage": counts, "files": files, "templates": cases}
	print(json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace('],["', '],\n["'), file=out)


if __name__ == "__main__":
	main(*sys.argv[1:])
