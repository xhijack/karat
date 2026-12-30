# Third-party notices

Karat ports behaviour from the Frappe Framework. License text of Frappe, copied from `reference/frappe/LICENSE` at the
tag in UPSTREAM.md:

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

## Vendored Frappe data (`crates/karat-upstream/data/`)

The crate `karat-upstream` contains byte-for-byte copies of files of the Python package `frappe/` from the tag in
UPSTREAM.md (JSON, text, CSV, HTML, SQL, Markdown, Python, JavaScript, CSS, XML, and 20 named `public/` files:
`web_template.js` and 19 SVG icons; list and sha256 in `data/MANIFEST.sha256`) and embeds them in the `karat` binary.
Copyright Frappe Technologies Pvt. Ltd. and Contributors, MIT license above (`data/LICENSE`). The `.py` files are only
read as text. Files whose header names another license are not copied (`scripts/vendor-upstream.sh`, `EXCLUDE`).

The initial data of a new site also comes from Frappe, with the same copyright and MIT license:
`crates/karat-cli/src/install/seed.json` (embedded in the `karat` binary) and `fixtures/newsite-v16.63.1/schema.sql`
(used only by tests), both generated from a site made with `bench new-site` at the tag in UPSTREAM.md.

`frappe/utils/identicon.py` is derived from Identicons (https://github.com/evuez/identicons, named in Frappe's
`attributions.md`): MIT License, (C) 2015, with the same MIT license terms as the text above.

## HTML sanitization allowlist (`crates/karat-core/src/html/allowlist.rs`)

The lists of tags, attributes, and SVG attributes are copied from `frappe/utils/html_utils.py` (Frappe, MIT license
above), which names `html5lib/sanitizer.py` as its source. License text of html5lib 1.1, copied from
`html5lib-1.1.dist-info/LICENSE` in the oracle interpreter:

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

The list of CSS properties (`STYLES`) comes from `bleach_allowlist.all_styles` (bleach-allowlist 1.0.3, used by upstream
`sanitize_html`). The wheel in the oracle does not carry a license file (metadata: "BSD License"); the text below is
copied from `LICENSE` in the upstream repository https://github.com/yourcelf/bleach-allowlist:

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

The HTML5 entity table (`crates/karat-core/src/html/entities.tsv`) and the `str.isprintable()` ranges
(`crates/karat-core/src/pyrepr.rs`) are data generated from the Python 3.14 interpreter of the oracle
(`html.entities.html5`, Unicode 16.0.0 database); both are facts of the WHATWG/Unicode standards, not copied code. The
table from file extension to MIME type (`crates/karat-doc/src/file/py_mimetypes.json`) is also data, generated
(`scripts/gen-mimetypes.sh`, `crates/karat-doc/src/file/gen_py_mimetypes.py`) from the state of the `mimetypes` module
of Python 3.14.8 in the oracle container after it has read `/etc/mime.types` of the oracle image (`suffix_map`,
`encodings_map`, `types_map`, `common_types`): the extension mapping of the IANA/distribution registry, not copied code
(review G4 D-8); the `mimetypes` algorithm, which replicates the behaviour of CPython, is covered by the CPython section
below.
Behaviour ports of code of third-party libraries other than Frappe are listed in the sections below, according to
[ADR 0006](docs/adr/0006-notice-port-perilaku-pihak-ketiga.md) (option B, accepted at Gate 2, 13 December 2026). That
code is rewritten in Rust with names and a structure that follow the original; no third-party source file is copied into
this repository.

## BeautifulSoup4 (`crates/karat-core/src/html/soup.rs`)

The HTML parser and serializer `soup` in `crates/karat-core/src/html/soup.rs` (moved from
`crates/karat-desk/src/www/env.rs` by S19 M5, `b77768f`; used by the renderer `www/env.rs` and by
`soup.find_all(class_="mention")` in `crates/karat-doc/src/collab/mentions.rs`) replicates the behaviour of
BeautifulSoup 4.13.5 with the builder `html.parser` (`bs4/builder/_htmlparser.py:BeautifulSoupHTMLParser`,
`bs4/__init__.py:BeautifulSoup` `endData`/`handle_endtag`, `bs4/element.py:Tag.decode` and `Tag._event_stream` with the
formatter `minimal`), the version installed in the oracle interpreter. License text of BeautifulSoup 4.13.5, copied from
`beautifulsoup4-4.13.5.dist-info/licenses/LICENSE` in the oracle interpreter:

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

Karat replicates behaviour of the CPython 3.14 standard library that is visible from outside Frappe, in the version of
the oracle interpreter (Python 3.14.8):

- `html/parser.py:HTMLParser` (`convert_charrefs=False`, `goahead`, `CDATA_CONTENT_ELEMENTS`, `RCDATA_CONTENT_ELEMENTS`)
  in `crates/karat-core/src/html/soup.rs`, underneath the BeautifulSoup port;
- `csv.writer` (`Modules/_csv.c`: `csv_writerow`, `join_append_data`, the `quoting` values) in
  `crates/karat-desk/src/export.rs`;
- `mimetypes` (`MimeTypes.guess_type` and the tables `suffix_map`, `encodings_map`, `types_map`, `common_types`) in
  `crates/karat-doc/src/file/mime.rs` and the data `crates/karat-doc/src/file/py_mimetypes.json`;
- other CPython behaviour ports named in ADR 0006: `urllib.parse` (`crates/karat-desk/src/www/urlparse.rs`),
  `Modules/_json.c` (`crates/karat-core/src/html/json_py.rs`), `base64` (`crates/karat-auth/src/b64.rs`), `uuid.uuid7`
  (`crates/karat-doc/src/naming/uuid.rs`), `repr`/`str` (`crates/karat-db/src/query/py.rs`), and
  `xml/etree/ElementTree.py:_serialize_xml` (`crates/karat-desk/src/boot/custom_icon.rs`).
- additions from the M5 inventory (S1, S6, S8; applied by G1): `email.utils.getaddresses`/`email._parseaddr`
  (`crates/karat-doc/src/validators.rs`), `zipfile` (`crates/karat-doc/src/file/zip.rs`), `textwrap.dedent` and
  `html.escape` (`crates/karat-http/src/gunicorn.rs`), `unicodedata` (`crates/karat-core/src/pystr.rs`), float repr
  (`crates/karat-doc/src/pyval.rs`), `str.format` (`crates/karat-doc/src/{lifecycle,validate}.rs`), half-to-even
  `round(int, -6)`, floor `divmod`, and the `str.join` text `sequence item N: expected str instance`
  (`crates/karat-http/src/{rate_limit,rate_limiter}.rs`), the `TypeError` text of the argument binding
  `ceval.c:too_many_positional` (`crates/karat-http/src/registry.rs`), `decimal` (default context prec 28,
  `ROUND_HALF_EVEN`) and `float.__repr__`/`json.dumps` (`crates/karat-zxcvbn/src/{decimal,pyval}.rs`), and the
  `str.isdecimal`/`str.isspace` tables of CPython 3.14 (Unicode 16.0.0 data, Unicode License v3) in
  `crates/karat-zxcvbn/data/unicode.json` and the casing tables of `str.islower`/`str.isupper`/`str.lower`
  (`Objects/unicodectype.c`, `Objects/unicodeobject.c:handle_capital_sigma`; Unicode 16.0.0 data, Unicode License v3) in
  `crates/karat-zxcvbn/data/unicode_case.json` (G1-fix M5, G1D-1).
- additions of M5 wave 2 (applied by G2, K-M5-27): the ranges of the predicates
  `str.isalpha`/`str.isdecimal`/`str.isdigit`/`str.isnumeric` of CPython 3.14.8 (Unicode 16.0.0 data, Unicode License
  v3) in `crates/karat-core/data/unicode_tables.rs` (S13), and the table `CASEFOLD_SPECIAL` of
  `str.casefold()`/`str.lower()` results of CPython 3.14.8 (Unicode 16.0.0 data, Unicode License v3) in
  `crates/karat-desk/src/user_admin/permission_manager.rs` (S15).
- additions of M5 wave 4 (applied by G4): `re/_parser.py` (`Tokenizer`, `parse`, `_parse_sub`, `_parse`, `_escape`,
  `_class_escape`, `parse_template`, `SubPattern.getwidth`, `fix_flags`, the `PatternError` texts),
  `re/_compiler.py:_compile` (the look-behind check), and `re/_constants.py` (`MAXREPEAT`, `MAXGROUPS`) in
  `crates/karat-core/src/pyre.rs` (S23); `datetime.date/time/datetime.fromisoformat` (`Modules/_datetimemodule.c`) in
  `crates/karat-core/src/dateutil/iso.rs` (S23); the `int()` limit of 4,300 digits
  (`sys.int_info.default_max_str_digits`, `Objects/longobject.c`, `ValueError` text
  "Exceeds the limit (4300 digits) for integer string conversion") in `crates/karat-core/src/pystr.rs`
  (`PY_INT_MAX_STR_DIGITS`, G3-fix-j G3A-1).
- additions of M5 wave 5 (G4-fix-j K-M5-68 (2); checked by ORCH after the rehearsal, K-M5-82 h): the IGNORECASE case
  folding of `re/_compiler.py` (`_compile` with `_sre.unicode_iscased`/`_sre.unicode_tolower`, `_optimize_charset`,
  `RANGE_UNI_IGNORE`) in `crates/karat-core/src/pyre.rs`, with the generated table `crates/karat-core/src/pyre_case.rs`
  (`oracle/scripts/gen_redirect_regex_corpus.py case-table`, run in the oracle image): the pairs of
  `_sre.unicode_tolower` and `_PyUnicode_ToUppercase` (`Objects/unicodectype.c`) of CPython 3.14.8 and a copy of the
  table `re/_casefix.py:_EXTRA_CASES` (a CPython file generated by `Tools/build/generate_re_casefix.py`). Both are
  Unicode 16.0.0 data (Unicode License v3; its license text is the same as the one copied in the Babel section below).
  The repetition semantics of `sre` (`MAX_UNTIL`/`MIN_UNTIL`), `re.match`/`re.sub` including `must_advance` after an
  empty match, and `_MAXCACHE` (`re/__init__.py`) are rewritten in `crates/karat-core/src/pyre_regex.rs` on top of
  `fancy-regex` (MIT, `docs/deps.md`), without code of `Modules/_sre`.
- additions of M5 wave 5b (G4-fix-j K-M5-85, checked by S26b): the charset prefix of `re/_compiler.py:_compile_info`
  (`_get_charset_prefix`, `_compile_charset`) and the prefix factoring of `re/_parser.py:_parse_sub` (the quirk of
  global vs local flags, answered with D-4) in
  `crates/karat-core/src/pyre.rs:leading_charset_quirk`/`charset_type_mismatch`; the semantics of
  `Modules/_sre/sre_lib.h` `SRE_OP_MAX_UNTIL`/`SRE_OP_MIN_UNTIL` (mandatory iterations without the `last_ptr` check) and
  `SRE_OP_POSSESSIVE_REPEAT` in `pyre.rs` (`Emit::check_empty_mandatory`, possessive per iteration). Only the behaviour
  is rewritten; no C or Python code is copied.
- additions of M6 wave 4 (S11a): the package `email` (`header.py:Header.encode`, `_ValueFormatter`, `decode_header`;
  `quoprimime.py`, `base64mime.py`, `generator.py`, `_header_value_parser.py`/`policy.py` for parsed headers,
  `utils.py:formataddr`, `parseaddr`), `email.utils.parseaddr(strict=True)` (`_pre_parse_validation`), and
  `quopri`/`binascii.b2a_qp` in `crates/karat-email/src/{header,mime,builder}.rs` and a hunk of
  `crates/karat-doc/src/validators.rs`.

Summary of changes (PSF License Version 2 item 3): the behaviour above is rewritten in Rust; only the output, the order,
and the error texts that are visible from outside are kept, and no C or Python code of CPython is included. The data
tables named above (e.g. `pyre_case.rs`) are output of CPython 3.14.8 over Unicode data, not code. That data (Unicode
Character Database 16.0.0) is licensed under the Unicode License v3. Its permission text is identical to the copy in the
Babel section below; only the copyright line differs: `Copyright © 1991-2026 Unicode, Inc.` for the UCD, not the
`2004-2025` of the CLDR data (compared by S1 M6, 22 Dec 2026, with `LICENSE-UNICODE` of the crates `unicode-ident`,
`unicode-normalization`, and `unicode-properties`; the end year follows the newest copy). License text of Python 3.14.8,
copied from `/usr/local/lib/python3.14/LICENSE.txt` in the oracle backend container:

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

The PDF scanner in `crates/karat-doc/src/file/pdf.rs` (replacement for `frappe/utils/pdf.py:pdf_contains_js`, DEV-36)
replicates the behaviour of pypdf 6.21.4 as installed in the oracle interpreter: decoding of stream filters
(`pypdf/filters.py:decode_stream_data`), output limits (`pypdf/_configuration.py:Configuration`,
`pypdf.errors.LimitReachedError`), name normalization (`pypdf.generic.NameObject.unnumber`), and the LZW decoder
(`pypdf/_codecs/_codecs.py:LzwCodec.decode`). License text of pypdf 6.21.4 (BSD-3-Clause), copied from
`pypdf-6.21.4.dist-info/licenses/LICENSE` in the oracle interpreter:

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

`LzwCodec.decode` of pypdf was converted from `PdfSharp/Pdf.Filters/LzwDecode.cs` of PDFsharp. Its original license
notice, copied from the comment in `pypdf/_codecs/_codecs.py` (pypdf 6.21.4, without the comment marker `#` and the
separator lines):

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

Karat replicates the behaviour of Werkzeug 3.1.9 as installed in the oracle interpreter, the part that is visible from
outside Frappe:

- `werkzeug/exceptions.py:HTTPException` (`get_body`, `get_response`, and the descriptions of `NotFound`,
  `MethodNotAllowed`, `RequestEntityTooLarge`, `InternalServerError`) in `crates/karat-http/src/werkzeug.rs`;
- `werkzeug/sansio/multipart.py:MultipartDecoder`, `werkzeug/formparser.py:MultiPartParser`/`FormDataParser`, and
  `werkzeug/http.py:parse_options_header` in `crates/karat-http/src/multipart.rs`;
- `werkzeug.http.dump_cookie` and `werkzeug.http.parse_cookie` in `crates/karat-core/src/cookies.rs` and
  `crates/karat-core/src/request.rs`;
- `werkzeug.http.dump_options_header`, `werkzeug.http.quote_header_value`, `werkzeug.utils.redirect`, and
  `werkzeug.utils.get_content_type` in `crates/karat-http/src/response.rs`;
- `werkzeug.urls.iri_to_uri` in `crates/karat-desk/src/www/urlparse.rs` (and its counterpart in
  `crates/karat-http/src/response.rs`);
- `werkzeug/routing/rules.py:Rule._parse_rule` and `werkzeug/routing/matcher.py:StateMachineMatcher` for the URL map of
  `/api` in `crates/karat-http/src/api/route.rs`.

License text of Werkzeug 3.1.9 (BSD-3-Clause), copied from `werkzeug-3.1.9.dist-info/licenses/LICENSE.txt` in the oracle
interpreter:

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

## Libraries whose behaviour is replicated (M5 S1 inventory, K-GATE2-14, applied by G1)

The sections below fulfil the extended option B of ADR 0006 (K-GATE2-14): libraries whose behaviour is closely
translated, whose texts/messages are replicated, or whose data is used. The inventory was made by S1 M5
(`docs/m5/handoff-s01.md`, section "Notice"), and G1 verified the licenses and the installed versions from `*.dist-info`
of the oracle interpreter (Python 3.14.8). Karat does not copy the code of these libraries; what it replicates is output
behaviour, formats, or texts that are visible from outside.

These need no section of their own:

- mysqlclient 2.2.7 (GPL-2.0-or-later): only observed behaviour (literal rendering, `max_allowed_packet`, the documented
  MariaDB escapes); no `MySQLdb`/`_mysql` code is translated, and the port of the escapes follows
  `frappe/database/mariadb/mysqlclient.py` (MIT) and the MariaDB documentation.
- cryptography 50.0.2 (Apache-2.0 OR BSD-3-Clause): `crates/karat-auth/src/crypto.rs` follows the public specification
  of the Fernet token; no code is translated.
- Redis server 7.2 (BSD-3-Clause): the rounding of `TTL` (`db.c:ttlGenericCommand`), glob (`util.c:stringmatchlen`), and
  the error texts `ERR value is not an integer or out of range` / `ERR invalid expire time in 'set' command` in the
  `MemoryBackend` for tests (`crates/karat-core/src/cache.rs`) are observed protocol behaviour.
- filelock 4.2.12 (MIT, `filelock-4.2.12.dist-info`, "Copyright (c) 2025 Bernát Gábor and contributors"; frappe
  `pyproject.toml` `filelock~=4.2.4`): only the observed lock semantics of `UnixFileLock` (`flock`, poll 0.05 seconds,
  timeout 30 seconds, the lock file is not unlinked) in `crates/karat-core/src/config.rs` (S5 M5); no code is
  translated. G1-fix-b corrected the version and the license from the old note "3.x (Unlicense)" (review G1 G1C-2,
  K-M5-26).
- RQ 2.6.1 (BSD-2-Clause), croniter 6.0.0 (MIT), markdown2 2.5.5 (MIT), python-dateutil 2.9.0.post0 (Apache-2.0 and
  BSD-3-Clause) and sqlparse 0.6.0 (BSD-3-Clause): the sections are added by the stages that port them (S10, S11, S19,
  S23) through the "Notice" section of each handoff. RQ and croniter were applied by G2 (sections at the end of the
  file), together with pytz 2025.2 (the list of zone names of S15); markdown2 was applied by G3 (S19); python-dateutil,
  sqlparse, and the origin attribution of Pygments 2.21.0 (BSD-2-Clause) were applied by G4 (S23, sections at the end of
  the file).
- `fancy-regex` (Rust crate, MIT) is an ordinary dependency (`docs/deps.md`), not a library whose behaviour is
  replicated; the behaviour of Python's `re` on top of it is replicated through `pyre.rs` (CPython section).
- The feedback code of `frappe/utils/password_strength.py`, which Frappe derived from sans-serif/python-zxcvbn, is
  already covered by the Frappe notice above (Karat ports that Frappe file, not the sans-serif repository); the license
  of the sans-serif repository is MIT with the copyright holder Dropbox, Inc., the same as zxcvbn Dropbox below.

## gunicorn 23.0.0 (`crates/karat-http/src/gunicorn.rs`)

The HTTP error pages and the worker error handling (`gunicorn/util.py:write_error`,
`gunicorn/workers/base.py:Worker.handle_error`), the header limits, and the background tasks are replicated from
Frappe's fork of gunicorn (based on 23.0.0, commit `54b59ca`).

Text copied from `gunicorn-23.0.0.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

The 404/301/403 pages of nginx, `try_files`, and the rewrites of the oracle's `frappe.conf` configuration are replicated
(text of the error pages verbatim). Text from `/usr/share/doc/nginx/copyright` in the frontend container of the oracle
image (stanza `Files: *` and the text `BSD-2-clause`):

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

`markupsafe.escape` and `Markup` are closely translated.

Text copied from `markupsafe-3.0.4.dist-info/licenses/LICENSE.txt` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

SQL rendering, identifier quoting, and literals follow the output of Frappe's fork of PyPika (`7ef6e40`). Apache-2.0:
the license text is included; the package does not carry a NOTICE file.

Text copied from `pypika-0.51.1.dist-info/licenses/LICENSE.txt` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

`converters.escape_string` and `escape_bool` (DEV-46) are closely translated.

Text copied from `pymysql-1.1.2.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

