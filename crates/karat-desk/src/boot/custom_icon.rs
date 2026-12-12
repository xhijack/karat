//! Key boot `custom_icons` (FR-DESK-6): `frappe/core/doctype/custom_icon/custom_icon.py:get_symbols` dan
//! `to_symbol` beserta `strip_namespaces`.
//!
//! Upstream mem-parse SVG dengan `xml.etree.ElementTree.fromstring` (expat) dan menulis `<symbol>` dengan
//! `ElementTree.tostring(symbol, encoding="unicode")`. Di sini parsing memakai `roxmltree` (namespace sudah
//! diresolusi, `xmlns` tidak menjadi atribut, sama dengan expat) dan pohon ElementTree dibangun ulang: komentar dan
//! processing instruction dibuang tanpa memutus teks (TreeBuilder tanpa `insert_comments`), jadi `text` elemen =
//! semua teks sebelum anak elemen pertama dan `tail` = semua teks setelahnya sampai elemen saudara berikutnya.
//! Serializer meniru `ElementTree._namespaces` dan `_serialize_xml` (Python 3.14 container oracle): deklarasi
//! `xmlns:<prefix>` hanya di akar dan urut prefix, prefix terkenal `_namespace_map` atau `ns<N>` (N = jumlah
//! namespace yang sudah tercatat), namespace `xml` tidak dideklarasikan, elemen kosong ` />`, escape teks
//! `_escape_cdata` dan atribut `_escape_attrib`. Diuji byte demi byte terhadap golden
//! `tests/data/boot-custom_icon.json` (`to_symbol` upstream di container backend oracle).
//!
//! `frappe.cache.get_value("custom_icon_symbols", ...)` tidak ditiru: daftar dihitung setiap boot segar (M4-D6: tanpa
//! cache Redis tambahan; hasil boot sendiri di-cache di hash `bootinfo`).

use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};

/// `DROPPED_ATTRIBUTES`.
const DROPPED_ATTRIBUTES: [&str; 3] = ["id", "width", "height"];

/// `ElementTree._namespace_map` (prefix terkenal).
const NAMESPACE_MAP: [(&str, &str); 7] = [
    ("http://www.w3.org/XML/1998/namespace", "xml"),
    ("http://www.w3.org/1999/xhtml", "html"),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf"),
    ("http://schemas.xmlsoap.org/wsdl/", "wsdl"),
    ("http://www.w3.org/2001/XMLSchema", "xs"),
    ("http://www.w3.org/2001/XMLSchema-instance", "xsi"),
    ("http://purl.org/dc/elements/1.1/", "dc"),
];

/// Nama atribut ElementTree: `{uri}local` bila bernamespace.
#[derive(Debug, Clone, PartialEq, Eq)]
struct QName {
    ns: Option<String>,
    local: String,
}

impl QName {
    fn plain(local: &str) -> Self {
        Self {
            ns: None,
            local: local.to_owned(),
        }
    }

    fn is_plain(&self, local: &str) -> bool {
        self.ns.is_none() && self.local == local
    }
}

/// Elemen ElementTree setelah `strip_namespaces` (tag = nama lokal).
#[derive(Debug, Clone, Default)]
struct Element {
    tag: String,
    attrib: Vec<(QName, String)>,
    text: String,
    children: Vec<Element>,
    tail: String,
}

/// Teks dan anak elemen `node` seperti TreeBuilder: komentar dan PI dilewati tanpa memutus teks.
fn content(node: roxmltree::Node<'_, '_>) -> (String, Vec<Element>) {
    let mut text = String::new();
    let mut children: Vec<Element> = Vec::new();
    for child in node.children() {
        if child.is_element() {
            children.push(element(child));
        } else if child.is_text() {
            let t = child.text().unwrap_or_default();
            match children.last_mut() {
                Some(prev) => prev.tail.push_str(t),
                None => text.push_str(t),
            }
        }
    }
    (text, children)
}

