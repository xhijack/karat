//! HTML sanitising and utilities (M3-D8): a port of `frappe/utils/html_utils.py` (`clean_html`, `clean_email_html`,
//! `has_html_tags`, `sanitize_html`, `sanitize_svg`, `is_json`, `unescape_html`) and
//! `frappe/utils/data.py:strip_html`.
//!
//! Upstream calls `nh3.clean`. nh3 0.3.7 on the oracle is a PyO3 wrapper around ammonia 4.1.4 and html5ever 0.39.0
//! (SBOM of the nh3 wheel). Karat uses ammonia 4.1.11 with html5ever, markup5ever, cssparser, and tendril at the same
//! versions as the SBOM (DEV-27, ADR 0005 accepted (B)).
//! The golden corpus `tests/data/html.oracle.json` (`tests/html_oracle.rs`) proves that the output is identical except for
//! the cases listed in DEV-27. Mapping of the `nh3.clean` arguments to `ammonia::Builder` (nh3 `src/lib.rs`,
//! docs/m3/validation.md 2.6):
//!
//! - `tags` → [`ammonia::Builder::tags`] (replaces ammonia's 75 default tags);
//! - `clean_content_tags` → [`ammonia::Builder::clean_content_tags`], `None` = ammonia's default `{script, style}`;
//! - `attributes["*"]` → [`ammonia::Builder::generic_attributes`]; other keys → [`ammonia::Builder::tag_attributes`],
//!   which **replaces** ammonia's default attributes per tag (`a href`, `td colspan`, ...) if `attributes` is given;
//!   without `attributes` (`clean_html`) ammonia's defaults still apply;
//! - `generic_attribute_prefixes`, `strip_comments`, `url_schemes`, `filter_style_properties` directly;
//! - `link_rel`, nh3's default `"noopener noreferrer"`.
//!
//! The allowlists (`allowlist.rs`) and the entity table (`entities.tsv`) are generated from the oracle interpreter by
//! `tests/gen_html_oracle.py emit`.

pub mod allowlist;
mod guard;
mod json_py;
mod markdown;
mod plain_text;
pub mod soup;
mod turn;
mod unescape;

pub(crate) use guard::in_turn;
pub use guard::{per_request, same_request};
pub use json_py::{
    JsonCheck, JsonContainer, JsonRecursionError, PY_JSON_MAX_DEPTH, check_json_py, is_json_py,
};
pub use markdown::html_to_markdown;
pub use plain_text::{entity_prefix, html_to_plain_text, within_limits};
pub use unescape::{entity_count, invalid_charrefs, is_invalid_codepoint, unescape_html};

