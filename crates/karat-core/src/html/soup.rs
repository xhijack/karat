//! Port BeautifulSoup 4.13.5 `html.parser` (Python 3.14 `html/parser.py:HTMLParser`, `convert_charrefs=False`;
//! `bs4/builder/_htmlparser.py:BeautifulSoupHTMLParser`) dan `str(soup)` dengan formatter `minimal`. Dipindah dari
//! `karat-desk/src/www/env.rs` (M4, `website/doctype/web_page/web_page.py:extract_script_and_style_tags`) ke
//! `karat-core` (M5 S19) supaya `karat-doc` bisa memakainya untuk `desk/doctype/notification_log/...` dan
//! `desk/notifications.py:extract_mentions` lewat [`find_all_class`]. Golden: `tests::soup_golden_oracle`
//! (keluaran interpreter oracle).

use std::collections::HashMap;
use std::sync::LazyLock;

/// `html.entities.html5` (tabel bersama `karat-core`, dibangkitkan dari interpreter oracle).
static HTML5: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
    include_str!("entities.tsv")
        .lines()
        .filter_map(|line| {
            let (name, cps) = line.split_once('\t')?;
            let text = cps
                .split(' ')
                .map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32))
                .collect::<Option<String>>()?;
            Some((name, text))
        })
        .collect()
});

/// `HTMLTreeBuilder.empty_element_tags`.
const VOID: [&str; 24] = [
    "area", "base", "basefont", "bgsound", "br", "col", "command", "embed", "frame", "hr", "image",
    "img", "input", "isindex", "keygen", "link", "menuitem", "meta", "nextid", "param", "source",
    "spacer", "track", "wbr",
];
/// `HTMLParser.CDATA_CONTENT_ELEMENTS` dan `RCDATA_CONTENT_ELEMENTS`.
const CDATA: [&str; 6] = ["script", "style", "xmp", "iframe", "noembed", "noframes"];
const RCDATA: [&str; 2] = ["textarea", "title"];

