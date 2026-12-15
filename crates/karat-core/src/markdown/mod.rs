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
//! - paragraf (`_form_paragraphs`), hard break dua spasi (`<br />`);
//! - judul ATX `#`..`######` dengan `header-ids` (`_slugify` ASCII, penghitung duplikat);
//! - daftar rapat satu tingkat (`*`/`+`/`-` atau `N.`, atribut `start`);
//! - code span satu backtick (`_encode_code`), `&` di luar entitas (`_encode_amps_and_angles`);
//! - emphasis/strong `*`/`_` (`GFMItalicAndBoldProcessor`, [`emphasis`]).
//!
//! Masukan yang bisa menyentuh sintaks lain (HTML, autolink, blockquote, tautan, gambar, tabel, escape backslash,
//! fenced code, indentasi, setext, hr, daftar longgar atau bertingkat, judul non-ASCII yang butuh NFKD) ditolak
//! [`MarkdownError::Unsupported`] sebelum diproses; pemanggil menjawabnya D-4 (STUB S-DESK-09). Isi yang disimpan
//! `Comment.validate` (`sanitize_html` `always_sanitize`) tidak pernah memuat `<`/`>` mentah selain komentar HTML,
//! jadi penolakan itu hanya mengenai sintaks markdown di luar subset.

#[cfg(test)]
mod corpus_tests;
mod emphasis;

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

/// Karakter yang langsung ditolak: HTML/autolink/blockquote (`<`, `>`), escape (`\`), tautan dan gambar (`[`, `]`),
/// tabel (`|`), pemisah baris lain `str.splitlines` (dipakai `_detab`), kontrol, dan area pakai-pribadi (placeholder
/// code span Karat).
fn check_chars(text: &str) -> Result<(), MarkdownError> {
    for c in text.chars() {
        match c {
            '<' | '>' => return unsupported("HTML atau blockquote"),
            '\\' => return unsupported("escape backslash"),
            '[' | ']' => return unsupported("tautan atau gambar"),
            '|' => return unsupported("tabel"),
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

/// Garis yang dibaca markdown2 sebagai hr (`_hr_re`) atau garis bawah setext (`(=+|-+)[ \t]*`), dan baris yang
/// hanya penanda daftar.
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

/// Blok hasil `_run_block_gamut`.
#[derive(Debug)]
enum Block<'a> {
    Header(usize, &'a str),
    List(ListKind, Vec<&'a str>),
    Para(Vec<&'a str>),
}

/// Satu konversi (`Markdown.reset`: tabel kode dan penghitung id judul per panggilan).
#[derive(Default)]
struct Converter {
    code: Vec<String>,
    header_ids: HashMap<String, usize>,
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

    /// `_run_span_gamut` (1251-1278) untuk subset: code span, `_encode_amps_and_angles`, emphasis, hard break.
    fn span_gamut(&mut self, text: &str) -> Result<String, MarkdownError> {
        let text = self.code_spans(text)?;
        let text = encode_amps(&text);
        let text = emphasis::italics_and_bold(&text);
        Ok(hard_breaks(&text))
    }

    /// `_list_sub` + `_process_list_items` untuk daftar rapat: `<ul>\n<li>..</li>\n</ul>`.
    fn list(&mut self, kind: ListKind, lines: &[&str]) -> Result<String, MarkdownError> {
        let tag = match kind {
            ListKind::Ul => "ul",
            ListKind::Ol => "ol",
        };
        let mut opts = String::new();
        if kind == ListKind::Ol
            && let Some((_, marker, _)) = lines.first().and_then(|l| list_item(l))
            && marker != "1."
        {
            opts = format!(" start=\"{}\"", &marker[..marker.len() - 1]);
        }
        let mut out = format!("<{tag}{opts}>\n");
        for line in lines {
            let Some((_, _, item)) = list_item(line) else {
                return unsupported("baris daftar");
            };
            out.push_str("<li>");
            out.push_str(&self.span_gamut(item)?);
            out.push_str("</li>\n");
        }
        out.push_str(&format!("</{tag}>"));
        Ok(out)
    }

    fn convert(&mut self, text: &str) -> Result<String, MarkdownError> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        check_chars(&text)?;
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
                Block::List(kind, lines) => self.list(kind, &lines)?,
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
        // `_unescape_special_chars`: isi code span kembali.
        for (i, c) in self.code.iter().enumerate() {
            html = html.replace(&Self::code_key(i), c);
        }
        html.push('\n');
        Ok(html)
    }
}

/// Tutup satu potongan baris tak kosong: daftar rapat (baris pertama butir daftar) atau paragraf.
fn flush<'a>(chunk: &mut Vec<&'a str>, out: &mut Vec<Block<'a>>) -> Result<(), MarkdownError> {
    if chunk.is_empty() {
        return Ok(());
    }
    let lines = std::mem::take(chunk);
    match list_item(lines[0]) {
        Some((kind, _, _)) => {
            if let Some(Block::List(prev, _)) = out.last()
                && *prev == kind
            {
                return unsupported("daftar longgar");
            }
            for l in &lines {
                match list_item(l) {
                    Some((k, _, item)) if k == kind => {
                        if list_item(item).is_some() || is_rule_like(item) {
                            return unsupported("butir daftar bertingkat");
                        }
                    }
                    _ => return unsupported("baris lanjutan daftar"),
                }
            }
            out.push(Block::List(kind, lines));
        }
        None => out.push(Block::Para(lines)),
    }
    Ok(())
}

/// `_run_block_gamut` (1220-1248) atas subset: judul ATX lebih dulu (selalu blok sendiri), lalu potongan antarbaris
/// kosong menjadi daftar (bila baris pertamanya butir daftar) atau paragraf.
fn blocks(text: &str) -> Result<Vec<Block<'_>>, MarkdownError> {
    let mut out: Vec<Block<'_>> = Vec::new();
    let mut chunk: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        // `_ws_only_line_re`: baris spasi/tab saja dikosongkan.
        if line.trim_matches([' ', '\t']).is_empty() {
            flush(&mut chunk, &mut out)?;
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return unsupported("indentasi");
        }
        if line.contains("                                                 ") {
            return unsupported("spasi beruntun");
        }
        if is_rule_like(line) {
            return unsupported("hr atau setext");
        }
        if starts_with_unicode_digit(line) {
            return unsupported("digit non-ASCII di awal baris");
        }
        if let Some((n, t)) = atx_header(line)? {
            if chunk.first().is_some_and(|l| list_item(l).is_some()) {
                return unsupported("judul sesudah butir daftar");
            }
            flush(&mut chunk, &mut out)?;
            out.push(Block::Header(n, t));
            continue;
        }
        chunk.push(line);
    }
    flush(&mut chunk, &mut out)?;
    Ok(out)
}

/// `_encode_amps_and_angles` (2212-2226) untuk teks tanpa `<`/`>` mentah: `&` yang tidak diikuti
/// `#?[xX]?(?:[0-9a-fA-F]+|\w+);` menjadi `&amp;`.
fn encode_amps(text: &str) -> String {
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
    fn di_luar_subset() {
        for t in [
            "<p>x</p>",
            "> kutip",
            "    kode",
            "[a](b)",
            "a | b",
            "judul\n===",
            "---",
            "- a\nlanjut",
            "- a\n\n- b",
            "##",
            "# café",
            "``a``",
            "`a",
            "\\*",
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