use crate::error::{ExcType, FrappeError};
use ammonia::Builder;
use serde_json::{Map, Value as Json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Default of `nh3.clean(link_rel=...)`.
const LINK_REL: &str = "noopener noreferrer";

/// `REMOVE_CONTENT_TAGS = {"script", "style"}` (`html_utils.py`), the same as ammonia's default.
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

/// Tags that Comment excludes (`core/doctype/comment/comment.py:Comment.validate`).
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

/// `nh3.ALLOWED_URL_SCHEMES` plus other schemes.
fn url_schemes(extra: &[&'static str]) -> HashSet<&'static str> {
    let mut schemes = set(allowlist::URL_SCHEMES);
    schemes.extend(extra);
    schemes
}

/// `nh3.clean` in `sanitize_html` with a given set of tags (`disallowed_tags` only changes the tags).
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

/// `sanitize_html(..., disallowed_tags="*")` (User): no tags at all.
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

/// `HTML_TAG_PATTERN = re.compile(r"<[a-zA-Z][^>]*>")` (`html_utils.py:has_html_tags`): there is a `<` followed by an
/// ASCII letter with a `>` somewhere after it. Linear (a `form_dict` value from a Guest can be as large as the body):
/// it is enough to compare with the position of the last `>`.
pub fn has_html_tags(s: &str) -> bool {
    let b = s.as_bytes();
    let Some(last_gt) = b.iter().rposition(|&c| c == b'>') else {
        return false;
    };
    b[..last_gt]
        .windows(2)
        .any(|w| w[0] == b'<' && w[1].is_ascii_alphabetic())
}

/// `frappe/utils/data.py:strip_html(text)`: removes every `<...>` and single-line comments.
///
/// Equal to `_striptags_re = re.compile(r"(<!--.*?-->|<[^>]*>)")` with `sub("", text)`: at every `<`, a comment closed
/// by `-->` on the same line takes precedence, otherwise up to the first `>`. Written by hand to stay linear: the next
/// position of `-->`, `\n`, and `>` is only looked up again once it has been passed, while the regex scans for it again
/// from every `<!--`.
pub fn strip_html(text: &str) -> String {
    /// First position of `pat` that is >= `from` (`usize::MAX` if there is none); `at` keeps the last result.
    fn next(at: &mut usize, text: &str, from: usize, pat: &str) -> usize {
        if *at < from {
            *at = text[from..].find(pat).map_or(usize::MAX, |p| from + p);
        }
        *at
    }
    let (mut gt, mut close, mut newline) = (0, 0, 0);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(p) = text[i..].find('<').map(|p| i + p) {
        out.push_str(&text[i..p]);
        let end = next(&mut gt, text, p + 1, ">");
        if end == usize::MAX {
            // Without a `>` after it nothing else can match.
            i = p;
            break;
        }
        i = end + 1;
        if text[p..].starts_with("<!--") {
            let end = next(&mut close, text, p + 4, "-->");
            if end < next(&mut newline, text, p + 4, "\n") {
                i = end + 3;
            }
        }
    }
    out.push_str(&text[i..]);
    out
}

/// `html_utils.py:clean_html(html)`: `msgprint` calls it for every message (`utils/messages.py`). No shortcut: `a & b`
/// → `a &amp; b`, `\r\n` → `\n`, `<script>` is removed with its content, tags outside the list are removed without
/// their content, comments are removed.
///
/// Text that [`sanitize_html`] rejects ([`SanitizeError::TooComplex`], [`SanitizeError::Busy`]) is escaped entirely
/// (DEV-82).
pub fn clean_html(html: &str) -> String {
    clean(&CLEAN, html).unwrap_or_else(|_| escape(html))
}

/// `html.escape(s)` Python (`quote=True`).
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + s.len() / 4);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            c => out.push(c),
        }
    }
    out
}

/// `html_utils.py:clean_email_html(html)`.
pub fn clean_email_html(html: &str) -> Result<String, SanitizeError> {
    clean(&CLEAN_EMAIL, html)
}

/// `html_utils.py:sanitize_svg(svg)`: only SVG elements and attributes.
pub fn sanitize_svg(svg: &str) -> Result<String, SanitizeError> {
    clean(&SANITIZE_SVG, svg)
}

/// `nh3.clean`, after its cost has been checked.
fn clean(builder: &Builder<'_>, html: &str) -> Result<String, SanitizeError> {
    guard::run(html, || builder.clean(html).to_string())
}

/// The `disallowed_tags` argument of `sanitize_html`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisallowedTags<'a> {
    /// `disallowed_tags="*"`: all tags are removed (`core/doctype/user/user.py`).
    All,
    /// List of tags taken out of the allowlist (e.g. [`COMMENT_DISALLOWED_TAGS`]).
    Tags(&'a [&'a str]),
}

/// Optional arguments of `sanitize_html(html, linkify=False, always_sanitize=False, disallowed_tags=None)`. `linkify`
/// has had no effect since upstream started using nh3, so it is not represented.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SanitizeOpts<'a> {
    pub always_sanitize: bool,
    pub disallowed_tags: Option<DisallowedTags<'a>>,
}

