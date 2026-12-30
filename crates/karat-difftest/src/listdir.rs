//! `listdir_order` per step (K12, docs/m3/handoff-keputusan.md; docs/difftest.md "Normalisasi lingkungan"):
//! orders that upstream takes from `os.listdir` are made canonical on BOTH sides before the comparison.
//!
//! `os.listdir` returns the directory order of the filesystem from which the app is read. On ext4 with `dir_index`
//! that is htree hash order (half-MD4 with a `s_hash_seed` per filesystem), so the oracle (an image layer on the
//! root filesystem through overlayfs) and Karat (`var/apps` in `/home`) use different orders for the same file
//! names, and that order is not Frappe behaviour. Two shapes of upstream values have an order that comes from
//! `os.listdir`:
//!
//! - [`Form::Keys`]: an object whose keys are inserted in `os.listdir` order, e.g. `__templates`
//!   (`desk/form/meta.py:FormMeta.add_html_templates`). The keys are sorted by code point; the content of every key
//!   is still compared.
//! - [`Form::JsTemplates`]: the string `script` of a page (`core/doctype/page/page.py:Page.load_assets`), which
//!   starts with one line `frappe.templates["<name>"] = '<html>';\n` per HTML template
//!   (`bundler.py:html_to_js_template`; template whitespace is collapsed by `scrub_html_template`, so one template
//!   = one line), added in FRONT of `script` in `os.listdir` order. Only the run of template lines at the start of
//!   the string is sorted; the rest of `script` (the page JS) stays as is.
//!
//! This normalization does not hide a missing template, an extra template, or different content: only the order is
//! made canonical, so the set of keys/lines and their content are still compared strictly. `raw` is rewritten too:
//! object members and template lines are moved within the original JSON text (separators, spaces, and escapes of
//! other bytes stay), so the byte-for-byte comparison of `raw` still holds for everything except that order.

use crate::path::{ExpectPath, Root, Seg};
use serde::Deserialize;
use serde_json::Value;

/// Shape of a value whose order comes from `os.listdir`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// Object: the key order is made canonical (code point).
    Keys,
    /// Page `script` string: the run of lines `frappe.templates[...] = '...';` at the start is sorted.
    JsTemplates,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Form::Keys => "keys",
            Form::JsTemplates => "js_templates",
        }
    }
}

/// Valid `listdir_order` path: rooted at `body`, without `$keys`/`$len` (`[*]` is allowed).
pub fn valid_path(p: &ExpectPath) -> bool {
    p.root == Root::Body && !p.is_derived() && !p.segs.is_empty()
}

/// `true` when `a` equals `b` or is a prefix of it (with `[*]` matching any segment): two entries like this
/// are nested and rejected by `--check`.
pub fn nested(a: &[Seg], b: &[Seg]) -> bool {
    a.len() <= b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| matches!(x, Seg::All) || matches!(y, Seg::All) || x == y)
}

/// One template line `frappe.templates["<name>"] = '<html>';` (without `\n`), the form of
/// `bundler.py:html_to_js_template`.
pub fn is_template_line(line: &str) -> bool {
    line.strip_prefix("frappe.templates[\"")
        .and_then(|rest| rest.split_once("\"] = '"))
        .is_some_and(|(name, _)| !name.contains('"') && line.ends_with("';"))
}

/// Make `script` canonical: the run of template lines at the start (each ending in `\n`) is sorted by its text; the
/// rest of the string stays. Returns `None` when nothing changed.
pub fn canonical_script(s: &str) -> Option<String> {
    let lines: Vec<&str> = s.split_inclusive('\n').collect();
    let n = lines
        .iter()
        .take_while(|l| l.strip_suffix('\n').is_some_and(is_template_line))
        .count();
    if n < 2 {
        return None;
    }
    let mut head: Vec<&str> = lines[..n].to_vec();
    head.sort_unstable();
    if head == lines[..n] {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    for l in head.into_iter().chain(lines[n..].iter().copied()) {
        out.push_str(l);
    }
    Some(out)
}

/// One parsed entry.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: ExpectPath,
    pub form: Form,
}

