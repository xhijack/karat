# Generator of the golden corpus for `karat-email` (M6 S11a): the real output of the oracle interpreter (Python 3.14,
# the packages `email`, lxml, cssutils, Premailer, BeautifulSoup) and of Frappe v16.63.1 code, without a site, DB, Redis
# or network.
#
#   docker run --rm -i --network none --entrypoint bash karat-oracle:v16.63.1 -c \
#     'cd /home/frappe/frappe-bench/sites && timeout -s KILL 240 ../env/bin/python -' \
#     < crates/karat-email/tests/gen_email_oracle.py > /tmp/email.oracle
#   sed -n 1p /tmp/email.oracle > crates/karat-email/data/email_css.v16.63.1.json
#   sed -n 2p /tmp/email.oracle > crates/karat-email/data/email_css_rtl.v16.63.1.json
#   sed -n 3p /tmp/email.oracle > crates/karat-email/tests/data/email.oracle.json
#
# Line 1: the rules of `email.bundle.css` according to Premailer (in order of application) and the content of the
# remaining `<style>`. Line 2: the RTL counterpart from `dist/css-rtl/` (languages `ar`/`he`/`fa`/`ps`). Line 3: the
# test corpus (`src/tests.rs`). `boundary`, `Content-ID`, `Message-Id` and `Date` are normalized by the comparison, not
# here.
import base64
import glob
import json
import logging
import os
import sys
import tempfile

OUT = sys.stdout
sys.stdout = sys.stderr

import cssutils

cssutils.log.setLevel(logging.CRITICAL)

BENCH = "/home/frappe/frappe-bench"
SITE = "oracle.localhost"
tmp = tempfile.mkdtemp() + "/sites"
os.makedirs(tmp + "/../logs")
os.chdir(tmp)
os.makedirs(f"{SITE}/logs")
os.makedirs("assets")
with open(f"{SITE}/site_config.json", "w") as f:
	json.dump({"db_name": "x", "db_type": "mariadb"}, f)
with open("common_site_config.json", "w") as f:
	f.write("{}")
with open("apps.txt", "w") as f:
	f.write("frappe\n")
(css_path,) = glob.glob(f"{BENCH}/apps/frappe/frappe/public/dist/css/email.bundle*.css")
with open(css_path, encoding="utf-8") as f:
	CSS = f.read()
with open("assets/email.css", "w") as f:
	f.write(CSS)
(css_rtl_path,) = glob.glob(f"{BENCH}/apps/frappe/frappe/public/dist/css-rtl/email.bundle*.css")
with open(css_rtl_path, encoding="utf-8") as f:
	CSS_RTL = f.read()
with open("assets/email-rtl.css", "w") as f:
	f.write(CSS_RTL)

import frappe

frappe.init(SITE, sites_path=tmp)
HOOKS = {"email_css": ["email.bundle.css"], "app_title": ["Frappe Framework"], "jinja": {"methods": ["frappe.utils.jinja_globals"], "filters": ["frappe.utils.data.global_date_format", "frappe.utils.markdown", "frappe.website.utils.abs_url"]}}
frappe.get_hooks = lambda hook=None, default=None, app_name=None: HOOKS.get(hook, [] if default is None else default)
SETTINGS = {}
RECEIVED = {}


class DB:
	VARCHAR_LEN = 140

	def get_default(self, key, *a):
		return SETTINGS.get(key)

	def get_global(self, key, *a):
		return '["frappe"]' if key == "installed_apps" else None

	def get_value(self, *a, **k):
		# The `message_id` of the received Communication (`set_thread_headers`).
		return RECEIVED.get("message_id")

	def __getattr__(self, name):
		# The rest of the DB API is only registered in the Jinja globals, never called.
		return lambda *a, **k: None


frappe.local.db = DB()
frappe.local.lang = "en"
frappe.local.session = frappe._dict(user="Administrator", data=frappe._dict())
frappe.get_website_settings = lambda key: SETTINGS.get("website_" + key)
frappe.get_system_settings = lambda key, *a: SETTINGS.get("system_" + key)

import frappe.locale
import frappe.utils.jinja_globals

frappe.locale.get_locale_value = lambda *a, **k: None
frappe.utils.jinja_globals.bundled_asset = lambda path, *a, **k: "/assets/email-rtl.css" if frappe.utils.jinja_globals.is_rtl() else "/assets/email.css"

from email import policy
from email.parser import Parser

import frappe.email.email_body as eb
import frappe.email.doctype.email_queue.email_queue as eq
from frappe.core.utils import html_to_plain_text
from premailer import Premailer
from premailer.merge_style import csstext_to_pairs

# --- Rules of email.bundle.css ---
p = Premailer(html="<p></p>", external_styles=["assets/email.css"], strip_important=False, allow_loading_external_files=True)
rules, leftover = p._parse_style_rules(CSS, 0)
rules.sort(key=lambda r: r[0])
css_data = [
	[[selector, csstext_to_pairs(bulk)] for _, selector, bulk in rules],
	p._css_rules_to_string(leftover),
]

# --- Rules of rtl_email.bundle.css (RTL languages) ---
rules_rtl, leftover_rtl = p._parse_style_rules(CSS_RTL, 0)
rules_rtl.sort(key=lambda r: r[0])
css_data_rtl = [
	[[selector, csstext_to_pairs(bulk)] for _, selector, bulk in rules_rtl],
	p._css_rules_to_string(leftover_rtl),
]


def attempt(fn, *a, **k):
	try:
		return fn(*a, **k)
	except Exception as e:
		return {"error": type(e).__name__}


