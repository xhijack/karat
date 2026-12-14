"""Pembangkit crates/karat-core/data/unicode_tables.rs (M5 S13, docs/m5/plan.md bagian 3.2 S13).

Predikat karakter `str` CPython yang terlihat dari luar di jalur kustomisasi DocType:

- `str.isalpha()` (`_PyUnicode_IsAlpha`, kategori Lu/Ll/Lt/Lm/Lo);
- `str.isdecimal()` (`_PyUnicode_IsDecimalDigit`), `str.isdigit()` (`_PyUnicode_IsDigit`), `str.isnumeric()`
  (`_PyUnicode_IsNumeric`);
- `str.isalnum()` = isalpha atau isdecimal atau isdigit atau isnumeric (`Py_UNICODE_ISALNUM`);
- `\\w` pola `str` `re` (`SRE_UNI_IS_WORD` = `Py_UNICODE_ISALNUM(ch) || ch == '_'`), dipakai
  `frappe/database/schema.py:validate_column_name` (`[\\W]`), `core/doctype/doctype/doctype.py:DEPENDS_ON_PATTERN`.

Pemakai: `custom/doctype/custom_field/custom_field.py:set_fieldname` (`c.isdigit() or c.isalpha() or c == "_"`),
`custom/doctype/customize_form/customize_form.py` (`c.isalnum() or c == "_"`). Tabel berasal dari Python bench
image oracle (Unicode versi Python itu, bukan versi `char` Rust), dijalankan di container sandbox, bukan oracle
hidup (docs/m5/plan.md bagian 9 "Oracle"):

    docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python \\
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_unicode_tables.py \\
      > crates/karat-core/data/unicode_tables.rs

Keluaran: berkas Rust yang di-`include!` `crates/karat-core/src/pystr.rs`, berisi rentang inklusif `(awal, akhir)`
code point per predikat (terurut, tidak bertumpuk, tidak bersebelahan) dan sha256 per predikat atas 0x110000 byte
(`b"1"`/`b"0"` per code point U+0000..U+10FFFF, surrogate termasuk) yang dihitung langsung dari pemanggilan CPython
per code point, terpisah dari rentang. Untuk `\\w` digest dihitung lewat `re.fullmatch(r"\\w", ch)` (mesin regex
sungguhan), bukan lewat `isalnum`, supaya uji Rust juga membuktikan rumus `SRE_UNI_IS_WORD`. Uji
`karat_core::pystr::tests::tabel_unicode_sama_dengan_cpython` membandingkan semua code point dengan digest itu.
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
	w("// @generated oracle/scripts/gen_unicode_tables.py: JANGAN disunting tangan.\n")
	w(f"// Python {py}, Unicode {uni} (karat-oracle:v16.63.1, container sandbox).\n")
	w("// Rentang inklusif (awal, akhir) code point; digest sha256 atas b\"1\"/b\"0\" per code point U+0000..U+10FFFF.\n\n")
	w(f'/// Versi Python pembangkit tabel.\npub const PY_VERSION: &str = "{py}";\n')
	w(f'/// `unicodedata.unidata_version` Python pembangkit tabel.\npub const PY_UNIDATA_VERSION: &str = "{uni}";\n')
	for name, label, fn in predicates():
		flags = [bool(fn(chr(cp))) for cp in range(MAX)]
		digest = hashlib.sha256(bytes(0x31 if f else 0x30 for f in flags)).hexdigest()
		rs = ranges(flags)
		count = sum(flags)
		w(f"\n/// `{label}`: {count} code point, {len(rs)} rentang.\n")
		if name in ("ALNUM", "WORD"):
			# Tidak dipakai saat runtime (dihitung dari predikat lain), hanya digest untuk uji.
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
