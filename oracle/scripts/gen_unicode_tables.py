"""Generator of crates/karat-core/data/unicode_tables.rs (M5 S13, docs/m5/plan.md section 3.2 S13).

The CPython `str` character predicates that are visible from outside in the DocType customization paths:

- `str.isalpha()` (`_PyUnicode_IsAlpha`, categories Lu/Ll/Lt/Lm/Lo);
- `str.isdecimal()` (`_PyUnicode_IsDecimalDigit`), `str.isdigit()` (`_PyUnicode_IsDigit`), `str.isnumeric()`
  (`_PyUnicode_IsNumeric`);
- `str.isalnum()` = isalpha or isdecimal or isdigit or isnumeric (`Py_UNICODE_ISALNUM`);
- `\\w` of a `str` pattern of `re` (`SRE_UNI_IS_WORD` = `Py_UNICODE_ISALNUM(ch) || ch == '_'`), used by
  `frappe/database/schema.py:validate_column_name` (`[\\W]`), `core/doctype/doctype/doctype.py:DEPENDS_ON_PATTERN`.

Users: `custom/doctype/custom_field/custom_field.py:set_fieldname` (`c.isdigit() or c.isalpha() or c == "_"`),
`custom/doctype/customize_form/customize_form.py` (`c.isalnum() or c == "_"`). The tables come from the bench Python of
the oracle image (the Unicode version of that Python, not the version of the Rust `char`), run in a sandbox container,
not the live oracle (docs/m5/plan.md section 9 "Oracle"):

    docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python \\
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_unicode_tables.py \\
      > crates/karat-core/data/unicode_tables.rs

Output: a Rust file that `crates/karat-core/src/pystr.rs` includes with `include!`. It holds the inclusive code point
ranges `(start, end)` per predicate (sorted, not overlapping, not adjacent) and a sha256 per predicate over 0x110000
bytes (`b"1"`/`b"0"` per code point U+0000..U+10FFFF, surrogates included) that is computed directly from CPython calls
per code point, independently of the ranges. For `\\w` the digest is computed with `re.fullmatch(r"\\w", ch)` (the real
regex engine), not with `isalnum`, so that the Rust test also proves the formula `SRE_UNI_IS_WORD`. The test
`karat_core::pystr::tests::unicode_tables_match_cpython` compares all code points with that digest.
"""

import hashlib
import platform
import re
import sys
import unicodedata

MAX = 0x110000
WORD = re.compile(r"\w")


def predicates():
	return [
		("ALPHA", "str.isalpha", lambda ch: ch.isalpha()),
		("DECIMAL", "str.isdecimal", lambda ch: ch.isdecimal()),
		("DIGIT", "str.isdigit", lambda ch: ch.isdigit()),
		("NUMERIC", "str.isnumeric", lambda ch: ch.isnumeric()),
		("ALNUM", "str.isalnum", lambda ch: ch.isalnum()),
		("WORD", "re \\w", lambda ch: WORD.fullmatch(ch) is not None),
	]


def ranges(flags):
	out = []
	start = None
	for cp, f in enumerate(flags):
		if f and start is None:
			start = cp
		elif not f and start is not None:
			out.append((start, cp - 1))
			start = None
	if start is not None:
		out.append((start, MAX - 1))
	return out


def main():
	py = platform.python_version()
	uni = unicodedata.unidata_version
	w = sys.stdout.write
	w("// @generated oracle/scripts/gen_unicode_tables.py: do NOT edit by hand.\n")
	w(f"// Python {py}, Unicode {uni} (karat-oracle:v16.63.1, container sandbox).\n")
	w(
		"// Inclusive code point ranges (start, end); sha256 digest over b\"1\"/b\"0\" per code point "
		"U+0000..U+10FFFF.\n\n"
	)
	w(f'/// Version of the Python that generated the tables.\npub const PY_VERSION: &str = "{py}";\n')
	w(
		"/// `unicodedata.unidata_version` of the Python that generated the tables.\n"
		f'pub const PY_UNIDATA_VERSION: &str = "{uni}";\n'
	)
	for name, label, fn in predicates():
		flags = [bool(fn(chr(cp))) for cp in range(MAX)]
		digest = hashlib.sha256(bytes(0x31 if f else 0x30 for f in flags)).hexdigest()
		rs = ranges(flags)
		count = sum(flags)
		w(f"\n/// `{label}`: {count} code points, {len(rs)} ranges.\n")
		if name in ("ALNUM", "WORD"):
			# Not used at runtime (computed from other predicates), only a digest for the tests.
			w(f'#[cfg(test)]\npub(crate) const SHA256_{name}: &str = "{digest}";\n')
			continue
		w(f"pub(crate) const {name}: &[(u32, u32)] = &[\n")
		line = "   "
		for a, b in rs:
			item = f" (0x{a:X}, 0x{b:X}),"
			if len(line) + len(item) > 116:
				w(line + "\n")
				line = "   "
			line += item
		if line.strip():
			w(line + "\n")
		w("];\n")
		w(f'#[cfg(test)]\npub(crate) const SHA256_{name}: &str = "{digest}";\n')
	sys.stderr.write(f"Python {py}, Unicode {uni}\n")


if __name__ == "__main__":
	main()