# --- Premailer ---
HTML = [
	"<p>satu</p>",
	"teks polos & <b>tebal</b>",
	"<!DOCTYPE html><html><head><title>A < B & C</title></head><body><p>x</p></body></html>",
	"<!doctype HTML><html><body>x</body></html>",
	'<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">\n<html xmlns="http://www.w3.org/1999/xhtml">\n<head><meta charset="utf-8" /></head><body>\n<p>é</p>\n</body>\n</html>\n',
	"<!-- depan --><div>a</div><!-- belakang -->",
	"<!DOCTYPE html><!-- c --><html><body><p>a</p></body></html><!-- d -->",
	"<div><p>a<p>b<div>c</p>d</div>",
	"<p>a<div>b</div>c</p>",
	"<p>a<ul><li>1<li>2</ul>b</p>",
	"<table><tr><td>1<td>2<tr><th>3</table>",
	"<table>x<tr><td><table><tr><td>dalam</td></tr></table></td></tr></table>",
	"<td>tanpa tabel</td>",
	"<ul><li>a<ul><li>b</li></ul></li></ul>",
	"<b><i>x</b></i> y",
	"<a href=1>x<a href=2>y</a></a>",
	"<h1>a<p>b</h1>c",
	"<P CLASS=A>Besar</P><BR><Hr>",
	"<br/><br></br>x</br>",
	"<img src=\"/a b.png\" alt='x \"y\" z'><img alt='a\"b&#39;c'>",
	'<a href="http://x/?a=1&b=2&amp;c=3&copy=4">é</a>',
	'<a href=" http://x/é ü?q=[1]{2}|\\^`<>">spasi</a>',
	'<a name="é x" title="é x">n</a><form action="/x y"></form><img src="data:image/png;base64,AA==">',
	'<a href="<!--unsubscribe_url-->" target="_blank">Unsubscribe</a><!--cc_message-->',
	"<input disabled checked=checked type=text value><option selected>",
	"<p data-x data-y=''>v</p>",
	"&nbsp;&copy;&euro;&lt;&gt;&amp;&quot;&apos;&notit;&bogus;&#128;&#x41;&#0;&#xD800;&amp",
	"a &lt;b&gt; c &amp;amp; d",
	"<pre>\n a\n  b</pre><textarea><b>&lt;</textarea><p>x</p>",
	"<script>if (a < b && c) { x('</p>') }</script><p>y</p>",
	"<title>di dalam <b>badan</b></title><p>x</p>",
	"<div>\n<div>a</div>\n<div>b</div>\n</div>",
	"<div><div>a</div><div>b</div></div>",
	"<div><span>a</span><span>b</span><div>c</div></div>",
	"<blockquote><p>a</p><p>b</p></blockquote>",
	"<ol><li><p>a</p></li><li>b</li></ol>",
	"<o:p>w</o:p><v:rect x:y=1>z</v:rect>",
	"<svg viewBox='0 0 1 1'><path d='M0 0'/></svg><p>x</p>",
	"<!--[if mso]><table><tr><td><![endif]--><p>x</p><!--[if mso]></td></tr></table><![endif]-->",
	"<![CDATA[x]]><p>y</p><?php echo 1 ?>",
	"<!-- a -- b --!><p>x</p><!-->y<!--->z",
	"a < b <3 <",
	"x</",
	"x<p",
	"<p>x</p",
	"<p class='a' class='b' id=c>x</p>",
	"<p/>x<div/>y",
	"<html lang=id><head></head><head><body class=a><body class=b>x</html>y",
	"<head><title>t</title></head>teks",
	"<meta charset=latin1><p>é</p>",
	"  \n <p>x</p>  \n",
	"<body><p>a</p>\n\n</body>\n</html>\n\n",
	"<p>x\r\ny\rz</p>\r\n",
	"<p>\U0001f600 中文 \u200b\ufeff\u00a0</p>",
	"<center><font color=red>a<p>b</font></center>",
	"<dl><dt>a<dd>b<dt>c</dl>",
	"<select><option>1<option>2</select><button>b</button><label>l</label>",
	"<iframe src='x'><b>y</b></iframe><noscript><p>z</p></noscript>",
	"<section><article><p>a</p></article></section><video controls><source src=a></video>",
	"<p>a</p> <p>b</p>",
	"<div><p>a</p><br><p>b</p></div>",
	"<table><tbody><tr><td>a</td></tr></tbody></table><table class='table'><thead><tr><th>h</th></tr></thead></table>",
	# <style> and the style attribute
	"<style>p { color: red }</style><p>a</p>",
	"<html><head><style type='text/css'>p, .b > i { color: RED; margin: 0px } #c { width: 10px !important } p:hover { color: blue } @media screen { p { color: green; } }</style></head><body><p id=c style='color:#FFFFFF; font-weight: bold'>a<span class=b><i>x</i></span></p></body></html>",
	"<style media=print>p{color:red}</style><p>a</p>",
	"<style media=screen>p{color:red}</style><p>a</p>",
	"<style data-premailer=ignore>p{color:red}</style><p>a</p>",
	"<style></style><p>a</p>",
	"<style>/* c */ p{color:red;} * {color:blue} a:hover, b:first-child {color:green} @import url(x.css); @font-face{font-family:X;src:url(y)} td{height:5px}</style><p>a</p><table><tr><td>1</td></tr></table><b>z</b>",
	"<style>div p{color:red} div>p{color:blue} p+p{color:green} p~b{color:pink} p[title]{margin:1px} p[title=x]{margin:2px} p.a.b{padding:0} p#d{padding:3px} i:last-child{color:gray}</style><div><p title=x>1</p><p class='a b' id=d>2</p><b>3<i>4</i></b></div>",
	"<style>p{color:unset;float:left} img{float:right}</style><p>a</p><img src=a><img src=b style='float:left'><img src=c style='color:red'>",
	"<style>p{background-color:#abc;text-align:center;vertical-align:top;width:10px;height:50%} b{background-color:transparent}</style><p width=5>a</p><b>x</b>",
	"<div class='btn btn-primary' style='margin-right: 8px'>x</div>",
	"<p style=''>a</p><p style='color'>b</p><p style='color:red;color:blue'>c</p>",
	"<div class='ql-editor read-mode'><p>a</p><ol><li data-list='bullet' class='ql-indent-1'><span class='ql-ui' contenteditable='false'></span>x</li><li data-list='ordered'><span class='ql-ui'></span>y</li></ol></div>",
	"<table class='table table-bordered'><thead><tr><th>h</th></tr></thead><tbody><tr><td>1</td><td style='width: 40%'>2</td></tr></tbody></table>",
	"<div class='text-right text-muted'>a</div><span class='indicator indicator-green'></span><img class='screenshot' src='/files/x.png'>",
	"<blockquote><p>k</p></blockquote><hr>",
]


def premail(html, css):
	return Premailer(
		html=html,
		external_styles=["assets/email.css"] if css else None,
		strip_important=False,
		allow_loading_external_files=True,
	).transform()