The format `$pbkdf2-sha256$`, the base64 variant "ab64", and `needs_update` follow passlib.

Text copied from `passlib-1.7.4.dist-info/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox container
`--rm --network none`, G1 M5):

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

## pydantic 2.12.5 and pydantic-core 2.41.5 (`crates/karat-http/src/registry.rs`, `crates/karat-desk/src/{handler,client,client_write}.rs`)

The lax mode of `transform_parameter_types` and the texts of the validation messages are replicated.

Text copied from `pydantic-2.12.5.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

Text copied from `pydantic_core-2.41.5.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

The form of floats, the depth limit of 1024, and the `OPT_*` options are replicated. orjson is licensed under Apache-2.0
OR MIT (the MPL-2.0 part is only for third-party code that the package bundles, and it is not replicated); Karat chooses
MIT.

Text copied from `orjson-3.11.9.dist-info/licenses/LICENSE-MIT` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

## Babel 2.18.0 and Unicode CLDR data (`crates/karat-doc/src/format.rs`, `crates/karat-desk/src/search/translate.rs`)

The date/time patterns of `babel/dates.py` (`format_date`, `format_time`) are closely translated; the copied patterns of
the locale `en` come from the CLDR data that Babel bundles.

Text copied from `babel-2.18.0.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

CLDR data, from `babel/locale-data/LICENSE.unicode` in the same image:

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

The behaviour of the filters and of `escape` is replicated on top of minijinja (Apache-2.0 crate, recorded in
`docs/deps.md`).

Text copied from `jinja2-3.1.6.dist-info/licenses/LICENSE.txt` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

The behaviour of EXIF, thumbnail, and optimize (size/orientation) is replicated; the output bytes differ (DEV-35). Text
copied from `pillow-13.0.0.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox container
`--rm --network none`, G1 M5); the PIL/Pillow part of the license file (the licenses of the libraries bundled in the
wheel are not relevant, because those libraries are not replicated).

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

`filetype.guess` and the signature table are closely translated.

Text copied from `filetype-1.2.0.dist-info/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox container
`--rm --network none`, G1 M5):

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

The behaviour of reconnects, `can_read`, timeouts, and raw commands (`set(nx=True, ex=)`, `incrby`, `ttl`, `expire`,
`get`) is replicated from observed behaviour; no code is translated.

Text copied from `redis-7.1.1.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox container
`--rm --network none`, G1 M5):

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

The keyword list and the tokenizer behaviour are used as data.

Text copied from `sql_metadata-3.0.1.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (sandbox
container `--rm --network none`, G1 M5):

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

The time zone data that `gen_momentjs.py` generates through `frappe/utils/momentjs.py` comes from moment-timezone
(public domain IANA tz data). Text from `apps/frappe/node_modules/moment-timezone/LICENSE` in the oracle image:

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

The matching algorithm, the scores, the time estimates, and the feedback are ported from zxcvbn-python (parity by golden
vectors and property tests).

Text copied from `zxcvbn-4.5.0.dist-info/LICENSE.txt` in the oracle image `karat-oracle:v16.63.1` (sandbox container
`--rm --network none`, G1 M5):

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

Origin of the algorithm and of the frequency lists/keyboard graphs; the data in `crates/karat-zxcvbn/data/` is generated
from its Python copy. The zxcvbn-python wheel does not include this file; G1 took the text from
`https://raw.githubusercontent.com/dropbox/zxcvbn/master/LICENSE.txt` (14 Dec 2026):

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

Attribution of the data sources of `crates/karat-zxcvbn/data/frequency_lists.json` (checked by G1 M5, 14 Dec 2026; the
`LICENSE.txt` of the Dropbox repository above contains only the MIT license of the code, without terms for the data).
The section "Acknowledgments" of the Dropbox zxcvbn README and the introduction of that README name the origin of the
lists, which are the same as in the Python copy (`zxcvbn/frequency_lists.py` of zxcvbn-python 4.5.0):

- frequency list of English words in television and film (2006), built by the contributors of Wiktionary
  (`http://en.wiktionary.org/wiki/Wiktionary:Frequency_lists`); the Wiktionary text is available under the Creative
  Commons Attribution-ShareAlike license (footer of the source page `Wiktionary:Frequency_lists/TV/2006/1-1000`);
- the password corpus released by Mark Burnett (Dropbox README:
  "Mark Burnett for releasing his 10M password corpus and for his 2005 book" *Perfect Passwords*);
- common first names and surnames from United States census data;
- word frequency list of the English Wikipedia (`data/english_wikipedia.txt` of the Dropbox repository; Wikipedia text
  is also available under the Creative Commons Attribution-ShareAlike license).

Changes by Karat: the lists are converted from Python modules of zxcvbn-python to ranked JSON (order and content stay
the same; check `crates/karat-zxcvbn/data/SHA256SUMS`). The license status of the data (the folder
`crates/karat-zxcvbn/data/` is licensed separately with attribution, the code stays MIT) was decided by the user on
16 December 2026 (K-M5-41, final for K-M5-18, `docs/m5/decisions.md`). The file that describes each data file (origin
and license classification) is `crates/karat-zxcvbn/data/README.md` (G1-fix M5).

## RQ 2.6.1 (`crates/karat-jobs/src/queue.rs`, `worker.rs`, `lua/*.lua`, M5 S10)

The queue behaviour, the job registries (started/finished/failed), TTL, and the status texts that are visible from
outside are replicated (`Queue.enqueue_call`/`push_job_id`, `dequeue_any`, the `exc_info` text
"Moved to FailedJobRegistry, due to AbandonedJobError"); no RQ code is copied. Text copied from
`rq-2.6.1.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (`License-Expression: BSD-2-Clause`;
checked again by G2 M5):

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

Cron expressions with 5/6/7 fields and the calculation of the next schedule are closely translated from croniter 6.0.0;
the golden corpus `crates/karat-jobs/tests/data/croniter.v6.0.0.json` is generated from the library installed in the
oracle image. Text copied from `croniter-6.0.0.dist-info/LICENSE` in the oracle image `karat-oracle:v16.63.1`
(`License: MIT License`; checked again by G2 M5):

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

Only the name list `pytz.common_timezones` (433 zone names, from the IANA time zone database, which is in the public
domain) is copied, for `frappe.core.doctype.user.user.get_timezones`; no pytz code. Text from
`pytz-2025.2.dist-info/LICENSE.txt` in the oracle image `karat-oracle:v16.63.1` (MIT); the email address in the original
copyright line is not copied into the repository (K-M5-2):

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

The subset of the Markdown conversion in `crates/karat-core/src/markdown/` (paragraphs, hard breaks, ATX headings with
`header-ids`, tight lists, code spans, the `&` escape, and the emphasis of `GFMItalicAndBoldProcessor`) is translated
from `markdown2.py` 2.5.5 with the extras that `frappe/utils/data.py:md_to_html` uses, the version installed in the
oracle interpreter; the golden corpus `crates/karat-core/tests/data/markdown2_corpus.jsonl` is the output of that
markdown2 for the test inputs (`oracle/scripts/gen_markdown2_corpus.py`). No markdown2 source file is copied. License
text, copied from `markdown2-2.5.5.dist-info/LICENSE.txt` in the oracle interpreter (the part that applies to the source
package; checked again by G3 M5 in the image `karat-oracle:v16.63.1`):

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

The rest of `LICENSE.txt` only names files of the subversion repository of markdown2 (perf/test) that are not in the
source package and that Karat does not use. No new Cargo dependency.

## python-dateutil 2.9.0.post0 (`crates/karat-core/src/dateutil/`, M5 S23)

`dateutil.parser.parse` (`dateutil/parser/_parser.py`: `_timelex.split`, `parser._parse`, `_ymd.resolve_ymd`,
`_build_naive`, `_build_tzaware`, `_parse_hms`, `_parse_min_sec`, `_assign_hms`, `_could_be_tzname`, `parserinfo`),
which `frappe/utils/data.py:getdate`/`get_datetime` call, is rewritten in Rust in `crates/karat-core/src/dateutil/` (U3,
K-M5-39); the golden corpus is generated from the oracle interpreter. Summary of changes (Apache License 2.0 item 4b):
the parser is rewritten in Rust, only the output and the error texts that are visible from outside are kept; no dateutil
source file is copied. Text from `python_dateutil-2.9.0.post0.dist-info/LICENSE` in the oracle image
`karat-oracle:v16.63.1` (dual license Apache-2.0 and BSD-3-Clause); the email addresses in the original copyright lines
are not copied into the repository (K-M5-2):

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

`sqlparse.format(sql, strip_comments=True, keyword_case="lower")`, which `frappe/utils/data.py:_sanitize_column` calls
(field names in Document Naming Rule conditions, through `get_filter`), is rewritten in Rust in
`crates/karat-core/src/sqlparse.rs`: the lexer (`keywords.py:SQL_REGEX`, `KEYWORDS*`, `lexer.py:Lexer.get_tokens`),
`engine/statement_splitter.py`, `engine/grouping.py:group`, and the filters (`filters/others.py:StripCommentsFilter`,
`filters/tokens.py:KeywordCaseFilter`, `filters/output.py`). No sqlparse source file is copied; the `SQL_REGEX` patterns
are written by hand, pattern by pattern, and the keyword dictionary is derived from `keywords.py`. Text from
`sqlparse-0.6.0.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (BSD-3-Clause); the email
address in the original copyright line is not copied into the repository (K-M5-2):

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

## Pygments 2.21.0 (origin attribution of the sqlparse lexer, M5 S23)

The `AUTHORS` file of sqlparse states that its lexer and its filter mechanism come from Pygments. Karat does not use or
copy Pygments code; this section is the origin attribution for the sqlparse port above. Text from
`pygments-2.21.0.dist-info/licenses/LICENSE` in the oracle image `karat-oracle:v16.63.1` (BSD-2-Clause):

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

## premailer 3.10.0 (`crates/karat-email/src/{inline_css,css}.rs`, M6 S11a)

The CSS inliner for email replicates the behaviour of `premailer/premailer.py` and `premailer/merge_style.py` with the
options that `frappe/email/email_body.py:inline_style_in_html` uses. Rewritten in Rust. The behaviour of `cssutils`
(LGPL-3.0) is only observed from its output in the oracle interpreter; none of its code, tables, or texts is copied.
`data/email_css.v16.63.1.json` and `data/email_css_rtl.v16.63.1.json` are derived from Frappe's `email.bundle.css` and
its RTL version (MIT, license in the section "Vendored Frappe data").

Text copied from `premailer-3.10.0.dist-info/LICENSE` in the oracle image `karat-oracle:v16.63.1` (its package metadata
says "Python"; its license text is BSD-3-Clause):

```text
Copyright (c) 2009-2012, Peter Bengtsson
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:
    * Redistributions of source code must retain the above copyright
      notice, this list of conditions and the following disclaimer.
    * Redistributions in binary form must reproduce the above copyright
      notice, this list of conditions and the following disclaimer in the
      documentation and/or other materials provided with the distribution.
    * Neither the name of Peter Bengtsson nor the
      names of its contributors may be used to endorse or promote products
      derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO,
THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL Peter Bengtsson OR CONTRIBUTORS
BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```

## libxml2 2.14.6 (`crates/karat-email/src/lxml.rs`, M6 S11a)

The behaviour of the HTML parser and serializer that premailer uses through lxml (`HTMLparser.c`: `htmlStartClose`,
`htmlAutoClose`, `htmlCheckImplied`, `htmlCheckParagraph`; `HTMLtree.c`: `htmlNodeDumpInternal`; the element table
`html40ElementTable`) is replicated in Rust. Text copied from `/usr/share/doc/libxml2/copyright` in the oracle image
`karat-oracle:v16.63.1` (MIT, Copyright 1998-2017 Daniel Veillard; the email address in the original copyright line is
not copied into the repository, K-M5-2):

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is fur-
nished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FIT-
NESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL THE
DANIEL VEILLARD BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CON-
NECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## XlsxWriter 3.2.9 (`crates/karat-doc/src/xlsx.rs`, `xlsx_theme.xml`, M6 S37)

The XLSX writer is a partial port of XlsxWriter, including its fixed XML texts and the default Office theme
(`theme.py`). BSD-2-Clause license:

```text
BSD 2-Clause License

Copyright (c) 2013-2025, John McNamara <jmcnamara@cpan.org>
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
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

## markdownify 1.2.3 (`crates/karat-core/src/html/markdown.rs`, M6 S37)

MIT license:

```text
The MIT License (MIT)

Copyright 2012-2018 Matthew Tretter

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

## Plus Jakarta Sans 2.071 (`crates/karat-http/brand/fonts/karat-sans.woff2`, M6 K-M6-129)

The font of the Karat themes, "Karat Sans", is a modified version of Plus Jakarta Sans: the shapes of I and l, the word
space, the vertical metrics, the weight range, and the glyph list. The changes are reproduced with
`scripts/brand/karat-sans.py`. The resulting font stays licensed under the SIL OFL 1.1; this text is also served at
`/assets/karat/fonts/OFL.txt`.

