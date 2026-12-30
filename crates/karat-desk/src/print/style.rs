//! `www/printview.py:get_print_style`, `get_page_margin`, `get_page_size_mm`, `get_preview_page_css`, and
//! `utils/print_format_generator.py:page_size_mm`.
//!
//! For prints, user-made css is only parsed in the render process ([`super::job::PrintJob`], K-M6-96). `boot` also
//! uses [`print_style`], but without a Print Format, so no css is parsed there.

use super::css::{self, Prop};
use super::settings::Settings;
use karat_core::json::py_float_repr;
use karat_core::{Ctx, Document, FrappeResult, Value, wire_struct};
use karat_doc::{num, pyval};
use minijinja::context;
use minijinja::value::Serde;
use regex::Regex;
use serde_json::{Map, Value as Json};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

const DEFAULT_FONT: &str = "
\t\"InterVariable\", \"Inter\", \"-apple-system\", \"BlinkMacSystemFont\",
\t\t\"Segoe UI\", \"Roboto\", \"Oxygen\", \"Ubuntu\", \"Cantarell\", \"Fira Sans\", \"Droid Sans\",
\t\t\"Helvetica Neue\", sans-serif;
\t";

const SIDES: [&str; 4] = ["margin-top", "margin-right", "margin-bottom", "margin-left"];

/// `utils/pdf_generator/browser.py:PageSize.page_sizes`, millimeters.
const PAGE_SIZES: [(&str, i64, i64); 50] = [
    ("A10", 26, 37),
    ("A1", 594, 841),
    ("A0", 841, 1189),
    ("A3", 297, 420),
    ("A2", 420, 594),
    ("A5", 148, 210),
    ("A4", 210, 297),
    ("A7", 74, 105),
    ("A6", 105, 148),
    ("A9", 37, 52),
    ("A8", 52, 74),
    ("B10", 31, 44),
    ("B1+", 720, 1020),
    ("B4", 250, 353),
    ("B5", 176, 250),
    ("B6", 125, 176),
    ("B7", 88, 125),
    ("B0", 1000, 1414),
    ("B1", 707, 1000),
    ("B2", 500, 707),
    ("B3", 353, 500),
    ("B2+", 520, 720),
    ("B8", 62, 88),
    ("B9", 44, 62),
    ("C10", 28, 40),
    ("C9", 40, 57),
    ("C8", 57, 81),
    ("C3", 324, 458),
    ("C2", 458, 648),
    ("C1", 648, 917),
    ("C0", 917, 1297),
    ("C7", 81, 114),
    ("C6", 114, 162),
    ("C5", 162, 229),
    ("C4", 229, 324),
    ("Legal", 216, 356),
    ("Junior Legal", 127, 203),
    ("Letter", 216, 279),
    ("Tabloid", 279, 432),
    ("Ledger", 432, 279),
    ("ANSI C", 432, 559),
    ("ANSI A (letter)", 216, 279),
    ("ANSI B (ledger & tabloid)", 279, 432),
    ("ANSI E", 864, 1118),
    ("ANSI D", 559, 864),
    ("C5E", 163, 229),
    ("Comm10E", 105, 241),
    ("DLE", 110, 220),
    ("Executive", 191, 254),
    ("Folio", 210, 330),
];

/// `RECEIPT_WIDTHS` `utils/pdf_generator/browser.py`.
const RECEIPTS: [(&str, i64); 2] = [("Receipt 80 mm", 80), ("Receipt 58 mm", 58)];

/// A size in millimeters; Python `int` and `float` print differently (`210mm`, `80.0mm`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mm {
    Int(i64),
    Float(f64),
}

impl Mm {
    fn value(self) -> f64 {
        match self {
            Mm::Int(i) => i as f64,
            Mm::Float(f) => f,
        }
    }
}

impl std::fmt::Display for Mm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mm::Int(i) => write!(f, "{i}"),
            Mm::Float(x) => f.write_str(&py_float_repr(*x)),
        }
    }
}

type Size = (Mm, Mm);

/// The Print Format fields read when the style and page size are chosen.
#[derive(Debug, Clone, Default)]
pub(super) struct FormatStyle {
    pub css: String,
    pub font: String,
    pub paper_size: String,
    /// `pdf_generator or resolve_pdf_generator()` is `chrome` or `PlutoPrint`.
    pub html_pdf: bool,
}

wire_struct!(FormatStyle {
    css,
    font,
    paper_size,
    html_pdf
});

/// The Print Style in use and its Print Format.
pub(super) struct Style {
    pub name: String,
    /// The css of that Print Style.
    pub css: String,
    pub format: Option<FormatStyle>,
}