# --- lxml: the libxml2 HTML parser and its writer (`pretty_print`), as Premailer uses them ---
LXML = [
	"<html><body>a</body></html><p>b</p>", "<html><body>a</body></html>b<p>c</p>", "<p>x</p></body>y</html>z<b>w</b>",
	"<!DOCTYPE html><!-- a --><html></html><!-- b --><p>c</p>", "<!-- a --><p>c</p></html><p>d</p>", "", "   ", "<!-- x -->",
	"<!DOCTYPE html>", "</p>", "<>", "<head>", "<title>x", "<script>x", "<!DOCTYPE>x",
	"<!DOCTYPE html SYSTEM 'about:legacy-compat'><p>x</p>", "<!DOCTYPE html PUBLIC 'a'><p>x</p>",
	"<!DOCTYPE html PUBLIC 'a' 'b\"c'><p>x</p>",
	"<!DOCTYPE HTML PUBLIC '-//W3C//DTD HTML 4.0 Transitional//EN' 'http://www.w3.org/TR/REC-html40/loose.dtd'><p>x</p>",
	"<p>a</p><!DOCTYPE x><p>b</p>", "<frameset><frame></frameset>", "<noframes><p>x</p></noframes>",
	"<body>a<head>b</head>c</body>", "<html><title>a</title>  <p>b</p>",
	"<html> <head> <title>a</title> </head> <body> x </body> </html> ", "<p>x\u0000y</p>", "<p a\u0000b=1 \u0000=2>x</p>",
	"<p =a=b '=\"x>y</p>", "<a\"b>x</a\"b>", "<div a=1 / b=2 /c>x</div>", "</div a='>'>x", "<b>a<div>b</b>c</div>d",
	"<table><tr><td><b>x</td><td>y</b></td></tr></table>", "<plaintext>a<b>c</plaintext>", "<xmp><b></xmp>",
	"<style><!-- p{} --></style><p>x</p>", "<script><!-- <script> </script> --></script>z", "<script>a</SCRIPT  >b",
	"<textarea>\n&lt;a</textarea>", "<title>a&amp;b</title>", "<p>a<br/>b<hr>c<img></p>",
	"<p style='a&quot;b' title=\"it's\">x</p>", "<p title='a\"b'>", "<option value=a selected=selected>x",
	"<p checked=x noshade=y multiple>x</p>", "<a href='a\nb\tc'>x</a>", "<a href='%zz%41 é'>",
	"<base href='x y'><link href='a b'><q cite='a b'><img longdesc='a b' usemap='a b'>", "<a name='a b' id='a b'>",
	"<p>&#10;&#13;&#9;\t</p>", "<p title='&#10;&#13;&#9;\t'>x</p>", "<p>\u0001\x7f\x80\x9f\ufffe</p>",
	"<a href=\"x<!--a>b\">x</a>", "<a href='<!--a--> b c<!--d'>x</a>", "<p title='<!--a--><b>'>x</p>",
	"<p title='<b>&amp;&lt;'>x</p>", "<div><b>a</b></div><div>b</div> <span>c</span>", "<div>a<p>b</p></div>",
	"<ul> <li>a</li><li>b</li> </ul>", "<p><b>a</b><i>b</i></p>", "<p><img><img></p>", "<pre><b>a</b><b>c</b></pre>",
	"<param><param>", "<foo><bar>a</bar><bar>b</bar></foo>", "<foo><p>a</p><p>b</p></foo>", "<A:B xmlns:a='x' a:c=1>x</A:B>",
	"<p xml:lang=id lang=x>a</p>", "<p xmlns='x' xmlns:o='y' o:p=1>a</p>",
	"<html xmlns:o='urn:x' xmlns='y'><o:p>x</o:p></html>",
]


def lxml_round(html):
	from lxml import etree

	root = etree.fromstring(html, etree.HTMLParser())
	tree = root.getroottree()
	out = tree if html.startswith(tree.docinfo.doctype) else root
	return etree.tostring(out, pretty_print=True, encoding="utf-8", method="html").decode()


# --- cssutils (content of <style>) ---
SHEETS = [
	"@media (max-width:600px){.a,.b>c{color:red;margin:0 0 1em;padding:1px!important} /* k */ p{color:red}}",
	"@media only screen and (max-width:600px) , print{p{} b{color:#FFFFFF}}",
	"@media screen{@font-face{font-family:x;src:url(a)} p{color:red}}", "@media screen{}", "@MEDIA Screen{P{COLOR:Red}}",
	"@media print{p{color:red}}", "@media screen{p{color:red}", "@supports (display:grid){p{color:red}} b{color:blue}",
	"@keyframes x{from{color:red}to{color:blue}} b{color:blue}", "p{color:red;margin:0;color:blue}",
	"p{color:red !important;margin:0;color:blue}", "p{}", "a:hover{}", "a:hover{color:red;margin:0!important}",
	"p{color:red}}b{color:blue}", "p{color:red", "p{color:red;b{color:blue}", "p{color:#12345;margin:0}", "p..x{color:red}",
	"p,{color:red}", "P{color:red}", "p[title=\"x y\"]{color:red} p[title='x']{color:red} p[ title ~= x ]{margin:0}",
	"p>b+i~u  a{color:red}", "p>b:hover , i::before,p:not(.x , .y){color:red}", "<!-- p{color:red} -->",
	"a:hover{background:url(data:image/png;base64,AA==)}", "p /* k */ b{color:red}", "p\n b\t i{color:red}",
	"p{/* k */color:red;/* j */}", "a:hover{/* k */color:red}", "#a #b.c.d e{color:red}",
	"p:first-child{color:red} p:nth-child(2){color:red} p:last-child b{color:red}", "p{*zoom:1;_height:1px;color:red}",
	"p{color:red;;margin:0}", "@charset 'x';p{color:red}", "p{font:12px/1 a,b}", "\\31 a{color:red}", ".a\\:b{color:red}",
	"p{color:red}b{color:blue}", "html{color:red}body{margin:0}", ".a.b,.A{color:red}", "p{color:red}\n/* x */\n",
	"@page{margin:0}b{color:red}", "@import 'x.css' screen;b{color:red}", "@namespace x 'y';b{color:red}",
	".a, /* k */ .b{color:red}", "@media screen{.a, /* k */ .b{color:red}}", "/* k */ p{color:red}", "p, b /* k */{color:red}",
	".2col{width:50%} b{color:blue}", "#2a{color:red}", ".-a{color:red} ._b{color:red}", ".-2a{color:red}", ".a\\32 b{color:red}",
	"a:not(.x){color:red}", "a:not(.x, .y){color:red} b{color:blue}", "a:not(b c){color:red}", "a:is(.x){color:red}",
	"a:hover{width:calc(1px+2px);color:red}", "p[title='a,b']{color:red}", "p[data-x^=a]{color:red} p[data-x$='b c']{margin:0}",
]


def sheet(css):
	rules, leftover = p._parse_style_rules(css, 0)
	return [[[specificity, selector, bulk] for specificity, selector, bulk in rules], p._css_rules_to_string(leftover)]