```text
Copyright 2020 The Plus Jakarta Sans Project Authors (https://github.com/tokotype/PlusJakartaSans)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL


-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded, 
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

<!-- gen-notices: begin (scripts/gen-notices.py, do not edit) -->

## Desk bundle (feature `desk-bundle`)

A binary built with the feature `desk-bundle` contains the output of Frappe's `bench build`
(`sites/assets`). The Frappe code in it comes from the Frappe repository, whose `LICENSE` file is MIT (text
above); files that contain another marker are in the marker table. The bundle also contains the npm packages
and third-party assets below. This section is generated from the esbuild source maps, the upstream yarn.lock
files, and the license files in the npm tarball of each package (method and limits:
`scripts/gen-notices.py`).
Column Origin: `esbuild` = goes into a file in `dist/`; `node_modules` = served directly; `vite:<app>` =
runtime dependency of that Vite app; `public` = its files are copied to `frappe/public`.

| npm package | Version | License | Origin |
| --- | --- | --- | --- |
| @antfu/install-pkg | 1.1.0 | MIT | vite:flow, vite:island, vite:studio |
| @antfu/install-pkg | 2.0.1 | MIT | vite:island |
| @atlaskit/pragmatic-drag-and-drop | 2.0.1 | Apache-2.0 | esbuild |
| @babel/helper-string-parser | 7.23.4 | MIT | esbuild |
| @babel/helper-string-parser | 7.29.14 | MIT | vite:flow |
| @babel/helper-string-parser | 7.29.7 | MIT | esbuild, vite:island, vite:studio |
| @babel/helper-validator-identifier | 7.22.20 | MIT | esbuild |
| @babel/helper-validator-identifier | 7.29.7 | MIT | esbuild, vite:flow, vite:island, vite:studio |
| @babel/parser | 7.23.4 | MIT | esbuild |
| @babel/parser | 7.29.14 | MIT | vite:flow |
| @babel/parser | 7.29.8 | MIT | vite:island, vite:studio |
| @babel/parser | 7.29.9 | MIT | esbuild |
| @babel/runtime | 7.29.7 | MIT | esbuild |
| @babel/types | 7.29.14 | MIT | vite:flow |
| @babel/types | 7.29.8 | MIT | vite:island, vite:studio |
| @codemirror/autocomplete | 6.20.3 | MIT | vite:flow, vite:island, vite:studio |
| @codemirror/commands | 6.10.4 | MIT | vite:studio |
| @codemirror/commands | 6.11.0 | MIT | vite:flow, vite:island |
| @codemirror/lang-css | 6.3.1 | MIT | vite:studio |
| @codemirror/lang-html | 6.4.12 | MIT | vite:studio |
| @codemirror/lang-javascript | 6.2.5 | MIT | vite:studio |
| @codemirror/lang-json | 6.0.2 | MIT | vite:flow, vite:studio |
| @codemirror/lang-python | 6.2.1 | MIT | vite:flow |
| @codemirror/lang-vue | 0.1.3 | MIT | vite:studio |
| @codemirror/language | 6.12.4 | MIT | vite:flow, vite:island, vite:studio |
| @codemirror/lint | 6.9.7 | MIT | vite:flow, vite:studio |
| @codemirror/search | 6.7.1 | MIT | vite:studio |
| @codemirror/search | 6.7.2 | MIT | vite:flow, vite:island |
| @codemirror/state | 6.7.1 | MIT | vite:studio |
| @codemirror/state | 6.7.4 | MIT | vite:flow, vite:island |
| @codemirror/view | 6.43.11 | MIT | vite:flow, vite:island |
| @codemirror/view | 6.43.8 | MIT | vite:studio |
| @cropper/element | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element | 2.2.0 | MIT | vite:island |
| @cropper/element | 2.3.1 | MIT | vite:flow |
| @cropper/element-canvas | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-canvas | 2.2.0 | MIT | vite:island |
| @cropper/element-canvas | 2.3.1 | MIT | vite:flow |
| @cropper/element-crosshair | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-crosshair | 2.2.0 | MIT | vite:island |
| @cropper/element-crosshair | 2.3.1 | MIT | vite:flow |
| @cropper/element-grid | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-grid | 2.2.0 | MIT | vite:island |
| @cropper/element-grid | 2.3.1 | MIT | vite:flow |
| @cropper/element-handle | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-handle | 2.2.0 | MIT | vite:island |
| @cropper/element-handle | 2.3.1 | MIT | vite:flow |
| @cropper/element-image | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-image | 2.2.0 | MIT | vite:island |
| @cropper/element-image | 2.3.1 | MIT | vite:flow |
| @cropper/element-selection | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-selection | 2.2.0 | MIT | vite:island |
| @cropper/element-selection | 2.3.1 | MIT | vite:flow |
| @cropper/element-shade | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-shade | 2.2.0 | MIT | vite:island |
| @cropper/element-shade | 2.3.1 | MIT | vite:flow |
| @cropper/element-viewer | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/element-viewer | 2.2.0 | MIT | vite:island |
| @cropper/element-viewer | 2.3.1 | MIT | vite:flow |
| @cropper/elements | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/elements | 2.2.0 | MIT | vite:island |
| @cropper/elements | 2.3.1 | MIT | vite:flow |
| @cropper/utils | 2.1.1 | MIT | vite:studio, vite:ui |
| @cropper/utils | 2.2.0 | MIT | vite:island |
| @cropper/utils | 2.3.1 | MIT | vite:flow |
| @editorjs/editorjs | 2.28.2 | Apache-2.0 | esbuild |
| @floating-ui/core | 1.7.5 | MIT | vite:flow |
| @floating-ui/core | 1.8.0 | MIT | vite:island, vite:studio |
| @floating-ui/dom | 1.7.6 | MIT | vite:flow |
| @floating-ui/dom | 1.8.0 | MIT | vite:island, vite:studio |
| @floating-ui/utils | 0.2.11 | MIT | vite:flow |
| @floating-ui/utils | 0.2.12 | MIT | vite:island, vite:studio |
| @floating-ui/vue | 1.1.11 | MIT | vite:flow, vite:island, vite:studio |
| @fullcalendar/core | 6.1.11 | MIT | esbuild |
| @fullcalendar/daygrid | 6.1.11 | MIT | esbuild |
| @fullcalendar/interaction | 6.1.11 | MIT | esbuild |
| @fullcalendar/list | 6.1.11 | MIT | esbuild |
| @fullcalendar/timegrid | 6.1.11 | MIT | esbuild |
| @headlessui/vue | 1.7.16 | MIT | esbuild |
| @iconify/types | 2.0.0 | MIT | vite:flow, vite:island, vite:studio |
| @iconify/utils | 3.1.3 | MIT | vite:flow |
| @iconify/utils | 3.1.4 | MIT | vite:studio |
| @iconify/utils | 3.1.7 | MIT | vite:island |
| @internationalized/date | 3.12.2 | Apache-2.0 | vite:flow |
| @internationalized/date | 3.12.3 | Apache-2.0 | vite:studio |
| @internationalized/date | 3.12.4 | Apache-2.0 | vite:island |
| @internationalized/number | 3.6.7 | Apache-2.0 | vite:flow, vite:studio |
| @internationalized/number | 3.6.8 | Apache-2.0 | vite:island |
| @jridgewell/gen-mapping | 0.3.13 | MIT | vite:flow, vite:island, vite:studio |
| @jridgewell/remapping | 2.3.5 | MIT | vite:flow, vite:island, vite:studio |
| @jridgewell/resolve-uri | 3.1.2 | MIT | vite:flow, vite:island, vite:studio |
| @jridgewell/sourcemap-codec | 1.5.5 | MIT | vite:flow, vite:studio |
| @jridgewell/sourcemap-codec | 1.6.0 | MIT | vite:island |
| @jridgewell/trace-mapping | 0.3.31 | MIT | vite:flow, vite:island, vite:studio |
| @lezer/common | 1.5.2 | MIT | vite:flow, vite:island, vite:studio |
| @lezer/css | 1.3.6 | MIT | vite:studio |
| @lezer/highlight | 1.2.3 | MIT | vite:flow, vite:island, vite:studio |
| @lezer/html | 1.3.13 | MIT | vite:studio |
| @lezer/javascript | 1.5.4 | MIT | vite:studio |
| @lezer/json | 1.0.3 | MIT | vite:flow, vite:studio |
| @lezer/lr | 1.4.10 | MIT | vite:flow, vite:island, vite:studio |
| @lezer/python | 1.1.19 | MIT | vite:flow |
| @lobehub/icons-static-svg | 1.95.0 | MIT | vite:flow |
| @marijn/find-cluster-break | 1.0.3 | MIT | vite:studio |
| @marijn/find-cluster-break | 1.0.4 | MIT | vite:flow, vite:island |
| @popperjs/core | 2.11.8 | MIT | esbuild, vite:flow, vite:island, vite:studio |
| @replit/codemirror-indentation-markers | 6.5.3 | MIT | vite:studio |
| @sentry/browser | 7.119.1 | MIT | esbuild |
| @sentry/core | 7.119.1 | MIT | esbuild |
| @sentry/types | 7.119.1 | MIT | esbuild |
| @sentry/utils | 7.119.1 | MIT | esbuild |
| @socket.io/component-emitter | 3.1.0 | MIT | esbuild |
| @socket.io/component-emitter | 3.1.2 | MIT | vite:flow, vite:island, vite:studio |
| @soda/get-current-script | embedded (text from 1.0.2) | MIT | esbuild |
| @swc/helpers | 0.5.23 | Apache-2.0 | vite:flow, vite:island, vite:studio |
| @tailwindcss/forms | 0.5.11 | MIT | vite:flow, vite:island, vite:studio |
| @tailwindcss/typography | 0.5.20 | MIT | vite:flow, vite:island, vite:studio |
| @tanstack/virtual-core | 3.17.1 | MIT | vite:flow |
| @tanstack/virtual-core | 3.17.7 | MIT | vite:studio |
| @tanstack/virtual-core | 3.17.9 | MIT | vite:island |
| @tanstack/vue-virtual | 3.13.29 | MIT | vite:flow |
| @tanstack/vue-virtual | 3.13.35 | MIT | vite:studio |
| @tanstack/vue-virtual | 3.13.37 | MIT | vite:island |
| @tiptap/core | 3.30.1 | MIT | vite:studio |
| @tiptap/core | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-blockquote | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-blockquote | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-bold | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-bold | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-bubble-menu | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-bubble-menu | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-bullet-list | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-bullet-list | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-code | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-code | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-code-block | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-code-block | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-code-block-lowlight | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-code-block-lowlight | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-document | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-document | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-dropcursor | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-dropcursor | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-floating-menu | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-floating-menu | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-gapcursor | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-gapcursor | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-hard-break | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-hard-break | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-heading | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-heading | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-horizontal-rule | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-horizontal-rule | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-italic | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-italic | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-link | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-link | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-list | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-list | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-list-item | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-list-item | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-list-keymap | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-list-keymap | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-ordered-list | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-ordered-list | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-paragraph | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-paragraph | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-placeholder | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-placeholder | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-strike | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-strike | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-table | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-table | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-task-item | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-task-item | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-task-list | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-task-list | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-text | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-text | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-text-align | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-text-align | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-text-style | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-text-style | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-typography | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-typography | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extension-underline | 3.30.1 | MIT | vite:studio |
| @tiptap/extension-underline | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/extensions | 3.30.1 | MIT | vite:studio |
| @tiptap/extensions | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/markdown | 3.30.1 | MIT | vite:studio |
| @tiptap/markdown | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/pm | 3.30.1 | MIT | vite:studio |
| @tiptap/pm | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/starter-kit | 3.30.1 | MIT | vite:studio |
| @tiptap/starter-kit | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/suggestion | 3.30.1 | MIT | vite:studio |
| @tiptap/suggestion | 3.31.3 | MIT | vite:flow, vite:island |
| @tiptap/vue-3 | 3.30.1 | MIT | vite:studio |
| @tiptap/vue-3 | 3.31.3 | MIT | vite:flow, vite:island |
| @types/estree | 1.0.9 | MIT | vite:flow, vite:island, vite:studio |
| @types/hast | 3.0.4 | MIT | vite:flow |
| @types/hast | 3.0.5 | MIT | vite:island, vite:studio |
| @types/trusted-types | 2.0.7 | MIT | vite:flow, vite:island, vite:studio |
| @types/unist | 3.0.3 | MIT | vite:flow, vite:island, vite:studio |
| @types/web-bluetooth | 0.0.20 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| @types/web-bluetooth | 0.0.21 | MIT | vite:flow, vite:island, vite:studio |
| @vue-flow/background | 1.2.0 | MIT | esbuild |
| @vue-flow/background | 1.3.2 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| @vue-flow/core | 1.26.0 | MIT | esbuild |
| @vue-flow/core | 1.48.2 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| @vue/cli-service | embedded (text from 4.5.19) | MIT | esbuild |
| @vue/compiler-core | 3.3.9 | MIT | esbuild |
| @vue/compiler-core | 3.5.41 | MIT | vite:studio |
| @vue/compiler-core | 3.5.42 | MIT | vite:island, vite:studio |
| @vue/compiler-core | 3.5.43 | MIT | esbuild, vite:island |
| @vue/compiler-core | 3.5.45 | MIT | vite:flow |
| @vue/compiler-dom | 3.3.9 | MIT | esbuild |
| @vue/compiler-dom | 3.5.41 | MIT | vite:studio |
| @vue/compiler-dom | 3.5.42 | MIT | vite:island, vite:studio |
| @vue/compiler-dom | 3.5.43 | MIT | esbuild, vite:island |
| @vue/compiler-dom | 3.5.45 | MIT | vite:flow |
| @vue/compiler-sfc | 3.5.41 | MIT | vite:studio |
| @vue/compiler-sfc | 3.5.42 | MIT | vite:island, vite:studio |
| @vue/compiler-sfc | 3.5.43 | MIT | vite:island |
| @vue/compiler-sfc | 3.5.45 | MIT | vite:flow |
| @vue/compiler-ssr | 3.5.41 | MIT | vite:studio |
| @vue/compiler-ssr | 3.5.42 | MIT | vite:island, vite:studio |
| @vue/compiler-ssr | 3.5.43 | MIT | vite:island |
| @vue/compiler-ssr | 3.5.45 | MIT | vite:flow |
| @vue/devtools-api | 6.5.1 | MIT | esbuild |
| @vue/devtools-api | 6.6.4 | MIT | vite:flow, vite:island, vite:studio |
| @vue/reactivity | 3.5.41 | MIT | vite:studio |
| @vue/reactivity | 3.5.42 | MIT | vite:island |
| @vue/reactivity | 3.5.43 | MIT | esbuild |
| @vue/reactivity | 3.5.45 | MIT | vite:flow |
| @vue/runtime-core | 3.5.41 | MIT | vite:studio |
| @vue/runtime-core | 3.5.42 | MIT | vite:island |
| @vue/runtime-core | 3.5.43 | MIT | esbuild |
| @vue/runtime-core | 3.5.45 | MIT | vite:flow |
| @vue/runtime-dom | 3.5.41 | MIT | vite:studio |
| @vue/runtime-dom | 3.5.42 | MIT | vite:island |
| @vue/runtime-dom | 3.5.43 | MIT | esbuild |
| @vue/runtime-dom | 3.5.45 | MIT | vite:flow |
| @vue/server-renderer | 3.5.41 | MIT | vite:studio |
| @vue/server-renderer | 3.5.42 | MIT | vite:island |
| @vue/server-renderer | 3.5.45 | MIT | vite:flow |
| @vue/shared | 3.3.9 | MIT | esbuild |
| @vue/shared | 3.5.41 | MIT | vite:studio |
| @vue/shared | 3.5.42 | MIT | vite:island, vite:studio |
| @vue/shared | 3.5.43 | MIT | esbuild, vite:island |
| @vue/shared | 3.5.45 | MIT | vite:flow |
| @vueuse/components | 14.4.0 | MIT | vite:studio |
| @vueuse/core | 10.11.1 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| @vueuse/core | 10.6.1 | MIT | esbuild |
| @vueuse/core | 11.3.0 | MIT | vite:flow, vite:island |
| @vueuse/core | 14.3.0 | MIT | vite:flow |
| @vueuse/core | 14.4.0 | MIT | vite:island, vite:studio |
| @vueuse/core | 9.13.0 | MIT | esbuild |
| @vueuse/metadata | 10.11.1 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| @vueuse/metadata | 11.3.0 | MIT | vite:flow, vite:island |
| @vueuse/metadata | 14.3.0 | MIT | vite:flow |
| @vueuse/metadata | 14.4.0 | MIT | vite:island, vite:studio |
| @vueuse/shared | 10.11.1 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| @vueuse/shared | 10.6.1 | MIT | esbuild |
| @vueuse/shared | 11.3.0 | MIT | vite:flow, vite:island |
| @vueuse/shared | 14.3.0 | MIT | vite:flow |
| @vueuse/shared | 14.4.0 | MIT | vite:island, vite:studio |
| @vueuse/shared | 9.13.0 | MIT | esbuild |
| ace-builds | 1.31.2 | BSD-3-Clause | node_modules |
| acorn | 8.17.0 | MIT | vite:flow |
| acorn | 8.18.0 | MIT | vite:island, vite:studio |
| air-datepicker | 2.2.3 | MIT | esbuild |
| any-promise | 1.3.0 | MIT | vite:studio |
| aria-hidden | 1.2.6 | MIT | vite:flow, vite:island, vite:studio |
| awesomplete | 1.1.5 | MIT | esbuild |
| bind-event-listener | 3.0.0 | MIT | esbuild |
| bootstrap | 4.6.2 | MIT | esbuild |
| charenc | 0.0.2 | BSD-3-Clause | esbuild |
| chokidar | 5.0.0 | MIT | vite:flow, vite:island, vite:studio |
| codemirror | 6.0.2 | MIT | vite:studio |
| commander | 4.1.1 | MIT | vite:studio |
| confbox | 0.1.8 | MIT | vite:flow, vite:island, vite:studio |
| confbox | 0.2.4 | MIT | vite:flow, vite:studio |
| confbox | 0.3.1 | MIT | vite:island |
| core-js | 3.33.3 | MIT | esbuild |
| crelt | 1.0.7 | MIT | vite:flow, vite:island, vite:studio |
| cropperjs | 1.6.1 | MIT | esbuild |
| cropperjs | 2.1.1 | MIT | vite:studio, vite:ui |
| cropperjs | 2.2.0 | MIT | vite:island |
| cropperjs | 2.3.1 | MIT | vite:flow |
| crypt | 0.0.2 | BSD-3-Clause | esbuild |
| cssesc | 3.0.0 | MIT | vite:island, vite:studio |
| csstype | 3.2.3 | MIT | vite:flow, vite:island, vite:studio |
| d3-color | 3.1.0 | ISC | vite:flow, vite:studio, vite:ui |
| d3-color | 3.1.1 | ISC | vite:island |
| d3-dispatch | 3.0.1 | ISC | vite:flow, vite:studio, vite:ui |
| d3-dispatch | 3.0.2 | ISC | vite:island |
| d3-drag | 3.0.0 | ISC | vite:flow, vite:studio, vite:ui |
| d3-drag | 3.0.1 | ISC | vite:island |
| d3-ease | 3.0.1 | BSD-3-Clause | vite:flow, vite:studio, vite:ui |
| d3-ease | 3.0.2 | BSD-3-Clause | vite:island |
| d3-interpolate | 3.0.1 | ISC | vite:flow, vite:studio, vite:ui |
| d3-interpolate | 3.0.2 | ISC | vite:island |
| d3-selection | 3.0.0 | ISC | vite:flow, vite:studio, vite:ui |
| d3-selection | 3.0.1 | ISC | vite:island |
| d3-timer | 3.0.1 | ISC | vite:flow, vite:studio, vite:ui |
| d3-timer | 3.0.2 | ISC | vite:island |
| d3-transition | 3.0.1 | ISC | vite:flow, vite:studio, vite:ui |
| d3-transition | 3.0.2 | ISC | vite:island |
| d3-zoom | 3.0.0 | ISC | vite:flow, vite:studio, vite:ui |
| d3-zoom | 3.0.1 | ISC | vite:island |
| dayjs | 1.11.21 | MIT | vite:flow, vite:studio |
| dayjs | 1.11.23 | MIT | vite:island |
| debug | 4.4.3 | MIT | vite:flow, vite:island, vite:studio |
| defu | 6.1.7 | MIT | vite:flow, vite:island, vite:studio |
| dequal | 2.0.3 | MIT | vite:flow, vite:island, vite:studio |
| devlop | 1.1.0 | MIT | vite:flow, vite:island, vite:studio |
| dompurify | 3.4.13 | (MPL-2.0 OR Apache-2.0) | vite:studio |
| dompurify | 3.4.15 | (MPL-2.0 OR Apache-2.0) | vite:island |
| dompurify | 3.4.18 | (MPL-2.0 OR Apache-2.0) | vite:flow |
| driver.js | 0.9.8 | MIT | esbuild |
| echarts | 6.1.0 | Apache-2.0 | vite:flow, vite:island, vite:studio |
| editorjs-undo | 0.1.6 | MIT | esbuild |
| engine.io-client | 6.6.6 | MIT | vite:flow, vite:island, vite:studio |
| engine.io-client | 6.6.7 | MIT | esbuild |
| engine.io-parser | 5.2.1 | MIT | esbuild |
| engine.io-parser | 5.2.3 | MIT | vite:flow, vite:island, vite:studio |
| entities | 2.2.0 | BSD-2-Clause | esbuild |
| entities | 7.0.1 | BSD-2-Clause | esbuild, vite:flow, vite:island, vite:studio |
| es-module-lexer | 1.7.0 | MIT | vite:flow, vite:island, vite:studio |
| escape-string-regexp | 5.0.0 | MIT | vite:flow, vite:island, vite:studio |
| estree-walker | 2.0.2 | MIT | esbuild, vite:flow, vite:island, vite:studio |
| estree-walker | 3.0.3 | MIT | vite:flow, vite:island, vite:studio |
| eventemitter3 | 2.0.3 | MIT | esbuild |
| eventemitter3 | 5.0.1 | MIT | esbuild |
| exsolve | 1.0.8 | MIT | vite:flow |
| exsolve | 1.1.1 | MIT | vite:island, vite:studio |
| fast-deep-equal | 2.0.1 | MIT | esbuild |
| fast-diff | 1.1.2 | Apache-2.0 | esbuild |
| fast-diff | 1.3.0 | Apache-2.0 | esbuild |
| fdir | 6.5.0 | MIT | vite:flow, vite:island, vite:studio |
| frappe-charts | 2.0.0-rc31 | MIT | esbuild |
| frappe-datatable | 1.22.0 | MIT | esbuild |
| frappe-gantt | 1.1.0 | MIT | node_modules |
| frappe-quill-image-resize | 3.0.9 | MIT | esbuild |
| frappe-ui | 1.0.2 | MIT | vite:flow, vite:island |
| frappe-ui | 1.1.0 | MIT | vite:studio |
| fuzzysort | 3.1.0 | MIT | vite:flow, vite:island, vite:studio |
| highlight.js | 10.7.3 | BSD-3-Clause | esbuild |
| highlight.js | 11.11.1 | BSD-3-Clause | vite:flow |
| highlight.js | 11.11.2 | BSD-3-Clause | vite:island, vite:studio |
| highlight.js | 11.12.0 | BSD-3-Clause | vite:island, vite:studio |
| html5-qrcode | 2.3.8 | Apache-2.0 | node_modules |
| idb-keyval | 6.2.5 | Apache-2.0 | vite:flow |
| idb-keyval | 6.3.0 | Apache-2.0 | vite:island, vite:studio |
| import-meta-resolve | 4.2.0 | MIT | vite:flow, vite:island, vite:studio |
| is-buffer | 1.1.6 | MIT | esbuild |
| jquery | 3.7.1 | MIT | esbuild |
| js-sha256 | 0.9.0 | MIT | node_modules |
| js-tokens | 9.0.1 | MIT | vite:flow, vite:island, vite:studio |
| jsbarcode | 3.11.6 | MIT | esbuild |
| json5 | 2.2.3 | MIT | vite:studio |
| leaflet | 1.9.4 | BSD-2-Clause | vite:flow, vite:island, vite:studio, vite:ui |
| leaflet-draw | 1.0.4 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| leaflet.locatecontrol | 0.89.1 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| lines-and-columns | 1.2.4 | MIT | vite:studio |
| linkifyjs | 4.3.3 | MIT | vite:flow, vite:island, vite:studio |
| local-pkg | 1.2.1 | MIT | vite:flow, vite:island, vite:studio |
| localforage | 1.10.0 | Apache-2.0 | esbuild |
| lodash-es | 4.17.21 | MIT | esbuild |
| lodash.clonedeep | 4.5.0 | MIT | esbuild |
| lodash.isequal | 4.5.0 | MIT | esbuild |
| lowlight | 3.3.0 | MIT | vite:flow, vite:island, vite:studio |
| lucide-static | 1.43.0 | ISC | vite:island |
| lucide-static | 1.45.0 | ISC | vite:flow |
| lucide-static | 1.46.0 | ISC | vite:studio |
| lucide-static | 1.47.0 | ISC | public |
| magic-string | 0.30.21 | MIT | vite:flow, vite:island, vite:studio |
| marked | 15.0.12 | MIT | vite:flow, vite:island, vite:studio |
| marked | 17.0.6 | MIT | vite:flow, vite:island, vite:studio |
| md5 | 2.3.0 | BSD-3-Clause | esbuild |
| mini-svg-data-uri | 1.4.4 | MIT | vite:flow, vite:island, vite:studio |
| mlly | 1.8.2 | MIT | vite:flow, vite:island, vite:studio |
| moment | 2.31.0 | MIT | esbuild |
| moment-timezone | 0.5.43 | MIT | esbuild |
| ms | 2.1.3 | MIT | vite:flow, vite:island, vite:studio |
| mz | 2.7.0 | MIT | vite:studio |
| nanoid | 3.3.18 | MIT | vite:island, vite:studio |
| nanoid | 3.3.20 | MIT | vite:flow |
| object-assign | 4.1.1 | MIT | vite:studio |
| obug | 2.1.3 | MIT | vite:flow |
| obug | 2.1.4 | MIT | vite:island, vite:studio |
| ohash | 2.0.11 | MIT | vite:flow, vite:studio |
| ohash | 2.0.12 | MIT | vite:island |
| orderedmap | 2.1.1 | MIT | vite:flow, vite:island, vite:studio |
| package-manager-detector | 1.6.0 | MIT | vite:flow |
| package-manager-detector | 1.8.0 | MIT | vite:island, vite:studio |
| parchment | 1.1.4 | BSD-3-Clause | esbuild |
| parchment | 3.0.0 | BSD-3-Clause | esbuild |
| pathe | 2.0.3 | MIT | vite:flow, vite:island, vite:studio |
| photoswipe | 5.4.3 | MIT | node_modules |
| picocolors | 1.1.1 | ISC | vite:flow, vite:island, vite:studio |
| picomatch | 4.0.4 | MIT | vite:flow |
| picomatch | 4.0.5 | MIT | vite:studio |
| picomatch | 4.0.7 | MIT | vite:island |
| pinia | 2.1.7 | MIT | esbuild |
| pinia | 2.3.1 | MIT | vite:studio |
| pirates | 4.0.7 | MIT | vite:studio |
| pkg-types | 1.3.1 | MIT | vite:flow, vite:island, vite:studio |
| pkg-types | 2.3.1 | MIT | vite:flow, vite:studio |
| pkg-types | 2.3.3 | MIT | vite:island |
| plyr | 3.7.8 | MIT | esbuild |
| popper.js | 1.16.1 | MIT | esbuild |
| postcss | 8.5.26 | MIT | vite:studio |
| postcss | 8.5.28 | MIT | vite:island |
| postcss | 8.5.32 | MIT | vite:flow |
| postcss-selector-parser | 6.0.10 | MIT | vite:island, vite:studio |
| postcss-selector-parser | 6.1.6 | MIT | vite:flow |
| preact | 10.12.1 | MIT | esbuild |
| prosemirror-changeset | 2.4.1 | MIT | vite:studio |
| prosemirror-changeset | 2.4.2 | MIT | vite:flow, vite:island |
| prosemirror-commands | 1.7.2 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-dropcursor | 1.8.3 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-gapcursor | 1.4.1 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-history | 1.5.0 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-inputrules | 1.5.1 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-keymap | 1.2.3 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-model | 1.25.11 | MIT | vite:island, vite:studio |
| prosemirror-model | 1.25.13 | MIT | vite:flow |
| prosemirror-schema-list | 1.5.1 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-state | 1.4.4 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-tables | 1.8.5 | MIT | vite:flow, vite:island, vite:studio |
| prosemirror-transform | 1.12.0 | MIT | vite:flow, vite:studio |
| prosemirror-transform | 1.12.1 | MIT | vite:island |
| prosemirror-view | 1.42.2 | MIT | vite:studio |
| prosemirror-view | 1.42.3 | MIT | vite:island |
| prosemirror-view | 1.42.9 | MIT | vite:flow |
| quansync | 0.2.11 | MIT | vite:flow, vite:island, vite:studio |
| quill | 1.3.7 | BSD-3-Clause | esbuild |
| quill | 2.0.3 | BSD-3-Clause | esbuild |
| quill-delta | 3.6.3 | MIT | esbuild |
| quill-delta | 5.1.0 | MIT | esbuild |
| quill-magic-url | 3.0.2 | MIT | esbuild |
| qz-tray | 2.2.3 | LGPL-2.1 | node_modules |
| raf-schd | 4.0.3 | MIT | esbuild |
| readdirp | 5.0.0 | MIT | vite:flow |
| readdirp | 5.1.1 | MIT | vite:island, vite:studio |
| reka-ui | 2.10.1 | MIT | vite:flow |
| reka-ui | 2.10.3 | MIT | vite:studio |
| reka-ui | 2.10.4 | MIT | vite:island |
| rope-sequence | 1.3.4 | MIT | vite:flow, vite:island, vite:studio |
| scule | 1.3.0 | MIT | vite:flow, vite:island, vite:studio |
| showdown | 2.1.0 | MIT | esbuild |
| socket.io-client | 4.8.3 | MIT | vite:flow, vite:island, vite:studio |
| socket.io-client | 4.8.4 | MIT | esbuild |
| socket.io-parser | 4.2.7 | MIT | esbuild, vite:flow, vite:island, vite:studio |
| sortablejs | 1.14.0 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| sortablejs | 1.15.7 | MIT | esbuild |
| source-map-js | 1.0.2 | BSD-3-Clause | esbuild |
| source-map-js | 1.2.1 | BSD-3-Clause | vite:island, vite:studio |
| source-map-js | 1.2.2 | BSD-3-Clause | esbuild, vite:flow |
| strip-literal | 3.1.0 | MIT | vite:flow, vite:island, vite:studio |
| style-inject | embedded (text from 0.3.0) | MIT | esbuild |
| style-mod | 4.1.3 | MIT | vite:flow, vite:island, vite:studio |
| sucrase | 3.35.1 | MIT | vite:studio |
| thememirror | 2.0.1 | MIT | vite:studio |
| thenify | 3.3.1 | MIT | vite:studio |
| thenify-all | 1.6.0 | MIT | vite:studio |
| tinyexec | 1.2.4 | MIT | vite:flow |
| tinyexec | 1.3.0 | MIT | vite:studio |
| tinyexec | 1.3.1 | MIT | vite:island |
| tinyglobby | 0.2.17 | MIT | vite:flow, vite:island, vite:studio |
| tippy.js | 6.3.7 | MIT | vite:flow, vite:island, vite:studio |
| ts-interface-checker | 0.1.13 | Apache-2.0 | vite:studio |
| tslib | 2.3.0 | 0BSD | vite:flow, vite:island, vite:studio |
| tslib | 2.8.1 | 0BSD | vite:flow, vite:island, vite:studio |
| typescript | 5.9.3 | Apache-2.0 | vite:flow, vite:island, vite:studio |
| ufo | 1.6.4 | MIT | vite:flow, vite:island, vite:studio |
| unimport | 4.2.0 | MIT | vite:flow, vite:island, vite:studio |
| unplugin | 2.3.11 | MIT | vite:flow, vite:island, vite:studio |
| unplugin | 3.0.0 | MIT | vite:flow |
| unplugin | 3.3.0 | MIT | vite:island, vite:studio |
| unplugin-auto-import | 19.3.0 | MIT | vite:flow, vite:island, vite:studio |
| unplugin-icons | 22.5.0 | MIT | vite:flow, vite:island, vite:studio |
| unplugin-utils | 0.2.5 | MIT | vite:flow, vite:island, vite:studio |
| unplugin-utils | 0.3.1 | MIT | vite:flow |
| unplugin-utils | 0.3.2 | MIT | vite:island, vite:studio |
| unplugin-vue-components | 32.1.0 | MIT | vite:flow, vite:island, vite:studio |
| util-deprecate | 1.0.2 | MIT | vite:flow, vite:island, vite:studio |
| vue | 3.5.41 | MIT | vite:studio |
| vue | 3.5.42 | MIT | vite:island |
| vue | 3.5.43 | MIT | esbuild |
| vue | 3.5.45 | MIT | vite:flow |
| vue-codemirror | 6.1.1 | MIT | vite:studio |
| vue-demi | 0.14.10 | MIT | vite:flow, vite:island, vite:studio, vite:ui |
| vue-demi | 0.14.6 | MIT | esbuild |
| vue-router | 4.6.4 | MIT | vite:flow, vite:island, vite:studio |
| vue-sonner | 2.0.9 | MIT | vite:flow, vite:island, vite:studio |
| vuedraggable | 4.1.0 | MIT | esbuild, vite:flow, vite:island, vite:studio, vite:ui |
| w3c-keyname | 2.2.8 | MIT | vite:flow, vite:island, vite:studio |
| webpack-virtual-modules | 0.6.2 | MIT | vite:flow, vite:island, vite:studio |
| ws | 8.21.0 | MIT | vite:flow |
| ws | 8.21.3 | MIT | vite:island, vite:studio |
| xmlhttprequest-ssl | 2.1.2 | MIT | vite:flow, vite:island, vite:studio |
| zrender | 6.1.0 | BSD-3-Clause | vite:flow, vite:island, vite:studio |

| Asset in `frappe/public` | License | Path | Copyright |
| --- | --- | --- | --- |
| Bootstrap 3.3.1 | MIT | `css/bootstrap.css` | Copyright 2011-2015 Twitter, Inc. |
| FingerprintJS 3.4.2 | MIT | `js/lib/fingerprintjs.js` | Copyright (c) FingerprintJS, Inc, 2023 |
| flag-icons 7.6.0 | MIT | `images/flags/` | Copyright (c) 2013 Panayiotis Lipiridis |
| Font Awesome 4 (font) | OFL-1.1 | `css/fonts/fontawesome/` | Copyright Dave Gandy, http://fontawesome.io |
| Font Awesome 4 (CSS) | MIT | `css/fonts/fontawesome/` | Copyright Dave Gandy, http://fontawesome.io |
| fuzzy_match.js | public domain or the license in its header | `js/frappe/ui/toolbar/fuzzy_match.js` | Forrest Smith |
| FullCalendar 3 | MIT | `js/lib/fullcalendar/` | Copyright (c) 2015 Adam Shaw |
| Inter | OFL-1.1 | `css/fonts/inter/` | Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter) |
| jQuery 2.2.4 | MIT | `js/lib/jquery/` | Copyright jQuery Foundation and other contributors, https://jquery.org/ |
| jSignature 2 | MIT | `js/lib/jSignature.min.js` | Copyright (c) 2012 Willow Systems Corp http://willow-systems.com; Copyright (c) 2010 Brinley Ang http://www.unbolt.net |
| Leaflet 1.2.0 | BSD-2-Clause | `js/lib/leaflet/` | Copyright (c) 2010-2016, Vladimir Agafonkin; Copyright (c) 2010-2011, CloudMade; All rights reserved. |
| Leaflet.draw 0.4.12 | MIT | `js/lib/leaflet_draw/` | Copyright 2012-2017 Jacob Toye and Leaflet |
| Leaflet.EasyButton | MIT | `js/lib/leaflet_easy_button/` | Copyright (C) 2014 Daniel Montague |
| Leaflet.Locate | MIT | `js/lib/leaflet_control_locate/` | Copyright (c) 2014 Dominik Moritz |
| microtemplate and class.js (John Resig) | MIT | `js/frappe/{microtemplate,class}.js` | Copyright John Resig, http://ejohn.org/ |
| Night Owl for highlight.js | MIT | `css/hljs-night-owl.css` | Copyright (c) 2018 Sarah Drasner; (c) Carl Baxter |
| normalize.css 3.0.2 | MIT | `css/bootstrap.css` | Nicolas Gallagher |

Files whose own content names a license other than MIT, from the Frappe source as well as from npm packages.
The `LICENSE` of the Frappe repository is MIT; `frappe/public/js/frappe/ui/slides.js` has the header
"GNU General Public License v3".

| File or package | Files | Marker in the file | Goes into |
| --- | --- | --- | --- |
| `@editorjs/editorjs` | 1 | Apache-2.0 | dist/js/desk.bundle.js |
| `ace-builds` | 1 | BSD license; new BSD license | served directly |
| `ace-builds` | 8 | BSD license | served directly |
| `fast-diff` | 1 | Apache License, Version 2.0 | dist/js/controls.bundle.js, dist/js/web_form.bundle.js |
| `frappe-quill-image-resize` | 1 | BSD-3-Clause | dist/js/controls.bundle.js, dist/js/web_form.bundle.js |
| `frappe/public/css/fonts/fontawesome/LICENSE` | 1 | SIL OFL 1.1 | served directly |
| `frappe/public/css/fonts/fontawesome/font-awesome.min.css` | 1 | SIL OFL 1.1 | served directly |
| `frappe/public/icons/lucide/icons.svg` | 1 | ISC | served directly |
| `frappe/public/js/frappe/ui/slides.js` | 1 | GNU General Public License v3 | dist/js/desk.bundle.js, served directly |
| `frappe/public/js/frappe/ui/toolbar/fuzzy_match.js` | 1 | dual-licensed; public domain | dist/js/desk.bundle.js, served directly |
| `frappe/public/js/frappe/utils/utils.js` | 1 | CC-BY-SA 4.0 | dist/js/desk.bundle.js, dist/js/frappe-web.bundle.js, served directly |
| `frappe/public/js/lib/jSignature.min.js` | 1 | AFL or new BSD | served directly |
| `localforage` | 1 | Apache License 2.0 | dist/js/controls.bundle.js, dist/js/desk.bundle.js, dist/js/web_form.bundle.js |
| `source-map-js` | 11 | New BSD license; BSD-3-Clause | dist/js/form_builder.bundle.js, dist/js/print_format_builder.bundle.js |

Two Frappe files in that table (K-M6-114):

- `slides.js`: its copyright belongs to Frappe Technologies Pvt. Ltd. Its header refers to `license.txt`, the
  license file of the Frappe repository at that time, which contains The MIT License. According to
  https://docs.frappe.io/legal/others/license-and-trademark (28 June 2026), the Frappe Framework is licensed
  under MIT, and the license file in each repository is the one that applies to that repository. This file is
  therefore passed on under Frappe's MIT license.
- `utils.js`, function `frappe.utils.debug.watch_property`: adapted by Frappe from the answer by jakub.g on
  Stack Overflow (https://stackoverflow.com/a/11658693), license CC BY-SA 4.0
  (https://creativecommons.org/licenses/by-sa/4.0/). Changes by Frappe: variable names. Karat does not change it.

Packages without a license file in their tarball; the license and the copyright holder below are
according to `package.json`:

- @headlessui/vue 1.7.16, @lobehub/icons-static-svg 1.95.0, @vue/devtools-api 6.5.1, @vue/devtools-api 6.6.4, fast-diff 1.1.2, leaflet-draw 1.0.4, popper.js 1.16.1, qz-tray 2.2.3, thememirror 2.0.1

qz-tray (LGPL-2.1) is served as a whole JavaScript source file, separate from other code, at
`/assets/frappe/node_modules/qz-tray/qz-tray.js`. Its complete source: https://github.com/qzind/tray.

### Bundle license text 1 ((MPL-2.0 OR Apache-2.0))

- dompurify 3.4.13
- dompurify 3.4.15
- dompurify 3.4.18
- ts-interface-checker 0.1.13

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
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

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

### Bundle license text 2 ((MPL-2.0 OR Apache-2.0))

- dompurify 3.4.13
- dompurify 3.4.15
- dompurify 3.4.18

```text
Mozilla Public License Version 2.0
==================================

