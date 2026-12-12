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
`types_map`, `common_types`): pemetaan ekstensi registri IANA/distribusi, bukan kode yang disalin (review G4 D-8).
Port perilaku kode pustaka pihak ketiga selain Frappe (mis. BeautifulSoup `html.parser`, modul `csv`/`html.parser`
CPython, pypdf/PDFsharp `LZWDecode`) menunggu keputusan kebijakan notice (draf
[ADR 0006](docs/adr/0006-notice-port-perilaku-pihak-ketiga.md)).