# --- cssutils (style attribute) ---
STYLES = [
	"color: red", "COLOR: RED", "color:#FFFFFF", "color:#ffffff", "color:#AABBCD", "color:#fFf", "color : rgb(255, 0, 0)",
	"color: RGB(255,0,0)", "color:rgba(0,0,0,.5)", "margin: 0px", "margin:0px auto 0.0em 00.50em", "margin:-.5px +1px",
	"padding: 10px   20px", "font-family: Arial, Helvetica,sans-serif", "font-family: 'Segoe UI', \"Open Sans\", x",
	"font: bold 12px/1.5 Arial, sans-serif", "font:12px / 30px a", "background: url(/a.png) no-repeat",
	"background: url('/a b.png')", 'background-image:url("a.png")', "width: calc(100% - 10px)", "width:calc( 1px + 2px )",
	"line-height:1.42857143", "line-height:1.10", "opacity:.70", "z-index:010", "width: 100PX", "width:100%;", ";;color:red;;",
	"color:red !important", "color:red!important", "color: red ! important", "color", "color:", ":red", "color:red;x",
	"mso-line-height-rule: exactly", "-webkit-text-size-adjust:none", "display:flex", "display: inline-flex", "box-shadow:0 3px 6px #0000001a",
	"box-shadow: 0 1px 2px rgba(0,0,0,0.1)", "border-radius:3px", "border: 1px solid #DDDDDD", "border:1px SOLID red", "text-align:Center",
	"color:red;color:blue", "color:red;COLOR:blue", "margin:0;margin-top:5px", "color:unset", "filter: progid:DXImageTransform(a=1)",
	"content:'x'", "content:\"\\2022\"", "/* a */ color: /* b */ red", "color:red /* c */", "--x: 1", "color: var(--x)",
	"transform: rotate(45deg) scale(1.0)", "transition: all .2s ease-in-out", "background:linear-gradient(to right, #fff 0%, #000 100%)",
	"font-size:12.0px", "font-size:1e3px", "color:transparent", "color:hsl(120, 100%, 50%)", "width:10 px", "a:b:c", "color:red}", "{color:red}",
	"grid-template-columns: 1fr 2fr", "aspect-ratio: 16 / 9", "background-position: 0 0", "letter-spacing:-.02em", "margin:0 0 1em!important",
	"list-style:none", "width:0%", "width:0pt", "transition:0s", "transform:rotate(0deg)", "color:#12345", "color:#1234", "font-weight:BOLD",
	"text-decoration:none;text-underline-offset:2px", "max-width:min(100%,600px)", "quotes:'a' 'b'", "font-family:Segoe UI,Fira Sans",
	"width:0rem", "width:0vh", "width:0ch", "width:0vw", "width:-0px", "width:+0px", "width:0.0000001px",
	"width:1234567.891px", "width:100000000px", "width:0.1234565px", "width:1.50em", "width:0.0", "margin:-0",
	"background:linear-gradient(#ffffff,#aabbcc)", "filter:alpha(opacity=50)", "width:calc(100% * 2 / 3)",
	"width:calc((1px + 2px) * 3)", "width:calc(1px+2px)", "color:#Ff00ff", "color:#ffff00",
	"transform:rotate(45deg)scale(1)", "border:1px solid rgba(0,0,0,.1)", "background:url( a.png )",
	"background:url(a,b.png)", "background:url(\"a'b\")", "background:url()", "content:'a\"b'", "content:'a\\'b'",
	"content:'\\a'", "content:'\\\\'", "content:''", "content:'a;b'", "color:red;content:'a", "font-family:\"a",
	"width:(1px)", "color:red blue", "font:italic bold .8em/1.2 Arial,sans-serif", "margin:1px,2px", "color:Red!IMPORTANT",
	"COLOR:rgb( 1 , 2 , 3 )", "color:rgb(1 2 3 / 50%)", "width:1.px", "width:.5", "width:1PX", "x:1Q", "width:50.0%",
	"color:red;margin", "color:é", "font-family:中文", "color:a\\62 c", "-x:1", "--X:1", "--x:", "--x: {a:b}", "1x:2", "a b:c",
	"background:URL(a)", "color:RGBA(0,0,0,1)", "color:HSL(1,2%,3%)", "width:Calc(1px)", "color:#fff url(x)", "a:U+26",
	"grid-area:[x] 1", "color:red;/**/", "margin:1px 2px 3px 4px", "width:1e-3px", "color:currentColor", "width:auto!",
	"width:auto !imp", "a:b!important c", "a:@b", "a:$b", "a:&b", "a:b|c", "a:b=c", "a:b.c", "a:1.2.3", "a:%", "a:50 %",
	"a:b:c;color:red", "a:-", "a:+", "a:a-b", "a:--b", "a:-1a", "a:1-1", "mso-padding-alt:0cm 5.4pt 0cm 5.4pt", "width:0cm",
	"width:0in", "width:0mm", "width:0pc", "width:0ex", "tab-size:4",
	"color:rgb(1,2,3/4)", "width:calc(1px -2px)", "width:calc(1px + -2px)", "width:calc(var(--a) + 1px)", "width:calc(100% - calc(1px + 2px))",
	"width:min(1px + 2px)", "a:1px + 2px", "a:1px+2px", "a:a\\62  c", "a:\\62", "content:'\\d'", "content:'\\22 x'", "content:'\\2022 x'",
	"content:'\\62 c'", "a:U+0025-00FF", "a:u+4??", "a:b!important!important", "a:b!importantc", "a:b!/* k */important", "a:b!x;color:red",
	"width:0.0000004em", "width:0.0000009px", "width:-0.0000001px", "width:1.0000001px", "width:00px", "width:9.9999996px",
]

# --- Plain text ---
PLAIN = [
	"", "x", "<p>a</p><p>b</p>", "Halo <b>dunia</b> &amp; teman", "<head><title>t</title></head><style>x</style><script>y</script>z",
	"<a href='http://x/y'>lihat <b>ini</b></a>", "<a href='http://x'>http://x</a>", "<a href='http://x'></a>", "<a href='#a'>jangkar</a>",
	"<a href='mailto:a@b.co'>surat</a><a href='tel:1'>tel</a><a href='javascript:x'>js</a>", "<a>tanpa</a><a href=''>kosong</a>",
	"<img src='http://x/a.png' alt='logo'><img src='http://x/b.png'><img src='data:image/png;base64,A' alt=d>", "<img src='/a.png' alt=''>",
	"<a href='http://x'><img src='http://x/a.png' alt='logo'></a>", "<a href='http://x'> a <span> b </span> </a>",
	"a<br>b<br/><br><br>c", "<div>a<div>b</div>c</div>", "<ul><li>1</li><li>2<ul><li>3</li></ul></li></ul>",
	"<table><tr><td>1</td><td>2</td></tr><tr><td>3</td></tr></table>", "<h1>J</h1>teks<h2>K</h2>",
	"<div class='email-unsubscribe'>hapus <a href='http://u'>u</a></div><p>sisa</p>", "<div class='a email-unsubscribe b'><div class='email-unsubscribe'>x</div></div>y",
	"<p>a\n b\t c</p>", "a <!-- komentar --> b", "<!DOCTYPE html><p>x</p>", "<p>é \u00a0 \u200b 中</p>", "&lt;b&gt; &copy; &#8364;",
	"<pre>a\n  b</pre>", "<p>a</p>\x0b\x0c<p>b\x1cc\x85d\u2028e</p>", "<p>a<p>b", "<span>a</span><span>b</span>", "<b>a</b><i>b</i> c",
	"<a href='http://a'>x<a href='http://b'>y</a></a>", "<img src='cid:abc' alt='x'>", "<a href='//x/y'>p</a><a href='/x'>r</a>", "<a href='HTTP://X'>t</a>",
	"<script><a href='http://x'>x</a></script>y", "<textarea><p>x</p></textarea>", "<a href='http://[x'>ipv6 rusak</a>",
	"a<script>x</script>b", "a <script>x</script> b", "a<template>x</template>b", "<ruby>a<rt>b</rt><rp>(</rp></ruby>c", "a<div class='email-unsubscribe'>x</div>b",
]