wire_struct!(Style { name, css, format });

impl Style {
    /// Empty `name`: `print_style` of Print Settings.
    pub(super) async fn load(
        ctx: &mut Ctx,
        settings: &Settings,
        name: Option<&str>,
        format: Option<FormatStyle>,
    ) -> FrappeResult<Self> {
        let name = match name.filter(|s| !s.is_empty()) {
            Some(s) => s.to_owned(),
            None => super::text(&settings.saved, "print_style"),
        };
        let mut css = String::new();
        if !name.is_empty() {
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `css` FROM `tabPrint Style` WHERE `name` = ? AND `disabled` = 0 LIMIT 1",
                &[Value::from(name.as_str())],
            )
            .await?;
            if let Some(found) = rows.first().and_then(|r| r.get("css")) {
                css = pyval::cstr(found);
            }
        }
        Ok(Self { name, css, format })
    }
}

/// `PAGE_LENGTH`: a number and its unit.
fn page_length(value: &str) -> Option<(f64, &str)> {
    static LENGTH: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"^([+-]?(?:[0-9]*\.)?[0-9]+)(px|mm|cm|in)$").ok());
    let found = LENGTH.as_ref()?.captures(value)?;
    let number = found.get(1)?.as_str().parse().ok()?;
    Some((number, found.get(2)?.as_str()))
}

fn is_margin(value: &str) -> bool {
    let value = value.trim();
    value == "0" || page_length(value).is_some()
}

fn known_size(name: &str) -> Option<(i64, i64)> {
    PAGE_SIZES
        .iter()
        .find(|(n, ..)| *n == name)
        .map(|&(_, w, h)| (w, h))
}

/// `page_size_mm(settings)`.
fn page_size_mm(size: &str, custom: impl Fn(&str) -> f64) -> Size {
    if size == "Custom" {
        let side = |key: &str, default: i64| match custom(key) {
            0.0 => Mm::Int(default),
            v => Mm::Float(v),
        };
        return (side("pdf_page_width", 210), side("pdf_page_height", 297));
    }
    let (w, h) = known_size(size).unwrap_or((210, 297));
    (Mm::Int(w), Mm::Int(h))
}

/// `settings | overrides` for one key.
fn setting(settings: &Document, overrides: &Map<String, Json>, key: &str) -> Value {
    match overrides.get(key) {
        Some(v) => pyval::from_json(v),
        None => settings.get(key).cloned().unwrap_or(Value::Null),
    }
}

/// `get_page_size_mm(overrides)`.
fn page_size(settings: &Document, overrides: &Map<String, Json>) -> Size {
    let name = pyval::cstr(&setting(settings, overrides, "pdf_page_size"));
    let (mut w, mut h) = page_size_mm(&name, |key| num::flt(&setting(settings, overrides, key)));
    if name != "Custom" && w.value() > h.value() {
        (w, h) = (h, w);
    }
    let orientation = setting(settings, overrides, "page_orientation");
    if pyval::as_str(&orientation) == Some("Landscape") {
        (w, h) = (h, w);
    }
    (w, h)
}

/// `overrides.get("pdf_page_size") or overrides.get("page_orientation") == "Landscape"`.
fn overrides_size(overrides: &Map<String, Json>) -> bool {
    let text = |k: &str| overrides.get(k).and_then(Json::as_str).unwrap_or_default();
    !text("pdf_page_size").is_empty() || text("page_orientation") == "Landscape"
}

/// `get_page_rule_margins(css)`.
fn page_rule_margins(css: &str) -> BTreeMap<String, String> {
    let mut margins = BTreeMap::new();
    let mut important = HashSet::new();
    for Prop {
        name,
        value,
        parts,
        important: priority,
    } in css::page_rule_properties(css)
    {
        let updates: Vec<(&str, &str)> = if name == "margin" {
            let at = |i: usize| parts.get(i).map(String::as_str);
            let top = at(0).unwrap_or_default();
            let right = at(1).unwrap_or(top);
            let sides = [top, right, at(2).unwrap_or(top), at(3).unwrap_or(right)];
            SIDES.into_iter().zip(sides).collect()
        } else {
            SIDES
                .into_iter()
                .filter(|s| *s == name)
                .map(|s| (s, value.as_str()))
                .collect()
        };
        for (side, value) in updates {
            if is_margin(value) && (priority || !important.contains(side)) {
                margins.insert(side.to_owned(), value.to_owned());
                if priority {
                    important.insert(side);
                }
            }
        }
    }
    margins
}

