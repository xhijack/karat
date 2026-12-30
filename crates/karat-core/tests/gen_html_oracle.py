# Generator of the golden corpus for `karat_core::html` and `karat_core::pyrepr` (M3-D8, M3-D9).
#
# Mode 1, in the oracle backend container (read only, without a site and without a DB):
#
#   docker compose -p karat-oracle exec -T backend bash -lc \
#     'cd /home/frappe/frappe-bench/sites && ../env/bin/python -I - corpus' \
#     < crates/karat-core/tests/gen_html_oracle.py \
#     > crates/karat-core/tests/data/html.oracle.json
#
# It holds the real output of the oracle interpreter (Python 3.14, nh3 0.3.7 = ammonia 4.1.4 + html5ever 0.39.0):
# - the allowlists of `frappe/utils/html_utils.py` (`acceptable_elements`, `svg_elements`, `mathml_elements`,
#   `acceptable_attributes`, `svg_attributes`), `bleach_allowlist.all_styles`, `nh3.ALLOWED_URL_SCHEMES`;
# - `sanitize_html` (default, Comment `disallowed_tags=["form","input","button"]`, User `disallowed_tags="*"`),
#   `clean_html`, `clean_email_html`, `sanitize_svg`, `has_html_tags`, `strip_html`, `is_json` per input;
# - `html.unescape`, `json.loads` (accepted/rejected), the table `html.entities.html5`;
# - `repr()` of str/tuple/dict/exception (`MySQLdb.IntegrityError`) and the code point ranges with
#   `not str.isprintable()`.
#
# Mode 2, local (any Python, without frappe): generate the source data from the oracle JSON above.
#
#   python3 -I crates/karat-core/tests/gen_html_oracle.py emit crates/karat-core/tests/data/html.oracle.json
#   cargo fmt -p karat-core   # rustfmt compacts short arrays (EXTRA_TAGS); the result is stable after that
#
# writes `crates/karat-core/src/html/allowlist.rs`, `crates/karat-core/src/html/entities.tsv`, and the region marked
# `NOT_PRINTABLE` in `crates/karat-core/src/pyrepr.rs`. The test `tests/html_oracle.rs` makes sure that those source
# files equal the JSON.
#
# Large inputs (JSON nesting beyond the CPython stack limit) are written as the specification
# `["rep", piece, n, suffix]` (= piece * n + suffix); output of more than 2.048 characters is stored as
# `{"sha256": ..., "len": ...}` so that the file stays small. The Rust test rebuilds the same input.

import hashlib
import json
import os
import sys


def build(spec):
	if isinstance(spec, str):
		return spec
	kind, unit, n, suffix = spec
	assert kind == "rep"
	return unit * n + suffix


def digest(value):
	if isinstance(value, str) and len(value) > 2048:
		return {"sha256": hashlib.sha256(value.encode("utf-8")).hexdigest(), "len": len(value)}
	return value