# --- Header ---
LONG = "Laporan mingguan penjualan dan pembelian untuk seluruh cabang di pulau Jawa dan Sumatra bulan Desember"
HEADERS = [
	["Subject", v]
	for v in [
		"pendek", "", " depan", "belakang ", "a  b\tc", LONG, LONG + " é", "é", "Rapat é " + LONG, "中文主题" * 12, "x" * 100, "x" * 100 + " y", "é" * 80,
		"Re: [ERP] <b>tebal</b> & \"kutip\" (x) =?utf-8?q?a?=", "=?utf-8?q?sudah_enkode_=C3=A9?= lanjut", "a, b; c: d", "\U0001f600 " * 20,
		"kata " * 14 + "é", "é " + "kata " * 20, "a_b?c=d é", "é_?=", "x" * 70 + " é", "a\u00a0b", "a\x01b", "satu\u2028dua", "https://x.example.com/" + "p" * 80,
		"kata " * 15 + "x" * 90 + " akhir", "- " * 60, "é" + "x" * 200, "a é b é c é d", "Nilai: é", "\"é\"", "tab\tdan é",
	]
] + [
	[name, v]
	for name in ("From", "Reply-To", "CC")
	for v in [
		"a@example.com", "Nama <a@example.com>", '"Nama, Koma" <a@example.com>', "Näma É <a@example.com>", '"Nä, ma" <a@example.com>', "a@example.com, b@example.com",
		", ".join(f"user{i}@example.com" for i in range(12)), ", ".join(f"Nama Panjang Sekali {i} <user{i}@example.com>" for i in range(6)),
		"Nama Yang Panjang Sekali Untuk Satu Baris Header Email Supaya Terlipat <alamat.panjang@example.com>", "é" * 50 + " <a@example.com>",
		"Näma <a@example.com>, B <b@example.com>, Çö <c@example.com>", "a@b.co (komentar)", '"x" <a@example.com>', "Dr. X <a@example.com>", "=?utf-8?q?=C3=A9?= <a@example.com>",
		"<a@example.com>", "x" * 90 + "@example.com", "O'Neil <o@example.com>", "A B <a@example.com>,C <c@example.com>", "ä@example.com", "a@exämple.com", "Nama a@example.com", "", "user@localhost",
		"X via KT Sink <kt-sink@example.com>", "A\\\"B <a@example.com>", '"A\\"B" <a@example.com>', "A [B] <a@example.com>", "中文 名字 <a@example.com>",
	]
] + [
	["To", v]
	for v in ["<!--recipient-->", "a@example.com, B é <b@example.com>", ", ".join(f"user{i}@example.com" for i in range(40))]
] + [
	["X-Original-From", v] for v in ["Näma É <a@example.com>", "KT Sink <kt-sink@example.com>", "Nama Yang Panjang Sekali Untuk Satu Baris Header Email Supaya Terlipat <alamat.panjang@example.com>"]
] + [
	["X-Frappe-Site", "http://oracle.localhost"],
	["X-Frappe-Site", "https://" + "s" * 90 + ".example.com"],
	["Message-Id", "<179777839475.54.515696654525750413@oracle.localhost>"],
	["Message-Id", "<179777839475.54.515696654525750413@" + "s" * 60 + ".example.com>"],
	["isnotification", "<notification>"],
	["References", "<a@x> <b@y>"],
	["Subject", "a\x0bb"], ["Subject", "a\x85b"], ["To", "a\x1cb <c@example.com>"], ["References", "<a@b>\x0c<c@d>"],
	["References", "<179777839475.54.515696654525750413@oracle.localhost> <179777839475.54.515696654525750413@oracle.localhost>"],
	["Date", "Sun, 20 Dec 2026 14:53:14 -0000"],
	["Content-Type", 'multipart/mixed; boundary="===============1234567890123456789=="'],
	["Content-Type", 'multipart/alternative; boundary="===============1234567890123456789=="'],
	["Content-Type", 'text/html; charset="utf-8"'],
	["MIME-Version", "1.0"],
]


def fold(name, value):
	return policy.SMTP.fold(name, policy.SMTP.header_store_parse(name, value)[1])


NAMES = ["", "Nama", "Nama Biasa", "Dr. X", "Näma", "中文", "a@b.co", "x a@b.co y", 'A "B" C', "A, B", "=?utf-8?q?=C3=A9?=", "=?utf-8?q?=3D=3Fx?=", "a\\b", "O'Neil", "x" * 150, "é" * 60, "  a   b ", "A\tB", "(x)", "é" * 200]

QP = [
	"", "a", "a\n", "a=b", "x" * 80, "x" * 75 + "\n", "x" * 76 + "\n", "x" * 77, "é" * 40, "akhir spasi \n", "akhir tab\t\nx", "a\n\nb", "\n", " ", "x" * 75 + " y", "x" * 74 + "é", "titik\n.\nx", "\x01\x7f", "a\r\nb", "http://x/?a=1&b=2" * 8,
	"baris satu\nbaris " + "é" * 30 + "\nFrom x\n", "x" * 73 + "é\n", "x" * 74 + " \n", "a \n", "\t", "é \n é",
]


def body(text):
	"""Content of the text part after `MIMEText(..., policy=SMTP).as_string()`."""
	from email.mime.text import MIMEText

	return MIMEText(text, "plain", eb.get_utf8_charset(), policy=policy.SMTP).as_string(policy=policy.SMTP)


import quopri

# --- Complete messages ---
AUTH = "templates/emails/auth_email.html"
BASE_ACCOUNT = {
	"name": "KT Sink", "email_id": "kt-sink@example.com", "default_sender": "KT Sink <kt-sink@example.com>", "always_bcc": None,
	"add_reply_to_header": 1, "reply_to_addresses": [], "add_x_original_from": 1, "always_use_account_email_id_as_sender": 0,
	"always_use_account_name_as_sender_name": 0, "footer": None, "brand_logo": None,
}
RESET_LINK = "http://oracle.localhost/update-password?key=0123456789abcdef0123456789abcdef&password_expired=1"
# `src/tests.rs:image_dir` creates the same files.
os.makedirs("assets/frappe/images")
os.makedirs(f"{SITE}/public/files")
for path, content in [("assets/frappe/images/a.png", b"gambar aset"), (f"{SITE}/public/files/b & c.jpg", b"gambar publik"), (f"{SITE}/public/files/kosong.png", b""), (f"{SITE}/public/files/tanpa_ekstensi", b"x")]:
	with open(path, "wb") as f:
		f.write(content)