1. Definitions
--------------

1.1. "Contributor"
    means each individual or legal entity that creates, contributes to
    the creation of, or owns Covered Software.

1.2. "Contributor Version"
    means the combination of the Contributions of others (if any) used
    by a Contributor and that particular Contributor's Contribution.

1.3. "Contribution"
    means Covered Software of a particular Contributor.

1.4. "Covered Software"
    means Source Code Form to which the initial Contributor has attached
    the notice in Exhibit A, the Executable Form of such Source Code
    Form, and Modifications of such Source Code Form, in each case
    including portions thereof.

1.5. "Incompatible With Secondary Licenses"
    means

    (a) that the initial Contributor has attached the notice described
        in Exhibit B to the Covered Software; or

    (b) that the Covered Software was made available under the terms of
        version 1.1 or earlier of the License, but not also under the
        terms of a Secondary License.

1.6. "Executable Form"
    means any form of the work other than Source Code Form.

1.7. "Larger Work"
    means a work that combines Covered Software with other material, in
    a separate file or files, that is not Covered Software.

1.8. "License"
    means this document.

1.9. "Licensable"
    means having the right to grant, to the maximum extent possible,
    whether at the time of the initial grant or subsequently, any and
    all of the rights conveyed by this License.

1.10. "Modifications"
    means any of the following:

    (a) any file in Source Code Form that results from an addition to,
        deletion from, or modification of the contents of Covered
        Software; or

    (b) any new file in Source Code Form that contains any Covered
        Software.

1.11. "Patent Claims" of a Contributor
    means any patent claim(s), including without limitation, method,
    process, and apparatus claims, in any patent Licensable by such
    Contributor that would be infringed, but for the grant of the
    License, by the making, using, selling, offering for sale, having
    made, import, or transfer of either its Contributions or its
    Contributor Version.

1.12. "Secondary License"
    means either the GNU General Public License, Version 2.0, the GNU
    Lesser General Public License, Version 2.1, the GNU Affero General
    Public License, Version 3.0, or any later versions of those
    licenses.

1.13. "Source Code Form"
    means the form of the work preferred for making modifications.

1.14. "You" (or "Your")
    means an individual or a legal entity exercising rights under this
    License. For legal entities, "You" includes any entity that
    controls, is controlled by, or is under common control with You. For
    purposes of this definition, "control" means (a) the power, direct
    or indirect, to cause the direction or management of such entity,
    whether by contract or otherwise, or (b) ownership of more than
    fifty percent (50%) of the outstanding shares or beneficial
    ownership of such entity.

2. License Grants and Conditions
--------------------------------

2.1. Grants

Each Contributor hereby grants You a world-wide, royalty-free,
non-exclusive license:

(a) under intellectual property rights (other than patent or trademark)
    Licensable by such Contributor to use, reproduce, make available,
    modify, display, perform, distribute, and otherwise exploit its
    Contributions, either on an unmodified basis, with Modifications, or
    as part of a Larger Work; and

(b) under Patent Claims of such Contributor to make, use, sell, offer
    for sale, have made, import, and otherwise transfer either its
    Contributions or its Contributor Version.

2.2. Effective Date

The licenses granted in Section 2.1 with respect to any Contribution
become effective for each Contribution on the date the Contributor first
distributes such Contribution.

2.3. Limitations on Grant Scope

The licenses granted in this Section 2 are the only rights granted under
this License. No additional rights or licenses will be implied from the
distribution or licensing of Covered Software under this License.
Notwithstanding Section 2.1(b) above, no patent license is granted by a
Contributor:

(a) for any code that a Contributor has removed from Covered Software;
    or

(b) for infringements caused by: (i) Your and any other third party's
    modifications of Covered Software, or (ii) the combination of its
    Contributions with other software (except as part of its Contributor
    Version); or

(c) under Patent Claims infringed by Covered Software in the absence of
    its Contributions.

This License does not grant any rights in the trademarks, service marks,
or logos of any Contributor (except as may be necessary to comply with
the notice requirements in Section 3.4).

2.4. Subsequent Licenses

No Contributor makes additional grants as a result of Your choice to
distribute the Covered Software under a subsequent version of this
License (see Section 10.2) or under the terms of a Secondary License (if
permitted under the terms of Section 3.3).

2.5. Representation

Each Contributor represents that the Contributor believes its
Contributions are its original creation(s) or it has sufficient rights
to grant the rights to its Contributions conveyed by this License.

2.6. Fair Use

This License is not intended to limit any rights You have under
applicable copyright doctrines of fair use, fair dealing, or other
equivalents.

2.7. Conditions

Sections 3.1, 3.2, 3.3, and 3.4 are conditions of the licenses granted
in Section 2.1.

3. Responsibilities
-------------------

3.1. Distribution of Source Form

All distribution of Covered Software in Source Code Form, including any
Modifications that You create or to which You contribute, must be under
the terms of this License. You must inform recipients that the Source
Code Form of the Covered Software is governed by the terms of this
License, and how they can obtain a copy of this License. You may not
attempt to alter or restrict the recipients' rights in the Source Code
Form.

