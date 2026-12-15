//! Sanitasi dan utilitas HTML (M3-D8): port `frappe/utils/html_utils.py` (`clean_html`, `clean_email_html`,
//! `has_html_tags`, `sanitize_html`, `sanitize_svg`, `is_json`, `unescape_html`) dan
//! `frappe/utils/data.py:strip_html`.
//!
//! Upstream memanggil `nh3.clean`. nh3 0.3.7 di oracle adalah pembungkus PyO3 untuk ammonia 4.1.4 dan html5ever
//! 0.39.0 (SBOM wheel nh3). Karat memakai ammonia 4.1.9 dengan html5ever, markup5ever, cssparser, dan tendril versi
//! yang sama dengan SBOM; 4.1.9 dipilih karena advisory RUSTSEC pada 4.1.4 (DEV-27, ADR 0005 diterima (B)). Corpus
//! golden `tests/data/html.oracle.json` (`tests/html_oracle.rs`) membuktikan keluaran identik kecuali kasus yang
//! terdaftar di DEV-27. Pemetaan argumen `nh3.clean` ke `ammonia::Builder` (nh3 `src/lib.rs`,
//! docs/m3/validation.md 2.6):
//!
//! - `tags` → [`ammonia::Builder::tags`] (mengganti 75 tag bawaan ammonia);
//! - `clean_content_tags` → [`ammonia::Builder::clean_content_tags`], `None` = bawaan ammonia `{script, style}`;
//! - `attributes["*"]` → [`ammonia::Builder::generic_attributes`]; key lain → [`ammonia::Builder::tag_attributes`],
//!   yang **mengganti** atribut per tag bawaan ammonia (`a href`, `td colspan`, ...) bila `attributes` diberikan;
//!   tanpa `attributes` (`clean_html`) bawaan ammonia tetap berlaku;
//! - `generic_attribute_prefixes`, `strip_comments`, `url_schemes`, `filter_style_properties` langsung;
//! - `link_rel` bawaan nh3 `"noopener noreferrer"`.
//!
//! Allowlist (`allowlist.rs`) dan tabel entitas (`entities.tsv`) dibangkitkan dari interpreter oracle oleh
//! `tests/gen_html_oracle.py emit`.

pub mod allowlist;
mod json_py;
pub mod soup;
mod unescape;

pub use json_py::{
    JsonCheck, JsonContainer, JsonRecursionError, PY_JSON_MAX_DEPTH, check_json_py, is_json_py,
};
pub use unescape::{entity_count, invalid_charrefs, is_invalid_codepoint, unescape_html};