/// `parse_page_size(value)`: `None` if any part is unknown.
fn parse_page_size(value: &str) -> Option<BTreeMap<String, String>> {
    let value = value.to_lowercase();
    let parts: Vec<&str> = value.split_whitespace().collect();
    if parts == ["auto"] {
        return Some(BTreeMap::new());
    }
    let pair = |w: String, h: String| [("page-width".to_owned(), w), ("page-height".to_owned(), h)];
    if let (Some(first), Some(last), 1..=2) = (parts.first(), parts.last(), parts.len())
        && parts.iter().all(|p| page_length(p).is_some())
    {
        return Some(pair((*first).to_owned(), (*last).to_owned()).into());
    }
    let mut size = BTreeMap::new();
    for part in parts {
        let known = PAGE_SIZES.iter().find(|(n, ..)| n.to_lowercase() == part);
        match known {
            _ if matches!(part, "portrait" | "landscape") && !size.contains_key("orientation") => {
                size.insert("orientation".to_owned(), part.to_owned());
            }
            Some(&(_, w, h)) if !size.contains_key("page-width") => {
                size.extend(pair(format!("{}mm", w.min(h)), format!("{}mm", w.max(h))));
            }
            _ => return None,
        }
    }
    (!size.is_empty()).then_some(size)
}

/// `get_page_rule_size(css)`.
fn page_rule_size(css: &str) -> BTreeMap<String, String> {
    let mut size = BTreeMap::new();
    let mut important = false;
    for prop in css::page_rule_properties(css) {
        if prop.name != "size" || (important && !prop.important) {
            continue;
        }
        if let Some(value) = parse_page_size(&prop.value) {
            size = value;
            important = important || prop.important;
        }
    }
    size
}

/// `get_page_margin(print_format, page_options)`.
fn page_margin(format: Option<&FormatStyle>, options: &BTreeMap<String, String>) -> String {
    let rules = match format {
        Some(f) if f.html_pdf => page_rule_margins(&f.css),
        _ => BTreeMap::new(),
    };
    let side = |s: &str| match format {
        Some(_) => options.get(s).or_else(|| rules.get(s)).cloned(),
        None => None,
    };
    SIDES
        .map(|s| side(s).unwrap_or_else(|| "15mm".to_owned()))
        .join(" ")
}

/// `convert_uom(value, unit, "mm", only_number=True)`.
fn to_mm((value, unit): (f64, &str)) -> Mm {
    const PX_PER_MM: f64 = 3.779_527_559_1;
    let px = match unit {
        "mm" => PX_PER_MM,
        "cm" => 37.795_275_591,
        "in" => 96.0,
        _ => 1.0,
    };
    Mm::Float(num::py_round(value * (px / PX_PER_MM), 3))
}

/// The content of all `<style>` in the format css, the print style, and the page. HTML without `<style>` is not
/// parsed.
fn stylesheet(css: &str, print_style: &str, html: &str) -> FrappeResult<String> {
    let has_style = html
        .as_bytes()
        .windows(6)
        .any(|w| w.eq_ignore_ascii_case(b"<style"));
    let html = if has_style { html } else { "" };
    let page = format!("<style>{css}</style><style>{print_style}</style>{html}");
    Ok(karat_core::html::soup::style_texts(&page)?.concat())
}

/// The size and margins for [`preview_context`] from the format css and the content of all `<style>` in the page
/// ([`stylesheet`]).
fn preview_page(
    settings: &Document,
    format: Option<&FormatStyle>,
    overrides: &Map<String, Json>,
    stylesheet: &str,
) -> (Mm, Mm, String) {
    let mut options: BTreeMap<String, String> = css::print_format_styles(stylesheet)
        .into_iter()
        .filter(|p| match p.name.as_str() {
            "page-size" | "orientation" => true,
            "page-width" | "page-height" => page_length(p.value.trim()).is_some(),
            name => SIDES.contains(&name) && is_margin(&p.value),
        })
        .map(|p| (p.name, p.value))
        .collect();
    let set = |o: &BTreeMap<String, String>, k: &str| o.get(k).is_some_and(|v| !v.is_empty());
    let html_pdf = format.filter(|f| f.html_pdf);
    let mut paper = html_pdf.map(|f| f.paper_size.as_str()).unwrap_or_default();
    if ["page-size", "page-width", "page-height"]
        .iter()
        .any(|k| set(&options, k))
    {
        paper = "";
    } else if let Some(f) = html_pdf.filter(|_| paper.is_empty()) {
        let mut rule = page_rule_size(&f.css);
        rule.append(&mut options);
        options = rule;
    }
    let length = |k: &str| options.get(k).and_then(|v| page_length(v)).map(to_mm);
    let custom = |key: &str| num::flt(&settings.get(key).cloned().unwrap_or(Value::Null));
    let receipt = RECEIPTS.iter().find(|(n, _)| *n == paper);
    let (mut w, mut h) = if overrides_size(overrides) {
        page_size(settings, overrides)
    } else if let Some((_, width)) = receipt {
        (Mm::Float(*width as f64), Mm::Int(0))
    } else if !paper.is_empty() {
        page_size_mm(paper, |_| 0.0)
    } else if let (Some(w), Some(h)) = (length("page-width"), length("page-height")) {
        (w, h)
    } else if set(&options, "page-size") {
        page_size_mm(&options["page-size"], custom)
    } else {
        page_size(settings, overrides)
    };
    let landscape = options
        .get("orientation")
        .is_some_and(|o| o.to_lowercase() == "landscape");
    if landscape && w.value() < h.value() {
        (w, h) = (h, w);
    }
    (w, h, page_margin(format, &options))
}