IMAGES = "\n".join(f"<p><img {attr}></p>" for attr in ['embed="assets/frappe/images/a.png"', "embed='/files/b &amp; c.jpg' alt=b", 'embed="/assets/frappe/images/a.png"', 'embed="assets/frappe/images/a.png" class=x', 'embed="files/hilang.png"', 'embed="files/kosong.png"', 'embed="lain/x.png"', 'embed="files/tanpa_ekstensi"'])
MAILS = [
	["plain", {"recipients": ["u@example.com"], "subject": "Riset <b>x</b>", "message": "<p>Halo <b>dunia</b> &amp; teman</p><a href='/desk/todo/1'>tautan</a>"}, {}, {}],
	["text", {"recipients": ["u@example.com"], "subject": "Tanpa tag", "message": "baris satu\nbaris dua & é"}, {}, {}],
	["password_reset", {"recipients": ["u@example.com"], "subject": "Password Reset", "template": "password_reset", "args": {"first_name": "Usi", "user": "u@example.com", "title": "Password Reset", "login_url": "http://oracle.localhost", "created_by": "Administrator", "link": RESET_LINK, "expiry_minutes": 20}, "with_container": True, "wrapper": AUTH}, {}, {"system_app_name": "Frappe"}],
	["password_reset_1", {"recipients": ["u@example.com"], "subject": "Password Reset", "template": "password_reset", "args": {"link": RESET_LINK, "expiry_minutes": 1}, "with_container": True, "wrapper": AUTH}, {"brand_logo": "/files/logo é.png"}, {"system_app_name": "Toko <A>"}],
	["new_user", {"recipients": ["u@example.com"], "sender": "Guest", "subject": "Welcome to Frappe", "template": "new_user", "args": {"first_name": "<b>Usi</b> & é", "user": "u@example.com", "app_name": "Frappe", "site_url": "http://oracle.localhost", "link": RESET_LINK}, "with_container": True, "wrapper": AUTH}, {}, {"system_app_name": "Toko"}],
	["administrator_logged_in", {"recipients": ["a@example.com", "b@example.com"], "subject": "Administrator Logged In", "template": "administrator_logged_in", "args": {"date_and_time": "24-12-2026 10:00:00", "ip_address": "<127.0.0.1>"}, "with_container": True, "wrapper": AUTH}, {}, {"system_app_name": "Frappe"}],
	["login_with_email_link", {"recipients": ["u@example.com"], "subject": "Login To Frappe", "template": "login_with_email_link", "args": {"link": "http://oracle.localhost/api/method/x?key=abc", "minutes": 10, "app_name": "Frappe"}, "with_container": True, "wrapper": AUTH}, {}, {"system_app_name": "Frappe"}],
	["new_notification", {"recipients": ["u@example.com"], "subject": "Budi assigned a new task é", "template": "new_notification", "args": {"body_content": "<strong>Budi</strong> assigned <b class=\"subject-title\">x</b>", "description": "## Judul\n\n- a\n- b *c*", "document_type": "ToDo", "document_name": "x 1", "doc_link": "http://oracle.localhost/desk/todo/x%201"}, "header": ["Assignment Update on x 1", "orange"]}, {}, {"system_app_name": "Frappe"}],
	["new_notification_plain", {"recipients": ["u@example.com"], "subject": "s", "template": "new_notification", "args": {"body_content": "isi", "description": None}, "header": ["New Notification", "orange"]}, {}, {"system_app_name": "Frappe", "website_app_name": "Situs", "website_app_logo": "/files/situs.png"}],
	["file_backup_notification", {"recipients": ["u@example.com"], "subject": "File backup is ready", "template": "file_backup_notification", "args": {"backup_path_files": "http://oracle.localhost/backups/a-files.tar", "backup_path_private_files": "http://oracle.localhost/backups/a-private-files.tar"}, "header": ["File backup is ready", "green"]}, {}, {"system_app_name": "Frappe"}],
	["workflow_action", {"recipients": ["u@example.com"], "subject": "Workflow Action on X", "template": "workflow_action", "args": {"message": "ToDo: x", "actions": [{"action_name": "Approve", "action_link": "http://oracle.localhost/api/method/a?x=1&_signature=ab", "is_primary": True}, {"action_name": "Reject", "action_link": "http://oracle.localhost/api/method/b?x=1", "is_primary": False}]}, "reference_doctype": "ToDo", "reference_name": "x"}, {}, {}],
	["header_text", {"recipients": ["u@example.com"], "subject": "S", "message": "<p>x</p>", "header": "Judul <i>x</i>"}, {}, {"system_app_name": "Frappe"}],
	["header_empty", {"recipients": ["u@example.com"], "subject": "S", "message": "<p>x</p>", "header": ["", "red"]}, {}, {}],
	["unsubscribe", {"recipients": ["u@example.com", "v@example.com"], "cc": ["w@example.com"], "subject": "Riset", "message": "<p>x</p>", "reference_doctype": "KT Simple", "reference_name": "kt-1", "unsubscribe_message": "Berhenti"}, {}, {}],
	["unsubscribe_footer", {"recipients": ["u@example.com"], "cc": ["W é <w@example.com>"], "subject": "Riset", "message": "<p>x</p>", "reference_doctype": "Newsletter", "reference_name": "n", "expose_recipients": "footer"}, {}, {}],
	["without_link", {"recipients": ["u@example.com"], "subject": "Riset", "message": "<p>x</p>", "reference_doctype": "Newsletter", "reference_name": "n", "add_unsubscribe_link": 0}, {}, {}],
	["expose_header", {"recipients": [f"penerima{i}@example.com" for i in range(9)], "subject": "Riset", "message": "<p>x</p>", "expose_recipients": "header"}, {}, {}],
	["footer", {"recipients": ["u@example.com"], "subject": "Riset", "message": "<p>x</p>"}, {"footer": "<p>Kaki <a href='/x'>akun</a></p>"}, {"email_footer_address": "Jalan 1\nKota é", "footers": ["Dikirim lewat <a href='https://x.example.com'>X</a>", "dua"]}],
	["footer_off", {"recipients": ["u@example.com"], "subject": "Riset", "message": "<p>x</p>"}, {}, {"disable_standard_email_footer": "1", "footers": ["satu"]}],
	["sender", {"recipients": ["u@example.com"], "sender": "Näma É <x@example.com>", "reply_to": "balas@example.com", "subject": "Rapat é", "message": "<p>x</p>"}, {}, {}],
	["sender_account", {"recipients": ["u@example.com"], "sender": "Budi <x@example.com>", "subject": "s", "message": "<p>x</p>"}, {"always_use_account_email_id_as_sender": 1}, {}],
	["sender_account_same", {"recipients": ["u@example.com"], "sender": "Budi <KT-sink@example.com>", "subject": "s", "message": "<p>x</p>"}, {"always_use_account_email_id_as_sender": 1}, {}],
	["sender_account_name", {"recipients": ["u@example.com"], "sender": "Budi <x@example.com>", "subject": "s", "message": "<p>x</p>"}, {"always_use_account_name_as_sender_name": 1, "add_x_original_from": 0}, {}],
	["reply_to_account", {"recipients": ["u@example.com"], "reply_to": "abaikan@example.com", "subject": "s", "message": "<p>x</p>"}, {"reply_to_addresses": [["Meja é", "meja@example.com"], ["", "b@example.com"]]}, {}],
	["without_reply_to", {"recipients": ["u@example.com"], "reply_to": "abaikan@example.com", "subject": "s", "message": "<p>x</p>"}, {"add_reply_to_header": 0}, {}],
	["always_bcc", {"recipients": ["u@example.com"], "bcc": ["b@example.com"], "subject": "s", "message": "<p>x</p>"}, {"always_bcc": "arsip@example.com"}, {}],
	["admin_dropped", {"recipients": ["Administrator", "u@example.com", "Guest"], "subject": "s", "message": "<p>x</p>", "expose_recipients": "header"}, {}, {}],
	["invalid_address", {"recipients": ["bukan-email"], "subject": "s", "message": "<p>x</p>"}, {}, {}],
	["invalid_sender", {"recipients": ["u@example.com"], "sender": "bukan email", "subject": "s", "message": "<p>x</p>"}, {}, {}],
	["raw_html", {"recipients": ["u@example.com"], "subject": "Mentah", "message": "<!DOCTYPE html><html><body><h1>{{ subject }}</h1><p class='btn'>{{ site_url }} {{ kosong }}</p></body></html>", "raw_html": True, "add_css": False}, {}, {}],
	["raw_html_css", {"recipients": ["u@example.com"], "subject": "Mentah", "message": "<html><body><p class='btn'>x</p></body></html>", "raw_html": True}, {}, {}],
	["communication", {"recipients": ["u@example.com"], "subject": "s", "message": "<p>x</p>", "communication": "c1"}, {}, {}],
	["attachment_descriptor", {"recipients": ["u@example.com"], "subject": "s", "message": "<p>x</p>", "attachments": [{"fid": "f1"}, {"file_url": "/files/a.txt"}, {"lain": 1}]}, {}, {}],
	["attachment_content", {"recipients": ["u@example.com"], "subject": "s", "message": "<p>x</p>", "attachments": [{"fname": "cetak é.html", "fcontent": "<p>é</p>\nbaris"}, {"fname": "data.csv", "fcontent": "a,b\n1,2\n"}, {"fname": "x.bin", "fcontent": "biner"}]}, {}, {}],
	["subject_long", {"recipients": ["u@example.com"], "subject": "  " + LONG + " é\n", "message": "<p>" + "kata é " * 40 + "</p>"}, {}, {}],
	["header_injected", {"recipients": ["u@example.com"], "sender": "A\r\nBcc: z@example.com <x@example.com>", "subject": "s\r\nBcc: z@example.com\u2028x", "message": "<p>x</p>"}, {}, {}],
	["reply_to_injected", {"recipients": ["u@example.com"], "reply_to": "b@example.com\r\nBcc: z@example.com", "subject": "=?utf-8?q?a=0D=0ABcc=3A_z=40example=2Ecom?=", "message": "<p>x</p>"}, {}, {}],
	["subject_injected", {"recipients": ["u@example.com"], "subject": "s\r\nBcc: z@example.com\u2028x\x0by\x85z é", "message": "<p>x</p>"}, {}, {}],
	["subject_encoded", {"recipients": ["u@example.com"], "subject": "=?utf-8?q?a=0D=0ABcc=3A_z=40example=2Ecom?=", "message": "<p>x</p>"}, {}, {}],
	["cc_injected", {"recipients": ["u@example.com"], "cc": ["C\r\nBcc: z@example.com <c@example.com>"], "subject": "s", "message": "<p>x</p>"}, {}, {}],
	["reply_to_account_injected", {"recipients": ["u@example.com"], "subject": "s", "message": "<p>x</p>"}, {"reply_to_addresses": [["A\r\nBcc: z@example.com", "b@example.com"], ["é\nBcc: z", "b@example.com"]]}, {}],
	["account_name_injected", {"recipients": ["u@example.com"], "sender": "Budi <x@example.com>", "subject": "s", "message": "<p>x</p>"}, {"name": "A\r\nBcc: z", "always_use_account_name_as_sender_name": 1}, {}],
	["account_injected", {"recipients": ["u@example.com"], "subject": "s", "message": "<p>x</p>"}, {"default_sender": "A\nBcc: z@example.com <kt-sink@example.com>", "reply_to_addresses": [["A\r\nBcc: z@example.com", "b@example.com"]]}, {}],
	["content_empty", {"recipients": ["u@example.com"], "subject": "", "message": ""}, {}, {}],
	["rtl", {"recipients": ["u@example.com"], "subject": "RTL", "message": "<p>مرحبا بالعالم</p>", "lang": "ar", "with_container": True}, {}, {"system_app_name": "Frappe"}],
	["references", {"recipients": ["u@example.com"], "cc": ["c@example.com"], "subject": "s", "message": "<p>x</p>", "communication": "c1", "references": "<masuk-1@example.com>"}, {}, {}],
	["inline_images", {"recipients": ["u@example.com"], "subject": "s", "message": IMAGES, "raw_html": True}, {}, {}],
	["inline_image_missing", {"recipients": ["u@example.com"], "subject": "s", "message": "<p><img embed='files/hilang.png' alt=x></p>", "raw_html": True}, {}, {}],
]