use ammonia::Builder;
use regex::Regex;
use serde_json::{Map, Value as Json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// `nh3.clean(link_rel=...)` bawaan.
const LINK_REL: &str = "noopener noreferrer";

/// `REMOVE_CONTENT_TAGS = {"script", "style"}` (`html_utils.py`), sama dengan bawaan ammonia.
const REMOVE_CONTENT_TAGS: &[&str] = &["script", "style"];

/// Tag `clean_html` (`html_utils.py:clean_html`).
pub const CLEAN_HTML_TAGS: &[&str] = &[
    "div", "p", "br", "ul", "ol", "li", "strong", "b", "em", "i", "u", "table", "thead", "tbody",
    "td", "tr", "a",
];

/// Tag `clean_email_html`.
pub const EMAIL_TAGS: &[&str] = &[
    "div", "p", "br", "ul", "ol", "li", "strong", "b", "em", "i", "u", "a", "table", "thead",
    "tbody", "td", "tr", "th", "pre", "code", "h1", "h2", "h3", "h4", "h5", "h6", "button", "img",
];

/// `attributes={"*": {...}}` `clean_email_html`.
pub const EMAIL_ATTRIBUTES: &[&str] =
    &["border", "colspan", "rowspan", "src", "href", "style", "id"];

/// `allowed_css_properties` `clean_email_html`.
pub const EMAIL_STYLES: &[&str] = &[
    "color",
    "border-color",
    "width",
    "height",
    "max-width",
    "background-color",
    "border-collapse",
    "border-radius",
    "border",
    "border-top",
    "border-bottom",
    "border-left",
    "border-right",
    "margin",
    "margin-top",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "padding",
    "padding-top",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "font-size",
    "font-weight",
    "font-family",
    "text-decoration",
    "line-height",
    "text-align",
    "vertical-align",
    "display",
];

/// Tag yang dikeluarkan Comment (`core/doctype/comment/comment.py:Comment.validate`).
pub const COMMENT_DISALLOWED_TAGS: &[&str] = &["form", "input", "button"];

fn set(items: &[&'static str]) -> HashSet<&'static str> {
    items.iter().copied().collect()
}

/// Tag `sanitize_html`: `acceptable_elements ∪ svg_elements ∪ mathml_elements ∪ {html, head, meta, link, body,
/// o:p}`.
fn sanitize_tags() -> HashSet<&'static str> {
    let mut tags = set(allowlist::ACCEPTABLE_ELEMENTS);
    tags.extend(allowlist::SVG_ELEMENTS);
    tags.extend(allowlist::MATHML_ELEMENTS);
    tags.extend(allowlist::EXTRA_TAGS);
    tags
}

/// `nh3.ALLOWED_URL_SCHEMES` ditambah skema lain.
fn url_schemes(extra: &[&'static str]) -> HashSet<&'static str> {
    let mut schemes = set(allowlist::URL_SCHEMES);
    schemes.extend(extra);
    schemes
}

/// `nh3.clean` di `sanitize_html` dengan himpunan tag tertentu (`disallowed_tags` hanya mengubah tag).
fn sanitize_builder<'a>(tags: HashSet<&'a str>) -> Builder<'a> {
    let mut b = Builder::default();
    b.tags(tags)
        .clean_content_tags(set(REMOVE_CONTENT_TAGS))
        .generic_attributes(set(allowlist::ACCEPTABLE_ATTRIBUTES))
        .tag_attributes(HashMap::from([("svg", set(allowlist::SVG_ATTRIBUTES))]))
        .generic_attribute_prefixes(set(&["data-"]))
        .strip_comments(false)
        .link_rel(Some(LINK_REL))
        .filter_style_properties(set(allowlist::STYLES))
        .url_schemes(url_schemes(&["cid"]));
    b
}

static SANITIZE: LazyLock<Builder<'static>> = LazyLock::new(|| sanitize_builder(sanitize_tags()));

/// `sanitize_html(..., always_sanitize=True, disallowed_tags=["form", "input", "button"])` (Comment).
static SANITIZE_COMMENT: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut tags = sanitize_tags();
    for t in COMMENT_DISALLOWED_TAGS {
        tags.remove(t);
    }
    sanitize_builder(tags)
});

/// `sanitize_html(..., disallowed_tags="*")` (User): tanpa tag sama sekali.
static SANITIZE_NO_TAGS: LazyLock<Builder<'static>> =
    LazyLock::new(|| sanitize_builder(HashSet::new()));

static CLEAN: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut b = Builder::default();
    b.tags(set(CLEAN_HTML_TAGS))
        .clean_content_tags(set(REMOVE_CONTENT_TAGS))
        .strip_comments(true)
        .link_rel(Some(LINK_REL));
    b
});

static CLEAN_EMAIL: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut b = Builder::default();
    b.tags(set(EMAIL_TAGS))
        .generic_attributes(set(EMAIL_ATTRIBUTES))
        .tag_attributes(HashMap::new())
        .clean_content_tags(set(REMOVE_CONTENT_TAGS))
        .filter_style_properties(set(EMAIL_STYLES))
        .strip_comments(true)
        .link_rel(Some(LINK_REL))
        .url_schemes(url_schemes(&["cid", "data"]));
    b
});

static SANITIZE_SVG: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut b = Builder::default();
    b.tags(set(allowlist::SVG_ELEMENTS))
        .generic_attributes(set(allowlist::SVG_ATTRIBUTES))
        .tag_attributes(HashMap::new())
        .strip_comments(true)
        .link_rel(Some(LINK_REL));
    b
});

/// `HTML_TAG_PATTERN = re.compile(r"<[a-zA-Z][^>]*>")` (`html_utils.py:has_html_tags`): ada `<` diikuti huruf ASCII
/// dengan `>` di suatu tempat setelahnya. Linear (nilai `form_dict` Guest bisa sebesar body): cukup dibandingkan
/// dengan posisi `>` terakhir.
pub fn has_html_tags(s: &str) -> bool {
    let b = s.as_bytes();
    let Some(last_gt) = b.iter().rposition(|&c| c == b'>') else {
        return false;
    };
    b[..last_gt]
        .windows(2)
        .any(|w| w[0] == b'<' && w[1].is_ascii_alphabetic())
}

/// `_striptags_re = re.compile(r"(<!--.*?-->|<[^>]*>)")` (`utils/data.py`). `.` tidak cocok dengan `\n` di Python
/// `re` maupun crate `regex`, dan keduanya memilih alternatif paling kiri lebih dulu.
static STRIPTAGS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(<!--.*?-->|<[^>]*>)").ok());

