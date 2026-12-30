//! Boot key `custom_icons` (FR-DESK-6): `frappe/core/doctype/custom_icon/custom_icon.py:get_symbols` and
//! `to_symbol` with `strip_namespaces`.
//!
//! Upstream parses the SVG with `xml.etree.ElementTree.fromstring` (expat) and writes `<symbol>` with
//! `ElementTree.tostring(symbol, encoding="unicode")`. Here parsing uses `roxmltree` (namespaces are already resolved,
//! `xmlns` does not become an attribute, the same as expat) and the roxmltree tree is serialised directly and
//! iteratively (without recursion, review G2 A-1) with the ElementTree model: comments and processing instructions are
//! dropped without splitting the text (TreeBuilder without `insert_comments`), so the `text` of an element = all text
//! before its first child element and `tail` = all text after it up to the next sibling element. The serialiser
//! replicates `ElementTree._namespaces` and `_serialize_xml` (Python 3.14 in the oracle container): `xmlns:<prefix>`
//! declarations only on the root and sorted by prefix, the well-known prefixes of `_namespace_map` or `ns<N>` (N =
//! number of namespaces recorded so far), the `xml` namespace is not declared, empty elements ` />`, text escape
//! `_escape_cdata` and attribute escape `_escape_attrib`. Tested byte for byte against the golden
//! `tests/data/boot-custom_icon.json` (upstream's `to_symbol` in the oracle's backend container).
//!
//! `frappe.cache.get_value("custom_icon_symbols", ...)` is not replicated: the list is computed on every fresh boot
//! (M4-D6: no extra Redis cache; the boot result itself is cached in the `bootinfo` hash).

use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};

/// `DROPPED_ATTRIBUTES`.
const DROPPED_ATTRIBUTES: [&str; 3] = ["id", "width", "height"];

/// `ElementTree._namespace_map` (well-known prefixes).
const NAMESPACE_MAP: [(&str, &str); 7] = [
    ("http://www.w3.org/XML/1998/namespace", "xml"),
    ("http://www.w3.org/1999/xhtml", "html"),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf"),
    ("http://schemas.xmlsoap.org/wsdl/", "wsdl"),
    ("http://www.w3.org/2001/XMLSchema", "xs"),
    ("http://www.w3.org/2001/XMLSchema-instance", "xsi"),
    ("http://purl.org/dc/elements/1.1/", "dc"),
];

/// ElementTree attribute name: `{uri}local` if it has a namespace.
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

/// Element depth (root `<svg>`/`<symbol>` = 1) from which a tree is rejected as `RecursionError`.
///
/// Upstream's `ElementTree.tostring` -> `_serialize_xml` recurses one Python frame per level, so a tree that is too
/// deep raises `RecursionError` (recursion limit 1000). The pure function in Python 3.14.8 of the oracle container
/// passes for a root with 995 nested `<g>` and fails from 996; in a real request the threshold is lower by the number
/// of frames on the gunicorn/frappe stack. `www/desk.py:get_context` wraps it as `SessionBootFailed` per request. The
/// exact threshold cannot be replicated; Karat rejects from depth 990 (DEV candidate in `docs/m4/handoff-g2fix.md`,
/// review G2 A-1). Walking and serialising are iterative here, so no depth exhausts the stack.
pub const MAX_DEPTH: usize = 990;

/// Text and child elements of `node` (each with its `tail`) like TreeBuilder: comments and PIs are skipped without
/// splitting the text, so `text` = all text before the first child element and a child's `tail` = all text after it up
/// to the next sibling element.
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

/// `true` if there is an element path of depth `limit` (root = 1). Iterative: an explicit stack, not recursion.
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

/// Namespace declarations that expat rejects (`ElementTree.fromstring` -> `ParseError`) but roxmltree accepts (review
/// G2 A-4): undeclaring a prefix with `xmlns:a=""` (only valid in Namespaces in XML 1.1) and declaring the prefix
/// `xmlns`. `xmlns=""` (clears the default namespace) is valid in both. Iterative (`descendants`), without expat's
/// line/column position (the message only goes into the SessionBootFailed log).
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

/// Byte `i` of `s` (0 if past the end).
fn byte_at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// Position right after the first `pat` from `i`.
fn skip_past(s: &[u8], i: usize, pat: &[u8]) -> Option<usize> {
    s.get(i..)?
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| i + p + pat.len())
}

/// `true` if the prolog contains `<!DOCTYPE ... [` (internal DTD subset). The prolog is scanned like roxmltree: spaces,
/// the XML declaration/PIs, and comments before `<!DOCTYPE`; an ExternalID literal is skipped whole.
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

/// `to_symbol` error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolError {
    /// The SVG cannot be parsed (`xml.etree.ElementTree.ParseError`).
    Parse(String),
    /// SVG with an internal DTD subset (`<!DOCTYPE svg [ ... ]>`), STUB S-BOOT-30: expat processes entity declarations,
    /// `ATTLIST` (attribute defaults), and parameter entities differently from roxmltree (character references in an
    /// entity literal are expanded at declaration and the replacement text is then parsed again; roxmltree parses the
    /// raw literal once and ignores `ATTLIST`). Not reachable through `CustomIcon.validate` (`sanitize_svg` drops the
    /// DOCTYPE), only through a row written without validate.
    InternalDtd,
    /// The tree is deeper than [`MAX_DEPTH`] (`RecursionError` from upstream's `_serialize_xml`).
    Recursion,
}

impl std::fmt::Display for SymbolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "ParseError: {e}"),
            Self::InternalDtd => f.write_str("Custom Icon SVG with an internal DTD subset"),
            Self::Recursion => f.write_str("RecursionError: maximum recursion depth exceeded"),
        }
    }
}