/// Apply all entries to `doc["body"]` and `doc["raw"]`. Returns problems (a value at the path does not have the
/// shape that is named); `null` values and paths that do not exist are skipped.
pub fn apply(doc: &mut Value, entries: &[Entry]) -> Vec<String> {
    let mut problems = Vec::new();
    if entries.is_empty() {
        return problems;
    }
    for e in entries {
        for v in e.path.get_all_mut(doc) {
            match (e.form, v) {
                (_, Value::Null) => {}
                (Form::Keys, Value::Object(o)) => o.sort_keys(),
                (Form::JsTemplates, Value::String(s)) => {
                    if let Some(c) = canonical_script(s) {
                        *s = c;
                    }
                }
                (form, other) => problems.push(format!(
                    "listdir_order `{}` ({}): the value is {}, not {}",
                    e.path.text,
                    form.name(),
                    kind(other),
                    match form {
                        Form::Keys => "object",
                        Form::JsTemplates => "string",
                    }
                )),
            }
        }
    }
    if let Some(Value::String(raw)) = doc.get_mut("raw")
        && let Some(rewritten) = rewrite_raw(raw, entries)
    {
        *raw = rewritten;
    }
    problems
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Rewrite the JSON text `raw` for all entries. `None` when `raw` is not one complete JSON value (an HTML body,
/// truncated text): the text is left alone.
pub fn rewrite_raw(raw: &str, entries: &[Entry]) -> Option<String> {
    let pats: Vec<(&[Seg], Form)> = entries
        .iter()
        .map(|e| (e.path.segs.as_slice(), e.form))
        .collect();
    let mut sc = Scan {
        b: raw.as_bytes(),
        src: raw,
        i: 0,
        pats: &pats,
        loc: Vec::new(),
        depth_in_match: 0,
        edits: Vec::new(),
    };
    sc.value()?;
    sc.ws();
    if sc.i != sc.b.len() {
        return None;
    }
    if sc.edits.is_empty() {
        return Some(raw.to_owned());
    }
    sc.edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(raw.len());
    let mut at = 0;
    for (start, end, text) in sc.edits {
        out.push_str(raw.get(at..start)?);
        out.push_str(&text);
        at = end;
    }
    out.push_str(raw.get(at..)?);
    Some(out)
}

#[derive(Debug, Clone)]
enum Loc {
    Key(String),
    Index(usize),
}

fn matches(pat: &[Seg], loc: &[Loc]) -> bool {
    pat.len() == loc.len()
        && pat.iter().zip(loc).all(|(s, l)| match (s, l) {
            (Seg::All, _) => true,
            (Seg::Key(k), Loc::Key(n)) => k == n,
            (Seg::Index(i), Loc::Index(j)) => i == j,
            _ => false,
        })
}

/// One object member in the text: the range `[key_start, value_end)` and the decoded key.
struct Member {
    start: usize,
    end: usize,
    key: String,
}

struct Scan<'a, 'p> {
    b: &'a [u8],
    src: &'a str,
    i: usize,
    pats: &'p [(&'p [Seg], Form)],
    loc: Vec<Loc>,
    /// > 0 inside a value that has already matched (a nested entry is not rewritten twice).
    depth_in_match: usize,
    /// `(start, end, new text)` for the matching value ranges.
    edits: Vec<(usize, usize, String)>,
}

