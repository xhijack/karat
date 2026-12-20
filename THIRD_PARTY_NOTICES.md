# Third-party notices

Karat mem-port perilaku dari Frappe Framework. Teks lisensi Frappe, disalin dari `reference/frappe/LICENSE` pada tag di UPSTREAM.md:

```text
The MIT License

Copyright (c) 2016-2021 Frappe Technologies Pvt. Ltd. <developers@frappe.io>

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## Allowlist sanitasi HTML (`crates/karat-core/src/html/allowlist.rs`)

Daftar tag, atribut, dan atribut SVG disalin dari `frappe/utils/html_utils.py` (Frappe, lisensi MIT di atas), yang
menyebut sumbernya `html5lib/sanitizer.py`. Teks lisensi html5lib 1.1, disalin dari `html5lib-1.1.dist-info/LICENSE`
di interpreter oracle:

```text
Copyright (c) 2006-2013 James Graham and other contributors

Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

Daftar properti CSS (`STYLES`) berasal dari `bleach_allowlist.all_styles` (bleach-allowlist 1.0.3, dipakai
`sanitize_html` upstream). Wheel di oracle tidak membawa file lisensi (metadata: "BSD License"); teks di bawah
disalin dari `LICENSE` repositori upstream https://github.com/yourcelf/bleach-allowlist:

```text
BSD 2-Clause License

Copyright (c) 2017, Charlie DeTar
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

Tabel entitas HTML5 (`crates/karat-core/src/html/entities.tsv`) dan rentang `str.isprintable()`
(`crates/karat-core/src/pyrepr.rs`) adalah data yang dibangkitkan dari interpreter Python 3.14 oracle
(`html.entities.html5`, basis data Unicode 16.0.0); keduanya fakta standar WHATWG/Unicode, bukan kode yang disalin.
Tabel ekstensi berkas ke tipe MIME (`crates/karat-doc/src/file/py_mimetypes.json`) juga data yang dibangkitkan
(`scripts/gen-mimetypes.sh`, `crates/karat-doc/src/file/gen_py_mimetypes.py`) dari keadaan modul `mimetypes` Python
3.14.8 di container oracle sesudah membaca `/etc/mime.types` image oracle (`suffix_map`, `encodings_map`,
`types_map`, `common_types`): pemetaan ekstensi registri IANA/distribusi, bukan kode yang disalin (review G4 D-8);
algoritma `mimetypes` yang meniru perilaku CPython tercakup bagian CPython di bawah.
Port perilaku kode pustaka pihak ketiga selain Frappe tercantum di bagian di bawah, sesuai
[ADR 0006](docs/adr/0006-notice-port-perilaku-pihak-ketiga.md) (opsi B, diterima di Gate 2, 13 Desember 2026). Kode
itu ditulis ulang dalam Rust dengan nama dan struktur yang mengikuti aslinya; tidak ada berkas sumber pihak ketiga
yang disalin ke repo ini.

## BeautifulSoup4 (`crates/karat-core/src/html/soup.rs`)

Pengurai dan serialisasi HTML `soup` di `crates/karat-core/src/html/soup.rs` (dipindah dari `crates/karat-desk/src/www/env.rs`
oleh S19 M5, `b77768f`; dipakai renderer `www/env.rs` dan `soup.find_all(class_="mention")` di
`crates/karat-doc/src/collab/mentions.rs`) meniru perilaku BeautifulSoup 4.13.5
dengan builder `html.parser` (`bs4/builder/_htmlparser.py:BeautifulSoupHTMLParser`, `bs4/__init__.py:BeautifulSoup`
`endData`/`handle_endtag`, `bs4/element.py:Tag.decode` dan `Tag._event_stream` dengan formatter `minimal`), versi yang
terpasang di interpreter oracle. Teks lisensi BeautifulSoup 4.13.5, disalin dari
`beautifulsoup4-4.13.5.dist-info/licenses/LICENSE` di interpreter oracle:

```text
Beautiful Soup is made available under the MIT license:

 Copyright (c) Leonard Richardson

 Permission is hereby granted, free of charge, to any person obtaining
 a copy of this software and associated documentation files (the
 "Software"), to deal in the Software without restriction, including
 without limitation the rights to use, copy, modify, merge, publish,
 distribute, sublicense, and/or sell copies of the Software, and to
 permit persons to whom the Software is furnished to do so, subject to
 the following conditions:

 The above copyright notice and this permission notice shall be
 included in all copies or substantial portions of the Software.

 THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
 EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
 MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
 NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS
 BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN
 ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
 CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 SOFTWARE.

Beautiful Soup incorporates code from the html5lib library, which is
also made available under the MIT license. Copyright (c) James Graham
and other contributors