3.2. Distribution of Executable Form

If You distribute Covered Software in Executable Form then:

(a) such Covered Software must also be made available in Source Code
    Form, as described in Section 3.1, and You must inform recipients of
    the Executable Form how they can obtain a copy of such Source Code
    Form by reasonable means in a timely manner, at a charge no more
    than the cost of distribution to the recipient; and

(b) You may distribute such Executable Form under the terms of this
    License, or sublicense it under different terms, provided that the
    license for the Executable Form does not attempt to limit or alter
    the recipients' rights in the Source Code Form under this License.

3.3. Distribution of a Larger Work

You may create and distribute a Larger Work under terms of Your choice,
provided that You also comply with the requirements of this License for
the Covered Software. If the Larger Work is a combination of Covered
Software with a work governed by one or more Secondary Licenses, and the
Covered Software is not Incompatible With Secondary Licenses, this
License permits You to additionally distribute such Covered Software
under the terms of such Secondary License(s), so that the recipient of
the Larger Work may, at their option, further distribute the Covered
Software under the terms of either this License or such Secondary
License(s).

3.4. Notices

You may not remove or alter the substance of any license notices
(including copyright notices, patent notices, disclaimers of warranty,
or limitations of liability) contained within the Source Code Form of
the Covered Software, except that You may alter any license notices to
the extent required to remedy known factual inaccuracies.

3.5. Application of Additional Terms

You may choose to offer, and to charge a fee for, warranty, support,
indemnity or liability obligations to one or more recipients of Covered
Software. However, You may do so only on Your own behalf, and not on
behalf of any Contributor. You must make it absolutely clear that any
such warranty, support, indemnity, or liability obligation is offered by
You alone, and You hereby agree to indemnify every Contributor for any
liability incurred by such Contributor as a result of warranty, support,
indemnity or liability terms You offer. You may include additional
disclaimers of warranty and limitations of liability specific to any
jurisdiction.

4. Inability to Comply Due to Statute or Regulation
---------------------------------------------------

If it is impossible for You to comply with any of the terms of this
License with respect to some or all of the Covered Software due to
statute, judicial order, or regulation then You must: (a) comply with
the terms of this License to the maximum extent possible; and (b)
describe the limitations and the code they affect. Such description must
be placed in a text file included with all distributions of the Covered
Software under this License. Except to the extent prohibited by statute
or regulation, such description must be sufficiently detailed for a
recipient of ordinary skill to be able to understand it.

5. Termination
--------------

5.1. The rights granted under this License will terminate automatically
if You fail to comply with any of its terms. However, if You become
compliant, then the rights granted under this License from a particular
Contributor are reinstated (a) provisionally, unless and until such
Contributor explicitly and finally terminates Your grants, and (b) on an
ongoing basis, if such Contributor fails to notify You of the
non-compliance by some reasonable means prior to 60 days after You have
come back into compliance. Moreover, Your grants from a particular
Contributor are reinstated on an ongoing basis if such Contributor
notifies You of the non-compliance by some reasonable means, this is the
first time You have received notice of non-compliance with this License
from such Contributor, and You become compliant prior to 30 days after
Your receipt of the notice.

5.2. If You initiate litigation against any entity by asserting a patent
infringement claim (excluding declaratory judgment actions,
counter-claims, and cross-claims) alleging that a Contributor Version
directly or indirectly infringes any patent, then the rights granted to
You by any and all Contributors for the Covered Software under Section
2.1 of this License shall terminate.

5.3. In the event of termination under Sections 5.1 or 5.2 above, all
end user license agreements (excluding distributors and resellers) which
have been validly granted by You or Your distributors under this License
prior to termination shall survive termination.

************************************************************************
*                                                                      *
*  6. Disclaimer of Warranty                                           *
*  -------------------------                                           *
*                                                                      *
*  Covered Software is provided under this License on an "as is"       *
*  basis, without warranty of any kind, either expressed, implied, or  *
*  statutory, including, without limitation, warranties that the       *
*  Covered Software is free of defects, merchantable, fit for a        *
*  particular purpose or non-infringing. The entire risk as to the     *
*  quality and performance of the Covered Software is with You.        *
*  Should any Covered Software prove defective in any respect, You     *
*  (not any Contributor) assume the cost of any necessary servicing,   *
*  repair, or correction. This disclaimer of warranty constitutes an   *
*  essential part of this License. No use of any Covered Software is   *
*  authorized under this License except under this disclaimer.         *
*                                                                      *
************************************************************************

************************************************************************
*                                                                      *
*  7. Limitation of Liability                                          *
*  --------------------------                                          *
*                                                                      *
*  Under no circumstances and under no legal theory, whether tort      *
*  (including negligence), contract, or otherwise, shall any           *
*  Contributor, or anyone who distributes Covered Software as          *
*  permitted above, be liable to You for any direct, indirect,         *
*  special, incidental, or consequential damages of any character      *
*  including, without limitation, damages for lost profits, loss of    *
*  goodwill, work stoppage, computer failure or malfunction, or any    *
*  and all other commercial damages or losses, even if such party      *
*  shall have been informed of the possibility of such damages. This   *
*  limitation of liability shall not apply to liability for death or   *
*  personal injury resulting from such party's negligence to the       *
*  extent applicable law prohibits such limitation. Some               *
*  jurisdictions do not allow the exclusion or limitation of           *
*  incidental or consequential damages, so this exclusion and          *
*  limitation may not apply to You.                                    *
*                                                                      *
************************************************************************

8. Litigation
-------------

Any litigation relating to this License may be brought only in the
courts of a jurisdiction where the defendant maintains its principal
place of business and such litigation shall be governed by laws of that
jurisdiction, without reference to its conflict-of-law provisions.
Nothing in this Section shall prevent a party's ability to bring
cross-claims or counter-claims.

9. Miscellaneous
----------------

This License represents the complete agreement concerning the subject
matter hereof. If any provision of this License is held to be
unenforceable, such provision shall be reformed only to the extent
necessary to make it enforceable. Any law or regulation which provides
that the language of a contract shall be construed against the drafter
shall not be used to construe this License against a Contributor.

10. Versions of the License
---------------------------

10.1. New Versions

Mozilla Foundation is the license steward. Except as provided in Section
10.3, no one other than the license steward has the right to modify or
publish new versions of this License. Each version will be given a
distinguishing version number.

10.2. Effect of New Versions

You may distribute the Covered Software under the terms of the version
of the License under which You originally received the Covered Software,
or under the terms of any subsequent version published by the license
steward.

10.3. Modified Versions

If you create software not governed by this License, and you want to
create a new license for such software, you may create and use a
modified version of this License if you rename the license and remove
any references to the name of the license steward (except to note that
such modified license differs from this License).

10.4. Distributing Source Code Form that is Incompatible With Secondary
Licenses

If You choose to distribute Source Code Form that is Incompatible With
Secondary Licenses under the terms of this version of the License, the
notice described in Exhibit B of this License must be attached.

Exhibit A - Source Code Form License Notice
-------------------------------------------

  This Source Code Form is subject to the terms of the Mozilla Public
  License, v. 2.0. If a copy of the MPL was not distributed with this
  file, You can obtain one at http://mozilla.org/MPL/2.0/.

If it is not possible or desirable to put the notice in a particular
file, then You may include the notice in a location (such as a LICENSE
file in a relevant directory) where a recipient would be likely to look
for such a notice.

You may add additional accurate notices of copyright ownership.

Exhibit B - "Incompatible With Secondary Licenses" Notice
---------------------------------------------------------

  This Source Code Form is "Incompatible With Secondary Licenses", as
  defined by the Mozilla Public License, v. 2.0.
```

### Bundle license text 3 (0BSD)

- tslib 2.3.0: Copyright (c) Microsoft Corporation.
- tslib 2.8.1: Copyright (c) Microsoft Corporation.

```text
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

### Bundle license text 4 (Apache-2.0)

- @atlaskit/pragmatic-drag-and-drop 2.0.1: Copyright 2022 Atlassian Pty Ltd
- idb-keyval 6.2.5: Copyright 2016, Jake Archibald
- idb-keyval 6.3.0: Copyright 2016, Jake Archibald
- fast-diff 1.1.2: Jason Chen

```text
Licensed under the Apache License, Version 2.0 (the "License"); you may not use this file except in
compliance with the License. You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software distributed under the License is
distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
implied. See the License for the specific language governing permissions and limitations under the
License.
```

### Bundle license text 5 (Apache-2.0)

- @editorjs/editorjs 2.28.2: Copyright © 2015-present CodeX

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

### Bundle license text 6 (Apache-2.0)

- @internationalized/date 3.12.2: Copyright 2019 Adobe
- @internationalized/date 3.12.3: Copyright 2019 Adobe
- @internationalized/date 3.12.4: Copyright 2019 Adobe
- @internationalized/number 3.6.7: Copyright 2019 Adobe
- @internationalized/number 3.6.8: Copyright 2019 Adobe
- @swc/helpers 0.5.23: Copyright 2024 SWC contributors.
- fast-diff 1.3.0: Copyright 2014-2023 Jason Chen
- localforage 1.10.0: Copyright 2014 Mozilla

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
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.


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

### Bundle license text 7 (Apache-2.0)

- echarts 6.1.0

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
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.





========================================================================
Apache ECharts Subcomponents:

The Apache ECharts project contains subcomponents with separate copyright
notices and license terms. Your use of the source code for these
subcomponents is also subject to the terms and conditions of the following
licenses.