impl Scan<'_, '_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn form_here(&self) -> Option<Form> {
        if self.depth_in_match > 0 {
            return None;
        }
        self.pats
            .iter()
            .find(|(p, _)| matches(p, &self.loc))
            .map(|(_, f)| *f)
    }

    fn value(&mut self) -> Option<()> {
        self.ws();
        let form = self.form_here();
        if form.is_some() {
            self.depth_in_match += 1;
        }
        let start = self.i;
        let members = match self.peek()? {
            b'{' => Some(self.object()?),
            b'[' => {
                self.array()?;
                None
            }
            b'"' => {
                self.string()?;
                None
            }
            _ => {
                self.literal()?;
                None
            }
        };
        let end = self.i;
        if let Some(form) = form {
            self.depth_in_match -= 1;
            let text = self.src.get(start..end)?;
            let edited = match (form, members) {
                (Form::Keys, Some(m)) => reorder_members(self.src, start, end, &m),
                (Form::JsTemplates, None) if text.starts_with('"') => reorder_script(text),
                _ => None,
            };
            if let Some(new) = edited {
                self.edits.push((start, end, new));
            }
        }
        Some(())
    }

    fn literal(&mut self) -> Option<()> {
        let start = self.i;
        while let Some(c) = self.peek() {
            if matches!(c, b',' | b']' | b'}' | b' ' | b'\t' | b'\n' | b'\r') {
                break;
            }
            self.i += 1;
        }
        let tok = std::str::from_utf8(self.b.get(start..self.i)?).ok()?;
        serde_json::from_str::<Value>(tok)
            .ok()
            .filter(|v| !v.is_string() && !v.is_array() && !v.is_object())
            .map(|_| ())
    }

    /// JSON string that starts at `"`; returns the raw text including the quotes.
    fn string(&mut self) -> Option<&str> {
        let start = self.i;
        self.i += 1;
        loop {
            match self.peek()? {
                b'\\' => self.i += 2,
                b'"' => {
                    self.i += 1;
                    break;
                }
                _ => self.i += 1,
            }
        }
        std::str::from_utf8(self.b.get(start..self.i)?).ok()
    }

    fn object(&mut self) -> Option<Vec<Member>> {
        self.i += 1;
        self.ws();
        let mut members = Vec::new();
        if self.peek()? == b'}' {
            self.i += 1;
            return Some(members);
        }
        loop {
            self.ws();
            let start = self.i;
            if self.peek()? != b'"' {
                return None;
            }
            let key: String = serde_json::from_str(self.string()?).ok()?;
            self.ws();
            if self.peek()? != b':' {
                return None;
            }
            self.i += 1;
            self.loc.push(Loc::Key(key.clone()));
            self.value()?;
            self.loc.pop();
            members.push(Member {
                start,
                end: self.i,
                key,
            });
            self.ws();
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    return Some(members);
                }
                _ => return None,
            }
        }
    }

    fn array(&mut self) -> Option<()> {
        self.i += 1;
        self.ws();
        if self.peek()? == b']' {
            self.i += 1;
            return Some(());
        }
        let mut idx = 0;
        loop {
            self.loc.push(Loc::Index(idx));
            self.value()?;
            self.loc.pop();
            idx += 1;
            self.ws();
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    return Some(());
                }
                _ => return None,
            }
        }
    }
}

/// Object `src[start..end)` with its members sorted by key (the same as `Map::sort_keys` in the body). The
/// separators between members (comma and spaces) stay in place. `None` when the order is already canonical.
fn reorder_members(src: &str, start: usize, end: usize, m: &[Member]) -> Option<String> {
    if m.len() < 2 {
        return None;
    }
    let mut order: Vec<usize> = (0..m.len()).collect();
    order.sort_by(|&x, &y| m[x].key.cmp(&m[y].key));
    if order.iter().enumerate().all(|(i, &j)| i == j) {
        return None;
    }
    let first = m.first()?;
    let last = m.last()?;
    let mut out = String::with_capacity(end - start);
    out.push_str(src.get(start..first.start)?);
    for (slot, &j) in order.iter().enumerate() {
        out.push_str(src.get(m[j].start..m[j].end)?);
        if let Some(next) = m.get(slot + 1) {
            out.push_str(src.get(m[slot].end..next.start)?);
        }
    }
    out.push_str(src.get(last.end..end)?);
    Some(out)
}