def corpus_inputs():
	inputs = [
		# docs/m3/validation.md 2.6 (oracle examples).
		"<script>alert(1)</script><b>x</b>",
		'<a href="javascript:alert(1)">x</a>',
		'<a href="https://example.com" target="_blank">x</a>',
		'<a href="https://ex.com" rel="nofollow">x</a>',
		"<img src=x onerror=alert(1)>",
		'<img src="data:image/png;base64,AAAA">',
		'<p style="color: red; position: fixed; background-image: url(javascript:1)">x</p>',
		'<p style="font-size:12px;behavior:url(x);display:flex;gap:4px">x</p>',
		'<div data-foo="1" data-bar=2 onclick="x()">d</div>',
		'<svg><circle r="5" onload="x()"></circle></svg>',
		"<table><tr><td>1</td></tr></table>",
		'<td colspan="2">x</td>',
		"<b>unclosed",
		"x &amp; y <i>z</i> &nbsp; & < >",
		"<<b>>",
		"<!-- c --><b>k</b>",
		"<noscript><b>n</b></noscript>",
		"<template><b>t</b></template>",
		'<iframe src="https://ex.com"></iframe>',
		'<html><head><meta charset="utf-8"></head><body><b>x</b></body></html>',
		'<link rel="stylesheet" href="x"><b>y</b>',
		'<form action="x"><button>b</button></form>',
		'<input type="text" value="x">',
		'<P CLASS="A">Upper</P>',
		"<p>tab\there\r\nnewline</p>",
		"<div>\x00null</div>",
		"a < b > c",
		"1 <2",
		'["<b>x</b>"]',
		'"<b>x</b>"',
		# Plain text, entities, angle brackets without a tag.
		"",
		"plain",
		"a & b",
		"1 < 2",
		"x > y",
		"x\r\ny",
		"x\ry",
		"<3",
		"a<b",
		"</>",
		"<>",
		"< b>",
		"<b >x</b >",
		"</b>",
		"</p>",
		"&amp;",
		"&nbsp;",
		"&copy",
		"&copy;",
		"&notit;",
		"&#39;",
		"&#x27;",
		"&#0;",
		"&#128;",
		"&bogus;",
		"&",
		"&;",
		"&#;",
		"AT&T <b>x</b>",
		"éè 中文 \U0001f600 <b>é</b>",
		" <b> </b>",
		"<p>\x0c\x01\x7f</p>",
		"<p>﻿bom</p>",
		# Comments, doctype, PI, CDATA.
		"<!---->",
		"<!-->",
		"<!--->",
		"<!-- a -- b -->",
		"<!-- unclosed <b>x</b>",
		"<!DOCTYPE html><b>x</b>",
		'<?xml version="1.0"?><b>x</b>',
		"<svg><![CDATA[x<y]]></svg>",
		"<![CDATA[x]]><b>y</b>",
		"<!-- markdown --><b>md</b>",
		# Attributes.
		"<p title='a\"b'>q</p>",
		"<p title=\"a'b\">q</p>",
		'<p title="a&amp;b &lt;">q</p>',
		'<p title="<x>">q</p>',
		'<p TITLE="Up" ID="x">q</p>',
		"<p id=a id=b>dup</p>",
		"<input disabled checked>",
		'<a href=" javascript:alert(1)">x</a>',
		'<a href="JaVaScRiPt:alert(1)">x</a>',
		'<a href="java&#x09;script:alert(1)">x</a>',
		'<a href="/relative/path?a=1&b=2">x</a>',
		'<a href="#frag">x</a>',
		'<a href="//evil.com/x">x</a>',
		'<a href="mailto:x@example.com">x</a>',
		'<a href="cid:abc@def">x</a>',
		'<img src="cid:part1">',
		'<a href="data:text/html,<b>x</b>">x</a>',
		'<a href="ftp://ex.com/f">x</a>',
		'<a href="tel:+62123">x</a>',
		'<a href="vbscript:x">x</a>',
		'<a href="http://ex.com/a b">x</a>',
		'<a href="https://ex.com" target="_blank" rel="nofollow noopener">x</a>',
		'<a name="anchor">x</a>',
		'<img src="http://x/y.png" width="10" height="10" alt="a" title="t">',
		'<img srcset="a.png 1x, b.png 2x" src="a.png">',
		'<span class="x" id="y" dir="rtl" lang="id">s</span>',
		'<div data-x-y="1" data-="2" data="3">d</div>',
		'<div aria-label="x" role="button" tabindex="0">d</div>',
		'<td colspan="2" rowspan="3" align="left" valign="top" nowrap>c</td>',
		'<ol start="3" type="a" reversed><li value="5">x</li></ol>',
		'<font color="red" face="Arial" size="3">f</font>',
		'<div style="">e</div>',
		'<p onmouseover="x()" onclick=y>e</p>',
		# Style.
		'<p style="color:red !important">s</p>',
		'<p style="COLOR: RED">s</p>',
		'<p style="color: expression(alert(1))">s</p>',
		"<p style=\"font-family: 'Arial', sans-serif\">s</p>",
		"<p style=\"background: url('x.png') no-repeat\">s</p>",
		'<p style="a:b;;color:blue;">s</p>',
		'<p style="--custom: 1; color: red">s</p>',
		'<p style="color:red; color: blue">s</p>',
		'<p style="width:10px /* c */; height: 5px">s</p>',
		'<p style="color: red; {}">s</p>',
		'<p style="margin: 0 auto; padding:1px 2px 3px 4px; border: 1px solid #ccc">s</p>',
		'<p style="text-align:center;vertical-align:middle;line-height:1.5">s</p>',
		'<p style="row-gap: 2px; column-gap: 3px; flex-direction: row">s</p>',
		'<p style="font-weight: bold; font-size: 14px; text-decoration: underline">s</p>',
		'<p style="color:\\72 ed">s</p>',
		'<p style="color: rgb(1, 2, 3)">s</p>',
		# Structure and the html5ever parser.
		"<table><td>x</td></table>",
		"<tr><td>x</td></tr>",
		"<table><caption>c</caption><colgroup><col span=2></colgroup><thead><tr><th>h</th></tr></thead></table>",
		"<table>text<tr><td>1</td></tr></table>",
		"<ul><li>a<li>b</ul>",
		"<li>loose</li>",
		"<p><div>x</div></p>",
		"<p>a<p>b",
		"<br/>",
		"<br></br>",
		"</br>",
		"<hr><hr/>",
		"<img/>",
		"<div/>x",
		"<b><i>x</b></i>",
		"<a><a>x</a></a>",
		"<b>1<p>2</b>3</p>",
		"<select><option>x</option></select>",
		"<textarea><b>x</b></textarea>",
		"<title><b>x</b></title>",
		"<xmp><b>x</b></xmp>",
		"<plaintext><b>x</b>",
		"<pre>\nx</pre>",
		"<pre>\n\nx</pre>",
		"<listing>\nx</listing>",
		"<style>p{color:red}</style>x",
		"<script>a</script>",
		"<SCRIPT>a</SCRIPT>b",
		"<scr<script>ipt>alert(1)</script>",
		"<script>unclosed",
		"<style>unclosed",
		"<noembed><b>x</b></noembed>",
		"<noframes><b>x</b></noframes>",
		"<object data=x><param name=a value=b></object>",
		"<embed src=x>",
		'<base href="http://evil/">',
		'<form><input name="x"><button onclick="x()">b</button></form>',
		"<details open><summary>s</summary>d</details>",
		"<video src=x controls poster=y></video>",
		"<audio src=x></audio>",
		"<canvas width=1></canvas>",
		"<marquee>m</marquee>",
		"<center>c</center>",
		"<blink>b</blink>",
		"<o:p></o:p>",
		"<w:Sdt>w</w:Sdt>",
		"<custom-el>c</custom-el>",
		"<h1>a</h1><h6>b</h6>",
		"<pre><code>x &lt; y</code></pre>",
		"<blockquote cite=x>q</blockquote>",
		"<dl><dt>t</dt><dd>d</dd></dl>",
		"<sub>1</sub><sup>2</sup><small>3</small><big>4</big>",
		"<abbr title=x>a</abbr><acronym>b</acronym><address>c</address>",
		"<map name=m><area shape=rect href=x></map>",
		"<label for=x>l</label><fieldset><legend>l</legend></fieldset>",
		"<optgroup label=x><option selected>o</option></optgroup>",
		"<strike>s</strike><s>s</s><del>d</del><ins>i</ins>",
		"<tt>t</tt><kbd>k</kbd><samp>s</samp><var>v</var><q>q</q><cite>c</cite><dfn>d</dfn>",
		"<span><span><span>deep</span></span></span>",
		"<p>a</p>\n<p>b</p>\n",
		"  <b>lead</b>  ",
		"<p> </p>",
		"<p>&nbsp;</p>",
		# SVG and MathML.
		'<svg viewBox="0 0 10 10" width="10"><path d="M0 0L10 10" fill="red" stroke-width="2"/></svg>',
		"<svg><foreignObject><b>x</b></foreignObject></svg>",
		"<svg><script>x</script></svg>",
		"<svg><style>x</style></svg>",
		'<svg><a xlink:href="javascript:x">l</a></svg>',
		'<svg><use href="#a"/></svg>',
		'<svg><animate attributeName="href" to="javascript:x"/></svg>',
		'<svg width="10" onload="x()"><rect x="1" y="1"/></svg>',
		'<svg><linearGradient id="g"><stop offset="0"/></linearGradient></svg>',
		'<svg><text x="0" y="1">t</text><g transform="rotate(1)"><line x1="0"/></g></svg>',
		'<svg><image href="x.png"/><image xlink:href="y.png"/></svg>',
		'<math><mi>x</mi><mo>=</mo><mn>1</mn></math>',
		'<math href="javascript:x"><mrow><msup><mi>e</mi><mn>2</mn></msup></mrow></math>',
		'<math><annotation-xml encoding="text/html"><b>x</b></annotation-xml></math>',
		"<math><mtext><b>t</b></mtext></math>",
		# JSON shapes (sanitize_html skips them if json.loads accepts them).
		'{"a":"<b>x</b>"}',
		'[NaN, "<b>x</b>"]',
		'[Infinity, -Infinity, "<b>x</b>"]',
		"<b>1</b>",
		"1 <b>",
		'[1,]<b>',
		'  "<b>x</b>"  ',
		'"<b>x</b>"\n',
		'﻿"<b>x</b>"',
		'{"a":1}<b>',
		'["<b>x</b>", 1e400]',
		"[" * 50 + '"<b>x</b>"' + "]" * 50,
		'"<b>\\u0041</b>"',
		'"<b>\\x41</b>"',
		'"<b>\t</b>"',
		# Email HTML.
		'<table border="1" style="border-collapse: collapse; width: 100%; position: absolute"><tr><td style="padding: 2px; color: red; float: left">x</td></tr></table>',
		'<img src="data:image/png;base64,AAAA" style="width: 10px; height: 5px; max-width: 100%">',
		'<button style="background-color: #fff; border-radius: 4px">b</button>',
		'<h3 id="h">h</h3><pre style="font-family: monospace">p</pre>',
		# Length and repetition.
		"<b>" * 30 + "x" + "</b>" * 30,
		"<div>" * 30 + "x",
		"&" * 40 + "<b>x</b>",
		"<i>" + "a" * 500 + "</i>",
		# Common Karat/Frappe msgprint messages (clean_html).
		"Could not find User: <script>x</script><i>nobody</i>",
		"Invalid field type: <class 'int'>",
		"<p>Halo</p> & <script>alert(1)</script> &amp; 1 < 2 > 0",
		"<strong>Title</strong> must be unique",
		'<a href="/app/kt-simple/kt-1" target="_blank">kt-1</a>',
		'<ol start="3"><li>x</li></ol>',
		"<p>\x0bvt\x0cff\x1b</p>",
		"<p> nbsp ls​zw‮rtl</p>",
		"<p>&#0;&#x110000;&#xD800;&#128;&#x80;&#65;&#x41;&amp;amp;</p>",
		"<p>&notit; &notin; &amp &copy &copy; &AElig &#X41</p>",
		# Cases that touch the fixes for the advisories of ammonia 4.1.5-4.1.9 (DEV-27).
		# RUSTSEC-2021-0157: quotes in CSS url().
		"<p style='background:url(\"cid:\\\");EVIL_CSS_HERE;background:url(\\\"cid:\")'>x</p>",
		"<p style=\"background: url(&quot;https://e.com/a.png&quot;)\">x</p>",
		"<p style=\"background: url('https://e.com/a.png')\">x</p>",
		"<p style=\"background-image: url(https://e.com/a.png)\">x</p>",
		"<p style=\"background-image: url(javascript:alert(1))\">x</p>",
		"<p style=\"background-image: url('javascript:alert(1)')\">x</p>",
		"<p style=\"background-image: url(cid:part1)\">x</p>",
		"<p style=\"background-image: url(/files/a.png)\">x</p>",
		"<p style=\"background:image-set(url('x.png') 1x)\">x</p>",
		"<div style=\"border: 1px solid #ccc; margin-top: 4px; padding: 0 2px; font-family: 'Inter', sans-serif\">x</div>",
		# RUSTSEC-2026-0373: URL( in upper case.
		"<p style='background:URL(\"https://evil.com/ping\");'>x</p>",
		"<p style='background:Url(\"javascript:x\");'>x</p>",
		# RUSTSEC-2021-0158: SVG animation.
		"<svg><set attributeName=\"href\" to=\"javascript:alert(1)\"/></svg>",
		'<svg xmlns="http://www.w3.org/2000/svg"><a><animateMotion attributeName="href" '
		"to=\"javascript:alert('X')\"></animateMotion><text y=\"30\">Click</text></a></svg>",
		'<svg><animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s"/></svg>',
		'<svg><animateColor attributeName="fill" from="red" to="blue"/></svg>',
		'<svg><animate attributeName="fill" values="red;blue" dur="1s"/></svg>',
		# RUSTSEC-2026-0533: MathML/SVG namespace switches (mXSS).
		"<math><mi><svg><title><b>x</b></title></svg></mi></math>",
		"<math><mtext><table><mglyph><style><img src=x onerror=alert(1)>",
		"<svg><foreignObject><math><mi>x</mi></math></foreignObject></svg>",
		"<math><mi><svg><style><img src=x></style></svg></mi></math>",
		"<svg><foreignObject><svg><title>t</title></svg></foreignObject></svg>",
		# Other attributes with a URL (filtered since 4.1.10).
		'<blockquote cite="javascript:x">q</blockquote>',
		'<img srcset="a.png 1x, javascript:alert(1) 2x">',
		# More SVG/MathML.
		'<svg><use xlink:href="#a"></use><use href="javascript:x"></use></svg>',
		'<svg><a xlink:href="javascript:alert(1)"><text y="10">t</text></a></svg>',
		'<svg style="color:red"><rect style="fill:red" x="1"/></svg>',
		'<SVG><Circle R="5"></Circle></SVG>',
		'<svg/onload=alert(1)>',
		'<img/src/onerror=alert(1)>',
		# More structure.
		'<meta http-equiv="refresh" content="0;url=javascript:x">',
		'<body onload="x()">b</body>',
		"<html><head><title>T</title><base href=\"x\"></head><body>b</body></html>",
		'<picture><source srcset="a.webp"><img src="a.png"></picture>',
		'<form action="javascript:x" method="post"><input name="a"><button type="submit">b</button></form>',
		"<!--[if IE]>x<![endif]--><b>k</b>",
		# More JSON.
		" [\"<b>x</b>\"] ",
		"[\"<b>x</b>\",]",
		"{'a': '<b>x</b>'}",
		"1e400 <b>x</b>",
		# Large inputs (the `rep` specification): JSON nesting and repetition.
		["rep", "[", 1000, '"<b>x</b>"' + "]" * 1000],
		["rep", "[", 10000, "<b>x</b>"],
		["rep", "[", 60000, "<b>x</b>"],
		["rep", '{"a":', 60000, "<b>x</b>"],
		["rep", "1", 4301, " <b>x</b>"],
		["rep", "<b>", 300, "x"],
		["rep", "<div>", 100, "x"],
		["rep", "<table>", 50, "x"],
		["rep", '<a href="x">', 30, "y"],
		["rep", "<!--", 20, "<b>x</b>"],
		["rep", "<tr><td>", 200, "x"],
		["rep", "<table>x", 200, ""],
	]
	seen = set()
	out = []
	for s in inputs:
		key = json.dumps(s)
		if key not in seen:
			seen.add(key)
			out.append(s)
	return out