/// Failure of [`sanitize_html`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SanitizeError {
    /// `is_json` raises a `RecursionError` (nesting deeper than [`PY_JSON_MAX_DEPTH`]): upstream only catches
    /// `ValueError`, so the error escapes as a 500.
    #[error(transparent)]
    Json(#[from] JsonRecursionError),
    /// Over [`crate::limits::HTML_NODES`] or [`crate::limits::HTML_WORK`] (DEV-82; no upstream equivalent):
    /// `ValidationError`.
    #[error("HTML content is nested too deeply or has too many elements or attributes")]
    TooComplex,
    /// No turn was obtained for a large sanitise ([`crate::limits::HTML_NODES_IN_FLIGHT`], DEV-82): 503.
    #[error("The server is busy processing other large documents. Please try again.")]
    Busy,
}

impl From<SanitizeError> for FrappeError {
    fn from(e: SanitizeError) -> Self {
        match e {
            SanitizeError::Json(e) => e.into(),
            SanitizeError::TooComplex => {
                FrappeError::throw(ExcType::ValidationError, e.to_string())
            }
            SanitizeError::Busy => {
                FrappeError::throw(ExcType::ServiceUnavailableError, e.to_string())
            }
        }
    }
}

/// `html_utils.py:sanitize_html(html)` with default arguments: text that `json.loads` accepts or that has no tags
/// (`has_html_tags`) is returned as is.
pub fn sanitize_html(html: &str) -> Result<String, SanitizeError> {
    sanitize_html_with(html, SanitizeOpts::default())
}

/// `html_utils.py:sanitize_html(html, always_sanitize=..., disallowed_tags=...)`.
pub fn sanitize_html_with(html: &str, opts: SanitizeOpts<'_>) -> Result<String, SanitizeError> {
    if !opts.always_sanitize {
        match check_json_py(html) {
            JsonCheck::Valid => return Ok(html.to_owned()),
            JsonCheck::TooDeep(err) => return Err(err.into()),
            JsonCheck::Invalid => {}
        }
        if !has_html_tags(html) {
            return Ok(html.to_owned());
        }
    }
    match opts.disallowed_tags {
        // `if disallowed_tags:`: an empty list is falsy.
        None | Some(DisallowedTags::Tags([])) => clean(&SANITIZE, html),
        Some(DisallowedTags::All) => clean(&SANITIZE_NO_TAGS, html),
        Some(DisallowedTags::Tags(remove)) if remove == COMMENT_DISALLOWED_TAGS => {
            clean(&SANITIZE_COMMENT, html)
        }
        Some(DisallowedTags::Tags(remove)) => {
            let mut tags: HashSet<&str> = sanitize_tags();
            for t in remove {
                tags.remove(t);
            }
            clean(&sanitize_builder(tags), html)
        }
    }
}