/// `HTMLTreeBuilder.DEFAULT_CDATA_LIST_ATTRIBUTES` (atribut multi-nilai, dipecah per whitespace).
fn list_attribute(tag: &str, attr: &str) -> bool {
    matches!(attr, "class" | "dropzone" | "accesskey")
        || matches!(
            (tag, attr),
            ("a" | "link", "rel" | "rev")
                | ("td" | "th", "headers")
                | ("form", "accept-charset")
                | ("object", "archive")
                | ("area", "rel")
                | ("icon", "sizes")
                | ("iframe", "sandbox")
                | ("output", "for")
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Comment,
    Doctype,
    Pi,
}

#[derive(Debug)]
enum Node {
    Tag {
        name: String,
        attrs: Vec<(String, String)>,
        children: Vec<usize>,
        parent: Option<usize>,
    },
    Str {
        kind: Kind,
        text: String,
        parent: usize,
    },
}

/// Pohon `BeautifulSoup` (`[document]` di indeks 0).
struct Soup {
    nodes: Vec<Node>,
    stack: Vec<usize>,
    data: Option<String>,
    closed_empty: Vec<String>,
}

impl Soup {
    fn new() -> Self {
        Self {
            nodes: vec![Node::Tag {
                name: "[document]".into(),
                attrs: Vec::new(),
                children: Vec::new(),
                parent: None,
            }],
            stack: vec![0],
            data: None,
            closed_empty: Vec::new(),
        }
    }

    fn name(&self, i: usize) -> &str {
        match &self.nodes[i] {
            Node::Tag { name, .. } => name,
            Node::Str { .. } => "",
        }
    }

    fn current(&self) -> usize {
        self.stack.last().copied().unwrap_or(0)
    }

    fn append(&mut self, node: Node) -> usize {
        let parent = self.current();
        let idx = self.nodes.len();
        self.nodes.push(node);
        if let Node::Tag { children, .. } = &mut self.nodes[parent] {
            children.push(idx);
        }
        idx
    }

    fn handle_data(&mut self, s: &str) {
        self.data.get_or_insert_with(String::new).push_str(s);
    }

    /// `BeautifulSoup.endData`: teks yang seluruhnya whitespace ASCII (juga kosong) dipadatkan menjadi `"\n"`
    /// atau `" "`, kecuali di dalam `pre`/`textarea`.
    fn end_data(&mut self, kind: Kind) {
        let Some(mut text) = self.data.take() else {
            return;
        };
        let preserve = self
            .stack
            .iter()
            .any(|&t| matches!(self.name(t), "pre" | "textarea"));
        if !preserve
            && text
                .chars()
                .all(|c| matches!(c, ' ' | '\n' | '\t' | '\x0c' | '\r'))
        {
            text = if text.contains('\n') { "\n" } else { " " }.to_owned();
        }
        let parent = self.current();
        self.append(Node::Str { kind, text, parent });
    }

    fn soup_starttag(&mut self, name: &str, attrs: Vec<(String, String)>) -> usize {
        self.end_data(Kind::Text);
        let parent = self.current();
        let idx = self.append(Node::Tag {
            name: name.to_owned(),
            attrs,
            children: Vec::new(),
            parent: Some(parent),
        });
        self.stack.push(idx);
        idx
    }

    /// `BeautifulSoup.handle_endtag` -> `_popToTag`: tutup sampai tag terbuka terdekat bernama sama; tanpa tag
    /// terbuka bernama itu tidak ada yang ditutup.
    fn soup_endtag(&mut self, name: &str) {
        self.end_data(Kind::Text);
        if !self.stack.iter().skip(1).any(|&t| self.name(t) == name) {
            return;
        }
        while self.stack.len() > 1 {
            let top = self.stack.pop().unwrap_or(0);
            if self.name(top) == name {
                break;
            }
        }
    }

    /// `BeautifulSoupHTMLParser.handle_starttag`: atribut tanpa nilai menjadi `""`, atribut ganda nilai
    /// terakhir di posisi pertama; void element langsung ditutup dan dicatat.
    fn handle_starttag(&mut self, tag: &str, attrs: Vec<(String, Option<String>)>, empty: bool) {
        let mut dict: Vec<(String, String)> = Vec::new();
        for (k, v) in attrs {
            let v = v.unwrap_or_default();
            match dict.iter_mut().find(|(n, _)| *n == k) {
                Some(slot) => slot.1 = v,
                None => dict.push((k, v)),
            }
        }
        self.soup_starttag(tag, dict);
        if empty && VOID.contains(&tag) {
            self.handle_endtag(tag, false);
            self.closed_empty.push(tag.to_owned());
        }
    }

    fn handle_endtag(&mut self, tag: &str, check_already_closed: bool) {
        if check_already_closed && let Some(p) = self.closed_empty.iter().position(|t| t == tag) {
            self.closed_empty.remove(p);
        } else {
            self.soup_endtag(tag);
        }
    }

    fn handle_comment(&mut self, data: &str, kind: Kind) {
        self.end_data(Kind::Text);
        self.handle_data(data);
        self.end_data(kind);
    }

    /// `handle_charref`: < 256 lewat windows-1252 (byte tak terdefinisi jatuh ke `chr`), lalu `chr`, lalu
    /// U+FFFD.
    fn handle_charref(&mut self, name: &str) {
        let num = if let Some(h) = name.strip_prefix(['x', 'X']) {
            u32::from_str_radix(h.trim_start_matches(['x', 'X']), 16).ok()
        } else {
            name.parse::<u32>().ok()
        };
        let ch = num.and_then(|n| {
            if n < 256 {
                cp1252(n).or_else(|| char::from_u32(n))
            } else {
                char::from_u32(n)
            }
        });
        self.handle_data(&ch.unwrap_or('\u{fffd}').to_string());
    }

    fn handle_entityref(&mut self, name: &str) {
        match HTML5.get(format!("{name};").as_str()) {
            Some(text) => {
                let t = text.clone();
                self.handle_data(&t);
            }
            None => self.handle_data(&format!("&{name}")),
        }
    }
}

/// `bytearray([n]).decode("windows-1252")` (None untuk 0x81, 0x8D, 0x8F, 0x90, 0x9D).
fn cp1252(n: u32) -> Option<char> {
    const HIGH: [u32; 32] = [
        0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
        0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
    ];
    match n {
        0x80..=0x9F => match HIGH[(n - 0x80) as usize] {
            0 => None,
            c => char::from_u32(c),
        },
        _ => char::from_u32(n),
    }
}

fn is_tag_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\x0c' | ' ')
}

/// Cocokkan `[\t\n\r\f ]*` mulai `i`, kembalikan posisi sesudahnya.
fn skip_space(b: &[char], mut i: usize) -> usize {
    while i < b.len() && is_tag_space(b[i]) {
        i += 1;
    }
    i
}

/// Nilai atribut sesudah `=`: `'[^']*'`, `"[^"]*"`, atau `(?!['"])[^>\t\n\r\f ]*`. None bila tidak cocok.
fn attr_value(b: &[char], i: usize) -> Option<usize> {
    match b.get(i) {
        Some(&q @ ('\'' | '"')) => b[i + 1..]
            .iter()
            .position(|&c| c == q)
            .map(|p| i + 1 + p + 1),
        _ => {
            let mut j = i;
            while j < b.len() && b[j] != '>' && !is_tag_space(b[j]) {
                j += 1;
            }
            Some(j)
        }
    }
}

/// Satu atribut hasil [`attr_at`]: `(akhir nama, rentang nilai mentah, akhir sebelum spasi pengikut)`.
type Attr = (usize, Option<(usize, usize)>, usize);