def is_json_inputs():
	return [
		"",
		" ",
		"1",
		"01",
		"-",
		"-0",
		"-01",
		"1.",
		".5",
		"1.5",
		"1e5",
		"1E+5",
		"1e-5",
		"1e",
		"1e+",
		"NaN",
		"-NaN",
		"Infinity",
		"-Infinity",
		"+1",
		"nan",
		"inf",
		"true",
		"True",
		"false",
		"null",
		"None",
		'"a',
		'"a"',
		'"\\x"',
		'"\\u12"',
		'"\\u12G4"',
		'"\\u00e9"',
		'"\\uD800"',
		'"\\ud83d\\ude00"',
		'"\t"',
		'"\x01"',
		'"\x7f"',
		'"é"',
		'"\\/"',
		'"\\b\\f\\n\\r\\t\\"\\\\"',
		'"\\U0041"',
		'"\\\'"',
		" [1, 2 ] ",
		"[1,]",
		"[,1]",
		"[1 2]",
		"[]",
		"[ ]",
		"[]]",
		"[[]",
		"{}",
		"{ }",
		'{"a":1,}',
		"{a:1}",
		"{'a':1}",
		'{"a" : 1 }',
		'{"a":1 "b":2}',
		'{"a"}',
		'{"a":}',
		'{"":""}',
		'{"a":{"b":[]}}',
		'{"a":1,"a":2}',
		"1 2",
		"\n1\n",
		"\t\r\n 1",
		" 1",
		"1 ",
		"\x0c1",
		'"a"x',
		"[1e400]",
		"[-1e400, 1e-400]",
		"1" * 4300,
		"1" * 4301,
		"-" + "1" * 4300,
		"-" + "1" * 4301,
		"1" * 5000 + ".0",
		"1" * 5000 + "e0",
		"[" * 100 + "]" * 100,
		"[" * 100 + "]" * 99,
		"﻿1",
		"１",
		"١",
		"[1,\n2]",
		"tru",
		"truex",
		"nul",
		"[true,false,null,NaN]",
		"Infinityx",
		"-Inf",
		"--1",
		"0x10",
		"1_000",
		'"\\ud800\\u0041"',
		"[\"a\" , \"b\"]",
		'{"a":[1,{"b":null}],"c":"d"}',
		"\" \"",
		"\"\x00\"",
		"\"a\x1f\"",
		"[1e400, -1e400]",
		"{1:2}",
		"\"unterminated",
		"[\"\\u12\"]",
		"{\"a\":1}{\"b\":2}",
		"0." + "1" * 5000,
		"[0," + "1" * 4301 + "]",
		# Deep nesting: a plain interpreter (this generator) raises RecursionError from depth 52153; the HTTP path of the
		# oracle is lower (DEV-28). The corpus only has depths far from the limit.
		["rep", "[", 1000, "]" * 1000],
		["rep", "[", 10000, ""],
		["rep", "[", 60000, ""],
		["rep", "[", 60000, "x"],
		["rep", '{"a":', 60000, ""],
		["rep", "[1,", 60000, ""],
		["rep", " ", 1000, "1"],
	]


