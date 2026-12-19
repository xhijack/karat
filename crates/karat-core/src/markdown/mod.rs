//! Subset markdown2 2.5.5 dan `frappe.utils.markdown` (FR-DESK-7, M5-D13, S-DESK-09; docs/m5/timeline.md 2.5).
//!
//! Isi Comment tipe `Comment` di docinfo (`frappe/desk/form/load.py:add_comments`) melewati
//! `frappe/utils/__init__.py:markdown(text, sanitize=True, linkify=True)`: teks ber-tag HTML (keluaran Quill Desk)
//! apa adanya, selain itu `frappe/utils/data.py:md_to_html` = `markdown2.markdown(text, extras={fenced-code-blocks,
//! tables, header-ids, toc, highlightjs-lang, html-classes {table, img}})`, lalu `sanitize_html`. Karat memport jalur
//! `markdown2.Markdown.convert` untuk subset berikut, diuji terhadap korpus emas `tests/data/markdown2_corpus.jsonl`
//! (`oracle/scripts/gen_markdown2_corpus.py`):
//!
//! - normalisasi `\r\n`/`\r`, `_detab` (tab ke kolom 4), baris spasi saja dikosongkan;
//! - paragraf (`_form_paragraphs`, indentasi 1-3 spasi dan baris lanjutan berindentasi), hard break dua spasi
//!   (`<br />`);
//! - judul ATX `#`..`######` dan setext (`===`/`---`) dengan `header-ids` (`_slugify` ASCII, penghitung duplikat);
//! - hr (`_hr_re`) dan blok kode berindentasi (`_do_code_blocks`);
//! - daftar satu tingkat (`*`/`+`/`-` atau `N.`, atribut `start`), rapat maupun longgar (butir satu baris);
//! - code span satu backtick (`_encode_code`), escape backslash (`_encode_backslash_escapes`; `\` lain seperti
//!   `C:\data` tetap), `&` di luar entitas (`_encode_amps_and_angles`);
//! - kurung siku dan `|` sebagai teks biasa (`[1]`, `[ ]`, `[a][b]` tanpa definisi, `a | b` tanpa baris pemisah);
//! - tautan dan gambar inline `[teks](url "judul")`/`![alt](src)` (`_do_links`/`LinkProcessor`, [`links`], G4-fix-j
//!   K-M5-63 a);
//! - emphasis/strong `*`/`_` (`GFMItalicAndBoldProcessor`, [`emphasis`]).
//!
//! Masukan yang bisa menyentuh sintaks lain (HTML, autolink, blockquote, definisi tautan, alt gambar dengan escape
//! atau code span, URL dengan code span, tabel, fenced code, escape backtick, daftar bertingkat atau butir dengan
//! baris lanjutan, judul non-ASCII yang butuh NFKD) ditolak [`MarkdownError::Unsupported`]; pemanggil menjawabnya
//! D-4 (STUB S-DESK-09). Isi yang disimpan `Comment.validate` (`sanitize_html` `always_sanitize`) tidak pernah memuat `<`/`>`
//! mentah selain komentar HTML, jadi penolakan itu hanya mengenai sintaks markdown di luar subset. Subset diperluas
//! G3-fix-u (K-M5-48): teks polos tidak memicu D-4.

#[cfg(test)]
mod corpus_tests;
mod emphasis;
mod links;

use crate::html::{JsonRecursionError, has_html_tags, sanitize_html};
use crate::pystr::{is_py_space, py_isdecimal, py_word_char};
use std::collections::HashMap;

/// Penanda `<!-- markdown -->` (`utils/__init__.py:markdown`).
pub const MARKDOWN_MARKER: &str = "<!-- markdown -->";