def ordered(self, emails=None):
	return [e for e in dict.fromkeys(emails or []) if e]


eq.QueueBuilder._get_emails_list = ordered


def outgoing(message, account, recipient, attachments, expose=None):
	queue = frappe._dict(message=message, expose_recipients=expose, add_unsubscribe_link=0, recipients=[], communication=None, attachments_list=[])
	ctx = eq.SendMailContext(queue)
	ctx.__dict__["attachments"] = attachments
	ctx.get_unsubscribe_str = lambda r: quopri.encodestring(b"http://oracle.localhost/api/method/u?token=abc%3D&_signature=" + b"0" * 60).decode()
	ctx.get_receivers_str = lambda: "This email was sent to a@example.com"
	ctx.get_tracker_url = lambda r: "http://oracle.localhost/t?name=x"
	return ctx.build_message(recipient).decode()


SENT_FILES = [
	{"fname": "a é.pdf", "fcontent": bytes(range(256))},
	{"fname": "catatan.txt", "fcontent": "halo é\nbaris\r\n".encode()},
	{"fname": "g.png", "fcontent": b"\x89PNG\r\n\x1a\n" + b"x" * 80},
	{"fname": 'kutip"dan\\miring\r\nBcc: z@example.com.zip', "fcontent": b"PK"},
	{"fname": "nama berkas yang panjang sekali supaya melewati batas tujuh puluh delapan kolom header.xlsx", "fcontent": b""},
	{"fname": "suara.mp3", "fcontent": b"ID3"},
	{"fname": "arsip.tar.gz", "fcontent": b"\x1f\x8b"},
	{"fname": "é" * 40 + ".docx", "fcontent": b"PK"},
]