def unescape_inputs():
	return [
		"",
		"no entities",
		"&amp;",
		"&amp",
		"&ampx",
		"&AMP;",
		"&AMP",
		"&Amp;",
		"&notin;",
		"&notit;",
		"&not",
		"&noti",
		"&#65;",
		"&#x41;",
		"&#X41;",
		"&#65",
		"&#65x",
		"&#x;",
		"&#;",
		"&#0;",
		"&#13;",
		"&#128;",
		"&#129;",
		"&#x9F;",
		"&#xD800;",
		"&#xDFFF;",
		"&#x110000;",
		"&#1;",
		"&#11;",
		"&#xfffe;",
		"&#x10FFFF;",
		"&#99999999999999999999;",
		"&#0065;",
		"&#x0000000041;",
		"&nbsp;x",
		"&lt;b&gt;",
		"a&b",
		"&;",
		"&&amp;",
		"&\tamp;",
		"& amp;",
		"&" + "a" * 40 + ";",
		"&" + "a" * 32,
		"&" + "a" * 33,
		"&ampamp;",
		"&frac12;",
		"&frac12",
		"&acE;",
		"&NotEqualTilde;",
		"&#x1F600;",
		"&#128512;",
		"&é;",
		"&#٣;",
		"&lt",
		"&lt;&lt",
		"&gt&lt;",
		"&quot;&apos;&apos",
		"&Aacute;&aacute&Aacut",
		"&\rlt;",
		"&\x0blt;",
		"x&#x26;amp;y",
		"&#x26;#65;",
		"&nbsp&nbsp;",
		"&zwj;&zwnj;&lrm;",
		"&CounterClockwiseContourIntegral;",
		"&CounterClockwiseContourIntegra",
		"<p>a &amp; b</p>",
		"&#1114112;",
		"&#x7f;",
		"&#xFDD0;",
		"&copyx",
		"&AEligx",
		"&a",
		"&ab",
		"&ltx",
		"&am\np;",
		"&" + "a" * 31 + ";",
		"&" + "a" * 32 + ";",
		"&ThickSpace;",
		"&nGt;",
		"&fjlig;",
		"&\U0001F600;",
		"&#x٣;",
		"&\x0c",
		"&<",
		"&#38;#38;",
		"&#X;",
		"&#xg;",
	]


