"""Generator of the golden corpus of markdown2 2.5.5 and `frappe.utils.markdown` for Karat (FR-DESK-7, S-DESK-09,
docs/m5/plan.md section 3.2 S19, timeline.md 2.5).

Pure computation (no site, no DB, no network), so it runs in a throw-away container of the pinned oracle image, not in
the live oracle container (plan section 9 "Oracle, Redis, port, DB, disk, docker"):

    docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_markdown2_corpus.py \
      > crates/karat-core/tests/data/markdown2_corpus.jsonl

Upstream paths that `crates/karat-core/src/markdown/` replicates:

- `frappe/utils/data.py:md_to_html(text)` = `markdown2.markdown(text or "", extras={fenced-code-blocks, tables,
  header-ids, toc, highlightjs-lang, html-classes {table, img}})`;
- `frappe/utils/__init__.py:markdown(text, sanitize=True, linkify=True)`: `is_html` and the marker `<!-- markdown -->`,
  then `sanitize_html(html, linkify=True)`;
- `frappe/core/doctype/comment/comment.py:Comment.validate`: stored content = `sanitize_html(content,
  always_sanitize=True, disallowed_tags=["form", "input", "button"])`. docinfo (`frappe/desk/form/load.py:
  add_comments`) calls `frappe.utils.markdown` on that stored content.

The parts `LINKS` and `generated_links` (G4-fix-j, K-M5-63 a): inline links and images of `_do_links`/`LinkProcessor`,
added after the old cases. The part `PLAIN` (G3-fix-u, K-M5-48, review G3 G3C-2): plain text that once triggered D-4
S-DESK-09 (`[1]`, `C:\\data`, `a | b`, indentation, hr, loose lists) and inline links/images; the combination generator
uses those fragments and blocks too.

Each JSON line: `text` (input), `md` (`md_to_html(text)`, string or null), `stored` (stored content), `docinfo`
(`frappe.utils.markdown(stored)`). The fixed cases are written by hand (timeline.md 2.5 and syntax inside and outside
the subset of Karat); the combination cases are generated with a fixed seed so that the corpus can be generated again
identically.
"""

import json
import random
import sys

from frappe.utils import markdown as frappe_markdown
from frappe.utils.data import md_to_html
from frappe.utils.html_utils import sanitize_html

SEED = 0x519D0C2
SEED_LINKS = 0x6A4F_1C63
DISALLOWED = ["form", "input", "button"]

