//! Key boot `custom_icons` (FR-DESK-6): `frappe/core/doctype/custom_icon/custom_icon.py:get_symbols` dan
//! `to_symbol` beserta `strip_namespaces`.
//!
//! Upstream mem-parse SVG dengan `xml.etree.ElementTree.fromstring` (expat) dan menulis `<symbol>` dengan
//! `ElementTree.tostring(symbol, encoding="unicode")`. Di sini parsing memakai `roxmltree` (namespace sudah
//! diresolusi, `xmlns` tidak menjadi atribut, sama dengan expat) dan pohon roxmltree diserialisasi langsung secara
//! iteratif (tanpa rekursi, review G2 A-1) dengan model ElementTree: komentar dan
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

/// Kedalaman elemen (akar `<svg>`/`<symbol>` = 1) yang mulai ditolak sebagai `RecursionError`.
///
/// Upstream `ElementTree.tostring` -> `_serialize_xml` rekursif satu frame Python per tingkat, sehingga pohon yang
/// terlalu dalam menaikkan `RecursionError` (batas rekursi 1000). Fungsi murni di Python 3.14.8 container oracle
/// lolos untuk akar dengan 995 `<g>` bersarang dan gagal mulai 996; di request nyata ambangnya lebih rendah sebanyak
/// frame di tumpukan gunicorn/frappe. `www/desk.py:get_context` membungkusnya menjadi `SessionBootFailed` per
/// request. Ambang persis tidak bisa ditiru; Karat menolak mulai kedalaman 990 (kandidat DEV di
/// `docs/m4/handoff-g2fix.md`, review G2 A-1). Penelusuran dan serialisasi di sini iteratif, jadi kedalaman berapa pun
/// tidak menghabiskan stack.
pub const MAX_DEPTH: usize = 990;

