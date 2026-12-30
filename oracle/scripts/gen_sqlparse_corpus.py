"""Generator of the golden corpus of sqlparse 0.6.0 (`sqlparse.format(s, strip_comments=True, keyword_case="lower")`)
and `frappe/utils/data.py:_sanitize_column` for Karat (S23, U3: the `sqlparse.format` part of S-META-09;
docs/m5/plan.md section 3.2 S23).

Pure computation (no site, no DB, no network), so it runs in a throw-away container of the pinned oracle image, not in
the live oracle container (plan section 9 "Oracle, Redis, port, DB, disk, docker"):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_sqlparse_corpus.py \
      > crates/karat-core/tests/data/sqlparse_corpus.jsonl

With the argument `keywords` (`... -I - keywords < ...`) the script prints the Rust keyword table for
`crates/karat-core/src/sqlparse.rs` (the dictionaries of `Lexer.default_initialization`, the first dictionary wins).

Upstream path that `crates/karat-core/src/sqlparse.rs` replicates: `sqlparse/__init__.py:format` ->
`formatter.build_filter_stack` (`KeywordCaseFilter("lower")`, `StripCommentsFilter`, grouping) ->
`engine/filter_stack.py:FilterStack.run` (`lexer.tokenize`, `StatementSplitter`, `grouping.group`) ->
`filters/others.py:SerializerUnicode`; then `frappe/utils/data.py:_sanitize_column(s, "mariadb")`.

Each JSON line (after the `meta` line): `{"s": text, "tree": tree, "f": format result, "san": sanitize result}`. `tree`
= the list of statements after `grouping.group` and before `StripCommentsFilter` (group `[class, [child...]]`, token
`[type, value]` with the type without the prefix `Token.`), or null if grouping raises. `f`/`san` = `{"ok": text}` or
`{"exc": class, "str": message}`; `frappe.throw` is replaced by a marker (`exc` `Throw`, `cls` the Frappe exception
class, `str` the message) so that no site is needed.
"""

import json
import random
import sys

import sqlparse
from sqlparse import filters, lexer
from sqlparse import tokens as T
from sqlparse.engine import grouping
from sqlparse.engine.statement_splitter import StatementSplitter
from sqlparse.exceptions import SQLParseError

import frappe
import frappe.utils.data as fdata

SEED = 0x5A1C0723


class Throw(Exception):
	def __init__(self, msg, exc):
		super().__init__(msg)
		self.exc = exc


def _throw(msg, exc=None, title=None, *args, **kwargs):
	raise Throw(msg, exc)


frappe.throw = _throw
frappe._ = lambda s, *a, **k: s


def keywords_table():
	lx = lexer.Lexer.get_default_instance()
	merged = {}
	for d in lx._keywords:
		for k, v in d.items():
			merged.setdefault(k, v)
	names = {
		T.Keyword: "KW_KEYWORD",
		T.Name.Builtin: "KW_BUILTIN",
		T.Keyword.DML: "KW_DML",
		T.Keyword.DDL: "KW_DDL",
		T.Keyword.DCL: "KW_DCL",
		T.Keyword.CTE: "KW_CTE",
		T.Operator: "KW_OPERATOR",
		T.Name: "KW_NAME",
	}
	groups = {}
	for k, v in merged.items():
		# The word regex `\w[$#\w]*` never produces keywords with a space or a hyphen.
		if not all(c.isalnum() or c in "_$#" for c in k):
			continue
		groups.setdefault(names[v], []).append(k)
	for name in names.values():
		words = sorted(groups.get(name, []))
		lines, cur = [], ""
		for w in words:
			if len(cur) + len(w) + 1 > 72:
				lines.append(cur)
				cur = ""
			cur += w + " "
		lines.append(cur)
		body = " \\\n    ".join(line.rstrip() for line in lines if line)
		print(f'const {name}: &str = "{body}";')


def dump(tok):
	if tok.is_group:
		return [type(tok).__name__, [dump(t) for t in tok.tokens]]
	return [str(tok.ttype)[6:], tok.value]


def pipeline(s):
	"""`FilterStack.run` with a dump of the tree after grouping; the result is compared with `sqlparse.format`."""
	stream = lexer.tokenize(s)
	stream = filters.KeywordCaseFilter("lower").process(stream)
	trees, out = [], []
	for stmt in StatementSplitter().process(stream):
		grouping.group(stmt)
		trees.append(dump(stmt))
		filters.StripCommentsFilter().process(stmt)
		out.append(filters.SerializerUnicode().process(stmt))
	return trees, "".join(out)