FIXED = [
    # timeline.md 2.5 (corpus of the md.py research, 13 Dec 2026)
    "halo",
    "halo dunia\nbaris dua",
    "a\n\nb",
    "a  \nb",
    "*miring* **tebal** `kode`",
    "# judul",
    "- satu\n- dua",
    "x_y_z dan snake_case",
    "a < b & c",
    "http://example.com",
    "<p>sudah html</p>",
    "teks <!-- markdown --> lagi",
    "",
    "    indent kode",
    "> kutip",
    "[tautan](http://a.b)",
    "a\tb",
    "baris1\r\nbaris2",
    "<b>x</b> *y*",
    # fixture v5 kt5-cmt-markdown and kt5-cmt-published
    "## Judul komentar\n\nParagraf *miring* dan **tebal**.\n\n- butir satu\n- butir dua",
    "Komentar terbit kt5",
    # paragraphs and lines
    "satu kalimat saja.",
    "dua\nbaris",
    "tiga\nbaris\nteks",
    "para satu\n\npara dua\n\npara tiga",
    "para satu\n\n\n\npara dua",
    "\n\nawal kosong",
    "akhir kosong\n\n\n",
    "spasi akhir   ",
    "  spasi awal",
    "   tiga spasi awal",
    "baris  \nbreak  \nlagi",
    "baris   \ntiga spasi",
    "baris \nsatu spasi",
    "a\r\rb",
    "a\rb",
    "tab\tdi\ttengah",
    "\ttab awal",
    "teks dengan    banyak   spasi",
    "unicode: café naïve ümlaut",
    "emoji 🎉 dan 日本語",
    "angka 1. bukan daftar",
    "teks\n1. setelah teks",
    "teks\n- setelah teks",
    "100% benar",
    "a & b",
    "a &amp; b",
    "&copy; 2026",
    "&#169; &#xA9;",
    "& sendiri",
    "AT&T",
    "a&b;c",
    "tanya? seru! titik.",
    "kurung (biasa) dan {kurawal}",
    "tanda $ dan ^ dan ~",
    "garis - tengah",
    "garis -- dua",
    "plus + tanda",
    "pagar # tengah",
    "titik dua: nilai",
    "kutip \"ganda\" dan 'tunggal'",
    "garis miring / dan |",
    # ATX headers
    "# satu",
    "## dua",
    "### tiga",
    "#### empat",
    "##### lima",
    "###### enam",
    "####### tujuh",
    "#tanpa spasi",
    "# judul #",
    "# judul ##",
    "# judul#",
    "#   banyak spasi",
    "# Judul Dengan Huruf Besar",
    "# judul: dengan tanda!",
    "# judul\n\nparagraf",
    "# judul\nparagraf langsung",
    "paragraf\n# judul langsung",
    "# judul\n# judul",
    "# satu\n\n## dua\n\n### tiga",
    "# café",
    "# 日本",
    "# *miring* judul",
    "# a_b_c",
    "#",
    "##",
    "# ",
    "# #",
    "#hashtag di awal",
    "teks #hashtag",
    # setext and hr
    "judul\n=====",
    "judul\n-----",
    "judul\n=",
    "---",
    "***",
    "___",
    "* * *",
    "- - -",
    "a\n\n---\n\nb",
    # emphasis
    "*a*",
    "_a_",
    "**a**",
    "__a__",
    "***a***",
    "___a___",
    "*a* *b*",
    "**a** **b**",
    "*a **b** c*",
    "**a *b* c**",
    "*tidak tertutup",
    "**tidak tertutup",
    "tidak *tertutup",
    "a * b * c",
    "a*b*c",
    "a**b**c",
    "a_b_c",
    "a__b__c",
    "snake_case_name",
    "_awal",
    "akhir_",
    "*  spasi*",
    "* spasi*",
    "*spasi *",
    "**a*",
    "*a**",
    "*a*b*",
    "**strong***em*",
    "*(**foo**)*",
    "_*campur*_",
    "*_campur_*",
    "**multi\nbaris**",
    "*miring\nbaris*",
    "2 * 3 * 4",
    "2*3*4",
    "*,koma*",
    "*a*.",
    "(*a*)",
    "\"*a*\"",
    "*a*b",
    "a*b*",
    "_a_b",
    "a_b_",
    "__init__",
    "kata_kata_kata",
    "**bold**text",
    "text**bold**",
    "*1*",
    "*é*",
    # code span
    "`kode`",
    "``kode ` dalam``",
    "a `b` c",
    "`*bukan miring*`",
    "`a & b`",
    "`<tag>`",
    "`belum tertutup",
    # fenced code
    "```\nkode\n```",
    "```python\nprint(1)\n```",
    "~~~\nkode\n~~~",
    "teks\n```\nkode\n```",
    # list
    "- a",
    "* a",
    "+ a",
    "- a\n- b\n- c",
    "* a\n* b",
    "+ a\n+ b",
    "- a\n* b",
    "1. a",
    "1. a\n2. b",
    "2. a\n3. b",
    "1. a\n1. b\n1. c",
    "10. sepuluh",
    "- a\n\n- b",
    "- a\n\nparagraf",
    "paragraf\n\n- a\n- b",
    "- a\n  lanjut",
    "- a\nlanjut malas",
    "- a\n    - anak",
    "- *miring*\n- **tebal**",
    "- a_b_c",
    "1. a\n- b",
    "- a\n1. b",
    "-tanpa spasi",
    "1.tanpa spasi",
    "- ",
    "-",
    "- - x",
    "* * x",
    "- [ ] tugas",
    "- [x] selesai",
    "- `kode`",
    "- a & b",
    "- # bukan judul",
    # blockquote, indented code, tables, links, images, html, escapes
    "> a\n> b",
    ">kutip",
    "    kode\n    lagi",
    "        dalam",
    "| a | b |\n|---|---|\n| 1 | 2 |",
    "a | b",
    "[a](http://x.y \"judul\")",
    "[a][1]\n\n[1]: http://x.y",
    "![alt](http://x.y/g.png)",
    "<http://x.y>",
    "<a@b.c>",
    "<div>blok</div>",
    "<span>inline</span> teks",
    "teks <br> teks",
    "\\*bukan miring\\*",
    "\\# bukan judul",
    "a\\\\b",
    "\\_x\\_",
    "<script>alert(1)</script>",
    "<!-- markdown -->**tebal**",
    "<!-- markdown -->\n# judul",
    "teks dengan <!-- komentar -->",
    "<p>a</p><!-- markdown -->",
    "{\"a\": 1}",
    "[1, 2]",
    "null",
    "123",
    "true",
    "<div class=\"ql-editor read-mode\"><p>komentar Quill</p></div>",
    "<div class=\"ql-editor read-mode\"><p>Halo <span class=\"mention\" data-id=\"user_limited@example.com\" data-value=\"User Terbatas\" data-denotation-char=\"@\">@User Terbatas</span></p></div>",
    "<p><img src=\"x\" onerror=\"alert(1)\"></p>",
    "<form><input name=\"a\"></form>",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<a href=\"http://x.y\">tautan</a>",
    "a\n\n<div>blok</div>\n\nb",
]