/// JSON string token `"…"` (with quotes) that holds a page `script`: split at the escape `\n`, sort the run of
/// template lines at the start by their decoded text (the same as [`canonical_script`]), the rest stays byte for
/// byte.
fn reorder_script(token: &str) -> Option<String> {
    let inner = token.strip_prefix('"')?.strip_suffix('"')?;
    let b = inner.as_bytes();
    // Raw pieces, each ending in the escape `\n` except the last.
    let mut pieces: Vec<&str> = Vec::new();
    let (mut at, mut i) = (0, 0);
    while i < b.len() {
        if b[i] == b'\\' {
            if b.get(i + 1) == Some(&b'n') {
                pieces.push(inner.get(at..i + 2)?);
                at = i + 2;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    pieces.push(inner.get(at..)?);
    // (decoded line with `\n`, raw piece): the same sort key as `canonical_script`.
    let mut head: Vec<(String, &str)> = Vec::new();
    for p in &pieces {
        let Some(line_raw) = p.strip_suffix("\\n") else {
            break;
        };
        let mut decoded: String = serde_json::from_str(&format!("\"{line_raw}\"")).ok()?;
        if !is_template_line(&decoded) {
            break;
        }
        decoded.push('\n');
        head.push((decoded, p));
    }
    let n = head.len();
    if n < 2 {
        return None;
    }
    let mut sorted = head.clone();
    sorted.sort_by(|x, y| x.0.cmp(&y.0));
    if sorted.iter().map(|x| x.1).eq(head.iter().map(|x| x.1)) {
        return None;
    }
    let mut out = String::with_capacity(token.len());
    out.push('"');
    for (_, p) in &sorted {
        out.push_str(p);
    }
    for p in &pieces[n..] {
        out.push_str(p);
    }
    out.push('"');
    Some(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::diff::{Labels, diff_opt};
    use serde_json::json;

    fn entry(p: &str, form: Form) -> Entry {
        Entry {
            path: ExpectPath::parse(p).unwrap(),
            form,
        }
    }

    fn doc(raw: &str) -> Value {
        json!({ "status": 200, "body": serde_json::from_str::<Value>(raw).unwrap(), "raw": raw })
    }

    const LABELS: Labels<'static> = Labels {
        a: "oracle",
        b: "karat",
    };

    /// Make both sides canonical, then compare `body` and `raw` like the runner.
    fn compare(a: &str, b: &str, entries: &[Entry]) -> Vec<String> {
        let (mut da, mut db) = (doc(a), doc(b));
        assert!(apply(&mut da, entries).is_empty());
        assert!(apply(&mut db, entries).is_empty());
        let mut out = diff_opt("body", da.get("body"), db.get("body"), LABELS);
        out.extend(diff_opt("raw", da.get("raw"), db.get("raw"), LABELS));
        out
    }

    fn templates(order: &[(&str, &str)]) -> String {
        let inner: Vec<String> = order
            .iter()
            .map(|(k, v)| format!("\"{k}\":{}", serde_json::to_string(v).unwrap()))
            .collect();
        format!(
            "{{\"docs\":[{{\"name\":\"Audit Trail\",\"__templates\":{{{}}},\"__css\":null}}],\"user_settings\":\"{{}}\"}}",
            inner.join(",")
        )
    }

    #[test]
    fn keys_order_from_listdir_is_canonical_in_body_and_raw() {
        let e = [entry("body.docs[0].__templates", Form::Keys)];
        let a = templates(&[("audit_trail", "<div>a</div>"), ("rows", "<p>r</p>")]);
        let b = templates(&[("rows", "<p>r</p>"), ("audit_trail", "<div>a</div>")]);
        // Without normalization they differ (key order and raw).
        assert!(!compare(&a, &b, &[]).is_empty());
        assert_eq!(compare(&a, &b, &e), Vec::<String>::new());
        // raw is rewritten in canonical order; the other separators stay.
        let mut d = doc(&b);
        apply(&mut d, &e);
        assert_eq!(d["raw"], json!(a));
        let keys: Vec<_> = d["body"]["docs"][0]["__templates"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, ["audit_trail", "rows"]);
    }

    #[test]
    fn keys_still_detect_missing_extra_and_changed_templates() {
        let e = [entry("body.docs[0].__templates", Form::Keys)];
        let base = templates(&[("audit_trail", "<div>a</div>"), ("rows", "<p>r</p>")]);
        // One template missing.
        let missing = templates(&[("audit_trail", "<div>a</div>")]);
        let d = compare(&base, &missing, &e);
        assert!(d.iter().any(|l| l.contains("rows")), "{d:?}");
        // Extra template.
        let extra = templates(&[
            ("rows", "<p>r</p>"),
            ("extra", "<b/>"),
            ("audit_trail", "<div>a</div>"),
        ]);
        let d = compare(&base, &extra, &e);
        assert!(d.iter().any(|l| l.contains("extra")), "{d:?}");
        // Different content.
        let changed = templates(&[("rows", "<p>R</p>"), ("audit_trail", "<div>a</div>")]);
        let d = compare(&base, &changed, &e);
        assert!(d.iter().any(|l| l.contains("rows")), "{d:?}");
        // Another byte format (a space after the colon) stays visible in raw.
        let spaced = base.replace("\"rows\":", "\"rows\": ");
        let d = compare(&base, &spaced, &e);
        assert!(d.iter().any(|l| l.starts_with("raw")), "{d:?}");
    }

    #[test]
    fn keys_keep_separators_and_whitespace() {
        let e = [entry("body.t", Form::Keys)];
        let mut d = doc(r#"{"t": {"b": 2, "c": {"z": 1, "a": 2}, "a": 1}, "u": 0}"#);
        apply(&mut d, &e);
        // Only the object at the path; objects inside it are not sorted.
        assert_eq!(
            d["raw"],
            json!(r#"{"t": {"a": 1, "b": 2, "c": {"z": 1, "a": 2}}, "u": 0}"#)
        );
        assert_eq!(
            d["body"]["t"],
            json!({"a": 1, "b": 2, "c": {"z": 1, "a": 2}})
        );
        let ks: Vec<_> = d["body"]["t"]["c"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(ks, ["z", "a"]);
    }

    fn script(templates: &[(&str, &str)], rest: &str) -> String {
        let mut s = String::new();
        for (k, v) in templates {
            s.push_str(&format!("frappe.templates[\"{k}\"] = '{v}';\n"));
        }
        s.push_str(rest);
        s
    }

    fn page(script: &str) -> String {
        json!({"docs": [{"name": "print-format-builder", "script": script, "style": "x"}]})
            .to_string()
    }

    const JS: &str =
        "frappe.pages[\"p\"].on_page_load = function(w) {\n\tw.x = 1;\n}\n\n//# sourceURL=p.js";

    #[test]
    fn js_templates_order_is_canonical_in_body_and_raw() {
        let e = [entry("body.docs[0].script", Form::JsTemplates)];
        let a = page(&script(
            &[
                ("pfb_column_selector", "<p class=\"m\">{{ __(\"A\") }}</p>"),
                ("pfb_sidebar", "<div>s</div>"),
                ("pfb_section", "<div>\\u00e9</div>"),
            ],
            JS,
        ));
        let b = page(&script(
            &[
                ("pfb_section", "<div>\\u00e9</div>"),
                ("pfb_sidebar", "<div>s</div>"),
                ("pfb_column_selector", "<p class=\"m\">{{ __(\"A\") }}</p>"),
            ],
            JS,
        ));
        assert!(!compare(&a, &b, &[]).is_empty());
        assert_eq!(compare(&a, &b, &e), Vec::<String>::new());
        // body and raw stay consistent: the rewritten raw parses to the same value as the canonical body.
        let mut d = doc(&b);
        apply(&mut d, &e);
        let reparsed: Value = serde_json::from_str(d["raw"].as_str().unwrap()).unwrap();
        assert_eq!(reparsed, d["body"]);
        let s = d["body"]["docs"][0]["script"].as_str().unwrap();
        assert!(s.starts_with("frappe.templates[\"pfb_column_selector\"]"));
        assert!(s.ends_with(JS));
    }

    #[test]
    fn js_templates_still_detect_missing_extra_and_changed_templates() {
        let e = [entry("body.docs[0].script", Form::JsTemplates)];
        let t = [
            ("a_layout", "<div>l</div>"),
            ("b_field", "<div>f</div>"),
            ("c_section", "<div>s</div>"),
        ];
        let base = page(&script(&t, JS));
        // One template missing.
        let missing = page(&script(&[t[2], t[0]], JS));
        let d = compare(&base, &missing, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
        // Extra template.
        let extra = page(&script(&[t[2], ("d_extra", "<i/>"), t[1], t[0]], JS));
        let d = compare(&base, &extra, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
        // Different content in one template.
        let changed = page(&script(&[t[1], ("c_section", "<div>S</div>"), t[0]], JS));
        let d = compare(&base, &changed, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
        // Different page JS.
        let js = page(&script(&[t[2], t[1], t[0]], &JS.replace("x = 1", "x = 2")));
        let d = compare(&base, &js, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
    }

    #[test]
    fn only_leading_template_lines_move() {
        // Template lines after the page JS do not come from `load_assets` and are not moved.
        let s = script(
            &[("b", "<b/>"), ("a", "<a/>")],
            "x();\nfrappe.templates[\"z\"] = '<z/>';\nfrappe.templates[\"y\"] = '<y/>';\n",
        );
        let c = canonical_script(&s).unwrap();
        assert_eq!(
            c,
            "frappe.templates[\"a\"] = '<a/>';\nfrappe.templates[\"b\"] = '<b/>';\nx();\nfrappe.templates[\"z\"] = '<z/>';\nfrappe.templates[\"y\"] = '<y/>';\n"
        );
        // One template, or already canonical: unchanged.
        assert_eq!(canonical_script(&script(&[("a", "<a/>")], JS)), None);
        assert_eq!(
            canonical_script(&script(&[("a", "<a/>"), ("b", "<b/>")], JS)),
            None
        );
        assert!(is_template_line(
            "frappe.templates[\"k\"] = '<p>it''s</p>';"
        ));
        assert!(!is_template_line("frappe.templates[\"k\"] = '<p>';x"));
        assert!(!is_template_line("frappe.templates[k] = '<p>';"));
    }

    #[test]
    fn wrong_form_is_reported_and_null_skipped() {
        let mut d = doc(r#"{"docs":[{"__templates":null,"script":{"a":1},"x":"s"}]}"#);
        let p = apply(
            &mut d,
            &[
                entry("body.docs[0].__templates", Form::Keys),
                entry("body.docs[0].script", Form::JsTemplates),
                entry("body.docs[0].x", Form::Keys),
                entry("body.docs[0].tidak_ada", Form::Keys),
            ],
        );
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p[0].contains("script") && p[0].contains("object"), "{p:?}");
        assert!(
            p[1].contains("docs[0].x") && p[1].contains("string"),
            "{p:?}"
        );
    }

    #[test]
    fn raw_not_json_is_left_alone_and_wildcards_match() {
        let e = [entry("body.docs[*].t", Form::Keys)];
        assert_eq!(rewrite_raw("<html>", &e), None);
        assert_eq!(
            rewrite_raw(r#"{"docs":[{"t":{"b":1,"a":2}},{"t":{"d":1,"c":2}}]}"#, &e).unwrap(),
            r#"{"docs":[{"t":{"a":2,"b":1}},{"t":{"c":2,"d":1}}]}"#
        );
    }

    #[test]
    fn nested_paths() {
        let s = |p: &str| ExpectPath::parse(p).unwrap().segs;
        assert!(nested(&s("body.docs[0]"), &s("body.docs[0].script")));
        assert!(nested(&s("body.docs[*].x"), &s("body.docs[0].x")));
        assert!(!nested(&s("body.docs[0].x"), &s("body.docs[0].y")));
        assert!(!nested(&s("body.docs[1].x"), &s("body.docs[0].x")));
    }
}