Beautiful Soup has an optional dependency on the soupsieve library,
which is also made available under the MIT license. Copyright (c)
Isaac Muse
```

## CPython (Python 3.14.8)

Karat meniru perilaku pustaka standar CPython 3.14 yang terlihat dari luar Frappe, versi interpreter oracle (Python
3.14.8):

- `html/parser.py:HTMLParser` (`convert_charrefs=False`, `goahead`, `CDATA_CONTENT_ELEMENTS`,
  `RCDATA_CONTENT_ELEMENTS`) di `crates/karat-core/src/html/soup.rs`, di bawah port BeautifulSoup;
- `csv.writer` (`Modules/_csv.c`: `csv_writerow`, `join_append_data`, nilai `quoting`) di
  `crates/karat-desk/src/export.rs`;
- `mimetypes` (`MimeTypes.guess_type` dan tabel `suffix_map`, `encodings_map`, `types_map`, `common_types`) di
  `crates/karat-doc/src/file/mime.rs` dan data `crates/karat-doc/src/file/py_mimetypes.json`;
- port perilaku CPython lain yang disebut ADR 0006: `urllib.parse` (`crates/karat-desk/src/www/urlparse.rs`),
  `Modules/_json.c` (`crates/karat-core/src/html/json_py.rs`), `base64` (`crates/karat-auth/src/b64.rs`),
  `uuid.uuid7` (`crates/karat-doc/src/naming/uuid.rs`), `repr`/`str` (`crates/karat-db/src/query/py.rs`), dan
  `xml/etree/ElementTree.py:_serialize_xml` (`crates/karat-desk/src/boot/custom_icon.rs`).
- tambahan inventaris M5 (S1, S6, S8; diterapkan G1): `email.utils.getaddresses`/`email._parseaddr`
  (`crates/karat-doc/src/validators.rs`), `zipfile` (`crates/karat-doc/src/file/zip.rs`), `textwrap.dedent` dan
  `html.escape` (`crates/karat-http/src/gunicorn.rs`), `unicodedata` (`crates/karat-core/src/pystr.rs`), repr float
  (`crates/karat-doc/src/pyval.rs`), `str.format` (`crates/karat-doc/src/{lifecycle,validate}.rs`), `round(int, -6)`
  setengah-ke-genap, `divmod` lantai, dan teks `str.join` `sequence item N: expected str instance`
  (`crates/karat-http/src/{rate_limit,rate_limiter}.rs`), teks `TypeError` binding `ceval.c:too_many_positional`
  (`crates/karat-http/src/registry.rs`), `decimal` (konteks bawaan prec 28, `ROUND_HALF_EVEN`) dan `float.__repr__`/
  `json.dumps` (`crates/karat-zxcvbn/src/{decimal,pyval}.rs`), serta tabel `str.isdecimal`/`str.isspace` CPython 3.14
  (data Unicode 16.0.0, Unicode License v3) di `crates/karat-zxcvbn/data/unicode.json` dan tabel casing
  `str.islower`/`str.isupper`/`str.lower` (`Objects/unicodectype.c`, `Objects/unicodeobject.c:handle_capital_sigma`;
  data Unicode 16.0.0, Unicode License v3) di `crates/karat-zxcvbn/data/unicode_case.json` (G1-fix M5, G1D-1).
- tambahan gelombang 2 M5 (diterapkan G2, K-M5-27): rentang predikat `str.isalpha`/`str.isdecimal`/`str.isdigit`/
  `str.isnumeric` CPython 3.14.8 (data Unicode 16.0.0, Unicode License v3) di `crates/karat-core/data/unicode_tables.rs`
  (S13), dan tabel `CASEFOLD_SPECIAL` hasil `str.casefold()`/`str.lower()` CPython 3.14.8 (data Unicode 16.0.0,
  Unicode License v3) di `crates/karat-desk/src/user_admin/permission_manager.rs` (S15).
- tambahan gelombang 4 M5 (diterapkan G4): `re/_parser.py` (`Tokenizer`, `parse`, `_parse_sub`, `_parse`, `_escape`,
  `_class_escape`, `parse_template`, `SubPattern.getwidth`, `fix_flags`, teks `PatternError`), `re/_compiler.py:_compile`
  (cek look-behind), dan `re/_constants.py` (`MAXREPEAT`, `MAXGROUPS`) di `crates/karat-core/src/pyre.rs` (S23);
  `datetime.date/time/datetime.fromisoformat` (`Modules/_datetimemodule.c`) di `crates/karat-core/src/dateutil/iso.rs`
  (S23); batas `int()` 4.300 digit (`sys.int_info.default_max_str_digits`, `Objects/longobject.c`, teks `ValueError`
  "Exceeds the limit (4300 digits) for integer string conversion") di `crates/karat-core/src/pystr.rs`
  (`PY_INT_MAX_STR_DIGITS`, G3-fix-j G3A-1).
- tambahan gelombang 5 M5 (G4-fix-j K-M5-68 (2); diperiksa ORCH pasca-gladi K-M5-82 h): lipat huruf IGNORECASE
  `re/_compiler.py` (`_compile` dengan `_sre.unicode_iscased`/`_sre.unicode_tolower`, `_optimize_charset`,
  `RANGE_UNI_IGNORE`) di `crates/karat-core/src/pyre.rs`, dengan tabel bangkitan `crates/karat-core/src/pyre_case.rs`
  (`oracle/scripts/gen_redirect_regex_corpus.py case-table`, dijalankan di image oracle): pasangan
  `_sre.unicode_tolower` dan `_PyUnicode_ToUppercase` (`Objects/unicodectype.c`) CPython 3.14.8 serta salinan tabel
  `re/_casefix.py:_EXTRA_CASES` (berkas CPython yang dibangkitkan `Tools/build/generate_re_casefix.py`). Keduanya
  data Unicode 16.0.0 (Unicode License v3; teks lisensinya sama dengan yang disalin di bagian Babel di bawah).
  Semantik pengulangan `sre` (`MAX_UNTIL`/`MIN_UNTIL`), `re.match`/`re.sub` termasuk `must_advance` sesudah
  kecocokan kosong, dan `_MAXCACHE` (`re/__init__.py`) ditulis ulang di `crates/karat-core/src/pyre_regex.rs` di atas
  `fancy-regex` (MIT, `docs/deps.md`), tanpa kode `Modules/_sre`.
- tambahan gelombang 5b M5 (G4-fix-j K-M5-85, diperiksa S26b): prefix charset `re/_compiler.py:_compile_info`
  (`_get_charset_prefix`, `_compile_charset`) dan faktor prefiks `re/_parser.py:_parse_sub` (kuirk flag global vs
  lokal, dijawab D-4) di `crates/karat-core/src/pyre.rs:leading_charset_quirk`/`charset_type_mismatch`; semantik
  `Modules/_sre/sre_lib.h` `SRE_OP_MAX_UNTIL`/`SRE_OP_MIN_UNTIL` (iterasi wajib tanpa cek `last_ptr`) dan
  `SRE_OP_POSSESSIVE_REPEAT` di `pyre.rs` (`Emit::check_empty_mandatory`, posesif per iterasi). Hanya perilaku yang
  ditulis ulang; tidak ada kode C atau Python yang disalin.

Ringkasan perubahan (PSF License Version 2 butir 3): perilaku di atas ditulis ulang dalam Rust; yang dipertahankan
hanya keluaran, urutan, dan teks galat yang terlihat dari luar, dan tidak ada kode C atau Python CPython yang
disertakan. Tabel data yang disebut di atas (mis. `pyre_case.rs`) adalah keluaran CPython 3.14.8 atas data Unicode,
bukan kode. Teks lisensi Python 3.14.8, disalin dari `/usr/local/lib/python3.14/LICENSE.txt` di container backend
oracle:

```text
A. HISTORY OF THE SOFTWARE
==========================