def repr_strings():
	return [
		"",
		"a",
		"'",
		'"',
		"'\"",
		"it's",
		'say "hi"',
		"a\nb",
		"\t",
		"\r",
		"\\",
		"\x00",
		"\x1f",
		"\x7f",
		"\x80",
		"\x9f",
		"\xa0",
		"\xad",
		"é",
		"​",
		" ",
		"　",
		"﻿",
		"\U0001f600",
		"\U000e0001",
		"\U0010ffff",
		"",
		"͸",
		"ß",
		"中文",
		"é",
		"؜",
		"؀",
		" ",
		" ",
		" x ",
		"\U0001fbf0",
		"\U00020000",
		"\U0002ebe0",
		"\U00031350",
		"�",
		"￿",
		"\U000f0000",
		"Duplicate entry 'x' for key 'PRIMARY'",
		"Duplicate entry 'kt-é' for key 'title'",
		"both ' and \"",
		"back\\slash \n\r\t",
		"\x00\x01\x1f\x7f\x80\x9f\xa0\xad",
		"​‎  ‮﻿",
		"\U000f0000\U0010ffff",
		"\U000e0001\U000e007f\U000e0100",
		"͸͹",
		"\U00030000\U0003134a\U00031350\U000323af\U000323b0",
		"　 ㅤﾠᅟᅠ",
		"\x85؜\U0001d173͏",
		"￹￺￻￼�",
		"\U0001fffe\U0001f600 é 中",
	]