/// `frappe/utils/data.py:strip_html(text)`: buang semua `<...>` dan komentar satu baris.
pub fn strip_html(text: &str) -> String {
    match STRIPTAGS.as_ref() {
        Some(re) => re.replace_all(text, "").into_owned(),
        None => text.to_owned(),
    }
}

/// `html_utils.py:clean_html(html)`: dipanggil `msgprint` untuk setiap pesan (`utils/messages.py`). Tanpa jalan
/// pintas: `a & b` → `a &amp; b`, `\r\n` → `\n`, `<script>` dibuang beserta isinya, tag di luar daftar dibuang tanpa
/// isinya, komentar dibuang.
pub fn clean_html(html: &str) -> String {
    CLEAN.clean(html).to_string()
}

/// `html_utils.py:clean_email_html(html)`.
pub fn clean_email_html(html: &str) -> String {
    CLEAN_EMAIL.clean(html).to_string()
}

/// `html_utils.py:sanitize_svg(svg)`: hanya elemen dan atribut SVG.
pub fn sanitize_svg(svg: &str) -> String {
    SANITIZE_SVG.clean(svg).to_string()
}

/// Argumen `disallowed_tags` `sanitize_html`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisallowedTags<'a> {
    /// `disallowed_tags="*"`: semua tag dibuang (`core/doctype/user/user.py`).
    All,
    /// Daftar tag yang dikeluarkan dari allowlist (mis. [`COMMENT_DISALLOWED_TAGS`]).
    Tags(&'a [&'a str]),
}

/// Argumen opsional `sanitize_html(html, linkify=False, always_sanitize=False, disallowed_tags=None)`. `linkify`
/// tidak berefek sejak upstream memakai nh3, jadi tidak diwakili.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SanitizeOpts<'a> {
    pub always_sanitize: bool,
    pub disallowed_tags: Option<DisallowedTags<'a>>,
}

/// `html_utils.py:sanitize_html(html)` dengan argumen bawaan: teks yang diterima `json.loads` atau tanpa tag
/// (`has_html_tags`) dikembalikan apa adanya.
///
/// `Err` hanya bila `is_json` melempar `RecursionError` (nesting lebih dari [`PY_JSON_MAX_DEPTH`]): upstream hanya
/// menangkap `ValueError`, jadi errornya lolos menjadi 500 (`From<JsonRecursionError> for FrappeError`).
pub fn sanitize_html(html: &str) -> Result<String, JsonRecursionError> {
    sanitize_html_with(html, SanitizeOpts::default())
}

/// `html_utils.py:sanitize_html(html, always_sanitize=..., disallowed_tags=...)`.
pub fn sanitize_html_with(
    html: &str,
    opts: SanitizeOpts<'_>,
) -> Result<String, JsonRecursionError> {
    if !opts.always_sanitize {
        match check_json_py(html) {
            JsonCheck::Valid => return Ok(html.to_owned()),
            JsonCheck::TooDeep(err) => return Err(err),
            JsonCheck::Invalid => {}
        }
        if !has_html_tags(html) {
            return Ok(html.to_owned());
        }
    }
    let out = match opts.disallowed_tags {
        // `if disallowed_tags:`: list kosong falsy.
        None | Some(DisallowedTags::Tags([])) => SANITIZE.clean(html),
        Some(DisallowedTags::All) => SANITIZE_NO_TAGS.clean(html),
        Some(DisallowedTags::Tags(remove)) if remove == COMMENT_DISALLOWED_TAGS => {
            SANITIZE_COMMENT.clean(html)
        }
        Some(DisallowedTags::Tags(remove)) => {
            let mut tags: HashSet<&str> = sanitize_tags();
            for t in remove {
                tags.remove(t);
            }
            sanitize_builder(tags).clean(html)
        }
    };
    Ok(out.to_string())
}