def mail_case(name, mail, account, settings):
	mail = dict(mail)
	frappe.local.lang = mail.pop("lang", "en")
	RECEIVED["message_id"] = mail.pop("references", None)
	acc = frappe._dict(BASE_ACCOUNT, **account)
	acc.reply_to_addresses = [frappe._dict(_name=n, email=e) for n, e in acc.reply_to_addresses]
	acc.is_exists_in_db = lambda: True
	SETTINGS.clear()
	SETTINGS.update({k: v for k, v in settings.items() if k != "footers"})
	HOOKS["default_mail_footer"] = settings.get("footers", [])
	template, args = mail.pop("template", None), mail.pop("args", None)
	message, text = mail.pop("message", None), None
	if template:
		message, text = eb.frappe.utils.jinja.get_email_from_template(template, args)
	errors = []
	frappe.log_error = lambda title=None, message=None, **k: errors.append(title)
	builder = eq.QueueBuilder(message=message, text_content=text, **mail)
	builder._email_account = acc
	builder._unsubscribed_user_emails = []
	try:
		out = builder.as_dict()
	except ValueError as e:
		return {"error": str(e)}
	if not out:
		return {"error": errors}
	keep = {k: out[k] for k in ("message", "message_id", "sender", "show_as_cc", "attachments")}
	keep["recipients"] = list(dict.fromkeys(builder.final_recipients() + builder.final_cc() + builder.final_bcc()))
	return keep


import frappe.utils.jinja

cases = []
for name, mail, account, settings in MAILS:
	cases.append({"name": name, "mail": mail, "account": {**BASE_ACCOUNT, **account}, "settings": settings, "out": mail_case(name, mail, account, settings)})
by_name = {c["name"]: c["out"] for c in cases}

sent = []
for name, recipient, files, expose in [
	("plain", "u@example.com", 0, None),
	("plain", "kt-sink@example.com", 0, None),
	("plain", "KT Sink <KT-Sink@Example.com>", 0, None),
	("unsubscribe", "w@example.com", 0, None),
	("unsubscribe_footer", "u@example.com", 0, None),
	("expose_header", "penerima1@example.com", 0, "header"),
	("subject_long", "u@example.com", 0, None),
	("reply_to_account", "meja@example.com", 0, None),
	("sender", "balas@example.com", 0, None),
	("plain", "u@example.com", len(SENT_FILES), None),
	("attachment_content", "u@example.com", 0, None),
	("without_reply_to", "u@example.com", 1, None),
	("plain", "Näma É <u@example.com>", 0, None),
	("unsubscribe", "Näma yang panjang sekali supaya barisnya melewati batas tujuh puluh delapan kolom <u@example.com>", 0, None),
	("subject_long", '"Näma, É" <u@example.com>', 1, None),
]:
	sent.append({"stored": name, "recipient": recipient, "files": files, "expose": expose, "out": outgoing(by_name[name]["message"], None, recipient, [dict(f) for f in SENT_FILES[:files]], expose)})


def redact(message):
	msg = Parser(policy=policy.SMTP).parsestr(message)
	msg.clear_content()
	msg.set_content(eq.REDACTED_MESSAGE)
	return msg.as_string()


# `frappe.render_template` on text (`src/tests.rs:render_template`).
TEMPLATE_ARGS = {"a": [1, "x", None, True, {"k": 1.5}], "n": 3, "html": "<b>\"'", "empty": None, "text": "", "title": "Judul"}
TEMPLATES = [
	"{{ a }} {{ n }} {{ empty }}", "{{ html }} {{ html|e }} {{ a|e }} {{ empty|escape }}", "{{ absent }}{% if absent %}x{% endif %}{{ absent or 'y' }}",
	"{% for x in absent %}x{% endfor %}{{ absent is defined }}", "{{ _('Halo {0}').format(n) }}", "{{ 'a\nb'.splitlines()|length }}\r\n",
	"debug: {{ debug }}", "{{ absent|default('x') }}{{ absent|d }}{{ absent|d(n) }}", "{{ empty|default('x') }} {{ empty|default('x', true) }}",
	"{{ text|default('x', boolean=True) }}{{ text|default('x') }}", "{{ n|default('x') }}{{ absent|default(default_value='x') }}",
	"{{ absent|default(none) }} {{ absent|default(default_value=none) }}", "{{ [absent, 'a'] }}", "{{ {1: 'a', 'b': [1.0, 'x\\'y'], (1,): []} }}",
	"{{ [[], {}, (), (1,), (1, 'b')] }} {{ (1, 2) }}", "{{ 1.0 }} {{ 1e20 }} {{ -0.5 }}", "{{ empty|int }} {{ a|int }} {{ absent|int }} {{ true|int }} {{ 3.9|int }}",
	"{% for x in ['12', '3.7', '', 'abc', ' 4 ', '-7'] %}{{ x|int }} {% endfor %}", "{{ ['12', 'x']|map('int')|list }}",
	"{% include 'templates/emails/email_footer.html' %}", "{% include 'not/there.html' ignore missing %}x", "{% if absent.name is defined %}x{% endif %}",
]
corpus = {
	"premailer": [[h, css, attempt(premail, h, css)] for h in HTML for css in (False, True)],
	"lxml": [[h, attempt(lxml_round, h)] for h in LXML],
	"sheets": [[s, attempt(sheet, s)] for s in SHEETS],
	"styles": [[s, attempt(csstext_to_pairs, s)] for s in STYLES],
	"plain": [[h, attempt(html_to_plain_text, h, exclude=".email-unsubscribe")] for h in PLAIN],
	"headers": [[n, v, attempt(fold, n, v)] for n, v in HEADERS],
	"display_names": [[n, attempt(eb.get_display_name, n), attempt(eb.format_sender, (n, "Cadangan"), "a@example.com")] for n in NAMES],
	"qp": [[t, attempt(body, t), quopri.encodestring(t.encode()).decode()] for t in QP],
	"mails": cases,
	"sent_files": [[f["fname"], base64.b64encode(f["fcontent"]).decode()] for f in SENT_FILES],
	"sent": sent,
	"redacted": [[n, redact(by_name[n]["message"])] for n in ("plain", "subject_long", "unsubscribe", "sender")],
	"subjects": [[n, str(Parser(policy=policy.SMTP).parsestr(by_name[n]["message"])["Subject"])] for n in ("plain", "subject_long", "sender", "new_notification", "content_empty")],
	"template_args": TEMPLATE_ARGS,
	"templates": [[t, attempt(frappe.render_template, t, dict(TEMPLATE_ARGS))] for t in TEMPLATES],
	"scrub_urls": [[h, frappe.utils.scrub_urls(h)] for h in ["<a href='/x'>", "<a href=x>", "<img src=\"files/a b\">", "<a href = '/x'>", "href=\"mailto:a\"", "href='http://x' src='//y/z'", "style=\"background-image: url('/a.png')\"", "background:url(a.png)", "<a href=''>", "<a href='#a'>", "data-src='/x'", "HREF='/x'", "<a href='data:x' src=tel:1>", "x: url(/a) y: url(http://b)", "href=\"é\"", "href='<!--unsubscribe_url-->'"]],
}
for row in (css_data, css_data_rtl, corpus):
	OUT.write(json.dumps(row, ensure_ascii=False, separators=(",", ":"), default=str).replace("\u2028", "\\u2028").replace("\x85", "\\u0085") + "\n")