/// Satu atribut `attrfind_tolerant`/`locatetagend` mulai `i` (lookbehind dicek pemanggil).
fn attr_at(b: &[char], i: usize) -> Option<Attr> {
    let c = *b.get(i)?;
    if is_tag_space(c) || c == '/' || c == '>' {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() && !is_tag_space(b[j]) && !matches!(b[j], '/' | '=' | '>') {
        j += 1;
    }
    let name_end = j;
    let k = skip_space(b, j);
    if b.get(k) == Some(&'=') {
        let v = skip_space(b, k + 1);
        if let Some(end) = attr_value(b, v) {
            return Some((name_end, Some((v, end)), end));
        }
    }
    Some((name_end, None, name_end))
}

fn lookbehind_ok(b: &[char], i: usize) -> bool {
    i > 0
        && matches!(
            b[i - 1],
            '\'' | '"' | '\t' | '\n' | '\r' | '\x0c' | ' ' | '/'
        )
}

/// `locatetagend.match(rawdata, i)`: posisi akhir pola (sesudah `>` bila ada).
fn locate_tag_end(b: &[char], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() && !is_tag_space(b[j]) && !matches!(b[j], '/' | '>') {
        j += 1;
    }
    while j < b.len() && (is_tag_space(b[j]) || b[j] == '/') {
        j += 1;
    }
    while lookbehind_ok(b, j)
        && let Some((_, _, end)) = attr_at(b, j)
    {
        j = end;
        while j < b.len() && (is_tag_space(b[j]) || b[j] == '/') {
            j += 1;
        }
    }
    if b.get(j) == Some(&'>') { j + 1 } else { j }
}

/// `tagfind_tolerant`: `(nama, akhir)`; pengikut `(?:[\t\n\r\f ]|/(?!>))*`.
fn tag_find(b: &[char], i: usize) -> (String, usize) {
    let mut j = i + 1;
    while j < b.len() && !is_tag_space(b[j]) && !matches!(b[j], '/' | '>') {
        j += 1;
    }
    let name: String = b[i..j].iter().collect();
    (name, skip_follow(b, j))
}

fn skip_follow(b: &[char], mut j: usize) -> usize {
    while j < b.len() && (is_tag_space(b[j]) || (b[j] == '/' && b.get(j + 1) != Some(&'>'))) {
        j += 1;
    }
    j
}

/// `_unescape_attrvalue`: `attr_charref` `&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]*)[;=]?`; numerik
/// selalu `unescape`, bernama hanya bila tidak diakhiri `=` dan namanya (dengan `;` bila ada) ada di `html5`.
fn unescape_attr(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != '&' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let numeric = b.get(j) == Some(&'#');
        if numeric {
            j += 1;
            let hex = matches!(b.get(j), Some('x' | 'X'));
            if hex {
                j += 1;
            }
            let start = j;
            while j < b.len()
                && (if hex {
                    b[j].is_ascii_hexdigit()
                } else {
                    b[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if j == start {
                out.push('&');
                i += 1;
                continue;
            }
        } else {
            if !b.get(j).is_some_and(char::is_ascii_alphabetic) {
                out.push('&');
                i += 1;
                continue;
            }
            while j < b.len() && b[j].is_ascii_alphanumeric() {
                j += 1;
            }
        }
        let term = b.get(j).copied().filter(|c| matches!(c, ';' | '='));
        let end = if term.is_some() { j + 1 } else { j };
        let r: String = b[i..end].iter().collect();
        let replace = numeric || (term != Some('=') && HTML5.contains_key(&r[1..]));
        if replace {
            out.push_str(&crate::html::unescape_html(&r));
        } else {
            out.push_str(&r);
        }
        i = end;
    }
    out
}

/// Hasil `extract_script_and_style_tags`.
pub struct Extracted {
    pub html: String,
    pub scripts: Vec<Option<String>>,
    pub styles: Vec<Option<String>>,
}

/// `HTMLParser.goahead` (sekali jalan dengan `end=True`, setara `feed` lalu `close` BeautifulSoup).
fn parse(raw: &str) -> Soup {
    let b: Vec<char> = raw.chars().collect();
    let n = b.len();
    let mut soup = Soup::new();
    let mut cdata: Option<(String, bool)> = None;
    let mut i = 0;
    let s = |a: usize, z: usize| -> String { b[a..z.min(n)].iter().collect() };
    let starts = |i: usize, p: &str| -> bool {
        p.chars().enumerate().all(|(k, c)| b.get(i + k) == Some(&c))
    };
    while i < n {
        let j = match &cdata {
            None => (i..n).find(|&k| matches!(b[k], '<' | '&')).unwrap_or(n),
            Some((elem, escapable)) => {
                let close = format!("</{elem}");
                let found = (i..n).find(|&k| {
                    (*escapable && b[k] == '&')
                        || (b[k] == '<'
                            && s(k, k + close.chars().count()).eq_ignore_ascii_case(&close)
                            && b.get(k + close.chars().count())
                                .is_some_and(|&c| is_tag_space(c) || c == '/' || c == '>'))
                });
                match found {
                    Some(k) => k,
                    None => {
                        soup.handle_data(&s(i, n));
                        i = n;
                        break;
                    }
                }
            }
        };
        if i < j {
            soup.handle_data(&s(i, j));
        }
        i = j;
        if i == n {
            break;
        }
        if b[i] == '<' {
            let k = if b.get(i + 1).is_some_and(char::is_ascii_alphabetic) {
                parse_starttag(&b, i, &mut soup, &mut cdata)
            } else if starts(i, "</") {
                parse_endtag(&b, i, &mut soup, &mut cdata)
            } else if starts(i, "<!--") {
                parse_comment(&b, i, &mut soup)
            } else if starts(i, "<?") {
                b[i + 2..].iter().position(|&c| c == '>').map(|p| {
                    soup.handle_comment(&s(i + 2, i + 2 + p), Kind::Pi);
                    i + 2 + p + 1
                })
            } else if starts(i, "<!") {
                parse_declaration(&b, i, &mut soup)
            } else {
                soup.handle_data("<");
                Some(i + 1)
            };
            i = match k {
                Some(k) => k,
                None => {
                    // Konstruksi tidak lengkap di akhir masukan (`goahead(end=1)`).
                    if starts(i, "</") && i + 2 == n {
                        soup.handle_data("</");
                    } else if starts(i, "</")
                        && !b.get(i + 2).is_some_and(char::is_ascii_alphabetic)
                    {
                        soup.handle_comment(&s(i + 2, n), Kind::Comment);
                    } else if starts(i, "<!--") {
                        let mut j = n;
                        for suf in ["--!", "--", "-"] {
                            if j >= i + 4 + suf.len() && s(n - suf.len(), n) == suf {
                                j -= suf.len();
                                break;
                            }
                        }
                        soup.handle_comment(&s(i + 4, j), Kind::Comment);
                    } else if s(i, i + 9).eq_ignore_ascii_case("<!doctype") {
                        let d = s(i + 2, n);
                        soup.handle_comment(d.get(8..).unwrap_or(""), Kind::Doctype);
                    } else if starts(i, "<!")
                        && !b.get(i + 1).is_some_and(char::is_ascii_alphabetic)
                    {
                        soup.handle_comment(&s(i + 2, n), Kind::Comment);
                    } else if starts(i, "<?") {
                        soup.handle_comment(&s(i + 2, n), Kind::Pi);
                    }
                    n
                }
            };
        } else if starts(i, "&#") {
            let mut j = i + 2;
            let hex = matches!(b.get(j), Some('x' | 'X'));
            if hex {
                j += 1;
            }
            let start = j;
            while j < n
                && (if hex {
                    b[j].is_ascii_hexdigit()
                } else {
                    b[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if j > start && j < n && !b[j].is_ascii_hexdigit() {
                soup.handle_charref(&s(i + 2, j));
                i = if b[j] == ';' { j + 1 } else { j };
            } else if j > start && j >= n {
                // `incomplete_charref` di akhir masukan.
                soup.handle_charref(&s(i + 2, n));
                i = n;
            } else if i + 3 < n {
                soup.handle_data("&#");
                i += 2;
            } else {
                break;
            }
        } else {
            // `&`.
            let mut j = i + 1;
            if b.get(j).is_some_and(char::is_ascii_alphabetic) {
                j += 1;
                while j < n && (b[j].is_ascii_alphanumeric() || matches!(b[j], '-' | '.')) {
                    j += 1;
                }
                if j < n && !b[j].is_ascii_alphanumeric() {
                    soup.handle_entityref(&s(i + 1, j));
                    i = if b[j] == ';' { j + 1 } else { j };
                } else {
                    // `incomplete` di akhir masukan: sisa teks sebagai nama entitas.
                    soup.handle_entityref(&s(i + 1, n));
                    i = n;
                }
            } else if i + 1 < n {
                soup.handle_data("&");
                i += 1;
            } else {
                break;
            }
        }
    }
    if i < n {
        soup.handle_data(&s(i, n));
    }
    soup.end_data(Kind::Text);
    soup
}

fn parse_starttag(
    b: &[char],
    i: usize,
    soup: &mut Soup,
    cdata: &mut Option<(String, bool)>,
) -> Option<usize> {
    let endpos = locate_tag_end(b, i + 1);
    if b.get(endpos.wrapping_sub(1)) != Some(&'>') || endpos <= i + 1 {
        return None;
    }
    let (name, mut k) = tag_find(b, i + 1);
    let tag = name.to_lowercase();
    let mut attrs: Vec<(String, Option<String>)> = Vec::new();
    while k < endpos {
        if !lookbehind_ok(b, k) {
            break;
        }
        let Some((name_end, value, end)) = attr_at(b, k) else {
            break;
        };
        let attrname: String = b[k..name_end].iter().collect();
        let value = value.map(|(v0, v1)| {
            let raw: String = b[v0..v1].iter().collect();
            let first = raw.chars().next();
            let unquoted = if raw.len() >= 2
                && matches!(first, Some('\'' | '"'))
                && raw.ends_with(first.unwrap_or(' '))
            {
                raw[1..raw.len() - 1].to_owned()
            } else {
                raw
            };
            if unquoted.is_empty() {
                unquoted
            } else {
                unescape_attr(&unquoted)
            }
        });
        attrs.push((attrname.to_lowercase(), value));
        k = skip_follow(b, end);
    }
    let end: String = b[k.min(endpos)..endpos].iter().collect();
    let end = end.trim();
    if end != ">" && end != "/>" {
        soup.handle_data(&b[i..endpos].iter().collect::<String>());
        return Some(endpos);
    }
    if end.ends_with("/>") {
        soup.handle_starttag(&tag, attrs, false);
        soup.handle_endtag(&tag, true);
    } else {
        soup.handle_starttag(&tag, attrs, true);
        if CDATA.contains(&tag.as_str()) {
            *cdata = Some((tag, false));
        } else if RCDATA.contains(&tag.as_str()) {
            *cdata = Some((tag, true));
        }
    }
    Some(endpos)
}

fn parse_endtag(
    b: &[char],
    i: usize,
    soup: &mut Soup,
    cdata: &mut Option<(String, bool)>,
) -> Option<usize> {
    let gt = b[i + 2..].iter().position(|&c| c == '>')? + i + 2;
    if !b.get(i + 2).is_some_and(char::is_ascii_alphabetic) {
        if b.get(i + 2) == Some(&'>') {
            return Some(i + 3);
        }
        // `parse_bogus_comment`.
        soup.handle_comment(&b[i + 2..gt].iter().collect::<String>(), Kind::Comment);
        return Some(gt + 1);
    }
    let j = locate_tag_end(b, i + 2);
    if b.get(j.wrapping_sub(1)) != Some(&'>') {
        return None;
    }
    let (name, _) = tag_find(b, i + 2);
    soup.handle_endtag(&name.to_lowercase(), true);
    *cdata = None;
    Some(j)
}

fn parse_comment(b: &[char], i: usize, soup: &mut Soup) -> Option<usize> {
    // `commentabruptclose` `-?>` tepat sesudah `<!--`.
    let k = i + 4;
    if b.get(k) == Some(&'>') {
        soup.handle_comment("", Kind::Comment);
        return Some(k + 1);
    }
    if b.get(k) == Some(&'-') && b.get(k + 1) == Some(&'>') {
        soup.handle_comment("", Kind::Comment);
        return Some(k + 2);
    }
    // `commentclose` `--!?>`.
    let mut j = k;
    while j + 2 < b.len() + 1 {
        if b.get(j) == Some(&'-') && b.get(j + 1) == Some(&'-') {
            if b.get(j + 2) == Some(&'>') {
                soup.handle_comment(&b[k..j].iter().collect::<String>(), Kind::Comment);
                return Some(j + 3);
            }
            if b.get(j + 2) == Some(&'!') && b.get(j + 3) == Some(&'>') {
                soup.handle_comment(&b[k..j].iter().collect::<String>(), Kind::Comment);
                return Some(j + 4);
            }
        }
        j += 1;
    }
    None
}

/// `parse_html_declaration`: `<!doctype ...>` -> Doctype (`decl[len("DOCTYPE "):]`), selain itu komentar palsu.
fn parse_declaration(b: &[char], i: usize, soup: &mut Soup) -> Option<usize> {
    let head: String = b[i..(i + 9).min(b.len())].iter().collect();
    if head.eq_ignore_ascii_case("<!doctype") {
        let gt = b[i + 9..].iter().position(|&c| c == '>')? + i + 9;
        let decl: String = b[i + 2..gt].iter().collect();
        soup.handle_comment(decl.get(8..).unwrap_or(""), Kind::Doctype);
        return Some(gt + 1);
    }
    let gt = b[i + 2..].iter().position(|&c| c == '>')? + i + 2;
    soup.handle_comment(&b[i + 2..gt].iter().collect::<String>(), Kind::Comment);
    Some(gt + 1)
}

/// Formatter `minimal` (`EntitySubstitution.substitute_xml`): `&`, `<`, `>`.
fn minimal(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Langkah `Tag._event_stream` bs4 (`bs4/element.py`): `Enter` menulis tag pembuka atau string, `Exit` menulis
/// tag penutup. Dipakai [`decode`] supaya kedalaman sarang tidak dibatasi tumpukan thread (review G3 C-1).
enum Event {
    Enter(usize),
    Exit(usize),
}

/// Tag pembuka `<name a="..">` (atribut terurut, nilai `minimal`, kutip seperti `bs4` `quoted_attribute_value`).
fn open_tag(out: &mut String, name: &str, attrs: &[(String, String)]) {
    out.push('<');
    out.push_str(name);
    let mut sorted: Vec<&(String, String)> = attrs.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, v) in sorted {
        let v = if list_attribute(name, k) {
            list_values(v).join(" ")
        } else {
            v.clone()
        };
        let v = minimal(&v);
        out.push(' ');
        out.push_str(k);
        out.push('=');
        if v.contains('"') {
            if v.contains('\'') {
                out.push('"');
                out.push_str(&v.replace('"', "&quot;"));
                out.push('"');
            } else {
                out.push('\'');
                out.push_str(&v);
                out.push('\'');
            }
        } else {
            out.push('"');
            out.push_str(&v);
            out.push('"');
        }
    }
}

/// `str.isspace` Python (kelas `\s` regex `str`): whitespace Unicode ditambah `\x1c`..`\x1f`, yang bukan
/// `White_Space` Unicode tetapi dipakai `nonwhitespace_re` (`\S+`) bs4.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Nilai atribut multi-nilai: `bs4.builder.HTMLTreeBuilder._replace_cdata_list_attribute_values` memecah dengan
/// `nonwhitespace_re.findall` (`\S+`).
fn list_values(v: &str) -> Vec<&str> {
    v.split(py_space).filter(|p| !p.is_empty()).collect()
}

/// `str(soup)` (`Tag.decode`, formatter `minimal`) secara iteratif dengan tumpukan eksplisit, seperti
/// `_event_stream` bs4 4.13.5 yang tidak bergantung pada kedalaman tumpukan Python.
fn decode(soup: &Soup, idx: usize, out: &mut String) {
    let mut stack = vec![Event::Enter(idx)];
    while let Some(ev) = stack.pop() {
        let i = match ev {
            Event::Exit(i) => {
                out.push_str("</");
                out.push_str(soup.name(i));
                out.push('>');
                continue;
            }
            Event::Enter(i) => i,
        };
        match &soup.nodes[i] {
            Node::Str { kind, text, parent } => match kind {
                Kind::Text => {
                    if matches!(soup.name(*parent), "script" | "style") {
                        out.push_str(text);
                    } else {
                        out.push_str(&minimal(text));
                    }
                }
                Kind::Comment => {
                    out.push_str("<!--");
                    out.push_str(text);
                    out.push_str("-->");
                }
                Kind::Doctype => {
                    out.push_str("<!DOCTYPE ");
                    out.push_str(text);
                    out.push('>');
                }
                Kind::Pi => {
                    out.push_str("<?");
                    out.push_str(text);
                    out.push('>');
                }
            },
            Node::Tag {
                name,
                attrs,
                children,
                parent,
            } => {
                if parent.is_some() {
                    open_tag(out, name, attrs);
                    if children.is_empty() && VOID.contains(&name.as_str()) {
                        out.push_str("/>");
                        continue;
                    }
                    out.push('>');
                    stack.push(Event::Exit(i));
                }
                stack.extend(children.iter().rev().map(|&c| Event::Enter(c)));
            }
        }
    }
}

/// Tag bernama `name` di pohon (urutan dokumen, `find_all`), yang masih tertaut ke akar. Penelusuran preorder
/// dengan tumpukan eksplisit seperti `Tag.descendants` bs4 (review G3 C-1); `idx` sendiri tidak ikut dicocokkan.
fn find_all(soup: &Soup, idx: usize, name: &str, out: &mut Vec<usize>) {
    let mut stack: Vec<usize> = match &soup.nodes[idx] {
        Node::Tag { children, .. } => children.iter().rev().copied().collect(),
        Node::Str { .. } => return,
    };
    while let Some(c) = stack.pop() {
        if let Node::Tag {
            name: n, children, ..
        } = &soup.nodes[c]
        {
            if n == name {
                out.push(c);
            }
            stack.extend(children.iter().rev().copied());
        }
    }
}

/// `Tag.string`: satu anak string -> teksnya; satu anak tag -> turun ke anak itu; selain itu None (loop, tanpa
/// rekursi; review G3 C-1).
fn tag_string(soup: &Soup, mut idx: usize) -> Option<String> {
    loop {
        let Node::Tag { children, .. } = &soup.nodes[idx] else {
            return None;
        };
        match children.as_slice() {
            [only] => match &soup.nodes[*only] {
                Node::Str { text, .. } => return Some(text.clone()),
                Node::Tag { .. } => idx = *only,
            },
            _ => return None,
        }
    }
}

fn extract(soup: &mut Soup, idx: usize) {
    let parent = match &soup.nodes[idx] {
        Node::Tag { parent, .. } => *parent,
        Node::Str { .. } => None,
    };
    if let Some(p) = parent
        && let Node::Tag { children, .. } = &mut soup.nodes[p]
    {
        children.retain(|&c| c != idx);
    }
}

/// `soup.find_all(class_=class)` atas `BeautifulSoup(html, "html.parser")`: atribut (nilai terakhir untuk atribut
/// ganda) tiap tag yang daftar `class`-nya memuat `class`, urutan dokumen. Dipakai
/// `desk/notifications.py:extract_mentions` (`class_="mention"`).
pub fn find_all_class(html: &str, class: &str) -> Vec<Vec<(String, String)>> {
    let soup = parse(html);
    let mut out = Vec::new();
    let mut stack: Vec<usize> = match &soup.nodes[0] {
        Node::Tag { children, .. } => children.iter().rev().copied().collect(),
        Node::Str { .. } => Vec::new(),
    };
    while let Some(c) = stack.pop() {
        if let Node::Tag {
            attrs, children, ..
        } = &soup.nodes[c]
        {
            let hit = attrs
                .iter()
                .find(|(k, _)| k == "class")
                .is_some_and(|(_, v)| {
                    let vals = list_values(v);
                    vals.contains(&class) || vals.join(" ") == class
                });
            if hit {
                out.push(attrs.clone());
            }
            stack.extend(children.iter().rev().copied());
        }
    }
    out
}

/// `web_page.py:extract_script_and_style_tags(html)`: parse `html.parser`, cabut semua `<script>` lalu
/// `<style>` (isi `.string`), lalu `str(soup)`.
pub fn extract_script_and_style_tags(html: &str) -> Extracted {
    let mut soup = parse(html);
    let mut take = |name: &str| -> Vec<Option<String>> {
        let mut found = Vec::new();
        find_all(&soup, 0, name, &mut found);
        let texts = found.iter().map(|&t| tag_string(&soup, t)).collect();
        for t in found {
            extract(&mut soup, t);
        }
        texts
    };
    let scripts = take("script");
    let styles = take("style");
    let mut out = String::new();
    decode(&soup, 0, &mut out);
    Extracted {
        html: out,
        scripts,
        styles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(html: &str) -> (String, Vec<Option<String>>, Vec<Option<String>>) {
        let e = extract_script_and_style_tags(html);
        (e.html, e.scripts, e.styles)
    }

    /// `extract_script_and_style_tags` = BeautifulSoup 4.13.5 `html.parser` (Python 3.14.8) di container oracle
    /// (`bs4.BeautifulSoup(html, "html.parser")`, cabut `script`/`style`, `str(soup)`): whitespace, urutan atribut,
    /// atribut multi-nilai, void element dan `<br/>` yang membuka, entitas teks dan atribut, nesting, komentar,
    /// `pre`/`textarea`, atribut ganda, script/style.
    #[test]
    fn soup_golden_oracle() {
        type Case = (
            &'static str,
            &'static str,
            Vec<Option<String>>,
            Vec<Option<String>>,
        );
        let cases: Vec<Case> = vec![
            (
                "<footer class=\"web-footer\">\n\t<div class=\"container\">\n\t\t<div>  </div>\n</div></footer>",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div> </div>\n</div></footer>",
                vec![],
                vec![],
            ),
            (
                "<a href=\"x\" target=\"_blank\" class=\"text-muted\">Frappe</a>",
                "<a class=\"text-muted\" href=\"x\" target=\"_blank\">Frappe</a>",
                vec![],
                vec![],
            ),
            (
                "<div class=\"  a   b  \">x</div>",
                "<div class=\"a b\">x</div>",
                vec![],
                vec![],
            ),
            (
                "<br><br/><img src=\"a.png\" alt=\"Logo\"><hr>",
                "<br/><br><img alt=\"Logo\" src=\"a.png\"/><hr/></br>",
                vec![],
                vec![],
            ),
            (
                "&copy; Acme &amp; Co & x &nbsp;y &#169; &#xA9; &foo; &foo bar &lt;b&gt;",
                "© Acme &amp; Co &amp; x  y © © &amp;foo &amp;foo bar &lt;b&gt;",
                vec![],
                vec![],
            ),
            (
                "<p title=\"a &amp; b &copy\" data-x='say \"hi\"' data-y=\"it's\" data-z='both \"a\" it's'>t</p>",
                "<p data-x='say \"hi\"' data-y=\"it's\" data-z='both \"a\" it' s'=\"\" title=\"a &amp; b ©\">t</p>",
                vec![],
                vec![],
            ),
            (
                "<input disabled checked=checked VALUE=Abc><BR>",
                "<input checked=\"checked\" disabled=\"\" value=\"Abc\"/><br/>",
                vec![],
                vec![],
            ),
            (
                "<div><span>a</div>b</span>c",
                "<div><span>a</span></div>bc",
                vec![],
                vec![],
            ),
            ("</p>orphan<p>open", "orphan<p>open</p>", vec![], vec![]),
            (
                "<!-- komentar -->x<!---->",
                "<!-- komentar -->x<!-- -->",
                vec![],
                vec![],
            ),
            (
                "a < b > c <1> <",
                "a &lt; b &gt; c &lt;1&gt; &lt;",
                vec![],
                vec![],
            ),
            (
                "<pre>  \n  x  </pre><textarea>  </textarea>",
                "<pre>  \n  x  </pre><textarea>  </textarea>",
                vec![],
                vec![],
            ),
            (
                "<div a=1 a=2 b>x</div>",
                "<div a=\"2\" b=\"\">x</div>",
                vec![],
                vec![],
            ),
            ("<img/><br></br><br/>", "<img/><br/><br/>", vec![], vec![]),
            (
                "<ul>\n  <li>a</li>\n  \n  <li>b</li>\n</ul>",
                "<ul>\n<li>a</li>\n<li>b</li>\n</ul>",
                vec![],
                vec![],
            ),
            (
                "<a href=\"/x?a=1&b=2\">l</a>",
                "<a href=\"/x?a=1&amp;b=2\">l</a>",
                vec![],
                vec![],
            ),
            (
                "<div> </div><div> \t </div>",
                "<div> </div><div> </div>",
                vec![],
                vec![],
            ),
            (
                "<b>x</b><script>var a = \"<b>\";</script><style>.a>b{}</style>z",
                "<b>x</b>z",
                vec![Some("var a = \"<b>\";".to_owned())],
                vec![Some(".a>b{}".to_owned())],
            ),
            ("<p>a<br>b</p>", "<p>a<br/>b</p>", vec![], vec![]),
            (
                "x &#0; &#128; &#x110000; &#65 y",
                "x \u{0} € \u{fffd} A y",
                vec![],
                vec![],
            ),
            (
                "<div data-label=\"Grup &amp; A\">\n\t\t\t\tBuilt on <a href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\" class=\"text-muted\">Frappe</a>\n</div>",
                "<div data-label=\"Grup &amp; A\">\n\t\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>",
                vec![],
                vec![],
            ),
            (
                "<img src='a.png' alt=\"Footer Logo\" class=\"footer-logo\">",
                "<img alt=\"Footer Logo\" class=\"footer-logo\" src=\"a.png\"/>",
                vec![],
                vec![],
            ),
            (
                "<a href=\"https://x.test\"\n\t\t\t\t\t\t\t target=\"_blank\"   rel=\"noreferrer\">L</a>",
                "<a href=\"https://x.test\" rel=\"noreferrer\" target=\"_blank\">L</a>",
                vec![],
                vec![],
            ),
            (
                "<div class=\"\">e</div><div class>f</div>",
                "<div class=\"\">e</div><div class=\"\">f</div>",
                vec![],
                vec![],
            ),
            (
                "<svg><use href=\"#icon-menu\"></use></svg>",
                "<svg><use href=\"#icon-menu\"></use></svg>",
                vec![],
                vec![],
            ),
            (
                "<span class=\"x\u{1c}mention\u{a0}y \">a</span>",
                "<span class=\"x mention y\">a</span>",
                vec![],
                vec![],
            ),
        ];
        for (input, want, scripts, styles) in cases {
            let (html, s, st) = roundtrip(input);
            assert_eq!(html, want, "{input:?}");
            assert_eq!(s, scripts, "{input:?}");
            assert_eq!(st, styles, "{input:?}");
        }
    }

    /// Review G3 C-1: `extract_script_and_style_tags` atas sarang 200.000 tingkat di thread bertumpukan 256 KiB
    /// (bs4 4.13.5 iteratif: `_event_stream`/`descendants`). Bentuk keluaran = bs4 di container oracle
    /// (`'<footer>' + '<div>'*n + 'a' + '</div>'*n + '</footer>'`, scripts `['x']`; `bs4deep.py` reviewer).
    #[test]
    fn soup_bersarang_dalam_tanpa_rekursi() {
        const N: usize = 200_000;
        let run = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let input = format!("<footer>{}a<script>x</script>", "<div>".repeat(N));
                roundtrip(&input)
            })
            .unwrap()
            .join()
            .unwrap();
        let want = format!(
            "<footer>{}a{}</footer>",
            "<div>".repeat(N),
            "</div>".repeat(N)
        );
        assert_eq!(run.0, want);
        assert_eq!(run.1, vec![Some("x".to_string())]);
        assert!(run.2.is_empty());
        // `<style>` di dasar sarang 200.000 `<b>`: `find_all` menemukannya tanpa rekursi.
        let chain = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let input = format!("{}<style>{}s</style>", "<b>".repeat(N), "<i>".repeat(3));
                roundtrip(&input)
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(chain.2, vec![Some("<i><i><i>s".to_string())]);
    }

    /// `find_all(class_="mention")` = bs4 4.13.5 di container oracle: token `class` dipecah `\S+` (termasuk
    /// `\x1c` dan NBSP), peka huruf besar, atribut ganda nilai terakhir, urutan dokumen termasuk tag bersarang.
    #[test]
    fn find_all_class_oracle() {
        let html = "<span class=\"x\u{1c}mention\">a</span><span class=\"mention\u{a0}y\" data-id=\"b\">b</span>\
                    <p class=\" Mention \">c</p><i class=\"mention\" data-is-group=\"true\" data-id=\"g\"></i>\
                    <b class=\"mention\" data-id=\"1\" data-id=\"2\"><u class=\"mention\" data-id=\"in\"></u></b>";
        let got: Vec<Option<String>> = find_all_class(html, "mention")
            .iter()
            .map(|a| {
                a.iter()
                    .find(|(k, _)| k == "data-id")
                    .map(|(_, v)| v.clone())
            })
            .collect();
        let want =
            [None, Some("b"), Some("g"), Some("2"), Some("in")].map(|v| v.map(str::to_owned));
        assert_eq!(got, want);
        assert!(find_all_class("<p>tanpa</p><div class=\"\">x</div>", "mention").is_empty());
        assert_eq!(find_all_class("<a class=\"a  b\">", "a b").len(), 1);
    }
}