/// Sanitasi `form_dict` Guest (`frappe/__init__.py:is_whitelisted` 498-503, S-HTTP-11): bila sesi Guest dan method
/// tidak `xss_safe`, setiap nilai `str` diganti `sanitize_html(value)` berurutan; `RecursionError` pertama
/// menghentikan proses seperti upstream. Nilai bukan string tidak disentuh.
///
/// Disiapkan untuk integrasi S13 di `karat-http` (setelah pemeriksaan whitelist).
pub fn sanitize_guest_form_dict(
    form_dict: &mut Map<String, Json>,
) -> Result<(), JsonRecursionError> {
    for value in form_dict.values_mut() {
        if let Json::String(s) = value {
            let clean = sanitize_html(s)?;
            if clean != *s {
                *s = clean;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn has_html_tags_seperti_regex() {
        for (s, want) in [
            ("", false),
            ("a < b > c", false),
            ("<b>", true),
            ("<b", false),
            ("< b>", false),
            ("<3>", false),
            ("x<a", false),
            ("<a>", true),
            ("<Z x=1>", true),
            ("<é>", false),
            ("<<b>>", true),
            ("<b<", false),
            ("<b <i>", true),
            ("<b\n>", true),
        ] {
            assert_eq!(has_html_tags(s), want, "{s:?}");
        }
    }

    #[test]
    fn strip_html_komentar_satu_baris() {
        assert_eq!(strip_html("<p>halo</p> <!-- x -->dunia"), "halo dunia");
        // `.` tidak cocok `\n`: komentar dua baris dipotong di `>` pertama (`<[^>]*>`).
        assert_eq!(strip_html("a<!-- x\n -> y -->b"), "a y -->b");
        assert_eq!(strip_html("a<!-- x\n y -->b"), "ab");
        assert_eq!(strip_html("1 < 2"), "1 < 2");
    }

    #[test]
    fn sanitize_html_jalan_pintas() {
        // JSON valid atau tanpa tag: apa adanya.
        assert_eq!(sanitize_html(r#"["<b>x</b>"]"#).unwrap(), r#"["<b>x</b>"]"#);
        assert_eq!(sanitize_html("a < b > c").unwrap(), "a < b > c");
        assert_eq!(
            sanitize_html("<script>x</script><b>y</b>").unwrap(),
            "<b>y</b>"
        );
        let deep = format!("{}<b>x</b>", "[".repeat(PY_JSON_MAX_DEPTH + 1));
        assert_eq!(
            sanitize_html(&deep).unwrap_err().to_string(),
            "Stack overflow (used 8156 kB) while decoding a JSON array from a unicode string"
        );
        // always_sanitize melewati is_json.
        let opts = SanitizeOpts {
            always_sanitize: true,
            disallowed_tags: Some(DisallowedTags::All),
        };
        assert_eq!(
            sanitize_html_with(&deep, opts).unwrap(),
            format!("{}x", "[".repeat(PY_JSON_MAX_DEPTH + 1))
        );
        // Daftar kosong falsy; daftar lain dikeluarkan dari allowlist.
        let empty = SanitizeOpts {
            always_sanitize: false,
            disallowed_tags: Some(DisallowedTags::Tags(&[])),
        };
        assert_eq!(
            sanitize_html_with("<form>f</form>", empty).unwrap(),
            "<form>f</form>"
        );
        let custom = SanitizeOpts {
            always_sanitize: false,
            disallowed_tags: Some(DisallowedTags::Tags(&["form"])),
        };
        assert_eq!(
            sanitize_html_with("<form><b>f</b></form>", custom).unwrap(),
            "<b>f</b>"
        );
    }

    #[test]
    fn guest_form_dict() {
        let mut m = Map::new();
        m.insert("a".into(), Json::String("<script>x</script>ok".into()));
        m.insert("b".into(), Json::from(1));
        m.insert("c".into(), Json::String("1 < 2".into()));
        sanitize_guest_form_dict(&mut m).unwrap();
        assert_eq!(m["a"], "ok");
        assert_eq!(m["b"], 1);
        assert_eq!(m["c"], "1 < 2");
        m.insert(
            "d".into(),
            Json::String(format!("{}<b>", "{\"a\":".repeat(PY_JSON_MAX_DEPTH + 1))),
        );
        assert_eq!(
            sanitize_guest_form_dict(&mut m).unwrap_err().container,
            JsonContainer::Object
        );
    }

    /// SEC-2: `clean_html` dipanggil untuk pesan yang bisa memuat input Guest utuh. html5ever dan `clean_dom`
    /// ammonia tidak rekursif, jadi masukan patologis tidak membuat stack overflow. Elemen bersarang sangat dalam
    /// (`<div>` x n) kuadratik di tree builder html5ever (pencarian "in scope" di tumpukan elemen terbuka), sama
    /// dengan nh3 di oracle: 20.000 `<div>` ±17 detik di build debug. Uji ini memakai 2.000.
    #[test]
    fn clean_html_patologis() {
        let cases = [
            "<".repeat(1 << 18),
            "&".repeat(1 << 18),
            "<b".repeat(1 << 17),
            "<div>".repeat(2_000),
            "<b><i>".repeat(10_000),
            "<table>".repeat(5_000),
            format!("{}{}>", "<b".repeat(1 << 16), "/".repeat(1 << 17)),
        ];
        let started = std::time::Instant::now();
        for c in &cases {
            let out = clean_html(c);
            assert!(out.len() <= c.len() * 5);
            sanitize_html(c).unwrap();
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(60),
            "clean_html patologis butuh {:?}",
            started.elapsed()
        );
    }
}