/// The context of `templates/print_formats/preview_page.css` (`get_preview_page_css(print_format, overrides,
/// html)`); `print_style` = the result of [`print_style`].
pub(super) fn preview_context(
    settings: &Settings,
    format: Option<&FormatStyle>,
    print_style: &str,
    html: &str,
) -> FrappeResult<minijinja::Value> {
    let css = format.map_or("", |f| f.css.as_str());
    let sheet = stylesheet(css, print_style, html)?;
    let Settings { saved, overrides } = settings;
    let (w, h, margin) = preview_page(saved, format, overrides, &sheet);
    Ok(
        context! { page_width => w.to_string(), page_height => h.to_string(), page_margin => margin },
    )
}

/// `get_font(print_settings, print_format, for_legacy)`.
fn font(settings: &Document, format: Option<&FormatStyle>, for_legacy: bool) -> String {
    let own = format.map(|f| f.font.clone()).unwrap_or_default();
    let site = settings.get("font").map(pyval::cstr).unwrap_or_default();
    match [own, site]
        .into_iter()
        .find(|f| !f.is_empty() && f != "Default")
    {
        Some(f) if !for_legacy => format!("{f}, sans-serif"),
        _ => DEFAULT_FONT.to_owned(),
    }
}

/// `get_print_style(style, print_format, for_legacy, overrides)`. `render`: `templates/styles/standard.css` with
/// that context.
pub(super) fn print_style<E>(
    settings: &Settings,
    style: &Style,
    for_legacy: bool,
    render: impl FnOnce(minijinja::Value) -> Result<String, E>,
) -> Result<String, E> {
    let Settings { saved, overrides } = settings;
    let format = style.format.as_ref();
    let all: Map<String, Json> = saved
        .fields
        .iter()
        .map(|(k, v)| (k.clone(), v.to_json()))
        .collect();
    let mut css = render(context! {
        print_settings => minijinja::Value::from(Serde(&all)),
        print_style => &style.name,
        font => font(saved, format, for_legacy),
        page_margin => page_margin(format, &BTreeMap::new()),
    })?;
    if !style.css.is_empty() {
        css.push('\n');
        css.push_str(&style.css);
    }
    let font = overrides
        .get("print_font")
        .and_then(Json::as_str)
        .unwrap_or_default();
    if !font.is_empty() {
        css.push_str(&format!(
            "\n@import url(\"https://fonts.googleapis.com/css?family={}:400,500,600,700\");\n.print-format, .print-format :is(div, span, td, th, h1, h2, h3, h4) {{ font-family: {font}, sans-serif; }}",
            font.replace(' ', "+")
        ));
    }
    let font_size = saved.get("font_size").map_or(0.0, num::flt);
    if font_size != 0.0 {
        css.push_str(&format!(
            "\n.print-format {{ font-size: {}pt; }}",
            py_float_repr(font_size)
        ));
    }
    css = imports_first(&css);
    if let Some(f) = format.filter(|f| !f.css.is_empty()) {
        css.push_str("\n\n");
        css.push_str(&f.css);
    }
    if overrides_size(overrides) {
        let (w, h) = page_size(saved, overrides);
        css.push_str(&format!(
            "\n.print-format {{ page-size: Custom; page-width: {w}mm; page-height: {h}mm; }}\n@page {{ size: {w}mm {h}mm; }}"
        ));
    }
    Ok(css)
}