/// Teks dan anak elemen `node` (dengan `tail` masing-masing) seperti TreeBuilder: komentar dan PI dilewati tanpa
/// memutus teks, jadi `text` = semua teks sebelum anak elemen pertama dan `tail` anak = semua teks sesudahnya sampai
/// elemen saudara berikutnya.
fn content<'a, 'i>(
    node: roxmltree::Node<'a, 'i>,
) -> (String, Vec<(roxmltree::Node<'a, 'i>, String)>) {
    let mut text = String::new();
    let mut children: Vec<(roxmltree::Node<'a, 'i>, String)> = Vec::new();
    for child in node.children() {
        if child.is_element() {
            children.push((child, String::new()));
        } else if child.is_text() {
            let t = child.text().unwrap_or_default();
            match children.last_mut() {
                Some((_, tail)) => tail.push_str(t),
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

/// `true` bila ada jalur elemen sedalam `limit` (akar = 1). Iteratif: stack eksplisit, bukan rekursi.
fn depth_reaches(root: roxmltree::Node<'_, '_>, limit: usize) -> bool {
    let mut stack = vec![(root, 1usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth >= limit {
            return true;
        }
        stack.extend(
            node.children()
                .filter(roxmltree::Node::is_element)
                .map(|c| (c, depth + 1)),
        );
    }
    false
}

/// Deklarasi namespace yang ditolak expat (`ElementTree.fromstring` -> `ParseError`) tetapi diterima roxmltree
/// (review G2 A-4): pembatalan prefix `xmlns:a=""` (hanya sah di Namespaces in XML 1.1) dan deklarasi prefix
/// `xmlns`. `xmlns=""` (namespace bawaan dikosongkan) sah di keduanya. Iteratif (`descendants`), tanpa posisi
/// baris/kolom expat (pesan hanya masuk log SessionBootFailed).
fn expat_namespace_error(doc: &roxmltree::Document<'_>) -> Option<&'static str> {
    doc.descendants()
        .filter(roxmltree::Node::is_element)
        .flat_map(|n| n.namespaces())
        .find_map(|ns| match ns.name() {
            Some("xmlns") => Some("reserved prefix (xmlns) must not be declared or undeclared"),
            Some(_) if ns.uri().is_empty() => Some("must not undeclare prefix"),
            _ => None,
        })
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
    /// Pohon lebih dalam dari [`MAX_DEPTH`] (`RecursionError` dari `_serialize_xml` upstream).
    Recursion,
}

impl std::fmt::Display for SymbolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "ParseError: {e}"),
            Self::InternalDtd => f.write_str("Custom Icon SVG dengan subset DTD internal"),
            Self::Recursion => f.write_str("RecursionError: maximum recursion depth exceeded"),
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
    if let Some(e) = expat_namespace_error(&doc) {
        return Err(SymbolError::Parse(e.into()));
    }
    let root = doc.root_element();
    // `ElementTree.tostring` -> `_serialize_xml` rekursif: pohon terlalu dalam -> `RecursionError` (sesudah parse,
    // sebelum serialisasi, seperti urutan upstream).
    if depth_reaches(root, MAX_DEPTH) {
        return Err(SymbolError::Recursion);
    }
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
    // `symbol.extend(root)` + `symbol.text = root.text` + `strip_namespaces`: anak dan teks `<svg>` dipindah ke
    // `<symbol>` dengan tag nama lokal.
    Ok(tostring(&attrib, root))
}

/// `ElementTree._namespaces`: prefix per URI dalam urutan kemunculan (tag lalu atribut, urutan dokumen `iter()`).
/// `root_attrib` = atribut `<symbol>`; elemen lain dibaca dari pohon `root` (iteratif, `descendants`).
fn namespaces(
    root_attrib: &[(QName, String)],
    root: roxmltree::Node<'_, '_>,
) -> Vec<(String, String)> {
    fn add(k: &QName, out: &mut Vec<(String, String)>) {
        // Tag sudah tanpa namespace (`strip_namespaces`); hanya atribut yang bisa bernamespace.
        let Some(uri) = &k.ns else { return };
        if out.iter().any(|(u, _)| u == uri) {
            return;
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
    let mut out = Vec::new();
    for (k, _) in root_attrib {
        add(k, &mut out);
    }
    for node in root
        .descendants()
        .skip(1)
        .filter(roxmltree::Node::is_element)
    {
        for (k, _) in attributes(node) {
            add(&k, &mut out);
        }
    }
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

/// Langkah serialisasi iteratif: buka elemen (tag, atribut, teks, lalu anak) atau tulis teks jadi (tag penutup,
/// `tail`).
enum Work<'a, 'i> {
    Open(roxmltree::Node<'a, 'i>),
    Raw(String),
}

/// `ElementTree.tostring(symbol, encoding="unicode")` (`short_empty_elements=True`, tanpa deklarasi XML) untuk
/// `<symbol>` beratribut `root_attrib` dengan teks dan anak `root`. Urutan keluaran sama dengan `_serialize_xml`
/// rekursif, tetapi memakai stack eksplisit.
fn tostring(root_attrib: &[(QName, String)], root: roxmltree::Node<'_, '_>) -> String {
    let ns = namespaces(root_attrib, root);
    let mut out = String::new();
    let mut stack: Vec<Work<'_, '_>> = Vec::new();
    open(&mut out, &mut stack, "symbol", root_attrib, root, &ns, true);
    while let Some(work) = stack.pop() {
        match work {
            Work::Raw(s) => out.push_str(&s),
            Work::Open(node) => {
                let attrib = attributes(node);
                open(
                    &mut out,
                    &mut stack,
                    node.tag_name().name(),
                    &attrib,
                    node,
                    &ns,
                    false,
                );
            }
        }
    }
    out
}

/// Satu tingkat `_serialize_xml`: tag pembuka (deklarasi `xmlns:<prefix>` hanya di akar, urut prefix), atribut,
/// ` />` bila tanpa teks dan anak, selain itu teks lalu anak (masing-masing diikuti `tail`) dan tag penutup lewat
/// `stack`.
fn open<'a, 'i>(
    out: &mut String,
    stack: &mut Vec<Work<'a, 'i>>,
    tag: &str,
    attrib: &[(QName, String)],
    node: roxmltree::Node<'a, 'i>,
    ns: &[(String, String)],
    is_root: bool,
) {
    out.push('<');
    out.push_str(tag);
    if is_root {
        let mut decls: Vec<&(String, String)> = ns.iter().collect();
        decls.sort_by(|a, b| a.1.cmp(&b.1));
        for (uri, prefix) in decls {
            out.push_str(&format!(" xmlns:{prefix}=\"{}\"", escape_attrib(uri)));
        }
    }
    for (k, v) in attrib {
        out.push_str(&format!(" {}=\"{}\"", qname(k, ns), escape_attrib(v)));
    }
    let (text, children) = content(node);
    if text.is_empty() && children.is_empty() {
        out.push_str(" />");
        return;
    }
    out.push('>');
    out.push_str(&escape_cdata(&text));
    stack.push(Work::Raw(format!("</{tag}>")));
    for (child, tail) in children.into_iter().rev() {
        stack.push(Work::Raw(escape_cdata(&tail)));
        stack.push(Work::Open(child));
    }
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
            Err(e @ (SymbolError::Parse(_) | SymbolError::Recursion)) => {
                return Err(FrappeError::internal(e.to_string()));
            }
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
                (None, Err(SymbolError::Recursion)) if c["error"] == json!("RecursionError") => {}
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
        // Prefix `ns<N>` per URI dalam urutan kemunculan, `xml` tidak dideklarasikan, deklarasi urut prefix di akar,
        // escape atribut `_escape_attrib`.
        let svg = "<svg xmlns:b=\"urn:b\" xmlns:a=\"urn:a\" a:x=\"1\" xml:space=\"preserve\"><g b:y=\"&quot;2&quot;&#10;\" \
                   a:z=\"3\"/></svg>";
        assert_eq!(
            to_symbol("t", svg).unwrap(),
            "<symbol xmlns:ns0=\"urn:a\" xmlns:ns1=\"urn:b\" ns0:x=\"1\" xml:space=\"preserve\" id=\"icon-t\" \
             stroke=\"none\"><g ns1:y=\"&quot;2&quot;&#10;\" ns0:z=\"3\" /></symbol>"
        );
    }

    fn nested(depth: usize) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\">{}{}</svg>",
            "<g>a".repeat(depth),
            "</g>b".repeat(depth)
        )
    }

    /// Review G2 A-1: pohon sedalam apa pun tidak menghabiskan stack (dulu `content`/`serialize` rekursif membuat
    /// proses abort). Dijalankan di thread ber-stack 256 KiB: penolakan `RecursionError` terjadi tanpa rekursi.
    #[test]
    fn bersarang_sangat_dalam_ditolak_tanpa_rekursi() {
        let handle = std::thread::Builder::new()
            .stack_size(256 << 10)
            .spawn(|| {
                let deep = to_symbol("t", &nested(100_000));
                // Tepat di bawah ambang: diserialisasi iteratif, juga di stack kecil.
                let below = to_symbol("t", &nested(MAX_DEPTH - 2)).map(|s| s.len());
                (deep, below)
            })
            .unwrap();
        let (deep, below) = handle.join().unwrap();
        assert_eq!(deep, Err(SymbolError::Recursion));
        assert!(
            below.as_ref().is_ok_and(|n| *n > 4 * MAX_DEPTH),
            "{below:?}"
        );
        // Akar + MAX_DEPTH - 1 tingkat `<g>` = kedalaman MAX_DEPTH: ditolak.
        assert_eq!(
            to_symbol("t", &nested(MAX_DEPTH - 1)),
            Err(SymbolError::Recursion)
        );
    }
}