# G3C-2 (review G3, K-M5-48): plain text that once triggered D-4 S-DESK-09 through `add_comment` (the triggers of the
# reviewer and the verifier: `[1]`, `C:\data`, `a | b`, an indent of 4 spaces, hr, loose lists) and its neighbours,
# inline links, images, and the exotic syntax that stays D-4 (reference link definitions, tables).
PLAIN = [
    "Lihat lampiran [1] atau C:\\data",
    "[1]",
    "[ ]",
    "[ ] tugas",
    "a [b] c",
    "[a] [b]",
    "[a][b]",
    "[a][]",
    "[]",
    "[[x]]",
    "teks [catatan] dan (kurung)",
    "[a]b",
    "x ] y [ z",
    "[tidak tertutup",
    "tutup ]",
    "[a] (b)",
    "[a]\n(b)",
    "![bukan gambar]",
    "! [x]",
    "[*miring*] dan [**tebal**]",
    "nilai [x_y_z] dan [a*b]",
    "[1]: catatan kaki",
    "[1]: http://x.y",
    "teks\n\n[1]: http://x.y \"judul\"",
    "[teks](http://a.b)",
    "[teks](http://a.b \"judul\")",
    "[teks](http://a.b 'judul')",
    "![alt](http://x.y/g.png)",
    "![alt](http://x.y/g.png \"judul\")",
    "lihat [di sini](http://a.b/c?d=1&e=2) ya",
    "[a](http://a.b) dan [c](http://c.d)",
    "[*miring*](http://a.b)",
    "[a_b](http://a.b/x_y)",
    "[a]()",
    "[a](b c)",
    "[a](http://a.b/(x))",
    "[a](http://a.b",
    "[a [b] c](http://a.b)",
    "![a](x.png) dan [b](y)",
    "[![a](x.png)](http://a.b)",
    "teks [1](catatan)",
    "C:\\data",
    "C:\\Users\\nama\\file.txt",
    "a\\b",
    "\\# bukan judul",
    "\\[1\\]",
    "\\- bukan daftar",
    "1\\. bukan daftar",
    "akhir \\",
    "\\",
    "\\\\",
    "\\n literal",
    "`a\\b`",
    "jalur \\\\server\\share",
    "\\`x\\`",
    "\\&amp;",
    "a \\& b",
    "\\(kurung\\) \\{kurawal\\} \\! \\. \\+",
    "C:\\data\\*.txt",
    "**tebal\\**",
    "a | b",
    "a|b",
    "| a |",
    "a | b\nc | d",
    "harga a | b | c",
    "x || y",
    "a | b\n--- | ---",
    "| a | b |\n|---|---|\n| 1 | 2 |",
    "a | b\n\n---",
    "    kode",
    "    kode\n    lagi",
    "teks\n\n    kode\n\nteks",
    "teks\n    lanjut",
    "  dua spasi",
    "     lima spasi",
    "\tkode tab",
    "    a\n\n    b",
    "    kode & x",
    "    kode *bukan* miring",
    "    kode\n  kurang",
    "    kode\n\n\n    lagi\n",
    "teks\n\n        delapan",
    "    [1] C:\\data a | b",
    "----------",
    "_ _ _",
    "  ---",
    "a\n***",
    "a\n\n***\n\nb",
    "* * *\n\nteks",
    "teks\n\n- - -\n\nlagi",
    "a\n\n___",
    "-- -",
    "judul\n===",
    "a\nb\n---",
    "Judul Dua\n--------",
    "- a\n\n- b\n\n- c",
    "1. a\n\n2. b",
    "- a\n- b\n\n- c",
    "- a\n\n  lanjut",
    "* satu\n\n* dua",
    "- **a**\n\n- *b*",
    "- a [1]\n\n- C:\\data",
    "- a\n  lanjut\n- b",
    "- a\nlanjut\n- b",
    "1. satu\n2. dua\n\n3. tiga",
    "- a\n\n\n- b",
    "- a\n\n- b\n\nparagraf",
    "1.  \nteks",
    "kata\n\n-\t\n`kode`",
]