/// Sanitising of a Guest's `form_dict` (`frappe/__init__.py:is_whitelisted` 498-503, S-HTTP-11): if the session is
/// Guest and the method is not `xss_safe`, every `str` value is replaced with `sanitize_html(value)` in order; the
/// first `RecursionError` stops the sanitising, like upstream. Values that are not strings are not touched.
///
/// Called by the `karat-http` pipeline after the whitelist check.
pub fn sanitize_guest_form_dict(form_dict: &mut Map<String, Json>) -> Result<(), SanitizeError> {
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

/// Run test `f` with a time limit: cost or turns that are no longer bounded fail with a message instead of
/// hanging the suite.
#[cfg(test)]
fn within(limit: std::time::Duration, f: impl FnOnce() + Send + 'static) {
    let (done, wait) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        f();
        let _ = done.send(());
    });
    if wait.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
        panic!("not finished within {limit:?}: the cost or the turn is not limited");
    }
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn has_html_tags_like_regex() {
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

    /// `strip_html` equals the upstream regex pattern for all short combinations of the relevant pieces.
    #[test]
    fn strip_html_matches_regex() {
        let re = regex::Regex::new(r"(<!--.*?-->|<[^>]*>)").unwrap();
        let parts = ["<", "<!--", "-->", "->", ">", "\n", "a", "é"];
        let mut texts = vec![String::new()];
        for _ in 0..5 {
            texts = texts
                .iter()
                .flat_map(|t| parts.iter().map(move |p| format!("{t}{p}")))
                .collect();
            for t in &texts {
                assert_eq!(strip_html(t), re.replace_all(t, ""), "{t:?}");
            }
        }
    }

    #[test]
    fn strip_html_single_line_comment() {
        assert_eq!(strip_html("<p>halo</p> <!-- x -->dunia"), "halo dunia");
        // `.` does not match `\n`: a two-line comment is cut at the first `>` (`<[^>]*>`).
        assert_eq!(strip_html("a<!-- x\n -> y -->b"), "a y -->b");
        assert_eq!(strip_html("a<!-- x\n y -->b"), "ab");
        assert_eq!(strip_html("1 < 2"), "1 < 2");
    }

    #[test]
    fn sanitize_html_shortcut() {
        // Valid JSON or no tags: as is.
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
        // always_sanitize skips is_json.
        let opts = SanitizeOpts {
            always_sanitize: true,
            disallowed_tags: Some(DisallowedTags::All),
        };
        assert_eq!(
            sanitize_html_with(&deep, opts).unwrap(),
            format!("{}x", "[".repeat(PY_JSON_MAX_DEPTH + 1))
        );
        // An empty list is falsy; another list is taken out of the allowlist.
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
            sanitize_guest_form_dict(&mut m).unwrap_err(),
            SanitizeError::Json(JsonRecursionError {
                container: JsonContainer::Object
            })
        );
    }

    /// SEC-2: `clean_html` is called for messages that may contain a Guest's input in full. html5ever and ammonia's
    /// `clean_dom` are not recursive, so pathological input does not cause a stack overflow. Input over
    /// [`crate::limits::HTML_WORK`] is stopped (DEV-82); the rest is sanitised as nh3 does.
    #[test]
    fn clean_html_pathological() {
        within(std::time::Duration::from_secs(20), || {
            let cases = [
                "<".repeat(1 << 18),
                "&".repeat(1 << 18),
                "<b".repeat(1 << 17),
                "<div>".repeat(1_000),
                "<div>".repeat(200_000),
                "<b><i>".repeat(10_000),
                "<table>".repeat(5_000),
                format!("{}{}>", "<b".repeat(1 << 16), "/".repeat(1 << 17)),
            ];
            for c in &cases {
                let out = clean_html(c);
                assert!(out.len() <= c.len() * 5);
                let complex = guard::too_complex(c);
                assert!(!complex || out == escape(c));
                assert_eq!(sanitize_html(c) == Err(SanitizeError::TooComplex), complex);
            }
        });
    }

    /// The deepest document that still passes the limits is sanitised on the `karat-html` thread: its tree is built,
    /// cleaned, written, and dropped without exhausting the stack (otherwise the test process aborts).
    #[test]
    fn deepest_document_fits_on_stack() {
        within(std::time::Duration::from_secs(20), || {
            use crate::limits::{HTML_NODES, PLAIN_HTML_NODES};
            for (tag, builder) in [
                ("span", &*SANITIZE),
                ("div", &*SANITIZE),
                ("b", &*SANITIZE),
                ("svg", &*SANITIZE_SVG),
            ] {
                let html = |depth: usize| {
                    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
                    let wide = "<br>".repeat(PLAIN_HTML_NODES);
                    format!("{}x{}{wide}", open.repeat(depth), close.repeat(depth))
                };
                let (mut fits, mut over) = (1, HTML_NODES);
                while over - fits > 1 {
                    let depth = usize::midpoint(fits, over);
                    if guard::too_complex(&html(depth)) {
                        over = depth;
                    } else {
                        fits = depth;
                    }
                }
                let out = clean(builder, &html(fits)).unwrap();
                assert_eq!(out.matches(&format!("<{tag}>")).count(), fits, "{tag}");
                assert!(fits > 1_000, "{tag}: {fits}");
            }
        });
    }
}