def result(fn):
	try:
		return {"ok": fn()}
	except Throw as e:
		return {"exc": "Throw", "cls": e.exc.__name__ if e.exc else None, "str": str(e)}
	except Exception as e:
		return {"exc": type(e).__name__, "str": str(e)}


def row(s):
	try:
		trees, out = pipeline(s)
	except SQLParseError:
		trees, out = None, None
	f = result(lambda: sqlparse.format(s, strip_comments=True, keyword_case="lower"))
	if out is not None and f != {"ok": out}:
		raise AssertionError(f"pipeline != format for {s!r}: {out!r} vs {f!r}")
	san = result(lambda: fdata._sanitize_column.__wrapped__(s, "mariadb"))
	return {"s": s, "tree": trees, "f": f, "san": san}


FIXED = [
	"", " ", "\n", "category", "Category", "CATEGORY", "user", "User", "Title", "name", "docstatus", "a,b", "x(y)",
	"a;b", "a'b", "a`b", "`category`", "`a``b`", "`a``", "``", "´ac´", "category -- x", "category --x\nb",
	"category#x", "category # x", "category # x\ny", "/* c */category", "category/* c */", "/* c */", "a/* c */b",
	"(/* c */a)", "(a/* c */)", "a /* c */ b", "a\n/* c */\nb", "-- x\n-- y\na", "-- x\n\n-- y\na", "a -- x\n-- y",
	"a, -- x\nb", "/*+ hint */ a", "a --+ hint\nb", "a # + h", "a /*+ h */ /* c */ b", "/* a */ /* b */ c",
	"select /* x */ 1", "a b", " a ", "a\nb", "a\r\nb", "a\rb", "a \n b \n", "a;\n", "a; b", "a ;b", "a;  ", "a; \nb",
	"ifnull(a,b)", "IFNULL(a, b)", "ifnull(a,'') and 1", "ifnull(select)", "ifnull(a) or b", "ifnull a,b select",
	"ifnull,Select", "ifnull,ſelect", "ifnull,x_select", "ifnull, and ,", "ifnull(case)", "ifnull()\ndrop",
	"é", "Ünïcode", "ſelect", "lımıt", "\u212aey", "İF", "ıf", "\u212bb", "ﬁrst", "ß", "a\u0301b", "a²b",
	"\x1cx", "a\u00a0b", "1.5e", "12a", ".55e", "'a\\'", '"a\\"', "x$1", "$$$$", "$a$ b $a$", "$a$ b", "/*/",
	"GO 2", "go 2x", "at time zone 'ΑΣ'", "AT TIME ZONE 'ΣΑΣ'", "END IFx", "ENDx", "%(a)s", "%ſ", "[a]", "a[1]",
	"#abc", "# x", "##ab", "@ab", "Éa", "a.1", "a .b", "a . 1", "x(", "X (", "a.b", "a::int", "date '2001-01-01'",
	"timestamp '2001-01-01' day", "count(*)", "a = b", "a as b", "a AS select", "null as x", "a b c", "1 a",
	"select * from x where a=1 order by b", "select a from t where b group by c", "case when a then b end",
	"begin; end;", "begin transaction; x", "create or replace function f() begin end", "declare x; begin end",
	"if x then y end if", "for x in y loop z end loop", "a := 1; b", "x over (partition by y)", "f(x) over w",
	"insert into t values (1), (2)", "a.b.c", "a.*", "a->b", "a->>'b'", "a [1]", "f(a)[1]", "a desc", "1 asc",
	"a nulls first", "left outer join b", "natural join", "union all", "not null", "if not exists",
	"double precision", "primary key", "handler for", "lateral view explode", "not like", "regexp binary",
	"not regexp", "a#>>'{x}'", "a@>b", "a<@b", "a?|b", "a?&b", "a#-b", "~!=", "+-/%", "\\cmd", ":name", "?x", "?",
	"%s", "a, b, c", "a,\nb", "null, role", "x = null", "1 + 2 * 3", "current_date - 1", "(a, b)", "((a))",
	"[[a]]", "a = (select 1)", "where a", "(where a)", "with x as (select 1) select", "x as (y)",
	"'unterminated", '"unterminated', "`unterminated", "a'b'c", 'a"b"c', "'a''b'", "'a\nb'", "'a\\\nb' c  \n d",
	"\"a\nb\" \n", "x  \r\n  y  ", "a\t", "\t", "a -- c", "a/**/b", "/**/", "/***/", "/* a */* b */",
	"a/*b", "a*/b", "--", "#", "# ", "--\n", "a\n\n-- c", "a -- c\n\n", "(-- c\na)", "f(/* c */)", "(a -- c\n)",
	"a.b /* c */ as x", "case /* c */ when 1 then 2 end", "x, /* c */ y", "x /* c */, y", "a = /* c */ b",
	"a /* c */ = b", "a\n-- c\n, b", "1 /* c */ asc", "values /* c */ (1)", "a :: /* c */ int",
]