def isprintable_ranges():
	ranges = []
	start = None
	for cp in range(0x110000):
		if 0xD800 <= cp <= 0xDFFF:
			printable = False
		else:
			printable = chr(cp).isprintable()
		if not printable and start is None:
			start = cp
		elif printable and start is not None:
			ranges.append([start, cp - 1])
			start = None
	if start is not None:
		ranges.append([start, 0x10FFFF])
	return ranges


def corpus():
	import html
	import html.entities
	import unicodedata

	import MySQLdb
	import nh3
	from bleach_allowlist import bleach_allowlist

	from frappe.utils import html_utils as h
	from frappe.utils.data import strip_html

	def is_json_result(s):
		try:
			json.loads(s)
		except RecursionError:
			return "recursion"
		except ValueError:
			return "invalid"
		return "valid"

	def call(fn, *args, **kw):
		try:
			return digest(fn(*args, **kw))
		except RecursionError as e:
			return {"error": "RecursionError", "message": str(e)}

	cases = []
	for spec in corpus_inputs():
		s = build(spec)
		cases.append(
			{
				"in": spec,
				"sanitize_html": call(h.sanitize_html, s),
				"comment": call(
					h.sanitize_html, s, always_sanitize=True, disallowed_tags=["form", "input", "button"]
				),
				"user": call(h.sanitize_html, s, always_sanitize=True, disallowed_tags="*"),
				"clean_html": digest(h.clean_html(s)),
				"clean_email_html": digest(h.clean_email_html(s)),
				"sanitize_svg": digest(h.sanitize_svg(s)),
				"has_html_tags": h.has_html_tags(s),
				"strip_html": digest(strip_html(s)),
				"is_json": is_json_result(s),
				"unescape_html": digest(h.unescape_html(s)),
			}
		)

	exc = MySQLdb.IntegrityError(1062, "Duplicate entry 'KTP-00013' for key 'PRIMARY'")
	exc_q = MySQLdb.IntegrityError(1062, 'Duplicate entry \'a"b\' for key \'title\'')
	objects = [
		("tuple_integrity", ("KT Parent", "KTP-00013", exc)),
		("tuple_integrity_quote", ("KT Parent", "e2e-x", exc_q)),
		("tuple_single", ("a",)),
		("tuple_empty", ()),
		("tuple_mixed", ("Invalid docstatus", 3)),
		("tuple_none_bool", (None, True, False, 1.5, -0.0, 1e16, 1e-05, 0.1)),
		("exc_one_arg", MySQLdb.DataError("x")),
		("exc_no_arg", MySQLdb.OperationalError()),
		("exc_two_arg", MySQLdb.DataError(1406, "Data too long for column 'title' at row 1")),
		("dict", {"a": 1, "b": [1, 2.5, None, True], "c": {"d": "é"}, 1: "x"}),
		("list_empty", []),
		("dict_empty", {}),
		("float_inf", (float("inf"), float("-inf"), float("nan"))),
		("nested_tuple", (("a", 1),)),
	]
	return {
		"versions": {
			"python": sys.version.split()[0],
			"unicode": unicodedata.unidata_version,
			"nh3": getattr(nh3, "__version__", None),
		},
		"allowlist": {
			"acceptable_elements": sorted(h.acceptable_elements),
			"svg_elements": sorted(h.svg_elements),
			"mathml_elements": sorted(h.mathml_elements),
			"extra_tags": sorted({"html", "head", "meta", "link", "body", "o:p"}),
			"acceptable_attributes": sorted(h.acceptable_attributes),
			"svg_attributes": sorted(h.svg_attributes),
			"styles": sorted(set(bleach_allowlist.all_styles) | {"gap", "row-gap"}),
			"url_schemes": sorted(nh3.ALLOWED_URL_SCHEMES),
			"nh3_allowed_tags": sorted(nh3.ALLOWED_TAGS),
			"nh3_clean_content_tags": sorted(nh3.CLEAN_CONTENT_TAGS),
		},
		"html": cases,
		"is_json": [[s, is_json_result(build(s))] for s in is_json_inputs()],
		"unescape": [[s, html.unescape(s)] for s in unescape_inputs()],
		"repr_str": [[s, repr(s)] for s in repr_strings()],
		"repr_obj": [[k, repr(v)] for k, v in objects],
		"str_exc": [[k, str(v)] for k, v in objects if isinstance(v, BaseException)],
		"entities": html.entities.html5,
		"invalid_charrefs": sorted([k, v] for k, v in html._invalid_charrefs.items()),
		"invalid_codepoints": sorted(html._invalid_codepoints),
		"not_printable": isprintable_ranges(),
	}