impl std::error::Error for SymbolError {}

/// `to_symbol(icon_name, svg)`: a standalone `<svg>` is rewritten as `<symbol id="icon-{icon_name}">`.
pub fn to_symbol(icon_name: &str, svg: &str) -> Result<String, SymbolError> {
    // STUB S-BOOT-30: an internal DTD subset is rejected before the parse (fail-closed), a DOCTYPE without a subset is
    // parsed as usual.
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
    // `ElementTree.tostring` -> `_serialize_xml` is recursive: a tree that is too deep -> `RecursionError` (after the
    // parse, before serialising, like upstream's order).
    if depth_reaches(root, MAX_DEPTH) {
        return Err(SymbolError::Recursion);
    }
    // `{key: value for key, value in root.attrib.items() if key not in DROPPED_ATTRIBUTES}`, then `set("id")` and
    // `set("stroke", "none")` if `stroke` is missing (dict key = name without namespace).
    let mut attrib: Vec<(QName, String)> = attributes(root)
        .into_iter()
        .filter(|(k, _)| !DROPPED_ATTRIBUTES.iter().any(|d| k.is_plain(d)))
        .collect();
    attrib.push((QName::plain("id"), format!("icon-{icon_name}")));
    if !attrib.iter().any(|(k, _)| k.is_plain("stroke")) {
        attrib.push((QName::plain("stroke"), "none".into()));
    }
    // `symbol.extend(root)` + `symbol.text = root.text` + `strip_namespaces`: the children and text of `<svg>` move to
    // `<symbol>` with local tag names.
    Ok(tostring(&attrib, root))
}

/// `ElementTree._namespaces`: prefix per URI in order of appearance (tag, then attributes, document order `iter()`).
/// `root_attrib` = the attributes of `<symbol>`; other elements are read from the tree `root` (iterative,
/// `descendants`).
fn namespaces(
    root_attrib: &[(QName, String)],
    root: roxmltree::Node<'_, '_>,
) -> Vec<(String, String)> {
    fn add(k: &QName, out: &mut Vec<(String, String)>) {
        // Tags already have no namespace (`strip_namespaces`); only attributes can have one.
        let Some(uri) = &k.ns else { return };
        if out.iter().any(|(u, _)| u == uri) {
            return;
        }
        let prefix = NAMESPACE_MAP
            .iter()
            .find(|(u, _)| u == uri)
            .map_or_else(|| format!("ns{}", out.len()), |(_, p)| (*p).to_owned());
        // `if prefix != "xml": namespaces[uri] = prefix` (xml is not counted and not declared).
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

/// Step of the iterative serialisation: open an element (tag, attributes, text, then children) or write finished text
/// (closing tag, `tail`).
enum Work<'a, 'i> {
    Open(roxmltree::Node<'a, 'i>),
    Raw(String),
}

/// `ElementTree.tostring(symbol, encoding="unicode")` (`short_empty_elements=True`, no XML declaration) for a
/// `<symbol>` with the attributes `root_attrib` and the text and children of `root`. The output order is the same as
/// the recursive `_serialize_xml`, but with an explicit stack.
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

/// One level of `_serialize_xml`: opening tag (`xmlns:<prefix>` declarations only on the root, sorted by prefix),
/// attributes, ` />` if there is no text and no children, otherwise the text, then the children (each followed by its
/// `tail`) and the closing tag through `stack`.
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

/// `get_symbols()`: `{"name": icon_name, "symbol": to_symbol(icon_name, svg)}` for every Custom Icon from
/// `frappe.get_all("Custom Icon", fields=["icon_name", "svg"], order_by="icon_name")`. An SVG that fails to parse
/// raises an error like upstream's `ParseError` (the boot fails; `www/desk.py` wraps it as `SessionBootFailed`).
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
    fn matches_upstream_elementtree() {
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
                // The golden is still recorded for an internal DTD subset; Karat rejects it (S-BOOT-30).
                (_, Err(SymbolError::InternalDtd)) => dtd.push(name),
                (want, got) => failures.push(format!("{name}: golden {want:?}, Karat {got:?}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert_eq!(
            dtd,
            [
                "entity",
                "entity-amp",
                "entity-single-charref",
                "entity-markup",
                "entity-nested",
                "entity-double-lt",
                "entity-quote",
                "entity-percent",
                "entity-markup-charref",
                "dtd-mixed",
                "entity-unreferenced",
                "entity-lt-in-attribute",
            ]
        );
    }

    #[test]
    fn internal_dtd_subset_recognized() {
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
    fn namespace_prefixes_in_order() {
        // Prefix `ns<N>` per URI in order of appearance, `xml` is not declared, declarations sorted by prefix on the
        // root, attribute escape `_escape_attrib`.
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

    /// Review G2 A-1: no tree depth exhausts the stack (recursive `content`/`serialize` used to make the process
    /// abort). Runs in a thread with a 256 KiB stack: the `RecursionError` rejection happens without recursion.
    #[test]
    fn very_deep_nesting_rejected_without_recursion() {
        let handle = std::thread::Builder::new()
            .stack_size(256 << 10)
            .spawn(|| {
                let deep = to_symbol("t", &nested(100_000));
                // Just below the threshold: serialised iteratively, also on a small stack.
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
        // Root + MAX_DEPTH - 1 levels of `<g>` = depth MAX_DEPTH: rejected.
        assert_eq!(
            to_symbol("t", &nested(MAX_DEPTH - 1)),
            Err(SymbolError::Recursion)
        );
    }
}