FRAGMENTS = [
    "kata",
    "Kata Besar",
    "*miring*",
    "**tebal**",
    "_garis_",
    "__dobel__",
    "snake_case",
    "a & b",
    "1.",
    "café",
    "#tag",
    "`kode`",
    "x*y",
    "100%",
    "(kurung)",
    ":",
    "!",
    "?",
    "-",
    "[1]",
    "C:\\data",
    "a | b",
    "[catatan]",
]


def generated(rng):
    out = []
    for _ in range(120):
        lines = []
        for _ in range(rng.randint(1, 4)):
            kind = rng.random()
            words = " ".join(rng.choice(FRAGMENTS) for _ in range(rng.randint(1, 5)))
            if kind < 0.15:
                lines.append("#" * rng.randint(1, 3) + " " + words)
            elif kind < 0.3:
                marker = rng.choice(["-", "*", "+", "1."])
                lines.append("\n".join(f"{marker} {rng.choice(FRAGMENTS)}" for _ in range(rng.randint(1, 3))))
            elif kind < 0.4:
                lines.append(words + "  \n" + rng.choice(FRAGMENTS))
            elif kind < 0.48:
                lines.append("    " + words)
            elif kind < 0.53:
                lines.append(rng.choice(["---", "***", "* * *", "___"]))
            elif kind < 0.6:
                marker = rng.choice(["-", "*", "1."])
                lines.append("\n\n".join(f"{marker} {rng.choice(FRAGMENTS)}" for _ in range(rng.randint(2, 3))))
            else:
                lines.append(words)
        sep = rng.choice(["\n\n", "\n\n", "\n"])
        out.append(sep.join(lines))
    return out


