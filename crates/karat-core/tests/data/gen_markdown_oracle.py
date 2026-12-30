"""Results of markdownify 1.2.3 (`frappe.core.utils.html2text(html, strip_links=True, wrap=False)`) for
`tests/markdown_oracle.rs`. Output lines: `[html, text]`.

    docker exec -i -w /tmp karat-oracle-backend-1 /home/frappe/frappe-bench/env/bin/python - \
      < gen_markdown_oracle.py > markdown.oracle.jsonl

The numeric argument (default 150) sets the number of random cases.
"""

import json
import random
import sys

from markdownify import markdownify

FIXED = [
    # Content of the Desk Text Editor (Quill).
    '<div class="ql-editor read-mode"><p>Halo <strong>tim</strong>, <em>cek</em> ini.</p><p><br></p><p>Baris dua</p></div>',
    '<div class="ql-editor read-mode"><h1>Judul</h1><h2>Sub <u>judul</u></h2><p>a<br>b<br/>c</p></div>',
    '<ol><li data-list="ordered">satu</li><li data-list="ordered">dua</li></ol><p>sesudah</p>',
    '<ol><li data-list="bullet"><span class="ql-ui"></span>satu</li><li data-list="bullet" class="ql-indent-1">dua</li></ol>',
    "<ul><li>a<ul><li>b<ul><li>c<ul><li>d</li></ul></li></ul></li></ul></li><li>e</li></ul><ul><li>f</li></ul>x",
    '<ol start="7"><li>a</li>\n<li>b<br>c</li><!-- x --><li><p>d</p><p>e</p></li></ol>',
    '<p><a href="https://a.b/c_d">tautan_x</a> dan <a href="/app">*app*</a></p>',
    '<p><span class="mention" data-id="a@b.c" data-value="Budi"><span>@Budi</span></span> tolong</p>',
    '<pre class="ql-syntax" spellcheck="false">\n\n  def f(x):\n    return x * 2_0\n\n</pre><p>x</p>',
    '<blockquote>kutip<br>dua<p>tiga</p></blockquote>sesudah<blockquote> </blockquote>',
    '<p>a <code>x_y</code> <code>a``b</code><code> </code> <kbd>Ctrl</kbd><samp>s*</samp></p>',
    '<p><img src="/files/a.png" alt="A" title="kata &quot;b&quot;"><img></p>',
    '<h3>a <img alt="logo" src="x"> <b>b</b></h3>',
    "<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>",
    '<table class="table table-bordered"><tbody><tr><td data-row="1">a</td><td>b<br>c</td></tr><tr><td colspan="2"><p>d</p></td></tr></tbody></table>',
    "<table><tr><td>a</td></tr><tr><th>b</th></tr></table>",
    "<table>\n<caption> judul </caption>\n<tbody>\n<tr>\n<td>a</td>\n</tr>\n</tbody>\n</table>",
    "<table><thead><tr><td>a</td></tr><tr><td>b</td></tr></thead><tbody><tr><td>c</td></tr></tbody></table>",
    "<table><thead></thead><tbody><tr><td>a</td></tr></tbody><tbody><tr><td colspan='0'>b</td></tr></tbody></table>",
    "<table><tbody><tr></tr><tr><td><table><tr><th>x</th></tr></table></td></tr></tbody></table>",
    '<video src="a.mp4" poster="p.png">teks</video><video><source><source src="b.mp4"></video><video poster="p"></video><video>x</video>',
    "<td>lepas</td><li>lepas</li><tr><td>lepas</td></tr>",
    # Spaces and newlines.
    "a\n  b\t\tc\r\n\r\nd <b> e </b>\n<i></i> <i> </i>f",
    "<p> a </p> <p>\n\n</p>\n<div>\tb\t</div> c <b>d</b> \n<div><div><div>e</div></div></div>",
    "<p>a</p><!----> <p>b</p><!-- c --> <!DOCTYPE html> d",
    "<div> <!----></div><div><!----> x</div><div>x\u00a0</div><div>\u00a0x</div>",
    "a<br><br><br>b<p>c</p><br>d",
    "<p>*a* _b_ \\ # c</p>\n# d\n1. e\n- f",
    "<dl><dt>a\n b</dt><dd>c<br>d</dd><dd></dd><dt></dt></dl>",
    "<th><dl><dt>a\n b</dt><dd>c</dd></dl><p>d</p><blockquote>e</blockquote><h1>f</h1><br>g<br></th>",
    "<del>a</del><s>b</s><sub>c</sub><sup> d </sup><q>e</q><u>f</u><small>g</small><ins>h</ins>",
    "<style>p { a: b }</style><script>x < y</script><p>isi</p><figure><figcaption>ket</figcaption></figure>",
    "<h7>a</h7><h0>b</h0><h12>c</h12><header>d</header><hr>e<hr/>",
    "<article>a</article><section> b </section><nav>c</nav><custom-tag>d</custom-tag><font color=red>e</font>",
    "<p>tak ditutup <b>tebal <i>miring<p>dua",
    "a & b < c > d &amp; &lt;e&gt; &copy;",
    "<b>a<br>b</b><i>\n c\n</i><pre>a<br>b <b>c</b>\n\n\nd</pre><pre></pre>",
    "<?pi isi?>x<![CDATA[y]]>z<![CDATA[a > b]]> c <![CDATA[<b>",
    "<table><tr><td>Alamat A<br>Jalan B<br/>Kota C <b>D</b></td></tr></table><h2>a<br>b<br/>c</h2>x<br>y<br/>z<hr/>w",
    '<table>\n<tr>\n<th>Item</th>\n<th>Qty</th>\n</tr>\n<!-- x --><tr>\n<td>A</td>\n<td colspan="2">2</td>\n</tr>\n</table>',
    "",
    "<p></p>",
    "<div>" * 60 + "dalam" + "</div>" * 60,
    "<ol><li>" * 8 + "dalam" + "</li></ol>" * 8,
]

TAGS = (
    "p div b strong i em u s code pre ul ol li li li br blockquote h1 h3 span a table tr td th tbody thead dl dt dd "
    "img hr sub q font"
).split()
TEXTS = ["a", " ", "\n", " b ", "c\n", "\n\n", "x_y", "*", "`", " \n d", "\u00a0", "1. e", "", "\t"]
R = random.Random(20261226)


def tree(depth):
    out = []
    for _ in range(R.randrange(1, 5)):
        pick = R.random()
        if depth == 0 or pick < 0.45:
            out.append(R.choice(TEXTS))
        elif pick < 0.5:
            out.append(R.choice(["<!-- k -->", "<!---->", "<![CDATA[k>_l]]>"]))
        else:
            tag = R.choice(TAGS)
            attrs = R.choice(["", "", "", ' colspan="3"', ' start="4"', ' alt="q" src="r"', ' title="t"'])
            is_void = tag in ("br", "img", "hr")
            out.append(f"<{tag}{attrs}{R.choice(['', '/']) if is_void else ''}>")
            if not is_void:
                out.append(tree(depth - 1))
                if R.random() < 0.95:
                    out.append(f"</{tag}>")
    return "".join(out)


count = int(sys.argv[1]) if len(sys.argv) > 1 else 150
for html in FIXED + [tree(R.randrange(1, 7)) for _ in range(count)]:
    print(json.dumps([html, markdownify(html, heading_style="ATX", strip=["a"], wrap=False)], ensure_ascii=False))