BSD 3-Clause (d3.js):
The following files embed [d3.js](https://github.com/d3/d3) BSD 3-Clause:
    `/src/chart/treemap/treemapLayout.ts`,
    `/src/chart/tree/layoutHelper.ts`,
    `/src/chart/graph/forceHelper.ts`,
    `/src/util/number.ts`
See `/licenses/LICENSE-d3` for details of the license.
```

### Bundle license text 8 (Apache-2.0)

- echarts 6.1.0: Copyright 2017-2026 The Apache Software Foundation

```text
Apache ECharts

This product includes software developed at
The Apache Software Foundation (https://www.apache.org/).
```

### Bundle license text 9 (Apache-2.0)

- html5-qrcode 2.3.8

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
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [2020] [MINHAZ <minhazav@gmail.com>]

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

### Bundle license text 10 (Apache-2.0)

- typescript 5.9.3

```text
Apache License

Version 2.0, January 2004

http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

"License" shall mean the terms and conditions for use, reproduction, and distribution as defined by Sections 1 through 9 of this document.

"Licensor" shall mean the copyright owner or entity authorized by the copyright owner that is granting the License.

"Legal Entity" shall mean the union of the acting entity and all other entities that control, are controlled by, or are under common control with that entity. For the purposes of this definition, "control" means (i) the power, direct or indirect, to cause the direction or management of such entity, whether by contract or otherwise, or (ii) ownership of fifty percent (50%) or more of the outstanding shares, or (iii) beneficial ownership of such entity.

"You" (or "Your") shall mean an individual or Legal Entity exercising permissions granted by this License.

"Source" form shall mean the preferred form for making modifications, including but not limited to software source code, documentation source, and configuration files.

"Object" form shall mean any form resulting from mechanical transformation or translation of a Source form, including but not limited to compiled object code, generated documentation, and conversions to other media types.

"Work" shall mean the work of authorship, whether in Source or Object form, made available under the License, as indicated by a copyright notice that is included in or attached to the work (an example is provided in the Appendix below).

"Derivative Works" shall mean any work, whether in Source or Object form, that is based on (or derived from) the Work and for which the editorial revisions, annotations, elaborations, or other modifications represent, as a whole, an original work of authorship. For the purposes of this License, Derivative Works shall not include works that remain separable from, or merely link (or bind by name) to the interfaces of, the Work and Derivative Works thereof.

"Contribution" shall mean any work of authorship, including the original version of the Work and any modifications or additions to that Work or Derivative Works thereof, that is intentionally submitted to Licensor for inclusion in the Work by the copyright owner or by an individual or Legal Entity authorized to submit on behalf of the copyright owner. For the purposes of this definition, "submitted" means any form of electronic, verbal, or written communication sent to the Licensor or its representatives, including but not limited to communication on electronic mailing lists, source code control systems, and issue tracking systems that are managed by, or on behalf of, the Licensor for the purpose of discussing and improving the Work, but excluding communication that is conspicuously marked or otherwise designated in writing by the copyright owner as "Not a Contribution."

"Contributor" shall mean Licensor and any individual or Legal Entity on behalf of whom a Contribution has been received by Licensor and subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of this License, each Contributor hereby grants to You a perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable copyright license to reproduce, prepare Derivative Works of, publicly display, publicly perform, sublicense, and distribute the Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of this License, each Contributor hereby grants to You a perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable (except as stated in this section) patent license to make, have made, use, offer to sell, sell, import, and otherwise transfer the Work, where such license applies only to those patent claims licensable by such Contributor that are necessarily infringed by their Contribution(s) alone or by combination of their Contribution(s) with the Work to which such Contribution(s) was submitted. If You institute patent litigation against any entity (including a cross-claim or counterclaim in a lawsuit) alleging that the Work or a Contribution incorporated within the Work constitutes direct or contributory patent infringement, then any patent licenses granted to You under this License for that Work shall terminate as of the date such litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the Work or Derivative Works thereof in any medium, with or without modifications, and in Source or Object form, provided that You meet the following conditions:

You must give any other recipients of the Work or Derivative Works a copy of this License; and

You must cause any modified files to carry prominent notices stating that You changed the files; and

You must retain, in the Source form of any Derivative Works that You distribute, all copyright, patent, trademark, and attribution notices from the Source form of the Work, excluding those notices that do not pertain to any part of the Derivative Works; and

If the Work includes a "NOTICE" text file as part of its distribution, then any Derivative Works that You distribute must include a readable copy of the attribution notices contained within such NOTICE file, excluding those notices that do not pertain to any part of the Derivative Works, in at least one of the following places: within a NOTICE text file distributed as part of the Derivative Works; within the Source form or documentation, if provided along with the Derivative Works; or, within a display generated by the Derivative Works, if and wherever such third-party notices normally appear. The contents of the NOTICE file are for informational purposes only and do not modify the License. You may add Your own attribution notices within Derivative Works that You distribute, alongside or as an addendum to the NOTICE text from the Work, provided that such additional attribution notices cannot be construed as modifying the License. You may add Your own copyright statement to Your modifications and may provide additional or different license terms and conditions for use, reproduction, or distribution of Your modifications, or for any such Derivative Works as a whole, provided Your use, reproduction, and distribution of the Work otherwise complies with the conditions stated in this License.

5. Submission of Contributions. Unless You explicitly state otherwise, any Contribution intentionally submitted for inclusion in the Work by You to the Licensor shall be under the terms and conditions of this License, without any additional terms or conditions. Notwithstanding the above, nothing herein shall supersede or modify the terms of any separate license agreement you may have executed with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade names, trademarks, service marks, or product names of the Licensor, except as required for reasonable and customary use in describing the origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or agreed to in writing, Licensor provides the Work (and each Contributor provides its Contributions) on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied, including, without limitation, any warranties or conditions of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A PARTICULAR PURPOSE. You are solely responsible for determining the appropriateness of using or redistributing the Work and assume any risks associated with Your exercise of permissions under this License.

8. Limitation of Liability. In no event and under no legal theory, whether in tort (including negligence), contract, or otherwise, unless required by applicable law (such as deliberate and grossly negligent acts) or agreed to in writing, shall any Contributor be liable to You for damages, including any direct, indirect, special, incidental, or consequential damages of any character arising as a result of this License or out of the use or inability to use the Work (including but not limited to damages for loss of goodwill, work stoppage, computer failure or malfunction, or any and all other commercial damages or losses), even if such Contributor has been advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing the Work or Derivative Works thereof, You may choose to offer, and charge a fee for, acceptance of support, warranty, indemnity, or other liability obligations and/or rights consistent with this License. However, in accepting such obligations, You may act only on Your own behalf and on Your sole responsibility, not on behalf of any other Contributor, and only if You agree to indemnify, defend, and hold each Contributor harmless for any liability incurred by, or claims asserted against, such Contributor by reason of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS
```

### Bundle license text 11 (BSD-2-Clause)

- Leaflet 1.2.0 (`public/js/lib/leaflet/`): Copyright (c) 2010-2016, Vladimir Agafonkin; Copyright (c) 2010-2011, CloudMade; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without modification, are
permitted provided that the following conditions are met:

   1. Redistributions of source code must retain the above copyright notice, this list of
      conditions and the following disclaimer.

   2. Redistributions in binary form must reproduce the above copyright notice, this list
      of conditions and the following disclaimer in the documentation and/or other materials
      provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY
EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE
COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR
TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 12 (BSD-2-Clause)

- entities 2.2.0: Copyright (c) Felix Böhm; All rights reserved.
- entities 7.0.1: Copyright (c) Felix Böhm; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.

Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

THIS IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS,
EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 13 (BSD-2-Clause)

- leaflet 1.9.4: Copyright (c) 2010-2023, Volodymyr Agafonkin; Copyright (c) 2010-2011, CloudMade; All rights reserved.

```text
BSD 2-Clause License


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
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

### Bundle license text 14 (BSD-3-Clause)

- ace-builds 1.31.2: Copyright (c) 2010, Ajax.org B.V.; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:
    * Redistributions of source code must retain the above copyright
      notice, this list of conditions and the following disclaimer.
    * Redistributions in binary form must reproduce the above copyright
      notice, this list of conditions and the following disclaimer in the
      documentation and/or other materials provided with the distribution.
    * Neither the name of Ajax.org B.V. nor the
      names of its contributors may be used to endorse or promote products
      derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL AJAX.ORG B.V. BE LIABLE FOR ANY
DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 15 (BSD-3-Clause)

- charenc 0.0.2: Copyright © 2011, Paul Vorbach. All rights reserved.; Copyright © 2009, Jeff Mott. All rights reserved.; All rights reserved.
- crypt 0.0.2: Copyright © 2011, Paul Vorbach. All rights reserved.; Copyright © 2009, Jeff Mott. All rights reserved.; All rights reserved.
- md5 2.3.0: Copyright © 2011-2012, Paul Vorbach.; Copyright © 2009, Jeff Mott.; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.
* Redistributions in binary form must reproduce the above copyright notice, this
  list of conditions and the following disclaimer in the documentation and/or
  other materials provided with the distribution.
* Neither the name Crypto-JS nor the names of its contributors may be used to
  endorse or promote products derived from this software without specific prior
  written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 16 (BSD-3-Clause)

- d3-ease 3.0.1: Copyright 2010-2021 Mike Bostock; Copyright 2001 Robert Penner; All rights reserved.
- d3-ease 3.0.2: Copyright 2010-2026 Mike Bostock; Copyright 2001 Robert Penner; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the name of the author nor the names of contributors may be used to
  endorse or promote products derived from this software without specific prior
  written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 17 (BSD-3-Clause)

- highlight.js 10.7.3: Copyright (c) 2006, Ivan Sagalaev.; All rights reserved.
- highlight.js 11.11.1: Copyright (c) 2006, Ivan Sagalaev.; All rights reserved.
- highlight.js 11.11.2: Copyright (c) 2006, Ivan Sagalaev.; All rights reserved.
- highlight.js 11.12.0: Copyright (c) 2006, Ivan Sagalaev.; All rights reserved.
- zrender 6.1.0: Copyright (c) 2017, Baidu Inc.; All rights reserved.

```text
BSD 3-Clause License


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the name of the copyright holder nor the names of its
  contributors may be used to endorse or promote products derived from
  this software without specific prior written permission.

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

### Bundle license text 18 (BSD-3-Clause)

- parchment 1.1.4: Copyright (c) 2015, Jason Chen; All rights reserved.
- parchment 3.0.0: Copyright (c) 2015-2021, Jason Chen; Copyright (c) 2022-2024, Slab, Inc.; All rights reserved.
- quill 1.3.7: Copyright (c) 2014, Jason Chen; Copyright (c) 2013, salesforce.com; All rights reserved.
- quill 2.0.3: Copyright (c) 2017-2024, Slab; Copyright (c) 2014, Jason Chen; Copyright (c) 2013, salesforce.com; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

1. Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 19 (BSD-3-Clause)

- source-map-js 1.0.2: Copyright (c) 2009-2011, Mozilla Foundation and contributors; All rights reserved.
- source-map-js 1.2.1: Copyright (c) 2009-2011, Mozilla Foundation and contributors; All rights reserved.
- source-map-js 1.2.2: Copyright (c) 2009-2011, Mozilla Foundation and contributors; All rights reserved.

```text
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the names of the Mozilla Foundation nor the names of project
  contributors may be used to endorse or promote products derived from this
  software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 20 (ISC)

- d3-color 3.1.0: Copyright 2010-2022 Mike Bostock
- d3-color 3.1.1: Copyright 2010-2026 Mike Bostock
- d3-dispatch 3.0.1: Copyright 2010-2021 Mike Bostock
- d3-dispatch 3.0.2: Copyright 2010-2026 Mike Bostock
- d3-drag 3.0.0: Copyright 2010-2021 Mike Bostock
- d3-drag 3.0.1: Copyright 2010-2026 Mike Bostock
- d3-interpolate 3.0.1: Copyright 2010-2021 Mike Bostock
- d3-interpolate 3.0.2: Copyright 2010-2026 Mike Bostock
- d3-selection 3.0.0: Copyright 2010-2021 Mike Bostock
- d3-selection 3.0.1: Copyright 2010-2026 Mike Bostock
- d3-timer 3.0.1: Copyright 2010-2021 Mike Bostock
- d3-timer 3.0.2: Copyright 2010-2026 Mike Bostock
- d3-transition 3.0.1: Copyright 2010-2021 Mike Bostock
- d3-transition 3.0.2: Copyright 2010-2026 Mike Bostock
- d3-zoom 3.0.0: Copyright 2010-2021 Mike Bostock
- d3-zoom 3.0.1: Copyright 2010-2026 Mike Bostock
- picocolors 1.1.1: Copyright (c) 2021-2024 Oleksii Raspopov, Kostiantyn Denysov, Anton Verinov

```text
Permission to use, copy, modify, and/or distribute this software for any purpose
with or without fee is hereby granted, provided that the above copyright notice
and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS
OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER
TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE.
```

### Bundle license text 21 (ISC)

- lucide-static 1.43.0: Copyright (c) 2026 Lucide Icons and Contributors; Copyright (c) 2013-present Cole Bemis
- lucide-static 1.45.0: Copyright (c) 2026 Lucide Icons and Contributors; Copyright (c) 2013-present Cole Bemis
- lucide-static 1.46.0: Copyright (c) 2026 Lucide Icons and Contributors; Copyright (c) 2013-present Cole Bemis
- lucide-static 1.47.0: Copyright (c) 2026 Lucide Icons and Contributors; Copyright (c) 2013-present Cole Bemis

```text
Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The following Lucide icons are derived from the Feather project:

airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out

The MIT License (MIT) (for the icons listed above)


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

### Bundle license text 22 (LGPL-2.1)

- qz-tray 2.2.3: QZ Industries, LLC

```text
                  GNU LESSER GENERAL PUBLIC LICENSE
                       Version 2.1, February 1999

 Copyright (C) 1991, 1999 Free Software Foundation, Inc.
 51 Franklin Street, Fifth Floor, Boston, MA  02110-1301  USA
 Everyone is permitted to copy and distribute verbatim copies
 of this license document, but changing it is not allowed.

[This is the first released version of the Lesser GPL.  It also counts
 as the successor of the GNU Library Public License, version 2, hence
 the version number 2.1.]

                            Preamble

  The licenses for most software are designed to take away your
freedom to share and change it.  By contrast, the GNU General Public
Licenses are intended to guarantee your freedom to share and change
free software--to make sure the software is free for all its users.

  This license, the Lesser General Public License, applies to some
specially designated software packages--typically libraries--of the
Free Software Foundation and other authors who decide to use it.  You
can use it too, but we suggest you first think carefully about whether
this license or the ordinary General Public License is the better
strategy to use in any particular case, based on the explanations below.

  When we speak of free software, we are referring to freedom of use,
not price.  Our General Public Licenses are designed to make sure that
you have the freedom to distribute copies of free software (and charge
for this service if you wish); that you receive source code or can get
it if you want it; that you can change the software and use pieces of
it in new free programs; and that you are informed that you can do
these things.

  To protect your rights, we need to make restrictions that forbid
distributors to deny you these rights or to ask you to surrender these
rights.  These restrictions translate to certain responsibilities for
you if you distribute copies of the library or if you modify it.

  For example, if you distribute copies of the library, whether gratis
or for a fee, you must give the recipients all the rights that we gave
you.  You must make sure that they, too, receive or can get the source
code.  If you link other code with the library, you must provide
complete object files to the recipients, so that they can relink them
with the library after making changes to the library and recompiling
it.  And you must show them these terms so they know their rights.

  We protect your rights with a two-step method: (1) we copyright the
library, and (2) we offer you this license, which gives you legal
permission to copy, distribute and/or modify the library.

  To protect each distributor, we want to make it very clear that
there is no warranty for the free library.  Also, if the library is
modified by someone else and passed on, the recipients should know
that what they have is not the original version, so that the original
author's reputation will not be affected by problems that might be
introduced by others.

  Finally, software patents pose a constant threat to the existence of
any free program.  We wish to make sure that a company cannot
effectively restrict the users of a free program by obtaining a
restrictive license from a patent holder.  Therefore, we insist that
any patent license obtained for a version of the library must be
consistent with the full freedom of use specified in this license.

  Most GNU software, including some libraries, is covered by the
ordinary GNU General Public License.  This license, the GNU Lesser
General Public License, applies to certain designated libraries, and
is quite different from the ordinary General Public License.  We use
this license for certain libraries in order to permit linking those
libraries into non-free programs.

  When a program is linked with a library, whether statically or using
a shared library, the combination of the two is legally speaking a
combined work, a derivative of the original library.  The ordinary
General Public License therefore permits such linking only if the
entire combination fits its criteria of freedom.  The Lesser General
Public License permits more lax criteria for linking other code with
the library.

  We call this license the "Lesser" General Public License because it
does Less to protect the user's freedom than the ordinary General
Public License.  It also provides other free software developers Less
of an advantage over competing non-free programs.  These disadvantages
are the reason we use the ordinary General Public License for many
libraries.  However, the Lesser license provides advantages in certain
special circumstances.

  For example, on rare occasions, there may be a special need to
encourage the widest possible use of a certain library, so that it becomes
a de-facto standard.  To achieve this, non-free programs must be
allowed to use the library.  A more frequent case is that a free
library does the same job as widely used non-free libraries.  In this
case, there is little to gain by limiting the free library to free
software only, so we use the Lesser General Public License.

  In other cases, permission to use a particular library in non-free
programs enables a greater number of people to use a large body of
free software.  For example, permission to use the GNU C Library in
non-free programs enables many more people to use the whole GNU
operating system, as well as its variant, the GNU/Linux operating
system.

  Although the Lesser General Public License is Less protective of the
users' freedom, it does ensure that the user of a program that is
linked with the Library has the freedom and the wherewithal to run
that program using a modified version of the Library.

  The precise terms and conditions for copying, distribution and
modification follow.  Pay close attention to the difference between a
"work based on the library" and a "work that uses the library".  The
former contains code derived from the library, whereas the latter must
be combined with the library in order to run.

                  GNU LESSER GENERAL PUBLIC LICENSE
   TERMS AND CONDITIONS FOR COPYING, DISTRIBUTION AND MODIFICATION

  0. This License Agreement applies to any software library or other
program which contains a notice placed by the copyright holder or
other authorized party saying it may be distributed under the terms of
this Lesser General Public License (also called "this License").
Each licensee is addressed as "you".

  A "library" means a collection of software functions and/or data
prepared so as to be conveniently linked with application programs
(which use some of those functions and data) to form executables.

  The "Library", below, refers to any such software library or work
which has been distributed under these terms.  A "work based on the
Library" means either the Library or any derivative work under
copyright law: that is to say, a work containing the Library or a
portion of it, either verbatim or with modifications and/or translated
straightforwardly into another language.  (Hereinafter, translation is
included without limitation in the term "modification".)

  "Source code" for a work means the preferred form of the work for
making modifications to it.  For a library, complete source code means
all the source code for all modules it contains, plus any associated
interface definition files, plus the scripts used to control compilation
and installation of the library.

  Activities other than copying, distribution and modification are not
covered by this License; they are outside its scope.  The act of
running a program using the Library is not restricted, and output from
such a program is covered only if its contents constitute a work based
on the Library (independent of the use of the Library in a tool for
writing it).  Whether that is true depends on what the Library does
and what the program that uses the Library does.

  1. You may copy and distribute verbatim copies of the Library's
complete source code as you receive it, in any medium, provided that
you conspicuously and appropriately publish on each copy an
appropriate copyright notice and disclaimer of warranty; keep intact
all the notices that refer to this License and to the absence of any
warranty; and distribute a copy of this License along with the
Library.

  You may charge a fee for the physical act of transferring a copy,
and you may at your option offer warranty protection in exchange for a
fee.

  2. You may modify your copy or copies of the Library or any portion
of it, thus forming a work based on the Library, and copy and
distribute such modifications or work under the terms of Section 1
above, provided that you also meet all of these conditions:

    a) The modified work must itself be a software library.

    b) You must cause the files modified to carry prominent notices
    stating that you changed the files and the date of any change.

    c) You must cause the whole of the work to be licensed at no
    charge to all third parties under the terms of this License.

    d) If a facility in the modified Library refers to a function or a
    table of data to be supplied by an application program that uses
    the facility, other than as an argument passed when the facility
    is invoked, then you must make a good faith effort to ensure that,
    in the event an application does not supply such function or
    table, the facility still operates, and performs whatever part of
    its purpose remains meaningful.

    (For example, a function in a library to compute square roots has
    a purpose that is entirely well-defined independent of the
    application.  Therefore, Subsection 2d requires that any
    application-supplied function or table used by this function must
    be optional: if the application does not supply it, the square
    root function must still compute square roots.)

These requirements apply to the modified work as a whole.  If
identifiable sections of that work are not derived from the Library,
and can be reasonably considered independent and separate works in
themselves, then this License, and its terms, do not apply to those
sections when you distribute them as separate works.  But when you
distribute the same sections as part of a whole which is a work based
on the Library, the distribution of the whole must be on the terms of
this License, whose permissions for other licensees extend to the
entire whole, and thus to each and every part regardless of who wrote
it.

Thus, it is not the intent of this section to claim rights or contest
your rights to work written entirely by you; rather, the intent is to
exercise the right to control the distribution of derivative or
collective works based on the Library.

In addition, mere aggregation of another work not based on the Library
with the Library (or with a work based on the Library) on a volume of
a storage or distribution medium does not bring the other work under
the scope of this License.

  3. You may opt to apply the terms of the ordinary GNU General Public
License instead of this License to a given copy of the Library.  To do
this, you must alter all the notices that refer to this License, so
that they refer to the ordinary GNU General Public License, version 2,
instead of to this License.  (If a newer version than version 2 of the
ordinary GNU General Public License has appeared, then you can specify
that version instead if you wish.)  Do not make any other change in
these notices.

  Once this change is made in a given copy, it is irreversible for
that copy, so the ordinary GNU General Public License applies to all
subsequent copies and derivative works made from that copy.

  This option is useful when you wish to copy part of the code of
the Library into a program that is not a library.

  4. You may copy and distribute the Library (or a portion or
derivative of it, under Section 2) in object code or executable form
under the terms of Sections 1 and 2 above provided that you accompany
it with the complete corresponding machine-readable source code, which
must be distributed under the terms of Sections 1 and 2 above on a
medium customarily used for software interchange.

  If distribution of object code is made by offering access to copy
from a designated place, then offering equivalent access to copy the
source code from the same place satisfies the requirement to
distribute the source code, even though third parties are not
compelled to copy the source along with the object code.

  5. A program that contains no derivative of any portion of the
Library, but is designed to work with the Library by being compiled or
linked with it, is called a "work that uses the Library".  Such a
work, in isolation, is not a derivative work of the Library, and
therefore falls outside the scope of this License.

  However, linking a "work that uses the Library" with the Library
creates an executable that is a derivative of the Library (because it
contains portions of the Library), rather than a "work that uses the
library".  The executable is therefore covered by this License.
Section 6 states terms for distribution of such executables.

  When a "work that uses the Library" uses material from a header file
that is part of the Library, the object code for the work may be a
derivative work of the Library even though the source code is not.
Whether this is true is especially significant if the work can be
linked without the Library, or if the work is itself a library.  The
threshold for this to be true is not precisely defined by law.

  If such an object file uses only numerical parameters, data
structure layouts and accessors, and small macros and small inline
functions (ten lines or less in length), then the use of the object
file is unrestricted, regardless of whether it is legally a derivative
work.  (Executables containing this object code plus portions of the
Library will still fall under Section 6.)

  Otherwise, if the work is a derivative of the Library, you may
distribute the object code for the work under the terms of Section 6.
Any executables containing that work also fall under Section 6,
whether or not they are linked directly with the Library itself.

  6. As an exception to the Sections above, you may also combine or
link a "work that uses the Library" with the Library to produce a
work containing portions of the Library, and distribute that work
under terms of your choice, provided that the terms permit
modification of the work for the customer's own use and reverse
engineering for debugging such modifications.

  You must give prominent notice with each copy of the work that the
Library is used in it and that the Library and its use are covered by
this License.  You must supply a copy of this License.  If the work
during execution displays copyright notices, you must include the
copyright notice for the Library among them, as well as a reference
directing the user to the copy of this License.  Also, you must do one
of these things:

    a) Accompany the work with the complete corresponding
    machine-readable source code for the Library including whatever
    changes were used in the work (which must be distributed under
    Sections 1 and 2 above); and, if the work is an executable linked
    with the Library, with the complete machine-readable "work that
    uses the Library", as object code and/or source code, so that the
    user can modify the Library and then relink to produce a modified
    executable containing the modified Library.  (It is understood
    that the user who changes the contents of definitions files in the
    Library will not necessarily be able to recompile the application
    to use the modified definitions.)

    b) Use a suitable shared library mechanism for linking with the
    Library.  A suitable mechanism is one that (1) uses at run time a
    copy of the library already present on the user's computer system,
    rather than copying library functions into the executable, and (2)
    will operate properly with a modified version of the library, if
    the user installs one, as long as the modified version is
    interface-compatible with the version that the work was made with.

    c) Accompany the work with a written offer, valid for at
    least three years, to give the same user the materials
    specified in Subsection 6a, above, for a charge no more
    than the cost of performing this distribution.

    d) If distribution of the work is made by offering access to copy
    from a designated place, offer equivalent access to copy the above
    specified materials from the same place.

    e) Verify that the user has already received a copy of these
    materials or that you have already sent this user a copy.

  For an executable, the required form of the "work that uses the
Library" must include any data and utility programs needed for
reproducing the executable from it.  However, as a special exception,
the materials to be distributed need not include anything that is
normally distributed (in either source or binary form) with the major
components (compiler, kernel, and so on) of the operating system on
which the executable runs, unless that component itself accompanies
the executable.

  It may happen that this requirement contradicts the license
restrictions of other proprietary libraries that do not normally
accompany the operating system.  Such a contradiction means you cannot
use both them and the Library together in an executable that you
distribute.

  7. You may place library facilities that are a work based on the
Library side-by-side in a single library together with other library
facilities not covered by this License, and distribute such a combined
library, provided that the separate distribution of the work based on
the Library and of the other library facilities is otherwise
permitted, and provided that you do these two things:

    a) Accompany the combined library with a copy of the same work
    based on the Library, uncombined with any other library
    facilities.  This must be distributed under the terms of the
    Sections above.

    b) Give prominent notice with the combined library of the fact
    that part of it is a work based on the Library, and explaining
    where to find the accompanying uncombined form of the same work.

  8. You may not copy, modify, sublicense, link with, or distribute
the Library except as expressly provided under this License.  Any
attempt otherwise to copy, modify, sublicense, link with, or
distribute the Library is void, and will automatically terminate your
rights under this License.  However, parties who have received copies,
or rights, from you under this License will not have their licenses
terminated so long as such parties remain in full compliance.

  9. You are not required to accept this License, since you have not
signed it.  However, nothing else grants you permission to modify or
distribute the Library or its derivative works.  These actions are
prohibited by law if you do not accept this License.  Therefore, by
modifying or distributing the Library (or any work based on the
Library), you indicate your acceptance of this License to do so, and
all its terms and conditions for copying, distributing or modifying
the Library or works based on it.

  10. Each time you redistribute the Library (or any work based on the
Library), the recipient automatically receives a license from the
original licensor to copy, distribute, link with or modify the Library
subject to these terms and conditions.  You may not impose any further
restrictions on the recipients' exercise of the rights granted herein.
You are not responsible for enforcing compliance by third parties with
this License.

  11. If, as a consequence of a court judgment or allegation of patent
infringement or for any other reason (not limited to patent issues),
conditions are imposed on you (whether by court order, agreement or
otherwise) that contradict the conditions of this License, they do not
excuse you from the conditions of this License.  If you cannot
distribute so as to satisfy simultaneously your obligations under this
License and any other pertinent obligations, then as a consequence you
may not distribute the Library at all.  For example, if a patent
license would not permit royalty-free redistribution of the Library by
all those who receive copies directly or indirectly through you, then
the only way you could satisfy both it and this License would be to
refrain entirely from distribution of the Library.

If any portion of this section is held invalid or unenforceable under any
particular circumstance, the balance of the section is intended to apply,
and the section as a whole is intended to apply in other circumstances.

It is not the purpose of this section to induce you to infringe any
patents or other property right claims or to contest validity of any
such claims; this section has the sole purpose of protecting the
integrity of the free software distribution system which is
implemented by public license practices.  Many people have made
generous contributions to the wide range of software distributed
through that system in reliance on consistent application of that
system; it is up to the author/donor to decide if he or she is willing
to distribute software through any other system and a licensee cannot
impose that choice.

This section is intended to make thoroughly clear what is believed to
be a consequence of the rest of this License.

  12. If the distribution and/or use of the Library is restricted in
certain countries either by patents or by copyrighted interfaces, the
original copyright holder who places the Library under this License may add
an explicit geographical distribution limitation excluding those countries,
so that distribution is permitted only in or among countries not thus
excluded.  In such case, this License incorporates the limitation as if
written in the body of this License.

  13. The Free Software Foundation may publish revised and/or new
versions of the Lesser General Public License from time to time.
Such new versions will be similar in spirit to the present version,
but may differ in detail to address new problems or concerns.

Each version is given a distinguishing version number.  If the Library
specifies a version number of this License which applies to it and
"any later version", you have the option of following the terms and
conditions either of that version or of any later version published by
the Free Software Foundation.  If the Library does not specify a
license version number, you may choose any version ever published by
the Free Software Foundation.

  14. If you wish to incorporate parts of the Library into other free