/// Kegagalan [`md_to_html`]/[`markdown`].
#[derive(Debug, thiserror::Error)]
pub enum MarkdownError {
    /// Sintaks di luar subset Karat (D-4 S-DESK-09).
    #[error("isi Comment dengan sintaks markdown2 di luar subset Karat ({0})")]
    Unsupported(&'static str),
    /// `sanitize_html` -> `is_json` `RecursionError`.
    #[error(transparent)]
    Json(#[from] JsonRecursionError),
}

impl From<MarkdownError> for crate::FrappeError {
    fn from(e: MarkdownError) -> Self {
        match e {
            // STUB S-DESK-09: isi Comment dengan sintaks markdown2 di luar subset (M7 hardening, SPEC.md:577).
            MarkdownError::Unsupported(_) => crate::FrappeError::not_implemented(e.to_string()),
            MarkdownError::Json(j) => j.into(),
        }
    }
}

fn unsupported<T>(what: &'static str) -> Result<T, MarkdownError> {
    Err(MarkdownError::Unsupported(what))
}

/// `utils/data.py:is_html(text)`: `HTML_TAG_PATTERN = re.compile("<[^>]+>")` cocok di suatu tempat.
pub fn is_html(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(off) = b[i..].iter().position(|&c| c == b'<') {
        let lt = i + off;
        match b[lt + 1..].iter().position(|&c| c == b'>') {
            Some(0) => i = lt + 1,
            Some(_) => return true,
            None => return false,
        }
    }
    false
}

/// `frappe/utils/__init__.py:markdown(text, sanitize=True, linkify=True)`; `None` = nilai bukan string
/// (`is_html` salah, `md_to_html(None or "")`).
pub fn markdown(text: Option<&str>) -> Result<String, MarkdownError> {
    let html = match text {
        Some(t) if is_html(t) && (!t.contains(MARKDOWN_MARKER) || has_html_tags(t)) => t.to_owned(),
        other => md_to_html(other.unwrap_or(""))?,
    };
    let html = html.replace(MARKDOWN_MARKER, "");
    Ok(sanitize_html(&html)?)
}

/// Karakter yang langsung ditolak: HTML/autolink/blockquote (`<`, `>`), pemisah baris lain `str.splitlines` (dipakai
/// `_detab`), kontrol, dan area pakai-pribadi (placeholder code span dan escape Karat).
fn check_chars(text: &str) -> Result<(), MarkdownError> {
    for c in text.chars() {
        match c {
            '<' | '>' => return unsupported("HTML atau blockquote"),
            '\n' | '\t' => {}
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{85}' => {
                return unsupported("karakter kontrol");
            }
            '\u{2028}' | '\u{2029}' => return unsupported("pemisah baris Unicode"),
            '\u{e000}'..='\u{f8ff}' => return unsupported("karakter pakai-pribadi"),
            _ => {}
        }
    }
    Ok(())
}

/// Sintaks di luar subset yang dikenali dari teks utuh: fenced code dan code span bertanda ganda (` `` `),
/// backslash sebelum backtick (`_code_span_re` `(?<!\\)`), definisi tautan (`_strip_link_definitions`
/// `^[ ]{0,3}\[(.+)\]:`), tabel (extra `tables`: baris ber-`|` diikuti baris pemisah), dan judul ATX dengan `\#`
/// (`(?<!\\)\#*`). Tautan dan gambar inline diproses [`links`] (G4-fix-j, K-M5-63 a); kurung siku lain (`[1]`,
/// `[ ]`, `[a][b]` tanpa definisi) tetap teks biasa di markdown2.
fn check_syntax(text: &str) -> Result<(), MarkdownError> {
    if text.contains("``") {
        return unsupported("fenced code atau code span bertanda ganda");
    }
    if text.contains("\\`") {
        return unsupported("escape backtick");
    }
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start_matches([' ', '\t']);
        if t.starts_with('[') && t.contains("]:") {
            return unsupported("definisi tautan");
        }
        if line.starts_with('#') && line.contains("\\#") {
            return unsupported("judul dengan escape #");
        }
        if line.contains('|') && lines.get(i + 1).is_some_and(|next| is_table_rule(next)) {
            return unsupported("tabel");
        }
    }
    Ok(())
}

/// Calon baris pemisah tabel (`Tables.run`, baris garis bawah): hanya `|`, `:`, `-`, dan spasi (`\s` Unicode),
/// memuat `|` dan `-`.
fn is_table_rule(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | ':' | '-') || is_py_space(c))
}