/// `@import url(...)` is moved to the start in one pass. Upstream's order for more than one import is not fixed (a
/// Python `set`); here the last one to appear comes first.
fn imports_first(css: &str) -> String {
    static IMPORT: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"@import url\([^)]+\);?").ok());
    let Some(import) = IMPORT.as_ref() else {
        return css.to_owned();
    };
    let (mut seen, mut found) = (HashSet::new(), Vec::new());
    let (mut rest, mut end) = (String::with_capacity(css.len()), 0);
    for m in import.find_iter(css) {
        rest.push_str(&css[end..m.start()]);
        end = m.end();
        if seen.insert(m.as_str()) {
            found.push(m.as_str());
        }
    }
    rest.push_str(&css[end..]);
    found.reverse();
    found.concat() + &rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `page`: css, the results of `get_page_rule_margins` and `get_page_rule_size`, and (width, height, margin) of
    /// `get_preview_page_css` per generator. The first 67 cases were recorded with size A4, the rest with Custom
    /// 100x150.
    const CORPUS: &str = include_str!("../../tests/data/print_css.json");

    fn settings(custom: bool) -> Document {
        let mut s = Document::new("Print Settings");
        s.set("pdf_page_size", if custom { "Custom" } else { "A4" });
        s.set("pdf_page_width", Value::Float(100.0));
        s.set("pdf_page_height", Value::Float(150.0));
        s
    }

    #[test]
    fn page_corpus() {
        let corpus: Json = serde_json::from_str(CORPUS).unwrap();
        for (i, case) in corpus["page"].as_array().unwrap().iter().enumerate() {
            let css = case["css"].as_str().unwrap();
            assert_eq!(json!(page_rule_margins(css)), case["margins"], "{css:?}");
            assert_eq!(json!(page_rule_size(css)), case["size"], "{css:?}");
            for (key, html_pdf, paper) in [
                ("chrome", true, ""),
                ("wkhtmltopdf", false, ""),
                ("chrome_a5", true, "A5"),
            ] {
                let Some(expected) = case.get(key) else {
                    continue;
                };
                let format = FormatStyle {
                    css: css.to_owned(),
                    paper_size: paper.to_owned(),
                    html_pdf,
                    ..FormatStyle::default()
                };
                let (w, h, margin) =
                    preview_page(&settings(i >= 67), Some(&format), &Map::new(), css);
                let got = json!([w.to_string(), h.to_string(), margin]);
                assert_eq!(&got, expected, "{key} {css:?}");
            }
        }
    }

    #[test]
    fn size_from_client_settings() {
        let custom = |w: f64, h: f64| json!({ "pdf_page_size": "Custom", "pdf_page_width": w, "pdf_page_height": h });
        for (overrides, w, h, tail) in [
            (json!({}), "210", "297", false),
            (json!({ "pdf_page_size": "A5" }), "148", "210", true),
            (
                json!({ "page_orientation": "Landscape" }),
                "297",
                "210",
                true,
            ),
            (
                json!({ "pdf_page_size": "Letter", "page_orientation": "Landscape" }),
                "279",
                "216",
                true,
            ),
            (custom(80.0, 0.0), "80.0", "297", true),
            (custom(200.0, 100.0), "200.0", "100.0", true),
            (json!({ "pdf_page_width": 10.0 }), "210", "297", false),
            (json!({ "pdf_page_size": "C5E" }), "163", "229", true),
            (json!({ "page_orientation": "" }), "210", "297", false),
        ] {
            let map = overrides.as_object().unwrap();
            let mut saved = settings(false);
            saved.set("pdf_page_width", Value::Float(0.0));
            saved.set("pdf_page_height", Value::Float(0.0));
            let (got_w, got_h, _) = preview_page(&saved, None, map, "");
            assert_eq!(
                (got_w.to_string(), got_h.to_string()),
                (w.to_owned(), h.to_owned()),
                "{overrides}"
            );
            assert_eq!(overrides_size(map), tail, "{overrides}");
        }
    }

    #[test]
    fn css_import_moved_to_start() {
        assert_eq!(
            imports_first("a{}@import url(\"x\");b{}@import url(\"x\");"),
            "@import url(\"x\");a{}b{}"
        );
        assert_eq!(imports_first("a{}"), "a{}");
        assert_eq!(
            imports_first("@import url(x);a{}@import url(y)"),
            "@import url(y)@import url(x);a{}"
        );
        // The cost is proportional to the text length.
        let started = std::time::Instant::now();
        let css: String = (0..100_000)
            .map(|i| format!("@import url({i});a{{}}"))
            .collect();
        assert_eq!(imports_first(&css).len(), css.len());
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }
}