programs whose distribution conditions are incompatible with these,
write to the author to ask for permission.  For software which is
copyrighted by the Free Software Foundation, write to the Free
Software Foundation; we sometimes make exceptions for this.  Our
decision will be guided by the two goals of preserving the free status
of all derivatives of our free software and of promoting the sharing
and reuse of software generally.

                            NO WARRANTY

  15. BECAUSE THE LIBRARY IS LICENSED FREE OF CHARGE, THERE IS NO
WARRANTY FOR THE LIBRARY, TO THE EXTENT PERMITTED BY APPLICABLE LAW.
EXCEPT WHEN OTHERWISE STATED IN WRITING THE COPYRIGHT HOLDERS AND/OR
OTHER PARTIES PROVIDE THE LIBRARY "AS IS" WITHOUT WARRANTY OF ANY
KIND, EITHER EXPRESSED OR IMPLIED, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
PURPOSE.  THE ENTIRE RISK AS TO THE QUALITY AND PERFORMANCE OF THE
LIBRARY IS WITH YOU.  SHOULD THE LIBRARY PROVE DEFECTIVE, YOU ASSUME
THE COST OF ALL NECESSARY SERVICING, REPAIR OR CORRECTION.

  16. IN NO EVENT UNLESS REQUIRED BY APPLICABLE LAW OR AGREED TO IN
WRITING WILL ANY COPYRIGHT HOLDER, OR ANY OTHER PARTY WHO MAY MODIFY
AND/OR REDISTRIBUTE THE LIBRARY AS PERMITTED ABOVE, BE LIABLE TO YOU
FOR DAMAGES, INCLUDING ANY GENERAL, SPECIAL, INCIDENTAL OR
CONSEQUENTIAL DAMAGES ARISING OUT OF THE USE OR INABILITY TO USE THE
LIBRARY (INCLUDING BUT NOT LIMITED TO LOSS OF DATA OR DATA BEING
RENDERED INACCURATE OR LOSSES SUSTAINED BY YOU OR THIRD PARTIES OR A
FAILURE OF THE LIBRARY TO OPERATE WITH ANY OTHER SOFTWARE), EVEN IF
SUCH HOLDER OR OTHER PARTY HAS BEEN ADVISED OF THE POSSIBILITY OF SUCH
DAMAGES.

                     END OF TERMS AND CONDITIONS

           How to Apply These Terms to Your New Libraries

  If you develop a new library, and you want it to be of the greatest
possible use to the public, we recommend making it free software that
everyone can redistribute and change.  You can do so by permitting
redistribution under these terms (or, alternatively, under the terms of the
ordinary General Public License).

  To apply these terms, attach the following notices to the library.  It is
safest to attach them to the start of each source file to most effectively
convey the exclusion of warranty; and each file should have at least the
"copyright" line and a pointer to where the full notice is found.

    <one line to give the library's name and a brief idea of what it does.>
    Copyright (C) <year>  <name of author>

    This library is free software; you can redistribute it and/or
    modify it under the terms of the GNU Lesser General Public
    License as published by the Free Software Foundation; either
    version 2.1 of the License, or (at your option) any later version.

    This library is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
    Lesser General Public License for more details.

    You should have received a copy of the GNU Lesser General Public
    License along with this library; if not, write to the Free Software
    Foundation, Inc., 51 Franklin Street, Fifth Floor, Boston, MA  02110-1301  USA

Also add information on how to contact you by electronic and paper mail.

You should also get your employer (if you work as a programmer) or your
school, if any, to sign a "copyright disclaimer" for the library, if
necessary.  Here is a sample; alter the names:

  Yoyodyne, Inc., hereby disclaims all copyright interest in the
  library `Frob' (a library for tweaking knobs) written by James Random Hacker.

  <signature of Ty Coon>, 1 April 1990
  Ty Coon, President of Vice

That's all there is to it!
```

### Bundle license text 23 (MIT)