def rust_str(s):
	return json.dumps(s, ensure_ascii=False)


def emit(json_path):
	root = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
	with open(json_path, encoding="utf-8") as f:
		data = json.load(f)
	al = data["allowlist"]

	def arr(name, doc, items):
		lines = [f"/// {doc}", f"pub const {name}: &[&str] = &["]
		lines += [f"    {rust_str(x)}," for x in items]
		lines.append("];")
		return "\n".join(lines)

	parts = [
		"//! HTML sanitising allowlists, generated from the oracle interpreter by `tests/gen_html_oracle.py emit`.",
		"//! Do not edit by hand; `tests/html_oracle.rs` compares them with `tests/data/html.oracle.json`.",
		"//!",
		"//! Sources: `frappe/utils/html_utils.py` (`acceptable_elements`, `svg_elements`, `mathml_elements`,",
		"//! `acceptable_attributes`, `svg_attributes`), which upstream adapted from html5lib's `sanitizer.py` (MIT);",
		"//! `bleach_allowlist.all_styles` (bleach-allowlist 1.0.3, BSD-2-Clause, see THIRD_PARTY_NOTICES.md); and",
		"//! `nh3.ALLOWED_URL_SCHEMES` (= url_schemes of `ammonia::Builder::default`).",
		"",
		arr("ACCEPTABLE_ELEMENTS", "`html_utils.acceptable_elements`.", al["acceptable_elements"]),
		"",
		arr("SVG_ELEMENTS", "`html_utils.svg_elements`.", al["svg_elements"]),
		"",
		arr("MATHML_ELEMENTS", "`html_utils.mathml_elements`.", al["mathml_elements"]),
		"",
		arr(
			"EXTRA_TAGS",
			'Additions of `sanitize_html`: `["html", "head", "meta", "link", "body", "o:p"]`.',
			al["extra_tags"],
		),
		"",
		arr(
			"ACCEPTABLE_ATTRIBUTES",
			"`html_utils.acceptable_attributes` (generic attributes `*`).",
			al["acceptable_attributes"],
		),
		"",
		arr("SVG_ATTRIBUTES", "`html_utils.svg_attributes`.", al["svg_attributes"]),
		"",
		arr(
			"STYLES",
			'`set(bleach_allowlist.all_styles) | {"gap", "row-gap"}` (`filter_style_properties` `sanitize_html`).',
			al["styles"],
		),
		"",
		arr("URL_SCHEMES", "`nh3.ALLOWED_URL_SCHEMES`.", al["url_schemes"]),
		"",
	]
	with open(os.path.join(root, "src/html/allowlist.rs"), "w", encoding="utf-8") as f:
		f.write("\n".join(parts))

	with open(os.path.join(root, "src/html/entities.tsv"), "w", encoding="utf-8") as f:
		for name in sorted(data["entities"]):
			cps = " ".join(f"{ord(c):X}" for c in data["entities"][name])
			f.write(f"{name}\t{cps}\n")

	# The `str.isprintable()` table is written into the marked region in `src/pyrepr.rs`.
	ranges = data["not_printable"]
	begin = "// BEGIN GENERATED NOT_PRINTABLE"
	end = "// END GENERATED NOT_PRINTABLE"
	lines = [
		begin,
		"/// Code point ranges with `str.isprintable() == False` in the oracle's Python (Python "
		+ data["versions"]["python"]
		+ ", Unicode "
		+ data["versions"]["unicode"]
		+ "),",
		"/// inclusive `(start, end)`, sorted, not overlapping. Generated by `tests/gen_html_oracle.py emit`.",
		"#[rustfmt::skip]",
		"const NOT_PRINTABLE: &[(u32, u32)] = &[",
	]
	row = []
	for a, b in ranges:
		row.append(f"(0x{a:X}, 0x{b:X})")
		if len(row) == 6:
			lines.append("    " + ", ".join(row) + ",")
			row = []
	if row:
		lines.append("    " + ", ".join(row) + ",")
	lines.append("];")
	lines.append(end)
	path = os.path.join(root, "src/pyrepr.rs")
	with open(path, encoding="utf-8") as f:
		src = f.read()
	i, j = src.index(begin), src.index(end) + len(end)
	with open(path, "w", encoding="utf-8") as f:
		f.write(src[:i] + "\n".join(lines) + src[j:])


if __name__ == "__main__":
	mode = sys.argv[1] if len(sys.argv) > 1 else "corpus"
	if mode == "emit":
		emit(sys.argv[2])
	else:
		json.dump(corpus(), sys.stdout, ensure_ascii=True, indent=1)
		sys.stdout.write("\n")