Python was created in the early 1990s by Guido van Rossum at Stichting
Mathematisch Centrum (CWI, see https://www.cwi.nl) in the Netherlands
as a successor of a language called ABC.  Guido remains Python's
principal author, although it includes many contributions from others.

In 1995, Guido continued his work on Python at the Corporation for
National Research Initiatives (CNRI, see https://www.cnri.reston.va.us)
in Reston, Virginia where he released several versions of the
software.

In May 2000, Guido and the Python core development team moved to
BeOpen.com to form the BeOpen PythonLabs team.  In October of the same
year, the PythonLabs team moved to Digital Creations, which became
Zope Corporation.  In 2001, the Python Software Foundation (PSF, see
https://www.python.org/psf/) was formed, a non-profit organization
created specifically to own Python-related Intellectual Property.
Zope Corporation was a sponsoring member of the PSF.

All Python releases are Open Source (see https://opensource.org for
the Open Source Definition).  Historically, most, but not all, Python
releases have also been GPL-compatible; the table below summarizes
the various releases.

    Release         Derived     Year        Owner       GPL-
                    from                                compatible? (1)

    0.9.0 thru 1.2              1991-1995   CWI         yes
    1.3 thru 1.5.2  1.2         1995-1999   CNRI        yes
    1.6             1.5.2       2000        CNRI        no
    2.0             1.6         2000        BeOpen.com  no
    1.6.1           1.6         2001        CNRI        yes (2)
    2.1             2.0+1.6.1   2001        PSF         no
    2.0.1           2.0+1.6.1   2001        PSF         yes
    2.1.1           2.1+2.0.1   2001        PSF         yes
    2.1.2           2.1.1       2002        PSF         yes
    2.1.3           2.1.2       2002        PSF         yes
    2.2 and above   2.1.1       2001-now    PSF         yes

Footnotes:

(1) GPL-compatible doesn't mean that we're distributing Python under
    the GPL.  All Python licenses, unlike the GPL, let you distribute
    a modified version without making your changes open source.  The
    GPL-compatible licenses make it possible to combine Python with
    other software that is released under the GPL; the others don't.

(2) According to Richard Stallman, 1.6.1 is not GPL-compatible,
    because its license has a choice of law clause.  According to
    CNRI, however, Stallman's lawyer has told CNRI's lawyer that 1.6.1
    is "not incompatible" with the GPL.

Thanks to the many outside volunteers who have worked under Guido's
direction to make these releases possible.


B. TERMS AND CONDITIONS FOR ACCESSING OR OTHERWISE USING PYTHON
===============================================================

Python software and documentation are licensed under the
Python Software Foundation License Version 2.

Starting with Python 3.8.6, examples, recipes, and other code in
the documentation are dual licensed under the PSF License Version 2
and the Zero-Clause BSD license.

Some software incorporated into Python is under different licenses.
The licenses are listed with code falling under that license.


PYTHON SOFTWARE FOUNDATION LICENSE VERSION 2
--------------------------------------------

1. This LICENSE AGREEMENT is between the Python Software Foundation
("PSF"), and the Individual or Organization ("Licensee") accessing and
otherwise using this software ("Python") in source or binary form and
its associated documentation.

2. Subject to the terms and conditions of this License Agreement, PSF hereby
grants Licensee a nonexclusive, royalty-free, world-wide license to reproduce,
analyze, test, perform and/or display publicly, prepare derivative works,
distribute, and otherwise use Python alone or in any derivative version,
provided, however, that PSF's License Agreement and PSF's notice of copyright,
i.e., "Copyright (c) 2001 Python Software Foundation; All Rights Reserved"
are retained in Python alone or in any derivative version prepared by Licensee.

3. In the event Licensee prepares a derivative work that is based on
or incorporates Python or any part thereof, and wants to make
the derivative work available to others as provided herein, then
Licensee hereby agrees to include in any such work a brief summary of
the changes made to Python.

4. PSF is making Python available to Licensee on an "AS IS"
basis.  PSF MAKES NO REPRESENTATIONS OR WARRANTIES, EXPRESS OR
IMPLIED.  BY WAY OF EXAMPLE, BUT NOT LIMITATION, PSF MAKES NO AND
DISCLAIMS ANY REPRESENTATION OR WARRANTY OF MERCHANTABILITY OR FITNESS
FOR ANY PARTICULAR PURPOSE OR THAT THE USE OF PYTHON WILL NOT
INFRINGE ANY THIRD PARTY RIGHTS.

5. PSF SHALL NOT BE LIABLE TO LICENSEE OR ANY OTHER USERS OF PYTHON
FOR ANY INCIDENTAL, SPECIAL, OR CONSEQUENTIAL DAMAGES OR LOSS AS
A RESULT OF MODIFYING, DISTRIBUTING, OR OTHERWISE USING PYTHON,
OR ANY DERIVATIVE THEREOF, EVEN IF ADVISED OF THE POSSIBILITY THEREOF.

6. This License Agreement will automatically terminate upon a material
breach of its terms and conditions.

7. Nothing in this License Agreement shall be deemed to create any
relationship of agency, partnership, or joint venture between PSF and
Licensee.  This License Agreement does not grant permission to use PSF
trademarks or trade name in a trademark sense to endorse or promote
products or services of Licensee, or any third party.

8. By copying, installing or otherwise using Python, Licensee
agrees to be bound by the terms and conditions of this License
Agreement.


BEOPEN.COM LICENSE AGREEMENT FOR PYTHON 2.0
-------------------------------------------

BEOPEN PYTHON OPEN SOURCE LICENSE AGREEMENT VERSION 1

1. This LICENSE AGREEMENT is between BeOpen.com ("BeOpen"), having an
office at 160 Saratoga Avenue, Santa Clara, CA 95051, and the
Individual or Organization ("Licensee") accessing and otherwise using
this software in source or binary form and its associated
documentation ("the Software").

2. Subject to the terms and conditions of this BeOpen Python License
Agreement, BeOpen hereby grants Licensee a non-exclusive,
royalty-free, world-wide license to reproduce, analyze, test, perform
and/or display publicly, prepare derivative works, distribute, and
otherwise use the Software alone or in any derivative version,
provided, however, that the BeOpen Python License is retained in the
Software, alone or in any derivative version prepared by Licensee.

3. BeOpen is making the Software available to Licensee on an "AS IS"
basis.  BEOPEN MAKES NO REPRESENTATIONS OR WARRANTIES, EXPRESS OR
IMPLIED.  BY WAY OF EXAMPLE, BUT NOT LIMITATION, BEOPEN MAKES NO AND
DISCLAIMS ANY REPRESENTATION OR WARRANTY OF MERCHANTABILITY OR FITNESS
FOR ANY PARTICULAR PURPOSE OR THAT THE USE OF THE SOFTWARE WILL NOT
INFRINGE ANY THIRD PARTY RIGHTS.

4. BEOPEN SHALL NOT BE LIABLE TO LICENSEE OR ANY OTHER USERS OF THE
SOFTWARE FOR ANY INCIDENTAL, SPECIAL, OR CONSEQUENTIAL DAMAGES OR LOSS
AS A RESULT OF USING, MODIFYING OR DISTRIBUTING THE SOFTWARE, OR ANY
DERIVATIVE THEREOF, EVEN IF ADVISED OF THE POSSIBILITY THEREOF.

5. This License Agreement will automatically terminate upon a material
breach of its terms and conditions.

6. This License Agreement shall be governed by and interpreted in all
respects by the law of the State of California, excluding conflict of
law provisions.  Nothing in this License Agreement shall be deemed to
create any relationship of agency, partnership, or joint venture
between BeOpen and Licensee.  This License Agreement does not grant
permission to use BeOpen trademarks or trade names in a trademark
sense to endorse or promote products or services of Licensee, or any
third party.  As an exception, the "BeOpen Python" logos available at
http://www.pythonlabs.com/logos.html may be used according to the
permissions granted on that web page.

7. By copying, installing or otherwise using the software, Licensee
agrees to be bound by the terms and conditions of this License
Agreement.


CNRI LICENSE AGREEMENT FOR PYTHON 1.6.1
---------------------------------------

1. This LICENSE AGREEMENT is between the Corporation for National
Research Initiatives, having an office at 1895 Preston White Drive,
Reston, VA 20191 ("CNRI"), and the Individual or Organization
("Licensee") accessing and otherwise using Python 1.6.1 software in
source or binary form and its associated documentation.

2. Subject to the terms and conditions of this License Agreement, CNRI
hereby grants Licensee a nonexclusive, royalty-free, world-wide
license to reproduce, analyze, test, perform and/or display publicly,
prepare derivative works, distribute, and otherwise use Python 1.6.1
alone or in any derivative version, provided, however, that CNRI's
License Agreement and CNRI's notice of copyright, i.e., "Copyright (c)
1995-2001 Corporation for National Research Initiatives; All Rights
Reserved" are retained in Python 1.6.1 alone or in any derivative
version prepared by Licensee.  Alternately, in lieu of CNRI's License
Agreement, Licensee may substitute the following text (omitting the
quotes): "Python 1.6.1 is made available subject to the terms and
conditions in CNRI's License Agreement.  This Agreement together with
Python 1.6.1 may be located on the internet using the following
unique, persistent identifier (known as a handle): 1895.22/1013.  This
Agreement may also be obtained from a proxy server on the internet
using the following URL: http://hdl.handle.net/1895.22/1013".

3. In the event Licensee prepares a derivative work that is based on
or incorporates Python 1.6.1 or any part thereof, and wants to make
the derivative work available to others as provided herein, then
Licensee hereby agrees to include in any such work a brief summary of
the changes made to Python 1.6.1.

4. CNRI is making Python 1.6.1 available to Licensee on an "AS IS"
basis.  CNRI MAKES NO REPRESENTATIONS OR WARRANTIES, EXPRESS OR
IMPLIED.  BY WAY OF EXAMPLE, BUT NOT LIMITATION, CNRI MAKES NO AND
DISCLAIMS ANY REPRESENTATION OR WARRANTY OF MERCHANTABILITY OR FITNESS
FOR ANY PARTICULAR PURPOSE OR THAT THE USE OF PYTHON 1.6.1 WILL NOT
INFRINGE ANY THIRD PARTY RIGHTS.

5. CNRI SHALL NOT BE LIABLE TO LICENSEE OR ANY OTHER USERS OF PYTHON
1.6.1 FOR ANY INCIDENTAL, SPECIAL, OR CONSEQUENTIAL DAMAGES OR LOSS AS
A RESULT OF MODIFYING, DISTRIBUTING, OR OTHERWISE USING PYTHON 1.6.1,
OR ANY DERIVATIVE THEREOF, EVEN IF ADVISED OF THE POSSIBILITY THEREOF.

6. This License Agreement will automatically terminate upon a material
breach of its terms and conditions.

7. This License Agreement shall be governed by the federal
intellectual property law of the United States, including without
limitation the federal copyright law, and, to the extent such
U.S. federal law does not apply, by the law of the Commonwealth of
Virginia, excluding Virginia's conflict of law provisions.
Notwithstanding the foregoing, with regard to derivative works based
on Python 1.6.1 that incorporate non-separable material that was
previously distributed under the GNU General Public License (GPL), the
law of the Commonwealth of Virginia shall govern this License
Agreement only as to issues arising under or with respect to
Paragraphs 4, 5, and 7 of this License Agreement.  Nothing in this
License Agreement shall be deemed to create any relationship of
agency, partnership, or joint venture between CNRI and Licensee.  This
License Agreement does not grant permission to use CNRI trademarks or
trade name in a trademark sense to endorse or promote products or
services of Licensee, or any third party.

8. By clicking on the "ACCEPT" button where indicated, or by copying,
installing or otherwise using Python 1.6.1, Licensee agrees to be
bound by the terms and conditions of this License Agreement.

        ACCEPT


CWI LICENSE AGREEMENT FOR PYTHON 0.9.0 THROUGH 1.2
--------------------------------------------------

Copyright (c) 1991 - 1995, Stichting Mathematisch Centrum Amsterdam,
The Netherlands.  All rights reserved.

Permission to use, copy, modify, and distribute this software and its
documentation for any purpose and without fee is hereby granted,
provided that the above copyright notice appear in all copies and that
both that copyright notice and this permission notice appear in
supporting documentation, and that the name of Stichting Mathematisch
Centrum or CWI not be used in advertising or publicity pertaining to
distribution of the software without specific, written prior
permission.

STICHTING MATHEMATISCH CENTRUM DISCLAIMS ALL WARRANTIES WITH REGARD TO
THIS SOFTWARE, INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS, IN NO EVENT SHALL STICHTING MATHEMATISCH CENTRUM BE LIABLE
FOR ANY SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT
OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

ZERO-CLAUSE BSD LICENSE FOR CODE IN THE PYTHON DOCUMENTATION
----------------------------------------------------------------------

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY
AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR
OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.
```

## pypdf (`crates/karat-doc/src/file/pdf.rs`)

Pemindai PDF di `crates/karat-doc/src/file/pdf.rs` (pengganti `frappe/utils/pdf.py:pdf_contains_js`, DEV-36) meniru
perilaku pypdf 6.21.4 yang terpasang di interpreter oracle: dekode filter stream (`pypdf/filters.py:decode_stream_data`),
batas keluaran (`pypdf/_configuration.py:Configuration`, `pypdf.errors.LimitReachedError`), normalisasi nama
(`pypdf.generic.NameObject.unnumber`), dan dekoder LZW (`pypdf/_codecs/_codecs.py:LzwCodec.decode`). Teks lisensi
pypdf 6.21.4 (BSD-3-Clause), disalin dari `pypdf-6.21.4.dist-info/licenses/LICENSE` di interpreter oracle:

```text
Copyright (c) 2006-2008, Mathieu Fenniak
Some contributions copyright (c) 2007, Ashish Kulkarni <kulkarni.ashish@gmail.com>
Some contributions copyright (c) 2014, Steve Witham <switham_github@mac-guyver.com>

All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

* Redistributions of source code must retain the above copyright notice,
this list of conditions and the following disclaimer.
* Redistributions in binary form must reproduce the above copyright notice,
this list of conditions and the following disclaimer in the documentation
and/or other materials provided with the distribution.
* The name of the author may not be used to endorse or promote products
derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE
LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```

`LzwCodec.decode` pypdf dikonversi dari `PdfSharp/Pdf.Filters/LzwDecode.cs` PDFsharp. Notice lisensi aslinya,
disalin dari komentar di `pypdf/_codecs/_codecs.py` (pypdf 6.21.4, tanpa penanda komentar `#` dan garis pemisah):

```text
Copyright (c) 2001-2024 empira Software GmbH, Troisdorf (Cologne Area),
Germany

http://docs.pdfsharp.net

MIT License

Permission is hereby granted, free of charge, to any person obtaining a
copy of this software and associated documentation files (the "Software"),
to deal in the Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, sublicense,
and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included
in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

## Werkzeug (Werkzeug 3.1.9)

Karat meniru perilaku Werkzeug 3.1.9 yang terpasang di interpreter oracle, bagian yang terlihat dari luar Frappe:

- `werkzeug/exceptions.py:HTTPException` (`get_body`, `get_response`, dan deskripsi `NotFound`, `MethodNotAllowed`,
  `RequestEntityTooLarge`, `InternalServerError`) di `crates/karat-http/src/werkzeug.rs`;
- `werkzeug/sansio/multipart.py:MultipartDecoder`, `werkzeug/formparser.py:MultiPartParser`/`FormDataParser`, dan
  `werkzeug/http.py:parse_options_header` di `crates/karat-http/src/multipart.rs`;
- `werkzeug.http.dump_cookie` dan `werkzeug.http.parse_cookie` di `crates/karat-core/src/cookies.rs` dan
  `crates/karat-core/src/request.rs`;
- `werkzeug.http.dump_options_header`, `werkzeug.http.quote_header_value`, `werkzeug.utils.redirect`, dan
  `werkzeug.utils.get_content_type` di `crates/karat-http/src/response.rs`;
- `werkzeug.urls.iri_to_uri` di `crates/karat-desk/src/www/urlparse.rs` (dan padanannya di
  `crates/karat-http/src/response.rs`);
- `werkzeug/routing/rules.py:Rule._parse_rule` dan `werkzeug/routing/matcher.py:StateMachineMatcher` untuk peta URL
  `/api` di `crates/karat-http/src/api/route.rs`.

Teks lisensi Werkzeug 3.1.9 (BSD-3-Clause), disalin dari `werkzeug-3.1.9.dist-info/licenses/LICENSE.txt` di
interpreter oracle:

```text
Copyright 2007 Pallets

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

1.  Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

2.  Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.

3.  Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## Pustaka yang perilakunya ditiru (inventaris M5 S1, K-GATE2-14, diterapkan G1)

Bagian di bawah memenuhi ADR 0006 opsi B yang diperluas (K-GATE2-14): pustaka yang perilakunya diterjemahkan dekat,
teks/pesannya ditiru, atau datanya dipakai. Inventaris disusun S1 M5 (`docs/m5/handoff-s01.md` bagian "Notice"), dan
lisensi serta versi terpasang diverifikasi G1 dari `*.dist-info` interpreter oracle (Python 3.14.8). Karat tidak
menyalin kode pustaka ini; yang ditiru adalah perilaku keluaran, format, atau teks yang terlihat dari luar.

Tidak butuh bagian tersendiri:

- mysqlclient 2.2.7 (GPL-2.0-or-later): hanya perilaku teramati (render literal, `max_allowed_packet`, escape MariaDB
  yang terdokumentasi); tidak ada kode `MySQLdb`/`_mysql` yang diterjemahkan, dan port escape mengikuti
  `frappe/database/mariadb/mysqlclient.py` (MIT) serta dokumentasi MariaDB.
- cryptography 50.0.2 (Apache-2.0 OR BSD-3-Clause): `crates/karat-auth/src/crypto.rs` mengikuti spesifikasi publik
  token Fernet; tidak ada kode yang diterjemahkan.
- Redis server 7.2 (BSD-3-Clause): pembulatan `TTL` (`db.c:ttlGenericCommand`), glob (`util.c:stringmatchlen`), dan
  teks galat `ERR value is not an integer or out of range` / `ERR invalid expire time in 'set' command` di
  `MemoryBackend` uji (`crates/karat-core/src/cache.rs`) adalah perilaku protokol yang teramati.
- filelock 4.2.12 (MIT, `filelock-4.2.12.dist-info`, "Copyright (c) 2025 Bernát Gábor and contributors"; frappe
  `pyproject.toml` `filelock~=4.2.4`): hanya semantik kunci `UnixFileLock` yang teramati (`flock`, poll 0,05 detik,
  timeout 30 detik, berkas kunci tidak di-unlink) di `crates/karat-core/src/config.rs` (S5 M5); tidak ada kode yang
  diterjemahkan. Versi dan lisensi dikoreksi G1-fix-b dari catatan lama "3.x (Unlicense)" (review G1 G1C-2, K-M5-26).
- RQ 2.6.1 (BSD-2-Clause), croniter 6.0.0 (MIT), markdown2 2.5.5 (MIT), python-dateutil 2.9.0.post0 (Apache-2.0 dan
  BSD-3-Clause) dan sqlparse 0.6.0 (BSD-3-Clause): bagian ditambahkan tahap yang mem-port-nya (S10, S11, S19, S23) lewat
  bagian "Notice" handoff masing-masing. RQ dan croniter diterapkan G2 (bagian di akhir berkas), bersama pytz 2025.2
  (daftar nama zona S15); markdown2 diterapkan G3 (S19); python-dateutil, sqlparse, dan atribusi asal Pygments 2.21.0
  (BSD-2-Clause) diterapkan G4 (S23, bagian di akhir berkas).
- `fancy-regex` (crate Rust, MIT) adalah dependency biasa (`docs/deps.md`), bukan pustaka yang perilakunya ditiru;
  perilaku `re` Python di atasnya ditiru lewat `pyre.rs` (bagian CPython).
- Kode feedback `frappe/utils/password_strength.py` yang diturunkan Frappe dari sans-serif/python-zxcvbn sudah tercakup
  notice Frappe di atas (Karat mem-port berkas Frappe itu, bukan repo sans-serif); lisensi repo sans-serif adalah MIT
  dengan pemegang hak cipta Dropbox, Inc., sama dengan zxcvbn Dropbox di bawah.

## gunicorn 23.0.0 (`crates/karat-http/src/gunicorn.rs`)

Halaman galat HTTP dan penanganan galat worker (`gunicorn/util.py:write_error`, `gunicorn/workers/base.py:Worker.handle_error`), batas header, dan tugas latar ditiru dari fork gunicorn Frappe (basis 23.0.0, commit `54b59ca`).

Teks disalin dari `gunicorn-23.0.0.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
2009-2024 (c) Benoît Chesneau <benoitc@gunicorn.org>
2009-2015 (c) Paul J. Davis <paul.joseph.davis@gmail.com>

Permission is hereby granted, free of charge, to any person
obtaining a copy of this software and associated documentation
files (the "Software"), to deal in the Software without
restriction, including without limitation the rights to use,
copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES
OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
OTHER DEALINGS IN THE SOFTWARE.
```

## nginx 1.26 (`crates/karat-http/src/nginx.rs`, `static_files.rs`, `files.rs`, `site.rs`)

Halaman 404/301/403 nginx, `try_files`, dan rewrite konfigurasi `frappe.conf` oracle ditiru (teks halaman galat verbatim). Teks dari `/usr/share/doc/nginx/copyright` di container frontend image oracle (stanza `Files: *` dan teks `BSD-2-clause`):

```text
Files: *
Copyright: Valentin V. Bartenev
 Ruslan Ermilov
 Roman Arutyunyan
 Maxim Dounin
 2011-2024, Nginx, Inc.
 2002-2021, Igor Sysoev

License: BSD-2-clause
 All rights reserved.
 .
 Redistribution and use in source and binary forms, with or without
 modification, are permitted provided that the following conditions are
 met:
 .
 1. Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
 2. Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.
 .
 THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
 IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
 TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
 PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
 OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
 SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
 LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
 DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
 THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
 (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
 OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## MarkupSafe 3.0.4 (`crates/karat-http/src/werkzeug.rs`, `crates/karat-desk/src/www/env.rs`)

`markupsafe.escape` dan `Markup` diterjemahkan dekat.

Teks disalin dari `markupsafe-3.0.4.dist-info/licenses/LICENSE.txt` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
Copyright 2010 Pallets

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

1.  Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

2.  Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.

3.  Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## PyPika 0.51.1 (`crates/karat-db/src/qb.rs`, `crates/karat-db/src/query/{engine.rs,labels.rs}`)

Render SQL, kutip identifier, dan literal mengikuti keluaran PyPika fork Frappe (`7ef6e40`). Apache-2.0: teks lisensi disertakan; paket tidak membawa berkas NOTICE.

Teks disalin dari `pypika-0.51.1.dist-info/licenses/LICENSE.txt` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "{}"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright {yyyy} {name of copyright owner}

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
```

## PyMySQL 1.1.2 (`crates/karat-desk/src/search/pyfn.rs`, `crates/karat-doc/src/delete.rs`, `listview.rs`)

`converters.escape_string` dan `escape_bool` (DEV-46) diterjemahkan dekat.

Teks disalin dari `pymysql-1.1.2.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
Copyright (c) 2010, 2013 PyMySQL contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## passlib 1.7.4 (`crates/karat-auth/src/password.rs`)

Format `$pbkdf2-sha256$`, base64 "ab64", dan `needs_update` mengikuti passlib.

Teks disalin dari `passlib-1.7.4.dist-info/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
.. -*- restructuredtext -*-

=====================
Copyrights & Licenses
=====================

Credits
=======
Passlib is primarily developed by Eli Collins.

Special thanks to Darin Gordon for testing and
feedback on the :mod:`passlib.totp` module.

License for Passlib
===================
Passlib is (c) `Assurance Technologies <http://www.assurancetechnologies.com>`_,
and is released under the `BSD license <http://www.opensource.org/licenses/bsd-license.php>`_::

    Passlib
    Copyright (c) 2008-2020 Assurance Technologies, LLC.
    All rights reserved.

    Redistribution and use in source and binary forms, with or without
    modification, are permitted provided that the following conditions are
    met:

    * Redistributions of source code must retain the above copyright
      notice, this list of conditions and the following disclaimer.

    * Redistributions in binary form must reproduce the above copyright
      notice, this list of conditions and the following disclaimer in the
      documentation and/or other materials provided with the distribution.

    * Neither the name of Assurance Technologies, nor the names of the
      contributors may be used to endorse or promote products derived
      from this software without specific prior written permission.

    THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
    "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
    LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
    A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
    OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
    SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
    LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
    DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
    THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
    (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
    OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Licenses for incorporated software
==================================
Passlib contains some code derived from the following sources:

MD5-Crypt
---------
The source file ``passlib/handlers/md5_crypt.py`` contains code derived from the original
`FreeBSD md5-crypt implementation <http://www.freebsd.org/cgi/cvsweb.cgi/~checkout~/src/lib/libcrypt/crypt.c?rev=1.2>`_,
which is available under the following license::

    "THE BEER-WARE LICENSE" (Revision 42):
    <phk@login.dknet.dk> wrote this file.  As long as you retain this notice you
    can do whatever you want with this stuff. If we meet some day, and you think
    this stuff is worth it, you can buy me a beer in return.   Poul-Henning Kamp

    converted to python May 2008
    by Eli Collins

DES
---
The source file ``passlib/crypto/des.py`` contains code derived from
`UnixCrypt.java <http://www.dynamic.net.au/christos/crypt/UnixCrypt2.txt>`_,
a pure-java implementation of the historic unix-crypt password hash algorithm.
It is available under the following license::

    UnixCrypt.java 0.9 96/11/25
    Copyright (c) 1996 Aki Yoshida. All rights reserved.
    Permission to use, copy, modify and distribute this software
    for non-commercial or commercial purposes and without fee is
    hereby granted provided that this copyright notice appears in
    all copies.

    modified April 2001
    by Iris Van den Broeke, Daniel Deville

    modified Aug 2005
    by Greg Wilkins (gregw)

    converted to python Jun 2009
    by Eli Collins

jBCrypt
-------
The source file ``passlib/crypto/_blowfish/base.py`` contains code derived
from `jBcrypt 0.2 <http://www.mindrot.org/projects/jBCrypt/>`_, a Java
implementation of the BCrypt password hash algorithm. It is available under
a BSD/ISC license::

    Copyright (c) 2006 Damien Miller <djm@mindrot.org>

    Permission to use, copy, modify, and distribute this software for any
    purpose with or without fee is hereby granted, provided that the above
    copyright notice and this permission notice appear in all copies.

    THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
    WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
    MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
    ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
    WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
    ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTUOUS ACTION, ARISING OUT OF
    OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

Wordsets
--------
The EFF wordsets in ``passlib/_data/wordsets`` are (c) 2016 the Electronic Freedom Foundation.
They were downloaded from `<https://www.eff.org/deeplinks/2016/07/new-wordlists-random-passphrases>`_,
and are released under the `Creative Commons License <https://www.eff.org/copyright>`_.
```

## pydantic 2.12.5 dan pydantic-core 2.41.5 (`crates/karat-http/src/registry.rs`, `crates/karat-desk/src/{handler,client,client_write}.rs`)

Mode lax `transform_parameter_types` dan teks pesan validasi ditiru.

Teks disalin dari `pydantic-2.12.5.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
The MIT License (MIT)

Copyright (c) 2017 to present Pydantic Services Inc. and individual contributors.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Teks disalin dari `pydantic_core-2.41.5.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
The MIT License (MIT)

Copyright (c) 2022 Samuel Colvin

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## orjson 3.11.9 (`crates/karat-core/src/json*`, `crates/karat-doc/src/serialize.rs`, `crates/karat-http/src/response.rs`)

Bentuk float, batas kedalaman 1024, dan opsi `OPT_*` ditiru. orjson berlisensi Apache-2.0 OR MIT (bagian MPL-2.0 hanya untuk kode pihak ketiga yang dibundel paket dan tidak ditiru); Karat memilih MIT.

Teks disalin dari `orjson-3.11.9.dist-info/licenses/LICENSE-MIT` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

## Babel 2.18.0 dan data Unicode CLDR (`crates/karat-doc/src/format.rs`, `crates/karat-desk/src/search/translate.rs`)

Pola tanggal/waktu `babel/dates.py` (`format_date`, `format_time`) diterjemahkan dekat; pola locale `en` yang disalin berasal dari data CLDR yang dibundel Babel.

Teks disalin dari `babel-2.18.0.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
Copyright (c) 2013-2026 by the Babel Team, see AUTHORS for more information.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

 1. Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
 2. Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in
    the documentation and/or other materials provided with the
    distribution.
 3. Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived
    from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

Data CLDR, dari `babel/locale-data/LICENSE.unicode` di image yang sama:

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 2004-2025 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.

SPDX-License-Identifier: Unicode-3.0
```

## Jinja2 3.1.6 (`crates/karat-desk/src/www/env.rs`, `crates/karat-desk/src/misc/desk_page.rs`)

Perilaku filter dan `escape` ditiru di atas minijinja (crate Apache-2.0, tercatat di `docs/deps.md`).

Teks disalin dari `jinja2-3.1.6.dist-info/licenses/LICENSE.txt` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
Copyright 2007 Pallets

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

1.  Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

2.  Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.

3.  Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## Pillow 13.0.0 (`crates/karat-doc/src/file/{image,ops,store}.rs`)

Perilaku EXIF, thumbnail, dan optimize (ukuran/orientasi) ditiru; byte keluaran berbeda (DEV-35). Teks disalin dari `pillow-13.0.0.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5); bagian PIL/Pillow dari berkas lisensi (lisensi pustaka yang dibundel wheel tidak relevan karena tidak ditiru).

```text
The Python Imaging Library (PIL) is

    Copyright © 1997-2011 by Secret Labs AB
    Copyright © 1995-2011 by Fredrik Lundh and contributors

Pillow is the friendly PIL fork. It is

    Copyright © 2010 by Jeffrey 'Alex' Clark and contributors

Like PIL, Pillow is licensed under the open source MIT-CMU License:

By obtaining, using, and/or copying this software and/or its associated
documentation, you agree that you have read, understood, and will comply
with the following terms and conditions:

Permission to use, copy, modify and distribute this software and its
documentation for any purpose and without fee is hereby granted,
provided that the above copyright notice appears in all copies, and that
both that copyright notice and this permission notice appear in supporting
documentation, and that the name of Secret Labs AB or the author not be
used in advertising or publicity pertaining to distribution of the software
without specific, written prior permission.

SECRET LABS AB AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS
SOFTWARE, INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS.
IN NO EVENT SHALL SECRET LABS AB OR THE AUTHOR BE LIABLE FOR ANY SPECIAL,
INDIRECT OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE
OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.
```

## filetype 1.2.0 (`crates/karat-doc/src/file/content.rs`)

`filetype.guess` dan tabel signature diterjemahkan dekat.

Teks disalin dari `filetype-1.2.0.dist-info/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
The MIT License (MIT)

Copyright (c) 2016 Tomás Aparicio

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## redis-py 7.1.1 (`crates/karat-db/src/cache/backend.rs`, `crates/karat-core/src/cache.rs`)

Perilaku sambung ulang, `can_read`, timeout, dan perintah mentah (`set(nx=True, ex=)`, `incrby`, `ttl`, `expire`, `get`) ditiru dari perilaku teramati; tidak ada kode yang diterjemahkan.

Teks disalin dari `redis-7.1.1.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
MIT License

Copyright (c) 2022-2023, Redis, inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## sql-metadata 3.0.1 (`crates/karat-desk/data/sql_metadata_keywords.tsv`, `crates/karat-desk/src/reportview.rs`)

Daftar kata kunci dan perilaku tokenizer dipakai sebagai data.

Teks disalin dari `sql_metadata-3.0.1.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
MIT License

Copyright (c) 2017 Maciej Brencz

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## moment-timezone (`crates/karat-desk/data/momentjs.json`)

Data zona waktu yang dibangkitkan `gen_momentjs.py` lewat `frappe/utils/momentjs.py` berasal dari moment-timezone (data IANA tz domain publik). Teks dari `apps/frappe/node_modules/moment-timezone/LICENSE` di image oracle:

```text
The MIT License (MIT)

Copyright (c) JS Foundation and other contributors

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## zxcvbn-python 4.5.0 (`crates/karat-zxcvbn`, S6 M5)

Algoritma pencocokan, skor, estimasi waktu, dan feedback di-port dari zxcvbn-python (paritas vektor emas dan property).

Teks disalin dari `zxcvbn-4.5.0.dist-info/LICENSE.txt` di image oracle `karat-oracle:v16.63.1` (container sandbox `--rm --network none`, G1 M5):

```text
MIT License

Copyright (c) 2016 Daniel Wolf

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## zxcvbn Dropbox (`crates/karat-zxcvbn/data/*.json`, S6 M5)

Asal algoritma dan daftar frekuensi/graf keyboard; data di `crates/karat-zxcvbn/data/` dibangkitkan dari salinan Python-nya. Wheel zxcvbn-python tidak menyertakan berkas ini; teks diambil G1 dari `https://raw.githubusercontent.com/dropbox/zxcvbn/master/LICENSE.txt` (14 Des 2026):

```text
Copyright (c) 2012-2016 Dan Wheeler and Dropbox, Inc.

Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

Atribusi sumber data `crates/karat-zxcvbn/data/frequency_lists.json` (diperiksa G1 M5 14 Des 2026; `LICENSE.txt` repo
Dropbox di atas hanya memuat lisensi MIT kode, tanpa ketentuan data). README Dropbox zxcvbn bagian "Acknowledgments"
dan pembukaannya menyebut asal daftar yang sama dengan salinan Python-nya (`zxcvbn/frequency_lists.py` zxcvbn-python
4.5.0):

- daftar frekuensi kata bahasa Inggris di televisi dan film (2006), dibangun para kontributor Wiktionary
  (`http://en.wiktionary.org/wiki/Wiktionary:Frequency_lists`); teks Wiktionary tersedia di bawah lisensi Creative
  Commons Attribution-ShareAlike (catatan kaki halaman sumber `Wiktionary:Frequency_lists/TV/2006/1-1000`);
- korpus password yang dirilis Mark Burnett (README Dropbox: "Mark Burnett for releasing his 10M password corpus and
  for his 2005 book" *Perfect Passwords*);
- nama depan dan nama keluarga umum dari data sensus Amerika Serikat;
- daftar frekuensi kata Wikipedia bahasa Inggris (`data/english_wikipedia.txt` repo Dropbox; teks Wikipedia juga
  tersedia di bawah lisensi Creative Commons Attribution-ShareAlike).

Perubahan oleh Karat: daftar diubah dari modul Python zxcvbn-python ke JSON berperingkat (urutan dan isi tetap; cek
`crates/karat-zxcvbn/data/SHA256SUMS`). Status lisensi data (folder `crates/karat-zxcvbn/data/` berlisensi terpisah
dengan atribusi, kode tetap MIT) diusulkan ORCH dan dibawa ke user di G2 (K-M5-18, `docs/m5/decisions.md`). Berkas
keterangan per berkas data (asal dan klasifikasi lisensi usulan itu, tanpa memutuskan) ada di
`crates/karat-zxcvbn/data/README.md` (G1-fix M5).

## RQ 2.6.1 (`crates/karat-jobs/src/queue.rs`, `worker.rs`, `lua/*.lua`, M5 S10)

Perilaku antrean, registri job (started/finished/failed), TTL, dan teks status yang terlihat dari luar ditiru
(`Queue.enqueue_call`/`push_job_id`, `dequeue_any`, teks `exc_info` "Moved to FailedJobRegistry, due to
AbandonedJobError"); tidak ada kode RQ yang disalin. Teks disalin dari `rq-2.6.1.dist-info/licenses/LICENSE` di image
oracle `karat-oracle:v16.63.1` (`License-Expression: BSD-2-Clause`; diperiksa ulang G2 M5):

```text
Copyright 2012 Vincent Driessen. All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

   1. Redistributions of source code must retain the above copyright notice,
      this list of conditions and the following disclaimer.

   2. Redistributions in binary form must reproduce the above copyright notice,
      this list of conditions and the following disclaimer in the documentation
      and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY VINCENT DRIESSEN ``AS IS'' AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT
SHALL VINCENT DRIESSEN OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE
OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

The views and conclusions contained in the software and documentation are those
of the authors and should not be interpreted as representing official policies,
either expressed or implied, of Vincent Driessen.
```

## croniter 6.0.0 (`crates/karat-jobs/src/cron.rs`, M5 S11)

Ekspresi cron 5/6/7 kolom dan perhitungan jadwal berikutnya diterjemahkan dekat dari croniter 6.0.0; korpus emas
`crates/karat-jobs/tests/data/croniter.v6.0.0.json` dibangkitkan dari pustaka yang terpasang di image oracle. Teks
disalin dari `croniter-6.0.0.dist-info/LICENSE` di image oracle `karat-oracle:v16.63.1` (`License: MIT License`;
diperiksa ulang G2 M5):

```text
Copyright (C) 2010-2012 Matsumoto Taichi

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## pytz 2025.2 (`crates/karat-desk/data/common_timezones.txt`, M5 S15)

Hanya daftar nama `pytz.common_timezones` (433 nama zona, berasal dari basis data zona IANA yang berdomain publik)
yang disalin, untuk `frappe.core.doctype.user.user.get_timezones`; tidak ada kode pytz. Teks dari
`pytz-2025.2.dist-info/LICENSE.txt` di image oracle `karat-oracle:v16.63.1` (MIT); alamat email di baris copyright
asli tidak disalin ke repo (K-M5-2):

```text
Copyright (c) 2003-2019 Stuart Bishop

Permission is hereby granted, free of charge, to any person obtaining a
copy of this software and associated documentation files (the "Software"),
to deal in the Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, sublicense,
and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

## markdown2 2.5.5 (`crates/karat-core/src/markdown/`)

Subset konversi Markdown di `crates/karat-core/src/markdown/` (paragraf, hard break, judul ATX dengan `header-ids`,
daftar rapat, code span, escape `&`, dan emphasis `GFMItalicAndBoldProcessor`) diterjemahkan dari `markdown2.py`
2.5.5 dengan extras yang dipakai `frappe/utils/data.py:md_to_html`, versi yang terpasang di interpreter oracle;
korpus emas `crates/karat-core/tests/data/markdown2_corpus.jsonl` adalah keluaran markdown2 itu atas masukan uji
(`oracle/scripts/gen_markdown2_corpus.py`). Tidak ada berkas sumber markdown2 yang disalin. Teks lisensi, disalin
dari `markdown2-2.5.5.dist-info/LICENSE.txt` di interpreter oracle (bagian yang berlaku untuk paket sumber; diperiksa
ulang G3 M5 di image `karat-oracle:v16.63.1`):

```text
This implementation of Markdown is licensed under the MIT License:

    The MIT License

    Copyright (c) 2012 Trent Mick
    Copyright (c) 2010 ActiveState Software Inc.

    Permission is hereby granted, free of charge, to any person obtaining a
    copy of this software and associated documentation files (the
    "Software"), to deal in the Software without restriction, including
    without limitation the rights to use, copy, modify, merge, publish,
    distribute, sublicense, and/or sell copies of the Software, and to permit
    persons to whom the Software is furnished to do so, subject to the
    following conditions:

    The above copyright notice and this permission notice shall be included
    in all copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
    OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
    MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
    NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
    DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
    OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
    USE OR OTHER DEALINGS IN THE SOFTWARE.
```

Sisa berkas `LICENSE.txt` hanya menyebut berkas repositori subversion markdown2 (perf/test) yang tidak ada di paket
sumber dan tidak dipakai Karat. Tidak ada dependency Cargo baru.

## python-dateutil 2.9.0.post0 (`crates/karat-core/src/dateutil/`, M5 S23)

`dateutil.parser.parse` (`dateutil/parser/_parser.py`: `_timelex.split`, `parser._parse`, `_ymd.resolve_ymd`,
`_build_naive`, `_build_tzaware`, `_parse_hms`, `_parse_min_sec`, `_assign_hms`, `_could_be_tzname`, `parserinfo`)
yang dipanggil `frappe/utils/data.py:getdate`/`get_datetime` ditulis ulang dalam Rust di `crates/karat-core/src/dateutil/`
(U3, K-M5-39); korpus emas dibangkitkan dari interpreter oracle. Ringkasan perubahan (Apache License 2.0 butir 4b):
parser ditulis ulang dalam Rust, hanya keluaran dan teks galat yang terlihat dari luar yang dipertahankan; tidak ada
berkas sumber dateutil yang disalin. Teks dari `python_dateutil-2.9.0.post0.dist-info/LICENSE` di image oracle
`karat-oracle:v16.63.1` (lisensi ganda Apache-2.0 dan BSD-3-Clause); alamat email di baris copyright asli tidak disalin
ke repo (K-M5-2):

```text
Copyright 2017- Paul Ganssle
Copyright 2017- dateutil contributors (see AUTHORS file)

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.

The above license applies to all contributions after 2017-12-01, as well as
all contributions that have been re-licensed (see AUTHORS file for the list of
contributors who have re-licensed their code).
--------------------------------------------------------------------------------
dateutil - Extensions to the standard Python datetime module.

Copyright (c) 2003-2011 - Gustavo Niemeyer
Copyright (c) 2012-2014 - Tomi Pieviläinen
Copyright (c) 2014-2016 - Yaron de Leeuw
Copyright (c) 2015-     - Paul Ganssle
Copyright (c) 2015-     - dateutil contributors (see AUTHORS file)

All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

    * Redistributions of source code must retain the above copyright notice,
      this list of conditions and the following disclaimer.
    * Redistributions in binary form must reproduce the above copyright notice,
      this list of conditions and the following disclaimer in the documentation
      and/or other materials provided with the distribution.
    * Neither the name of the copyright holder nor the names of its
      contributors may be used to endorse or promote products derived from
      this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

The above BSD License Applies to all code, even that also covered by Apache 2.0.
```

## sqlparse 0.6.0 (`crates/karat-core/src/sqlparse.rs`, M5 S23)

`sqlparse.format(sql, strip_comments=True, keyword_case="lower")` yang dipanggil `frappe/utils/data.py:_sanitize_column`
(nama field kondisi Document Naming Rule lewat `get_filter`) ditulis ulang dalam Rust di
`crates/karat-core/src/sqlparse.rs`: lexer (`keywords.py:SQL_REGEX`, `KEYWORDS*`, `lexer.py:Lexer.get_tokens`),
`engine/statement_splitter.py`, `engine/grouping.py:group`, dan filter (`filters/others.py:StripCommentsFilter`,
`filters/tokens.py:KeywordCaseFilter`, `filters/output.py`). Tidak ada berkas sumber sqlparse yang disalin; pola
`SQL_REGEX` ditulis tangan per pola dan kamus kata kunci diturunkan dari `keywords.py`. Teks dari `sqlparse-0.6.0.dist-info/licenses/LICENSE` di image oracle
`karat-oracle:v16.63.1` (BSD-3-Clause); alamat email di baris copyright asli tidak disalin ke repo (K-M5-2):

```text
Copyright (c) 2016, Andi Albrecht
All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

    * Redistributions of source code must retain the above copyright notice,
      this list of conditions and the following disclaimer.
    * Redistributions in binary form must reproduce the above copyright notice,
      this list of conditions and the following disclaimer in the documentation
      and/or other materials provided with the distribution.
    * Neither the name of the authors nor the names of its contributors may be
      used to endorse or promote products derived from this software without
      specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## Pygments 2.21.0 (atribusi asal lexer sqlparse, M5 S23)

Berkas `AUTHORS` sqlparse menyatakan lexer dan mekanisme filternya berasal dari Pygments. Karat tidak memakai atau
menyalin kode Pygments; bagian ini atribusi asal untuk port sqlparse di atas. Teks dari
`pygments-2.21.0.dist-info/licenses/LICENSE` di image oracle `karat-oracle:v16.63.1` (BSD-2-Clause):

```text
Copyright (c) 2006-2022 by the respective authors (see AUTHORS file).
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

* Redistributions of source code must retain the above copyright
  notice, this list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright
  notice, this list of conditions and the following disclaimer in the
  documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