fn attributes(node: roxmltree::Node<'_, '_>) -> Vec<(QName, String)> {
    node.attributes()
        .map(|a| {
            (
                QName {
                    ns: a.namespace().map(str::to_owned),
                    local: a.name().to_owned(),
                },
                a.value().to_owned(),
            )
        })
        .collect()
}

fn element(node: roxmltree::Node<'_, '_>) -> Element {
    let (text, children) = content(node);
    Element {
        tag: node.tag_name().name().to_owned(),
        attrib: attributes(node),
        text,
        children,
        tail: String::new(),
    }
}

/// Byte ke-`i` dari `s` (0 bila lewat ujung).
fn byte_at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// Posisi tepat setelah `pat` pertama mulai `i`.
fn skip_past(s: &[u8], i: usize, pat: &[u8]) -> Option<usize> {
    s.get(i..)?
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| i + p + pat.len())
}

/// `true` bila prolog memuat `<!DOCTYPE ... [` (subset DTD internal). Prolog dipindai seperti roxmltree: spasi,
/// deklarasi XML/PI, dan komentar sebelum `<!DOCTYPE`; literal ExternalID dilewati utuh.
fn has_internal_subset(svg: &str) -> bool {
    let s = svg.as_bytes();
    let mut i = 0;
    loop {
        while matches!(byte_at(s, i), b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        let rest = s.get(i..).unwrap_or_default();
        let next = if rest.starts_with(b"<!DOCTYPE") {
            break;
        } else if rest.starts_with(b"<?") {
            skip_past(s, i, b"?>")
        } else if rest.starts_with(b"<!--") {
            skip_past(s, i, b"-->")
        } else {
            None
        };
        match next {
            Some(n) => i = n,
            None => return false,
        }
    }
    i += 9;
    loop {
        match byte_at(s, i) {
            b'[' => return true,
            q @ (b'"' | b'\'') => match skip_past(s, i + 1, &[q]) {
                Some(n) => i = n,
                None => return false,
            },
            0 | b'>' => return false,
            _ => i += 1,
        }
    }
}

/// Galat `to_symbol`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolError {
    /// SVG tidak bisa di-parse (`xml.etree.ElementTree.ParseError`).
    Parse(String),
    /// SVG dengan subset DTD internal (`<!DOCTYPE svg [ ... ]>`), STUB S-BOOT-30: deklarasi entitas, `ATTLIST`
    /// (nilai bawaan atribut), dan entitas parameter diproses expat berbeda dengan roxmltree (referensi karakter di
    /// literal entitas diperluas saat deklarasi lalu replacement text di-parse ulang; roxmltree mem-parse literal
    /// mentah sekali dan mengabaikan `ATTLIST`). Tidak tercapai lewat `CustomIcon.validate` (`sanitize_svg` membuang
    /// DOCTYPE), hanya lewat baris yang ditulis tanpa validate.
    InternalDtd,
}

impl std::fmt::Display for SymbolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "ParseError: {e}"),
            Self::InternalDtd => f.write_str("Custom Icon SVG dengan subset DTD internal"),
        }
    }
}

impl std::error::Error for SymbolError {}