# G4-fix-j (K-M5-63 a): inline links and images (`_do_links` -> `LinkProcessor.run`), added after the old
# cases with their own seed so that the old rows do not change.
LINKS = [
    "![a\\*b](x)", "![a`c`b](x)", "[a](`x`)", "![a*b*](x)", "![![a](b)](c)", "[[a](b)](c)", "[a](u \"t\" x)",
    "[a](b )", "[a]( b )", "[a](u \"t&x\")", "[a](u \"t*y*\")", "[x](a_b*c)", "[x](a\\_b)", "[a]\n(b)", "[a] (b)",
    "[a\nb](c)", "[a](b\nc)", "![a](b) ![c](d)", "[a][x] [b](c)", "[a [b](c)][x]", "[a](b \"t\"  )", "[a](b \"\")",
    "**[a](b)**", "[**a**](b)", "x[a](b)y", "![](x)", "[](x)", "[a](#frag)", "[a](javascript:alert(1))",
    "[a](b 'c\"d')", "[a](mailto:x@y.z)", "[a](/app/kt-simple)", "[a](http://a.b/c?d=1&e=2#f)", "[a](b)(c)",
    "[a](b(c)d)", "[a](b(c)", "[a]()b)", "[\\[a\\]](b)", "[a](b) dan\n[c](d)", "# [judul](u)", "## ![g](u.png)",
    "- [a](b)\n- ![c](d)", "1. [a](b)\n\n2. [c](d)", "    [kode](b)", "[a](b \"t\" )", "[a](b\t\"t\")",
    "[a](\"t\")", "[a](b \"t)", "[a](b 't\")", "[a](b \"t\")x", "[a]\t(b)", "![a](b \"t\")[c](d)", "!![a](b)",
    "\\![a](b)", "![a]\n(b)", "[a](https://ex.am/p%20q)", "[café](http://ü.example/é)", "[a](b) [a](b)",
    "[a](b \"x &amp; y\")", "[a &amp; b](c)", "![a &amp; b](c)", "[*a*](b \"_t_\")", "[a](b\\)c)", "[a](b\\(c)",
    "[" + "a" * 3001 + "](b)", "[" + "a" * 2990 + "](b)", "[a]([b](c))", "[a](b \"[c](d)\")", "[a](<b>)",
    "teks *miring [a](b) masih* akhir", "[a](b)  \nbaris", "[a]: b\n\n[a]", "[`k`](b)", "![x](y) `k`",
]

LINK_FRAGMENTS = ["kata", "*m*", "**t**", "a_b", "x & y", "[1]", "`k`", "café", "(k)", "!", "a | b", "C:\\data"]
LINK_URLS = ["http://a.b", "http://a.b/c?d=1&e=2", "/app/x", "x.png", "#f", "", "b c", "a_b*c", "http://a.b/(x)",
             "javascript:alert(1)", "mailto:a@b.c", "ü/é"]
LINK_TITLES = ["", " \"judul\"", " 'judul'", " \"a&b\"", " \"*x*\"", " \"a 'b'\""]


def generated_links(rng):
    out = []
    for _ in range(150):
        parts = []
        for _ in range(rng.randint(1, 4)):
            r = rng.random()
            text = " ".join(rng.choice(LINK_FRAGMENTS) for _ in range(rng.randint(0, 2)))
            link = f"[{text}]({rng.choice(LINK_URLS)}{rng.choice(LINK_TITLES)})"
            if r < 0.3:
                parts.append("!" + link)
            elif r < 0.4:
                parts.append(f"[{rng.choice(LINK_FRAGMENTS)} ![{text}]({rng.choice(LINK_URLS)})]({rng.choice(LINK_URLS)})")
            elif r < 0.75:
                parts.append(link)
            else:
                parts.append(rng.choice(LINK_FRAGMENTS))
        sep = rng.choice([" ", " ", "\n", "\n\n", "\n- ", " dan "])
        out.append(sep.join(parts))
    return out


def record(text):
    try:
        md = md_to_html(text)
        md = None if md is None else str(md)
    except Exception as e:  # noqa: BLE001 - recorded in the corpus
        md = {"error": type(e).__name__}
    stored = sanitize_html(text, always_sanitize=True, disallowed_tags=DISALLOWED)
    try:
        docinfo = frappe_markdown(stored)
    except Exception as e:  # noqa: BLE001 - recorded in the corpus
        docinfo = {"error": type(e).__name__}
    return {"text": text, "md": md, "stored": stored, "docinfo": docinfo}


def main():
    rng = random.Random(SEED)
    seen = set()
    cases = []
    for text in FIXED + PLAIN + generated(rng) + LINKS + generated_links(random.Random(SEED_LINKS)):
        if text in seen:
            continue
        seen.add(text)
        cases.append(text)
    for text in cases:
        sys.stdout.write(json.dumps(record(text), ensure_ascii=False, sort_keys=True) + "\n")


main()