/// `Markdown._detab_line` (833-842).
fn detab_line(line: &str) -> String {
    let mut out = String::new();
    let mut col = 0usize;
    for c in line.chars() {
        if c == '\t' {
            let pad = 4 - col % 4;
            out.extend(std::iter::repeat_n(' ', pad));
            col += pad;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

/// `Markdown._detab` (844-866): `"\n".join(_detab_line(l) for l in text.splitlines())` (baris baru terakhir hilang).
fn detab(text: &str) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    lines
        .into_iter()
        .map(detab_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Spasi beruntun yang ditolak (`[ \t]{0,99}` di `_h_re` dan batas backtracking regex upstream).
const LONG_SPACES: &str = "                                                 ";

/// Jumlah spasi di awal baris (teks sudah `_detab`).
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `_hr_re` = `^[ ]{0,3}([-_*])[ ]{0,2}(\1[ ]{0,2}){2,}$`.
fn is_hr(line: &str) -> bool {
    let lead = indent(line);
    if lead > 3 {
        return false;
    }
    let rest = &line[lead..];
    let Some(mark) = rest.chars().next() else {
        return false;
    };
    if !matches!(mark, '-' | '_' | '*') {
        return false;
    }
    let mut marks = 0;
    let mut spaces = 0;
    for c in rest.chars() {
        if c == mark {
            marks += 1;
            spaces = 0;
        } else if c == ' ' {
            spaces += 1;
            if spaces > 2 {
                return false;
            }
        } else {
            return false;
        }
    }
    marks >= 3
}

/// Garis bawah setext `^(=+|-+)[ \t]*` (`_h_re` alternatif pertama): level judul.
fn setext_level(line: &str) -> Option<usize> {
    let t = line.trim_end_matches([' ', '\t']);
    if t.is_empty() {
        None
    } else if t.bytes().all(|b| b == b'=') {
        Some(1)
    } else if t.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

/// Garis yang dibaca markdown2 sebagai hr (`_hr_re`) atau garis bawah setext (`(=+|-+)[ \t]*`), dan baris yang
/// hanya penanda daftar. Dipanggil sesudah hr dan setext yang sah ditangani; sisanya ditolak.
fn is_rule_like(line: &str) -> bool {
    let t = line.trim_end_matches([' ', '\t']);
    if !t.is_empty() && (t.chars().all(|c| c == '=') || t.chars().all(|c| c == '-')) {
        return true;
    }
    let marks: Vec<char> = t.chars().filter(|c| *c != ' ').collect();
    if marks.len() >= 3
        && marks.iter().all(|c| *c == marks[0])
        && matches!(marks[0], '-' | '*' | '_')
    {
        return true;
    }
    matches!(t, "-" | "*" | "+")
}

/// Kelas penanda daftar (`_marker_ul` / `_marker_ol`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Ul,
    Ol,
}

/// Butir daftar di awal baris: `(?:[*+-]|\d+\.)[ \t]+` diikuti karakter bukan spasi. Kembali (jenis, penanda,
/// teks).
fn list_item(line: &str) -> Option<(ListKind, &str, &str)> {
    let (kind, marker_len) = match line.as_bytes().first()? {
        b'*' | b'+' | b'-' => (ListKind::Ul, 1),
        b'0'..=b'9' => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if line.as_bytes().get(digits) != Some(&b'.') {
                return None;
            }
            (ListKind::Ol, digits + 1)
        }
        _ => return None,
    };
    let rest = &line[marker_len..];
    let text = rest.trim_start_matches([' ', '\t']);
    if text.len() == rest.len() || text.is_empty() {
        return None;
    }
    Some((kind, &line[..marker_len], text))
}

/// Penanda daftar yang hanya diikuti spasi/tab (`- `, `1.  `): `_list_item_re` `(?:.+?)` dengan `re.S` menjadikan
/// baris berikutnya teks butir.
fn bare_list_marker(line: &str) -> bool {
    let marker_len = match line.as_bytes().first() {
        Some(b'*' | b'+' | b'-') => 1,
        Some(b'0'..=b'9') => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if line.as_bytes().get(digits) != Some(&b'.') {
                return false;
            }
            digits + 1
        }
        _ => return false,
    };
    let rest = &line[marker_len..];
    !rest.is_empty() && rest.trim_matches([' ', '\t']).is_empty()
}

/// Baris yang diawali digit desimal non-ASCII (`\d` Unicode di `_marker_ol`).
fn starts_with_unicode_digit(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|c| !c.is_ascii_digit() && py_isdecimal(c))
}

/// Judul ATX (`_h_re` alternatif kedua): `(\#{1,6})[ \t]*(.+?)[ \t]{0,99}(?<!\\)\#*\n+`. `Ok(None)` = bukan judul.
fn atx_header(line: &str) -> Result<Option<(usize, &str)>, MarkdownError> {
    let k = line.bytes().take_while(|&b| b == b'#').count();
    if k == 0 {
        return Ok(None);
    }
    if k == line.len() {
        // `#` saja tidak cocok; `##`.. cocok lewat backtracking dengan teks `#` (id `-1`).
        return if k == 1 {
            Ok(None)
        } else {
            unsupported("judul tanpa teks")
        };
    }
    let n = k.min(6);
    let rest = line[n..].trim_start_matches([' ', '\t']);
    let text = rest.trim_end_matches('#').trim_end_matches([' ', '\t']);
    if text.is_empty() {
        return unsupported("judul tanpa teks");
    }
    if !text.is_ascii() {
        return unsupported("judul non-ASCII (slug NFKD)");
    }
    Ok(Some((n, text)))
}

/// `_slugify(value)` (4398-4410) untuk teks ASCII: buang `[^\w\s-]`, `strip`, `lower`, `[-\s]+` -> `-`.
fn slugify_ascii(value: &str) -> String {
    let kept: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || is_py_space(*c))
        .collect();
    let lowered = kept.trim_matches(is_py_space).to_ascii_lowercase();
    let mut out = String::new();
    let mut in_sep = false;
    for c in lowered.chars() {
        if c == '-' || is_py_space(c) {
            if !in_sep {
                out.push('-');
            }
            in_sep = true;
        } else {
            out.push(c);
            in_sep = false;
        }
    }
    out
}