/// `to_symbol(icon_name, svg)`: `<svg>` mandiri ditulis ulang sebagai `<symbol id="icon-{icon_name}">`.
pub fn to_symbol(icon_name: &str, svg: &str) -> Result<String, SymbolError> {
    // STUB S-BOOT-30: subset DTD internal ditolak sebelum parse (fail-closed), DOCTYPE tanpa subset di-parse biasa.
    if has_internal_subset(svg) {
        return Err(SymbolError::InternalDtd);
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(svg, options)
        .map_err(|e| SymbolError::Parse(e.to_string()))?;
    let root = doc.root_element();
    // `{key: value for key, value in root.attrib.items() if key not in DROPPED_ATTRIBUTES}`, lalu `set("id")` dan
    // `set("stroke", "none")` bila `stroke` tidak ada (key dict = nama tanpa namespace).
    let mut attrib: Vec<(QName, String)> = attributes(root)
        .into_iter()
        .filter(|(k, _)| !DROPPED_ATTRIBUTES.iter().any(|d| k.is_plain(d)))
        .collect();
    attrib.push((QName::plain("id"), format!("icon-{icon_name}")));
    if !attrib.iter().any(|(k, _)| k.is_plain("stroke")) {
        attrib.push((QName::plain("stroke"), "none".into()));
    }
    let (text, children) = content(root);
    let symbol = Element {
        tag: "symbol".into(),
        attrib,
        text,
        children,
        tail: String::new(),
    };
    Ok(tostring(&symbol))
}

/// `ElementTree._namespaces`: prefix per URI dalam urutan kemunculan (tag lalu atribut, urutan dokumen).
fn namespaces(root: &Element) -> Vec<(String, String)> {
    fn walk(el: &Element, out: &mut Vec<(String, String)>) {
        // Tag sudah tanpa namespace (`strip_namespaces`); hanya atribut yang bisa bernamespace.
        for (k, _) in &el.attrib {
            let Some(uri) = &k.ns else { continue };
            if out.iter().any(|(u, _)| u == uri) {
                continue;
            }
            let prefix = NAMESPACE_MAP
                .iter()
                .find(|(u, _)| u == uri)
                .map_or_else(|| format!("ns{}", out.len()), |(_, p)| (*p).to_owned());
            // `if prefix != "xml": namespaces[uri] = prefix` (xml tidak dihitung dan tidak dideklarasikan).
            if prefix != "xml" {
                out.push((uri.clone(), prefix));
            }
        }
        for c in &el.children {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

fn qname(k: &QName, namespaces: &[(String, String)]) -> String {
    match &k.ns {
        None => k.local.clone(),
        Some(uri) => {
            let prefix = namespaces
                .iter()
                .find(|(u, _)| u == uri)
                .map(|(_, p)| p.as_str())
                .or_else(|| {
                    NAMESPACE_MAP
                        .iter()
                        .find(|(u, _)| u == uri)
                        .map(|(_, p)| *p)
                })
                .unwrap_or_default();
            format!("{prefix}:{}", k.local)
        }
    }
}

/// `ElementTree._escape_cdata`.
fn escape_cdata(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `ElementTree._escape_attrib`.
fn escape_attrib(text: &str) -> String {
    escape_cdata(text)
        .replace('"', "&quot;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#09;")
}

/// `ElementTree.tostring(elem, encoding="unicode")` (`short_empty_elements=True`, tanpa deklarasi XML).
fn tostring(root: &Element) -> String {
    let ns = namespaces(root);
    let mut out = String::new();
    serialize(&mut out, root, &ns, true);
    out
}

fn serialize(out: &mut String, el: &Element, ns: &[(String, String)], is_root: bool) {
    out.push('<');
    out.push_str(&el.tag);
    if is_root {
        let mut decls: Vec<&(String, String)> = ns.iter().collect();
        decls.sort_by(|a, b| a.1.cmp(&b.1));
        for (uri, prefix) in decls {
            out.push_str(&format!(" xmlns:{prefix}=\"{}\"", escape_attrib(uri)));
        }
    }
    for (k, v) in &el.attrib {
        out.push_str(&format!(" {}=\"{}\"", qname(k, ns), escape_attrib(v)));
    }
    if el.text.is_empty() && el.children.is_empty() {
        out.push_str(" />");
    } else {
        out.push('>');
        out.push_str(&escape_cdata(&el.text));
        for c in &el.children {
            serialize(out, c, ns, false);
        }
        out.push_str("</");
        out.push_str(&el.tag);
        out.push('>');
    }
    out.push_str(&escape_cdata(&el.tail));
}

/// `get_symbols()`: `{"name": icon_name, "symbol": to_symbol(icon_name, svg)}` untuk setiap Custom Icon dari
/// `frappe.get_all("Custom Icon", fields=["icon_name", "svg"], order_by="icon_name")`. SVG yang gagal di-parse
/// menaikkan error seperti `ParseError` upstream (boot gagal; `www/desk.py` membungkusnya `SessionBootFailed`).
pub async fn get_symbols(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let args = ExecuteArgs::new()
        .set("fields", json!(["icon_name", "svg"]))
        .set("order_by", json!("icon_name"));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Custom Icon", args).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let text = |k: &str| match row.get(k) {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let name = row.get("icon_name").map_or(Json::Null, Value::to_json);
        let symbol = match to_symbol(&text("icon_name"), &text("svg")) {
            Ok(symbol) => symbol,
            // STUB S-BOOT-30
            Err(SymbolError::InternalDtd) => {
                return Err(ctx.not_implemented(SymbolError::InternalDtd));
            }
            Err(e @ SymbolError::Parse(_)) => return Err(FrappeError::internal(e.to_string())),
        };
        out.push(json!({"name": name, "symbol": symbol}));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &str = include_str!("../../tests/data/boot-custom_icon.json");

    #[test]
    fn sama_dengan_elementtree_upstream() {
        let cases: Vec<Json> = serde_json::from_str(GOLDEN).unwrap();
        assert!(cases.len() >= 40);
        let mut failures: Vec<String> = Vec::new();
        let mut dtd: Vec<&str> = Vec::new();
        for c in &cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            match (c.get("symbol").and_then(Json::as_str), to_symbol(name, svg)) {
                (Some(want), Ok(got)) if got == want => {}
                (None, Err(SymbolError::Parse(_))) if c["error"] == json!("ParseError") => {}
                // Golden tetap direkam untuk subset DTD internal; Karat menolaknya (S-BOOT-30).
                (_, Err(SymbolError::InternalDtd)) => dtd.push(name),
                (want, got) => failures.push(format!("{name}: golden {want:?}, Karat {got:?}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert_eq!(
            dtd,
            [
                "entitas",
                "entitas-amp",
                "entitas-charref-tunggal",
                "entitas-markup",
                "entitas-bersarang",
                "entitas-lt-ganda",
                "entitas-kutip",
                "entitas-persen",
                "entitas-markup-charref",
                "dtd-campuran",
                "entitas-tak-dirujuk",
                "entitas-di-atribut-lt",
            ]
        );
    }

    #[test]
    fn subset_dtd_internal_dikenali() {
        for svg in [
            "<!DOCTYPE svg [<!ENTITY a \"b\">]><svg/>",
            "<?xml version=\"1.0\"?>\n<!-- c --><?pi x?>\n<!DOCTYPE svg SYSTEM 'a>[b' [ ]><svg/>",
        ] {
            assert!(has_internal_subset(svg), "{svg}");
        }
        for svg in [
            "<svg/>",
            "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x[1].dtd\"><svg/>",
            "<!-- <!DOCTYPE svg [ ]> --><svg/>",
            "<svg><!DOCTYPE svg [ ]></svg>",
            "<!DOCTYPE svg \"[",
        ] {
            assert!(!has_internal_subset(svg), "{svg}");
        }
    }

    #[test]
    fn prefix_namespace_berurutan() {
        let el = Element {
            tag: "symbol".into(),
            attrib: vec![
                (
                    QName {
                        ns: Some("urn:a".into()),
                        local: "x".into(),
                    },
                    "1".into(),
                ),
                (
                    QName {
                        ns: Some("http://www.w3.org/XML/1998/namespace".into()),
                        local: "space".into(),
                    },
                    "preserve".into(),
                ),
                (
                    QName {
                        ns: Some("urn:b".into()),
                        local: "y".into(),
                    },
                    "\"2\"\n".into(),
                ),
            ],
            ..Element::default()
        };
        assert_eq!(
            tostring(&el),
            "<symbol xmlns:ns0=\"urn:a\" xmlns:ns1=\"urn:b\" ns0:x=\"1\" xml:space=\"preserve\" \
             ns1:y=\"&quot;2&quot;&#10;\" />"
        );
    }
}