- @antfu/install-pkg 1.1.0: Copyright (c) 2021 Anthony Fu <https://github.com/antfu>
- @antfu/install-pkg 2.0.1: Copyright (c) 2021 Anthony Fu <https://github.com/antfu>
- @babel/helper-string-parser 7.23.4: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/helper-string-parser 7.29.14: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/helper-string-parser 7.29.7: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/helper-validator-identifier 7.22.20: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/helper-validator-identifier 7.29.7: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/parser 7.23.4: Copyright (C) 2012-2014 by various contributors (see AUTHORS)
- @babel/parser 7.29.14: Copyright (C) 2012-2014 by various contributors (see AUTHORS)
- @babel/parser 7.29.8: Copyright (C) 2012-2014 by various contributors (see AUTHORS)
- @babel/parser 7.29.9: Copyright (C) 2012-2014 by various contributors (see AUTHORS)
- @babel/runtime 7.29.7: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/types 7.29.14: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @babel/types 7.29.8: Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @codemirror/autocomplete 6.20.3: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/commands 6.10.4: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/commands 6.11.0: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lang-css 6.3.1: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lang-html 6.4.12: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lang-javascript 6.2.5: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lang-json 6.0.2: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lang-python 6.2.1: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lang-vue 0.1.3: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/language 6.12.4: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/lint 6.9.7: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/search 6.7.1: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/search 6.7.2: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/state 6.7.1: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/state 6.7.4: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/view 6.43.11: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @codemirror/view 6.43.8: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- @cropper/element 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-canvas 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-canvas 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-canvas 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-crosshair 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-crosshair 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-crosshair 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-grid 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-grid 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-grid 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-handle 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-handle 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-handle 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-image 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-image 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-image 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-selection 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-selection 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-selection 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-shade 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-shade 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-shade 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-viewer 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/element-viewer 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/element-viewer 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/elements 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/elements 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/elements 2.3.1: Copyright 2015-present Chen Fengyuan
- @cropper/utils 2.1.1: Copyright 2015-present Chen Fengyuan
- @cropper/utils 2.2.0: Copyright 2015-present Chen Fengyuan
- @cropper/utils 2.3.1: Copyright 2015-present Chen Fengyuan
- @floating-ui/core 1.7.5: Copyright (c) 2021-present Floating UI contributors
- @floating-ui/core 1.8.0: Copyright (c) 2021-present Floating UI contributors
- @floating-ui/dom 1.7.6: Copyright (c) 2021-present Floating UI contributors
- @floating-ui/dom 1.8.0: Copyright (c) 2021-present Floating UI contributors
- @floating-ui/utils 0.2.11: Copyright (c) 2021-present Floating UI contributors
- @floating-ui/utils 0.2.12: Copyright (c) 2021-present Floating UI contributors
- @floating-ui/vue 1.1.11: Copyright (c) 2021 Floating UI contributors
- @fullcalendar/core 6.1.11: Copyright (c) 2021 Adam Shaw
- @fullcalendar/daygrid 6.1.11: Copyright (c) 2021 Adam Shaw
- @fullcalendar/interaction 6.1.11: Copyright (c) 2021 Adam Shaw
- @fullcalendar/list 6.1.11: Copyright (c) 2021 Adam Shaw
- @fullcalendar/timegrid 6.1.11: Copyright (c) 2021 Adam Shaw
- @iconify/types 2.0.0: Copyright (c) 2021 - 2022 Vjacheslav Trushkin / Iconify OÜ
- @iconify/utils 3.1.3: Copyright (c) 2021-PRESENT Vjacheslav Trushkin
- @iconify/utils 3.1.4: Copyright (c) 2021-PRESENT Vjacheslav Trushkin
- @iconify/utils 3.1.7: Copyright (c) 2021-PRESENT Vjacheslav Trushkin
- @jridgewell/gen-mapping 0.3.13: Copyright 2024 Justin Ridgewell
- @jridgewell/remapping 2.3.5: Copyright 2024 Justin Ridgewell
- @jridgewell/resolve-uri 3.1.2: Copyright 2019 Justin Ridgewell
- @jridgewell/sourcemap-codec 1.5.5: Copyright 2024 Justin Ridgewell
- @jridgewell/sourcemap-codec 1.6.0: Copyright 2024 Justin Ridgewell
- @jridgewell/trace-mapping 0.3.31: Copyright 2024 Justin Ridgewell
- @lezer/common 1.5.2: Copyright (C) 2018 by Marijn Haverbeke and others
- @lezer/css 1.3.6: Copyright (C) 2018 by Marijn Haverbeke and others
- @lezer/highlight 1.2.3: Copyright (C) 2018 by Marijn Haverbeke and others
- @lezer/html 1.3.13: Copyright (C) 2018 by Marijn Haverbeke and others
- @lezer/javascript 1.5.4: Copyright (C) 2018 by Marijn Haverbeke and others
- @lezer/json 1.0.3: Copyright (C) 2020 by Marijn Haverbeke, Arun Srinivasan, and others
- @lezer/lr 1.4.10: Copyright (C) 2018 by Marijn Haverbeke and others
- @lezer/python 1.1.19: Copyright (C) 2020 by Marijn Haverbeke and others
- @marijn/find-cluster-break 1.0.3: Copyright (C) 2024 by Marijn Haverbeke
- @marijn/find-cluster-break 1.0.4: Copyright (C) 2024 by Marijn Haverbeke
- @popperjs/core 2.11.8: Copyright (c) 2019 Federico Zivolo
- @replit/codemirror-indentation-markers 6.5.3: Copyright (c) 2022 Replit
- @sentry/browser 7.119.1: Copyright (c) 2019 Sentry (https://sentry.io) and individual contributors. All rights reserved.
- @sentry/core 7.119.1: Copyright (c) 2019 Sentry (https://sentry.io) and individual contributors. All rights reserved.
- @sentry/types 7.119.1: Copyright (c) 2019 Sentry (https://sentry.io) and individual contributors. All rights reserved.
- @sentry/utils 7.119.1: Copyright (c) 2019 Sentry (https://sentry.io) and individual contributors. All rights reserved.
- @socket.io/component-emitter 3.1.0: Copyright (c) 2014 Component contributors
- @socket.io/component-emitter 3.1.2: Copyright (c) 2014 Component contributors
- @soda/get-current-script 1.0.2: Copyright (c) 2020 Haoqun Jiang; Copyright (c) 2015 Adam Miller
- @tailwindcss/forms 0.5.11: Copyright (c) Tailwind Labs, Inc.
- @tailwindcss/typography 0.5.20: Copyright (c) Tailwind Labs, Inc.
- @tanstack/virtual-core 3.17.1: Copyright (c) 2021-present Tanner Linsley
- @tanstack/virtual-core 3.17.7: Copyright (c) 2021-present Tanner Linsley
- @tanstack/virtual-core 3.17.9: Copyright (c) 2021-present Tanner Linsley
- @tanstack/vue-virtual 3.13.29: Copyright (c) 2021-present Tanner Linsley
- @tanstack/vue-virtual 3.13.35: Copyright (c) 2021-present Tanner Linsley
- @tanstack/vue-virtual 3.13.37: Copyright (c) 2021-present Tanner Linsley
- @tiptap/core 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/core 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-blockquote 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-blockquote 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-bold 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-bold 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-bubble-menu 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-bubble-menu 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-bullet-list 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-bullet-list 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-code 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-code 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-code-block 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-code-block 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-code-block-lowlight 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-code-block-lowlight 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-document 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-document 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-dropcursor 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-dropcursor 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-floating-menu 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-floating-menu 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-gapcursor 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-gapcursor 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-hard-break 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-hard-break 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-heading 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-heading 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-horizontal-rule 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-horizontal-rule 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-italic 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-italic 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-link 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-link 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-list 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-list 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-list-item 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-list-item 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-list-keymap 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-list-keymap 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-ordered-list 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-ordered-list 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-paragraph 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-paragraph 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-placeholder 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-placeholder 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-strike 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-strike 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-table 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-table 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-task-item 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-task-item 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-task-list 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-task-list 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-text 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-text 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-text-align 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-text-align 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-text-style 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-text-style 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-typography 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-typography 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-underline 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extension-underline 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extensions 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/extensions 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/markdown 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/markdown 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/pm 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/pm 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/starter-kit 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/starter-kit 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/suggestion 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/suggestion 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @tiptap/vue-3 3.30.1: Copyright (c) 2025, Tiptap GmbH
- @tiptap/vue-3 3.31.3: Copyright (c) 2025, Tiptap GmbH
- @types/estree 1.0.9: Copyright (c) Microsoft Corporation.
- @types/hast 3.0.4: Copyright (c) Microsoft Corporation.
- @types/hast 3.0.5: Copyright (c) Microsoft Corporation.
- @types/trusted-types 2.0.7: Copyright (c) Microsoft Corporation.
- @types/unist 3.0.3: Copyright (c) Microsoft Corporation.
- @types/web-bluetooth 0.0.20: Copyright (c) Microsoft Corporation.
- @types/web-bluetooth 0.0.21: Copyright (c) Microsoft Corporation.
- @vue-flow/background 1.2.0: Copyright (c) 2019-2023 webkid GmbH; Copyright (c) 2021-present Burak Cakmakoglu
- @vue-flow/background 1.3.2: Copyright (c) 2019-2024 webkid GmbH; Copyright (c) 2021-2024 Burak Cakmakoglu
- @vue-flow/core 1.26.0: Copyright (c) 2019-2023 webkid GmbH; Copyright (c) 2021-present Burak Cakmakoglu
- @vue-flow/core 1.48.2: Copyright (c) 2019-2025 webkid GmbH; Copyright (c) 2021-2025 Burak Cakmakoglu
- @vue/cli-service 4.5.19: Copyright (c) 2017-present, Yuxi (Evan) You
- @vue/compiler-core 3.3.9: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-core 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-core 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-core 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-core 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-dom 3.3.9: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-dom 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-dom 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-dom 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-dom 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-sfc 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-sfc 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-sfc 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-sfc 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-ssr 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-ssr 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-ssr 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/compiler-ssr 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/reactivity 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/reactivity 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/reactivity 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/reactivity 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-core 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-core 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-core 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-core 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-dom 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-dom 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-dom 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/runtime-dom 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/server-renderer 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/server-renderer 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/server-renderer 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/shared 3.3.9: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/shared 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/shared 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/shared 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- @vue/shared 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- @vueuse/components 14.4.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/core 10.11.1: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/core 10.6.1: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/core 11.3.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/core 14.3.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/core 14.4.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/core 9.13.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/metadata 10.11.1: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/metadata 11.3.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/metadata 14.3.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/metadata 14.4.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/shared 10.11.1: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/shared 10.6.1: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/shared 11.3.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/shared 14.3.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/shared 14.4.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- @vueuse/shared 9.13.0: Copyright (c) 2019-PRESENT Anthony Fu<https://github.com/antfu>
- acorn 8.17.0: Copyright (C) 2012-2022 by various contributors (see AUTHORS)
- acorn 8.18.0: Copyright (C) 2012-2022 by various contributors (see AUTHORS)
- air-datepicker 2.2.3: Copyright (c) 2016 Timofey Marochkin
- any-promise 1.3.0: Copyright (C) 2014-2016 Kevin Beaty
- aria-hidden 1.2.6: Copyright (c) 2017 Anton Korzunov
- awesomplete 1.1.5: Copyright (c) 2015 Lea Verou
- bind-event-listener 3.0.0: Copyright (c) 2020 Alexander Reardon
- bootstrap 4.6.2: Copyright (c) 2011-2022 Twitter, Inc.; Copyright (c) 2011-2022 The Bootstrap Authors
- chokidar 5.0.0: Copyright (c) 2012 Paul Miller (https://paulmillr.com), Elan Shanker
- codemirror 6.0.2: Copyright (C) 2018-2021 by Marijn Haverbeke and others
- commander 4.1.1: Copyright (c) 2011 TJ Holowaychuk
- core-js 3.33.3: Copyright (c) 2014-2023 Denis Pushkarev
- crelt 1.0.7: Copyright (C) 2020 by Marijn Haverbeke
- cropperjs 1.6.1: Copyright 2015-present Chen Fengyuan
- cropperjs 2.1.1: Copyright 2015-present Chen Fengyuan
- cropperjs 2.2.0: Copyright 2015-present Chen Fengyuan
- cropperjs 2.3.1: Copyright 2015-present Chen Fengyuan
- cssesc 3.0.0: Copyright Mathias Bynens <https://mathiasbynens.be/>
- csstype 3.2.3: Copyright (c) 2017-2018 Fredrik Nicol
- dayjs 1.11.21: Copyright (c) 2018-present, iamkun
- dayjs 1.11.23: Copyright (c) 2018-present, iamkun
- debug 4.4.3: Copyright (c) 2014-2017 TJ Holowaychuk; Copyright (c) 2018-2021 Josh Junon
- defu 6.1.7: Copyright (c) Pooya Parsa
- dequal 2.0.3: Copyright (c) Luke Edwards (lukeed.com)
- devlop 1.1.0: Copyright (c) 2023 Titus Wormer
- driver.js 0.9.8: Copyright (c) Kamran Ahmed
- editorjs-undo 0.1.6: Copyright (c) 2020 kommit
- engine.io-client 6.6.6: Copyright (c) 2014-present Guillermo Rauch and Socket.IO contributors
- engine.io-client 6.6.7: Copyright (c) 2014-present Guillermo Rauch and Socket.IO contributors
- engine.io-parser 5.2.1: Copyright (c) 2016 Guillermo Rauch (@rauchg)
- engine.io-parser 5.2.3: Copyright (c) 2014-present Guillermo Rauch and Socket.IO contributors
- es-module-lexer 1.7.0: Copyright (C) 2018-2022 Guy Bedford
- escape-string-regexp 5.0.0: Copyright (c) Sindre Sorhus (https://sindresorhus.com)
- estree-walker 2.0.2: Copyright (c) 2015-20 [these people](https://github.com/Rich-Harris/estree-walker/graphs/contributors)
- estree-walker 3.0.3: Copyright (c) 2015-20 [these people](https://github.com/Rich-Harris/estree-walker/graphs/contributors)
- eventemitter3 2.0.3: Copyright (c) 2014 Arnout Kazemier
- eventemitter3 5.0.1: Copyright (c) 2014 Arnout Kazemier
- fast-deep-equal 2.0.1: Copyright (c) 2017 Evgeny Poberezkin
- fdir 6.5.0: Copyright 2023 Abdullah Atta
- frappe-charts 2.0.0-rc31: Copyright (c) 2017 Prateeksha Singh
- frappe-datatable 1.22.0: Copyright (c) 2018 Frappe Technologies Pvt. Ltd.
- frappe-gantt 1.1.0: Copyright (c) 2024 Frappe Technologies Pvt. Ltd.
- frappe-quill-image-resize 3.0.9: Copyright © 2018
- frappe-ui 1.0.2: Copyright © 2022 Frappe Technologies Pvt. Ltd.
- frappe-ui 1.1.0: Copyright © 2022 Frappe Technologies Pvt. Ltd.
- fuzzysort 3.1.0: Copyright (c) 2018 Stephen Kamenar
- is-buffer 1.1.6: Copyright (c) Feross Aboukhadijeh
- jquery 3.7.1: Copyright OpenJS Foundation and other contributors, https://openjsf.org/
- js-sha256 0.9.0: Copyright (c) 2014-2017 Chen, Yi-Cyuan
- js-tokens 9.0.1: Copyright (c) 2014, 2015, 2016, 2017, 2018, 2019, 2020, 2021, 2022, 2023, 2024 Simon Lydell
- jsbarcode 3.11.6: Copyright (c) 2016 Johan Lindell (johan@lindell.me)
- leaflet.locatecontrol 0.89.1: Copyright © 2014 Dominik Moritz
- lines-and-columns 1.2.4: Copyright (c) 2015 Brian Donovan
- linkifyjs 4.3.3: Copyright (c) 2024 Nick Frasser
- local-pkg 1.2.1: Copyright (c) 2021 Anthony Fu <https://github.com/antfu>
- lowlight 3.3.0: Copyright (c) Titus Wormer
- magic-string 0.30.21: Copyright 2018 Rich Harris
- mini-svg-data-uri 1.4.4: Copyright (c) 2018 Taylor Hunt
- mlly 1.8.2: Copyright (c) Pooya Parsa
- moment 2.31.0: Copyright (c) OpenJS Foundation and other contributors
- moment-timezone 0.5.43: Copyright (c) JS Foundation and other contributors
- ms 2.1.3: Copyright (c) 2020 Vercel, Inc.
- mz 2.7.0: Copyright (c) 2014-2016 Jonathan Ong me@jongleberry.com and Contributors
- nanoid 3.3.18: Copyright 2017 Andrey Sitnik
- nanoid 3.3.20: Copyright 2017 Andrey Sitnik
- object-assign 4.1.1: Copyright (c) Sindre Sorhus (sindresorhus.com)
- obug 2.1.3: Copyright © 2025-PRESENT Kevin Deng (https://github.com/sxzz); Copyright (c) 2014-2017 TJ Holowaychuk; Copyright (c) 2018-2021 Josh Junon
- obug 2.1.4: Copyright © 2025-PRESENT Kevin Deng (https://github.com/sxzz); Copyright (c) 2014-2017 TJ Holowaychuk; Copyright (c) 2018-2021 Josh Junon
- ohash 2.0.11: Copyright (c) Pooya Parsa
- ohash 2.0.12: Copyright (c) Pooya Parsa
- orderedmap 2.1.1: Copyright (C) 2016 by Marijn Haverbeke and others
- package-manager-detector 1.6.0: Copyright (c) 2020-PRESENT Anthony Fu <https://github.com/antfu>
- package-manager-detector 1.8.0: Copyright (c) 2020-PRESENT Anthony Fu <https://github.com/antfu>
- photoswipe 5.4.3: Copyright (c) 2014-2022 Dmitry Semenov, https://dimsemenov.com
- picomatch 4.0.4: Copyright (c) 2017-present, Jon Schlinkert.
- picomatch 4.0.5: Copyright (c) 2017-present, Jon Schlinkert.
- picomatch 4.0.7: Copyright (c) 2017-present, Jon Schlinkert.
- pinia 2.1.7: Copyright (c) 2019-present Eduardo San Martin Morote
- pinia 2.3.1: Copyright (c) 2019-present Eduardo San Martin Morote
- pirates 4.0.7: Copyright (c) 2016-2018 Ari Porad
- plyr 3.7.8: Copyright (c) 2017 Sam Potts
- postcss 8.5.26: Copyright 2013 Andrey Sitnik
- postcss 8.5.28: Copyright 2013 Andrey Sitnik
- postcss 8.5.32: Copyright 2013 Andrey Sitnik
- postcss-selector-parser 6.0.10: Copyright (c) Ben Briggs (http://beneb.info)
- postcss-selector-parser 6.1.6: Copyright (c) Ben Briggs (http://beneb.info)
- preact 10.12.1: Copyright (c) 2015-present Jason Miller
- prosemirror-changeset 2.4.1: Copyright (C) 2017 by Marijn Haverbeke and others
- prosemirror-changeset 2.4.2: Copyright (C) 2017 by Marijn Haverbeke and others
- prosemirror-commands 1.7.2: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-dropcursor 1.8.3: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-gapcursor 1.4.1: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-history 1.5.0: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-inputrules 1.5.1: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-keymap 1.2.3: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-model 1.25.11: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-model 1.25.13: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-schema-list 1.5.1: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-state 1.4.4: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-tables 1.8.5: Copyright (C) 2015-2016 by Marijn Haverbeke and others
- prosemirror-transform 1.12.0: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-transform 1.12.1: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-view 1.42.2: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-view 1.42.3: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- prosemirror-view 1.42.9: Copyright (C) 2015-2017 by Marijn Haverbeke and others
- quansync 0.2.11: Copyright (c) 2025-PRESENT Anthony Fu <https://github.com/antfu> and Kevin Deng <https://github.com/sxzz>
- quill-delta 3.6.3: Copyright (c) 2014 Jason Chen
- quill-magic-url 3.0.2: Copyright (c) 2020 Jörg Bayreuther
- raf-schd 4.0.3: Copyright (c) 2021 Alex Reardon
- readdirp 5.0.0: Copyright (c) 2012-2019 Thorsten Lorenz, Paul Miller (https://paulmillr.com)
- readdirp 5.1.1: Copyright (c) 2012-2019 Thorsten Lorenz, Paul Miller (https://paulmillr.com)
- reka-ui 2.10.1: Copyright (c) 2023 UnoVue <https://github.com/unovue>
- reka-ui 2.10.3: Copyright (c) 2023 UnoVue <https://github.com/unovue>
- reka-ui 2.10.4: Copyright (c) 2023 UnoVue <https://github.com/unovue>
- rope-sequence 1.3.4: Copyright (C) 2016 by Marijn Haverbeke
- scule 1.3.0: Copyright (c) Pooya Parsa
- showdown 2.1.0: Copyright (c) 2018,2021 ShowdownJS
- socket.io-client 4.8.3: Copyright (c) 2014-present Guillermo Rauch and Socket.IO contributors
- socket.io-client 4.8.4: Copyright (c) 2014-present Guillermo Rauch and Socket.IO contributors
- socket.io-parser 4.2.7: Copyright (c) 2014-present Guillermo Rauch and Socket.IO contributors
- sortablejs 1.14.0: Copyright (c) 2019 All contributors to Sortable
- sortablejs 1.15.7: Copyright (c) 2019 All contributors to Sortable
- strip-literal 3.1.0: Copyright (c) 2022 Anthony Fu <https://github.com/antfu>
- style-inject 0.3.0: Copyright (c) 2015 egoist 0x142857@gmail.com
- style-mod 4.1.3: Copyright (C) 2018 by Marijn Haverbeke and others
- sucrase 3.35.1: Copyright (c) 2012-2018 various contributors (see AUTHORS)
- thenify 3.3.1: Copyright (c) 2014-2016 Jonathan Ong me@jongleberry.com and contributors
- thenify-all 1.6.0: Copyright (c) 2014 Jonathan Ong me@jongleberry.com
- tinyexec 1.2.4: Copyright (c) 2024 Tinylibs
- tinyexec 1.3.0: Copyright (c) 2024 Tinylibs
- tinyexec 1.3.1: Copyright (c) 2024 Tinylibs
- tinyglobby 0.2.17: Copyright (c) 2024 Madeline Gurriarán
- tippy.js 6.3.7: Copyright (c) 2017-present atomiks
- ufo 1.6.4: Copyright (c) Pooya Parsa
- unimport 4.2.0: Copyright (c) 2022 - UnJS
- unplugin 2.3.11: Copyright (c) 2021-PRESENT Nuxt Contrib
- unplugin 3.0.0: Copyright (c) 2021-PRESENT Nuxt Contrib
- unplugin 3.3.0: Copyright (c) 2021-PRESENT Nuxt Contrib
- unplugin-auto-import 19.3.0: Copyright (c) 2021-PRESENT Anthony Fu <https://github.com/antfu>
- unplugin-icons 22.5.0: Copyright (c) 2020-PRESENT Anthony Fu<https://github.com/antfu>
- unplugin-vue-components 32.1.0: Copyright (c) 2020-PRESENT Anthony Fu<https://github.com/antfu>
- util-deprecate 1.0.2: Copyright (c) 2014 Nathan Rajlich
- vue 3.5.41: Copyright (c) 2018-present, Yuxi (Evan) You
- vue 3.5.42: Copyright (c) 2018-present, Yuxi (Evan) You
- vue 3.5.43: Copyright (c) 2018-present, Yuxi (Evan) You
- vue 3.5.45: Copyright (c) 2018-present, Yuxi (Evan) You
- vue-codemirror 6.1.1: Copyright (c) 2020 Surmon
- vue-demi 0.14.10: Copyright (c) 2020-present, Anthony Fu
- vue-demi 0.14.6: Copyright (c) 2020-present, Anthony Fu
- vue-router 4.6.4: Copyright (c) 2019-present Eduardo San Martin Morote
- vue-sonner 2.0.9: Copyright (c) 2022 Yunwei Xiao
- vuedraggable 4.1.0: Copyright (c) 2016-2019 David Desmaisons
- w3c-keyname 2.2.8: Copyright (C) 2016 by Marijn Haverbeke and others
- webpack-virtual-modules 0.6.2: Copyright (c) 2017 SysGears
- ws 8.21.0: Copyright (c) 2011 Einar Otto Stangvik; Copyright (c) 2013 Arnout Kazemier and contributors; Copyright (c) 2016 Luigi Pinca and contributors
- ws 8.21.3: Copyright (c) 2011 Einar Otto Stangvik; Copyright (c) 2013 Arnout Kazemier and contributors; Copyright (c) 2016 Luigi Pinca and contributors
- xmlhttprequest-ssl 2.1.2: Copyright (c) 2010 passive.ly LLC
- Bootstrap 3.3.1 (`public/css/bootstrap.css`): Copyright 2011-2015 Twitter, Inc.
- FingerprintJS 3.4.2 (`public/js/lib/fingerprintjs.js`): Copyright (c) FingerprintJS, Inc, 2023
- Font Awesome 4 (CSS) (`public/css/fonts/fontawesome/`): Copyright Dave Gandy, http://fontawesome.io
- FullCalendar 3 (`public/js/lib/fullcalendar/`): Copyright (c) 2015 Adam Shaw
- jSignature 2 (`public/js/lib/jSignature.min.js`): Copyright (c) 2012 Willow Systems Corp http://willow-systems.com; Copyright (c) 2010 Brinley Ang http://www.unbolt.net
- Leaflet.draw 0.4.12 (`public/js/lib/leaflet_draw/`): Copyright 2012-2017 Jacob Toye and Leaflet
- Leaflet.EasyButton (`public/js/lib/leaflet_easy_button/`): Copyright (C) 2014 Daniel Montague
- Leaflet.Locate (`public/js/lib/leaflet_control_locate/`): Copyright (c) 2014 Dominik Moritz
- microtemplate and class.js (John Resig) (`public/js/frappe/{microtemplate,class}.js`): Copyright John Resig, http://ejohn.org/
- Night Owl for highlight.js (`public/css/hljs-night-owl.css`): Copyright (c) 2018 Sarah Drasner; (c) Carl Baxter
- normalize.css 3.0.2 (`public/css/bootstrap.css`): Nicolas Gallagher
- @headlessui/vue 1.7.16
- @lobehub/icons-static-svg 1.95.0: LobeHub
- @vue/devtools-api 6.5.1: Guillaume Chau
- @vue/devtools-api 6.6.4: Guillaume Chau
- leaflet-draw 1.0.4
- popper.js 1.16.1: Federico Zivolo
- thememirror 2.0.1: vdemedes

```text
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

### Bundle license text 24 (MIT)

- confbox 0.1.8: Copyright (c) Pooya Parsa; Copyright (C) 2011-2015 by Vitaly Puzrin; Copyright (c) Squirrel Chat et al., All rights reserved.; Copyright (c) Microsoft; Copyright (c) 2012-2018 Aseem Kishore, and others (https://github.com/json5/json5/graphs/contributors); Copyright (c) Sindre Sorhus (https://sindresorhus.com)

```text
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

---

js-yaml: https://github.com/nodeca/js-yaml/tree/master

(The MIT License)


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

---

smol-toml: https://github.com/squirrelchat/smol-toml/blob/mistress/LICENSE


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software without
   specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

---

jsonc-parser: https://github.com/microsoft/node-jsonc-parser/blob/main/LICENSE.md

The MIT License (MIT)


Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

---

json5: https://github.com/json5/json5/blob/main/LICENSE.md

MIT License


Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

---

detect-indent: https://github.com/sindresorhus/detect-indent/blob/main/license

MIT License


Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### Bundle license text 25 (MIT)

- confbox 0.2.4: Copyright (c) Pooya Parsa
- confbox 0.3.1: Copyright (c) Pooya Parsa

```text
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

## Third-Party Licenses

This software includes bundled third-party dependencies. The licenses and
copyright notices for these dependencies are available in
`dist/THIRD-PARTY-LICENSES.md` within the distributed package.
```

### Bundle license text 26 (MIT)

- exsolve 1.0.8: Copyright (c) Pooya Parsa; Copyright (c) 2021 Titus Wormer; Copyright Node.js contributors. All rights reserved.; Copyright Joyent, Inc. and other Node contributors. All rights reserved.
- exsolve 1.1.1: Copyright (c) Pooya Parsa; Copyright (c) 2021 Titus Wormer; Copyright Node.js contributors. All rights reserved.; Copyright Joyent, Inc. and other Node contributors. All rights reserved.

```text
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

---

This is a derivative work based on:
<https://github.com/unjs/mlly>.

---

This is a derivative work based on:
<https://github.com/wooorm/import-meta-resolve>.

Which is licensed:

"""
(The MIT License)


Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
'Software'), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""

---

This is a derivative work based on:
<https://github.com/nodejs/node>.

Which is licensed:

"""

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
"""

This license applies to parts of Node.js originating from the
https://github.com/joyent/node repository:

"""
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
"""
```

### Bundle license text 27 (MIT)

- flag-icons 7.6.0 (`public/images/flags/`): Copyright (c) 2013 Panayiotis Lipiridis

```text
SVG files in this directory are from flag-icons 7.6.0 (https://github.com/lipis/flag-icons).

The MIT License (MIT)


Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do
so, subject to the following conditions:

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

### Bundle license text 28 (MIT)

- import-meta-resolve 4.2.0: Copyright (c) Titus Wormer; Copyright Node.js contributors. All rights reserved.; Copyright Joyent, Inc. and other Node contributors. All rights reserved.

```text
Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
'Software'), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

---

This is a derivative work based on:
<https://github.com/nodejs/node>.
Which is licensed:

"""

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
"""

This license applies to parts of Node.js originating from the
https://github.com/joyent/node repository:

"""
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
"""
```

### Bundle license text 29 (MIT)

- jQuery 2.2.4 (`public/js/lib/jquery/`): Copyright jQuery Foundation and other contributors, https://jquery.org/

```text
This software consists of voluntary contributions made by many
individuals. For exact contribution history, see the revision history
available at https://github.com/jquery/jquery

The following license applies to all parts of this software except as
documented below:

====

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

====

All files located in the node_modules and external directories are
externally maintained libraries used by this software which have their
own licenses; we recommend you read them, as their terms may differ from
the terms above.
```

### Bundle license text 30 (MIT)

- json5 2.2.3: Copyright (c) 2012-2018 Aseem Kishore, and [others].

```text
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

[others]: https://github.com/json5/json5/contributors
```

### Bundle license text 31 (MIT)

- lodash-es 4.17.21: Copyright OpenJS Foundation and other contributors <https://openjsf.org/>
- lodash.clonedeep 4.5.0: Copyright jQuery Foundation and other contributors <https://jquery.org/>
- lodash.isequal 4.5.0: Copyright JS Foundation and other contributors <https://js.foundation/>

```text
Based on Underscore.js, copyright Jeremy Ashkenas,
DocumentCloud and Investigative Reporters & Editors <http://underscorejs.org/>

This software consists of voluntary contributions made by many
individuals. For exact contribution history, see the revision history
available at https://github.com/lodash/lodash

The following license applies to all parts of this software except as
documented below:

====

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

====

Copyright and related rights for sample code are waived via CC0. Sample
code is defined as all source code displayed within the prose of the
documentation.

CC0: http://creativecommons.org/publicdomain/zero/1.0/

====

Files located in the node_modules and vendor directories are externally
maintained libraries used by this software which have their own
licenses; we recommend you read them, as their terms may differ from the
terms above.
```

### Bundle license text 32 (MIT)

- marked 15.0.12: Copyright (c) 2018+, MarkedJS (https://github.com/markedjs/); Copyright (c) 2011-2018, Christopher Jeffrey (https://github.com/chjj/); Copyright © 2004, John Gruber; All rights reserved.
- marked 17.0.6: Copyright (c) 2018+, MarkedJS (https://github.com/markedjs/); Copyright (c) 2011-2018, Christopher Jeffrey (https://github.com/chjj/); Copyright © 2004, John Gruber; All rights reserved.

```text
# License information

## Contribution License Agreement

If you contribute code to this project, you are implicitly allowing your code
to be distributed under the MIT license. You are also implicitly verifying that
all code is your original work. `</legalese>`

## Marked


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

## Markdown

http://daringfireball.net/

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
* Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
* Neither the name “Markdown” nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

This software is provided by the copyright holders and contributors “as is” and any express or implied warranties, including, but not limited to, the implied warranties of merchantability and fitness for a particular purpose are disclaimed. In no event shall the copyright owner or contributors be liable for any direct, indirect, incidental, special, exemplary, or consequential damages (including, but not limited to, procurement of substitute goods or services; loss of use, data, or profits; or business interruption) however caused and on any theory of liability, whether in contract, strict liability, or tort (including negligence or otherwise) arising in any way out of the use of this software, even if advised of the possibility of such damage.
```

### Bundle license text 33 (MIT)

- pathe 2.0.3: Copyright (c) Pooya Parsa - Daniel Roe; Copyright Joyent, Inc. and other Node contributors.; Copyright (c) 2023-present Fabio Spampinato

```text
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

---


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

---

Bundled zeptomatch (https://github.com/fabiospampinato/zeptomatch)

The MIT License (MIT)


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
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

### Bundle license text 34 (MIT)

- pkg-types 1.3.1: Copyright (c) Pooya Parsa - Daniel Roe; Copyright Joyent, Inc. and other Node contributors.
- pkg-types 2.3.1: Copyright (c) Pooya Parsa - Daniel Roe; Copyright Joyent, Inc. and other Node contributors.
- pkg-types 2.3.3: Copyright (c) Pooya Parsa - Daniel Roe; Copyright Joyent, Inc. and other Node contributors.

```text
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

--------------------------------------------------------------------------------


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

### Bundle license text 35 (MIT)

- quill-delta 5.1.0: Copyright (c) 2022, Slab, Inc.

```text
BSD 3-Clause License


Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### Bundle license text 36 (MIT)

- unplugin-utils 0.2.5: Copyright © 2024 三咲智子 Kevin Deng (https://github.com/sxzz); Copyright (c) 2019 RollupJS Plugin Contributors (https://github.com/rollup/plugins/graphs/contributors)
- unplugin-utils 0.3.1: Copyright © 2025-PRESENT Kevin Deng (https://github.com/sxzz); Copyright (c) 2019 RollupJS Plugin Contributors (https://github.com/rollup/plugins/graphs/contributors)
- unplugin-utils 0.3.2: Copyright © 2025-PRESENT Kevin Deng (https://github.com/sxzz); Copyright (c) 2019 RollupJS Plugin Contributors (https://github.com/rollup/plugins/graphs/contributors)

```text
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

The MIT License (MIT)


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

### Bundle license text 37 (OFL-1.1)

- Font Awesome 4 (font) (`public/css/fonts/fontawesome/`): Copyright Dave Gandy, http://fontawesome.io
- Inter (`public/css/fonts/inter/`): Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

```text
This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

### Bundle license text 38 (public domain or the license in its header)

- fuzzy_match.js (`public/js/frappe/ui/toolbar/fuzzy_match.js`): Forrest Smith

```text
This software is dual-licensed to the public domain and under the following
license: you are granted a perpetual, irrevocable license to copy, modify,
publish, and distribute this file as you see fit.
```

<!-- gen-notices: end sha256=1c21c3eef3a93a2707b0ea65a733f3031905d537b4913f00e17ef54f60c8755e -->