/// `_escape_table` (`markdown2.py` 153-154) dalam urutan sisipan `_encode_backslash_escapes`.
const ESCAPABLE: &str = "\\`*_{}[]()>#+-.!";

/// Placeholder escape ke-`i` di [`ESCAPABLE`]. Diawali dan diakhiri karakter kata seperti hash `md5-<hex>`
/// upstream, jadi aturan flanking emphasis dan `_encode_amps_and_angles` di sekitarnya sama.
fn escape_key(i: usize) -> String {
    format!("e\u{e002}{i}\u{e003}e")
}

/// `_escape_special_chars` -> `_encode_backslash_escapes` (2247-2250) untuk teks tanpa tag mentah: `\` diikuti
/// karakter tabel escape menjadi placeholder yang dipulihkan `_unescape_special_chars`; `\` lain tetap (`C:\data`).
fn backslash_escapes(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let escaped = if c == '\\' {
            chars.peek().and_then(|n| ESCAPABLE.find(*n))
        } else {
            None
        };
        match escaped {
            Some(i) => {
                chars.next();
                out.push_str(&escape_key(i));
            }
            None => out.push(c),
        }
    }
    out
}

/// `_outdent` (`^(\t|[ ]{1,4})`) untuk satu baris blok kode.
fn outdent(line: &str) -> &str {
    let n = indent(line).min(4);
    &line[n..]
}