PIECES = [
	"select", "SELECT", "Select", "from", "FROM", "where", "and", "or", "as", "AS", "in", "case", "when", "then",
	"else", "end", "end if", "if", "not", "null", "NULL", "is", "like", "ilike", "order by", "group by", "asc",
	"desc", "nulls first", "union all", "create", "or replace", "join", "left join", "inner join", "cross join",
	"over", "values", "begin", "declare", "for", "loop", "end loop", "while", "timestamp", "date", "interval",
	"day", "hour", "current_date", "with", "distinct", "limit", "having", "into", "returning", "go", "exists",
	"double precision", "int", "varchar", "primary key", "regexp", "binary", "lateral view explode",
	"at time zone 'utc'", "drop", "update", "delete", "insert", "ifnull", "IFNULL", "coalesce", "role", "foreach",
	"straight join", "natural join", "full outer join", "handler for", "transaction", "work", "div", "sysdate",
	"grant", "a", "b", "category", "Category", "CATEGORY", "user", "User", "name", "x1", "_x", "a_b", "tbl",
	"t.col", "`tick`", "`a``b`", "´ac´", "[br]", '"dq"', "'str'", "'it''s'", "'esc\\'x'", "1", "12", "-3",
	"1.5", "1.", "1e5", "1.5E-3", "0x1F", "-0xAB", ".5", ",", ";", "(", ")", "[", "]", ".", "::", ":=", "*", "=",
	"!=", "<>", "<=", ">=", "+", "-", "/", "%", "||", "->", "->>", "#>", "#>>", "@>", "<@", "?", "?|", "?&",
	"#-", "~", "!", "&", "^", "|", "@", "#", "$", "$$", "$tag$", "%s", "%(n)s", ":name", "$1", "?x", "\\cmd",
	"-- c\n", "--c", "# c\n", "# c", "/* c */", "/*+ hint */", "--+ hint\n", "# + h", "/* multi\nline */",
	"/*", "*/", " ", "  ", "\t", "\n", "\r\n", "\r", "\x0b", "\x1c", "\u00a0", " \n ", "é", "É", "ı", "İ",
	"ſ", "\u212a", "\u212b", "ß", "ﬁ", "Σ", "ς", "²", "٣", "\u0301", "×", "ÿ", "Ÿ", "中", "‿", "Ⓐ", "'", '"',
	"`",
]


def random_cases(rng, n):
	out = []
	for _ in range(n):
		k = rng.randint(1, 12)
		parts = []
		for _ in range(k):
			parts.append(rng.choice(PIECES))
			if rng.random() < 0.45:
				parts.append(rng.choice([" ", " ", " ", "\n", "  "]))
		s = "".join(parts)
		if rng.random() < 0.15:
			s = s.upper()
		out.append(s[:200])
	return out


def main():
	if sys.argv[1:] == ["keywords"]:
		keywords_table()
		return
	rng = random.Random(SEED)
	cases = list(FIXED)
	cases += random_cases(rng, 4000)
	# The grouping limit (`MAX_GROUPING_DEPTH` 100): beyond the length of the condition field (140), still recorded.
	cases += ["(" * 102 + "a" + ")" * 102, "1" + "+1" * 120]
	seen = set()
	emit = sys.stdout.write
	emit(json.dumps({"kind": "meta", "sqlparse": sqlparse.__version__, "python": sys.version.split()[0]}) + "\n")
	for s in cases:
		if s in seen:
			continue
		seen.add(s)
		emit(json.dumps(row(s), sort_keys=True) + "\n")


main()