/// Blok hasil `_run_block_gamut`.
#[derive(Debug)]
enum Block<'a> {
    Header(usize, &'a str),
    Hr,
    /// Baris blok kode apa adanya (berindentasi atau kosong), baris tak kosong pertama dan terakhir.
    Code(Vec<&'a str>),
    /// Baris butir dan apakah `eols` butir itu dua baris baru (`_list_item_re` grup 5).
    List(ListKind, Vec<(&'a str, bool)>),
    Para(Vec<&'a str>),
}

/// Satu konversi (`Markdown.reset`: tabel kode dan penghitung id judul per panggilan).
#[derive(Default)]
struct Converter {
    code: Vec<String>,
    header_ids: HashMap<String, usize>,
    /// URL `_protect_url` (sudah `_html_escape_url`), dipulihkan `_unescape_special_chars`.
    urls: Vec<String>,
    /// Alt gambar `_hash_span`, dipulihkan `_unhash_html_spans` sesudah `_unescape_special_chars`.
    spans: Vec<String>,
}

impl Converter {
    /// Placeholder `_hash_text` untuk isi code span ke-`n`.
    fn code_key(n: usize) -> String {
        format!("\u{e000}{n}\u{e001}")
    }

    /// `header_id_from_text(text, prefix=None)` (1561-1588).
    fn header_id(&mut self, text: &str) -> String {
        let mut id = slugify_ascii(text);
        let count = self.header_ids.entry(id.clone()).or_insert(0);
        *count += 1;
        if id.is_empty() || *count > 1 {
            id.push_str(&format!("-{count}"));
        }
        id
    }

    /// `_do_code_spans` (1995-2018) untuk backtick tunggal berpasangan: isi di-`strip(" \t")`, `_encode_code`, lalu
    /// di-hash sampai `_unescape_special_chars`.
    fn code_spans(&mut self, text: &str) -> Result<String, MarkdownError> {
        if !text.contains('`') {
            return Ok(text.to_owned());
        }
        if text.contains("``") || text.matches('`').count() % 2 == 1 {
            return unsupported("code span bertanda ganda atau tidak berpasangan");
        }
        let mut out = String::new();
        let mut parts = text.split('`');
        if let Some(first) = parts.next() {
            out.push_str(first);
        }
        while let (Some(code), Some(after)) = (parts.next(), parts.next()) {
            let c = code
                .trim_matches([' ', '\t'])
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            self.code.push(c);
            out.push_str("<code>");
            out.push_str(&Self::code_key(self.code.len() - 1));
            out.push_str("</code>");
            out.push_str(after);
        }
        Ok(out)
    }

    /// `_run_span_gamut` (1251-1274) untuk subset: code span, escape backslash, tautan dan gambar inline
    /// (`_do_links`, [`links`]), `_encode_amps_and_angles`, emphasis, hard break.
    fn span_gamut(&mut self, text: &str) -> Result<String, MarkdownError> {
        let text = self.code_spans(text)?;
        let text = backslash_escapes(&text);
        let text = self.links(&text)?;
        let text = encode_amps(&text);
        let text = emphasis::italics_and_bold(&text);
        Ok(hard_breaks(&text))
    }

    /// `_list_sub` + `_process_list_items` + `_list_item_sub` (1703-1850): butir rapat lewat span gamut, butir longgar
    /// (`"\n\n" in item` atau butir sebelumnya diakhiri dua baris baru) lewat `_run_block_gamut` = satu paragraf.
    fn list(&mut self, kind: ListKind, items: &[(&str, bool)]) -> Result<String, MarkdownError> {
        let tag = match kind {
            ListKind::Ul => "ul",
            ListKind::Ol => "ol",
        };
        let mut opts = String::new();
        if kind == ListKind::Ol
            && let Some((_, marker, _)) = items.first().and_then(|(l, _)| list_item(l))
            && marker != "1."
        {
            opts = format!(" start=\"{}\"", &marker[..marker.len() - 1]);
        }
        let mut out = format!("<{tag}{opts}>\n");
        let mut last_two_eols = false;
        for (line, two_eols) in items {
            let Some((_, _, item)) = list_item(line) else {
                return unsupported("baris daftar");
            };
            let loose = *two_eols || last_two_eols;
            last_two_eols = *two_eols;
            out.push_str("<li>");
            if loose {
                if item.starts_with('#') {
                    return unsupported("judul di butir daftar longgar");
                }
                let html = self.span_gamut(item)?;
                out.push_str("<p>");
                out.push_str(html.trim_start_matches([' ', '\t']));
                out.push_str("</p>");
            } else {
                out.push_str(&self.span_gamut(item)?);
            }
            out.push_str("</li>\n");
        }
        out.push_str(&format!("</{tag}>"));
        Ok(out)
    }

    /// `_code_block_sub` (1921-1934): `_outdent`, `lstrip("\n")`, `rstrip()`, `_encode_code`.
    fn code_block(lines: &[&str]) -> String {
        let body = lines
            .iter()
            .map(|l| outdent(l))
            .collect::<Vec<_>>()
            .join("\n");
        let body = body.trim_start_matches('\n').trim_end_matches(is_py_space);
        let body = body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!("<pre><code>{body}\n</code></pre>")
    }

    fn convert(&mut self, text: &str) -> Result<String, MarkdownError> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        check_chars(&text)?;
        check_syntax(&text)?;
        let text = detab(&format!("{text}\n\n"));
        let blocks = blocks(&text)?;
        let mut out: Vec<String> = Vec::new();
        for b in blocks {
            out.push(match b {
                Block::Header(n, t) => {
                    let id = self.header_id(t);
                    let html = self.span_gamut(t)?;
                    format!("<h{n} id=\"{id}\">{html}</h{n}>")
                }
                Block::Hr => "<hr />".to_owned(),
                Block::Code(lines) => Self::code_block(&lines),
                Block::List(kind, items) => self.list(kind, &items)?,
                Block::Para(lines) => {
                    let html = self.span_gamut(&lines.join("\n"))?;
                    format!("<p>{}</p>", html.trim_start_matches([' ', '\t']))
                }
            });
        }
        if out.is_empty() {
            out.push("<p></p>".to_owned());
        }
        let mut html = out.join("\n\n");
        // `_unescape_special_chars`: URL `_protect_url` (nilainya bisa memuat escape), karakter ber-escape, dan isi
        // code span kembali; lalu `_unhash_html_spans`: alt gambar.
        for (i, u) in self.urls.iter().enumerate() {
            html = html.replace(&links::url_key(i), u);
        }
        if html.contains('\u{e002}') {
            for (i, c) in ESCAPABLE.chars().enumerate() {
                html = html.replace(&escape_key(i), c.encode_utf8(&mut [0; 4]));
            }
        }
        for (i, c) in self.code.iter().enumerate() {
            html = html.replace(&Self::code_key(i), c);
        }
        for (i, a) in self.spans.iter().enumerate() {
            html = html.replace(&links::span_key(i), a);
        }
        html.push('\n');
        Ok(html)
    }
}

/// Potongan baris tak kosong yang sedang dikumpulkan: daftar (baris pertama butir daftar di awal blok) atau
/// paragraf.
#[derive(Default)]
struct Chunk<'a> {
    lines: Vec<&'a str>,
    list: bool,
}

/// Tutup potongan. Daftar sejenis yang hanya dipisah baris kosong dari daftar sebelumnya melanjutkannya sebagai
/// daftar longgar (`whole_list` alternatif `\n{2,}(?=\S)(?![ \t]*penanda[ \t]+)` hanya berhenti di baris yang bukan
/// penanda sejenis).
fn flush<'a>(chunk: &mut Chunk<'a>, out: &mut Vec<Block<'a>>) -> Result<(), MarkdownError> {
    if chunk.lines.is_empty() {
        return Ok(());
    }
    let lines = std::mem::take(&mut chunk.lines);
    if !std::mem::take(&mut chunk.list) {
        out.push(Block::Para(lines));
        return Ok(());
    }
    let mut kind = None;
    let mut items = Vec::with_capacity(lines.len());
    for l in lines {
        match list_item(l) {
            Some((k, _, item)) if kind.is_none_or(|prev| prev == k) => {
                if list_item(item).is_some() || is_rule_like(item) {
                    return unsupported("butir daftar bertingkat");
                }
                kind = Some(k);
                items.push((l, false));
            }
            _ => return unsupported("baris lanjutan daftar"),
        }
    }
    let Some(kind) = kind else {
        return unsupported("baris daftar");
    };
    if let Some(Block::List(prev, prev_items)) = out.last_mut()
        && *prev == kind
    {
        if let Some(last) = prev_items.last_mut() {
            last.1 = true;
        }
        prev_items.extend(items);
        return Ok(());
    }
    out.push(Block::List(kind, items));
    Ok(())
}

/// `_run_block_gamut` (1220-1248) atas subset, baris demi baris menurut urutan pass upstream: judul (setext lalu
/// ATX), hr, daftar (hanya di awal teks atau sesudah baris kosong/judul/hr, `(?:(?<=\n\n)|\A\n?)`), blok kode
/// (`(?:\n\n|\A\n?)` lalu baris berindentasi 4 spasi; baris berindentasi di tengah paragraf tetap paragraf), lalu
/// paragraf.
fn blocks(text: &str) -> Result<Vec<Block<'_>>, MarkdownError> {
    // `_ws_only_line_re`: baris spasi/tab saja dikosongkan.
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| {
            if l.trim_matches([' ', '\t']).is_empty() {
                ""
            } else {
                l
            }
        })
        .collect();
    let mut out: Vec<Block<'_>> = Vec::new();
    let mut chunk = Chunk::default();
    // Posisi sesudah awal teks, baris kosong, judul, atau hr (keluaran upstream diakhiri `\n\n`): daftar dan blok
    // kode boleh mulai. Salah hanya tepat sesudah blok kode yang ditutup baris tak berindentasi.
    let mut fresh = true;
    // Daftar yang baru ditutup baris kosong: baris berindentasi berikutnya lanjutan butirnya (`(?=\S)`).
    let mut list_open = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.is_empty() {
            if !chunk.lines.is_empty() {
                list_open = chunk.list;
                flush(&mut chunk, &mut out)?;
            }
            fresh = true;
            i += 1;
            continue;
        }
        if line.contains(LONG_SPACES) {
            return unsupported("spasi beruntun");
        }
        let lead = indent(line);
        let body = &line[lead..];
        if starts_with_unicode_digit(body) {
            return unsupported("digit non-ASCII di awal baris");
        }
        if bare_list_marker(body) {
            return unsupported("penanda daftar tanpa teks");
        }
        if list_open && lead > 0 {
            return unsupported("lanjutan butir daftar sesudah baris kosong");
        }
        list_open = false;
        if chunk.lines.is_empty() && fresh && lead >= 4 {
            // `_do_code_blocks`: baris berindentasi dan baris kosong di antaranya.
            let mut last = i;
            let mut j = i;
            while j < lines.len() && (lines[j].is_empty() || indent(lines[j]) >= 4) {
                if !lines[j].is_empty() {
                    if lines[j].contains(LONG_SPACES) {
                        return unsupported("spasi beruntun");
                    }
                    last = j;
                }
                j += 1;
            }
            // Baris kode tepat sebelum garis bawah setext menjadi teks judul (`_do_headers` lebih dulu).
            if lines
                .get(last + 1)
                .is_some_and(|l| setext_level(l).is_some())
            {
                return unsupported("judul setext berindentasi");
            }
            out.push(Block::Code(lines[i..=last].to_vec()));
            fresh = false;
            i = last + 1;
            continue;
        }
        if let Some(level) = lines.get(i + 1).and_then(|l| setext_level(l)) {
            if lines[i + 1].trim_end_matches([' ', '\t']) == "-" {
                return unsupported("garis bawah setext satu tanda");
            }
            if chunk.list
                || lead > 0
                || line.starts_with('#')
                || is_rule_like(line)
                || list_item(line).is_some()
            {
                return unsupported("judul setext di luar subset");
            }
            if !line.is_ascii() {
                return unsupported("judul non-ASCII (slug NFKD)");
            }
            flush(&mut chunk, &mut out)?;
            out.push(Block::Header(level, line));
            fresh = true;
            i += 2;
            continue;
        }
        if is_hr(line) {
            flush(&mut chunk, &mut out)?;
            out.push(Block::Hr);
            fresh = true;
            i += 1;
            continue;
        }
        if is_rule_like(body) {
            return unsupported("hr atau setext");
        }
        if lead == 0
            && let Some((n, t)) = atx_header(line)?
        {
            if chunk.list {
                return unsupported("judul sesudah butir daftar");
            }
            flush(&mut chunk, &mut out)?;
            out.push(Block::Header(n, t));
            fresh = true;
            i += 1;
            continue;
        }
        let item = lead <= 3 && list_item(body).is_some();
        if chunk.lines.is_empty() {
            if item && lead > 0 {
                return unsupported("daftar berindentasi");
            }
            if item && !fresh {
                return unsupported("butir daftar sesudah blok kode");
            }
            chunk.list = item;
        } else if chunk.list && (lead > 0 || !item) {
            return unsupported("baris lanjutan daftar");
        }
        chunk.lines.push(line);
        i += 1;
    }
    flush(&mut chunk, &mut out)?;
    Ok(out)
}

/// `_encode_amps_and_angles` (2212-2226) untuk teks tanpa `<`/`>` mentah: `&` yang tidak diikuti
/// `#?[xX]?(?:[0-9a-fA-F]+|\w+);` menjadi `&amp;` (`_AMPERSAND_RE`), lalu `_ESCAPED_AMPERSAND_RE`
/// `(?:\\)*\&(badan)` menjadi `&amp;badan`. Sesudah langkah pertama setiap `&` diikuti badan entitas, dan pasangan
/// `\\` sudah menjadi placeholder escape, jadi langkah kedua = setiap `\&` menjadi `&amp;`.
fn encode_amps(text: &str) -> String {
    let out = encode_naked_amps(text);
    if out.contains("\\&") {
        out.replace("\\&", "&amp;")
    } else {
        out
    }
}

/// `_AMPERSAND_RE.sub("&amp;", text)`.
fn encode_naked_amps(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let body = after.strip_prefix('#').unwrap_or(after);
        let word_len: usize = body
            .chars()
            .take_while(|c| py_word_char(*c))
            .map(char::len_utf8)
            .sum();
        if word_len > 0 && body[word_len..].starts_with(';') {
            out.push('&');
        } else {
            out.push_str("&amp;");
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Hard break `re.sub(r" {2,}\n(?!\<(?:\/?(ul|ol|li))\>)", "<br />\n", text)`.
fn hard_breaks(text: &str) -> String {
    if !text.contains("  \n") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_none() {
            out.push_str(line);
            break;
        }
        let trimmed = line.trim_end_matches(' ');
        let next = lines.peek().copied().unwrap_or("");
        let blocked = ["<ul>", "</ul>", "<ol>", "</ol>", "<li>", "</li>"]
            .iter()
            .any(|t| next.starts_with(t));
        if line.len() - trimmed.len() >= 2 && !blocked {
            out.push_str(trimmed);
            out.push_str("<br />\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// `frappe/utils/data.py:md_to_html(text)` untuk subset Karat (lihat dokumentasi modul).
pub fn md_to_html(text: &str) -> Result<String, MarkdownError> {
    Converter::default().convert(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kasus_riset_timeline() {
        let ok = |t: &str| md_to_html(t).unwrap();
        assert_eq!(ok("halo"), "<p>halo</p>\n");
        assert_eq!(ok("a\n\nb"), "<p>a</p>\n\n<p>b</p>\n");
        assert_eq!(ok("a  \nb"), "<p>a<br />\nb</p>\n");
        assert_eq!(ok("# judul"), "<h1 id=\"judul\">judul</h1>\n");
        assert_eq!(
            ok("- satu\n- dua"),
            "<ul>\n<li>satu</li>\n<li>dua</li>\n</ul>\n"
        );
        assert_eq!(ok(""), "<p></p>\n");
        assert_eq!(ok("a\tb"), "<p>a   b</p>\n");
        assert_eq!(
            ok("2. a\n3. b"),
            "<ol start=\"2\">\n<li>a</li>\n<li>b</li>\n</ol>\n"
        );
        assert_eq!(
            ok("*miring* **tebal** `kode`"),
            "<p><em>miring</em> <strong>tebal</strong> <code>kode</code></p>\n"
        );
        assert_eq!(ok("a & b &amp; c"), "<p>a &amp; b &amp; c</p>\n");
    }

    #[test]
    fn teks_polos_g3fixu() {
        let ok = |t: &str| md_to_html(t).unwrap();
        assert_eq!(ok("[1]"), "<p>[1]</p>\n");
        assert_eq!(ok("a [b] c [ ]"), "<p>a [b] c [ ]</p>\n");
        assert_eq!(ok("C:\\data\\*.txt"), "<p>C:\\data*.txt</p>\n");
        assert_eq!(ok("\\\\"), "<p>\\</p>\n");
        assert_eq!(ok("a | b"), "<p>a | b</p>\n");
        assert_eq!(
            ok("    kode & x"),
            "<pre><code>kode &amp; x\n</code></pre>\n"
        );
        assert_eq!(ok("teks\n    lanjut"), "<p>teks\n    lanjut</p>\n");
        assert_eq!(ok("a\n***\nb"), "<p>a</p>\n\n<hr />\n\n<p>b</p>\n");
        assert_eq!(ok("judul\n==="), "<h1 id=\"judul\">judul</h1>\n");
        assert_eq!(
            ok("- a\n- b\n\n- c\n- d"),
            "<ul>\n<li>a</li>\n<li><p>b</p></li>\n<li><p>c</p></li>\n<li>d</li>\n</ul>\n"
        );
    }

    /// K-M5-63 (a): tautan dan gambar inline markdown2 2.5.5 (nilai harapan dari image oracle, `md_to_html`).
    #[test]
    fn tautan_dan_gambar_inline() {
        for (t, want) in [
            (
                "[a](u \"t\" x)",
                "<p><a href=\"u &quot;t&quot; x\">a</a></p>\n",
            ),
            ("[a]( b )", "<p><a href=\"b \">a</a></p>\n"),
            (
                "[a](u \"t&x\")",
                "<p><a href=\"u\" title=\"t&amp;x\">a</a></p>\n",
            ),
            ("[x](a\\_b)", "<p><a href=\"a_b\">x</a></p>\n"),
            ("[a [b](c)][x]", "<p>[a [b](c)][x]</p>\n"),
            ("[[a](b)](c)", "<p><a href=\"c\">[a](b)</a></p>\n"),
            (
                "![![a](b)](c)",
                "<p><img src=\"c\" alt=\"![a](b)\" class=\"screenshot\" /></p>\n",
            ),
            (
                "**[a](b)**",
                "<p><strong><a href=\"b\">a</a></strong></p>\n",
            ),
            (
                "[a](b 'c\"d')",
                "<p><a href=\"b\" title=\"c&quot;d\">a</a></p>\n",
            ),
        ] {
            assert_eq!(md_to_html(t).unwrap(), want, "{t:?}");
        }
        // Isi tersimpan skenario `read/timeline/docinfo_comments` lewat `frappe.utils.markdown` (docinfo).
        for (stored, want) in [
            (
                "Lihat [dokumen *penting*](http://a.b/c?d=1&amp;e=2 \"Judul &amp; catatan\") dan [rujukan][x] \
                 serta [x](/app/kt-simple).",
                "<p>Lihat <a href=\"http://a.b/c?d=1&amp;e=2\" title=\"Judul &amp; catatan\" \
                 rel=\"noopener noreferrer\">dokumen <em>penting</em></a> dan [rujukan][x] serta <a \
                 href=\"/app/kt-simple\" rel=\"noopener noreferrer\">x</a>.</p>\n",
            ),
            (
                "![tangkapan layar](/files/g.png \"Gambar\")\n\n[![logo](/files/l.png)](http://a.b)",
                "<p><img src=\"/files/g.png\" alt=\"tangkapan layar\" title=\"Gambar\" class=\"screenshot\"></p>\n\n\
                 <p><a href=\"http://a.b\" rel=\"noopener noreferrer\"><img src=\"/files/l.png\" alt=\"logo\" \
                 class=\"screenshot\"></a></p>\n",
            ),
        ] {
            assert_eq!(markdown(Some(stored)).unwrap(), want, "{stored:?}");
        }
    }

    #[test]
    fn di_luar_subset() {
        for t in [
            "<p>x</p>",
            "> kutip",
            "![a\\*b](x)",
            "![a`c`b](x)",
            "[a](`x`)",
            "[1]: http://x.y",
            "a | b\n--- | ---",
            "a\n-",
            "- a\nlanjut",
            "- a\n\n  lanjut",
            "- a\n\n    kode",
            "    kode\n- a",
            "    kode\n---",
            "- a\n---",
            "- a\n\n- # b",
            "##",
            "# café",
            "# a \\#",
            "``a``",
            "`a",
            "\\`a`",
            "===",
            "1.  \nteks",
        ] {
            assert!(
                matches!(md_to_html(t), Err(MarkdownError::Unsupported(_))),
                "{t:?}"
            );
        }
    }

    #[test]
    fn is_html_dan_penanda() {
        assert!(is_html("<p>x</p>"));
        assert!(is_html("a <!-- markdown --> b"));
        assert!(!is_html("a <> b"));
        assert!(!is_html("a < b"));
        assert_eq!(markdown(Some("<p>x</p>")).unwrap(), "<p>x</p>");
        assert_eq!(markdown(None).unwrap(), "<p></p>\n");
    }

    #[test]
    fn slug() {
        assert_eq!(slugify_ascii("judul: dengan tanda!"), "judul-dengan-tanda");
        assert_eq!(slugify_ascii("*miring* judul"), "miring-judul");
        assert_eq!(slugify_ascii("  a -- b  "), "a-b");
    }
}
