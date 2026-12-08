//! `listdir_order` per langkah (K12, docs/m3/handoff-keputusan.md; docs/difftest.md "Normalisasi lingkungan"):
//! urutan yang upstream ambil dari `os.listdir` dikanonikkan di KEDUA sisi sebelum perbandingan.
//!
//! `os.listdir` mengembalikan urutan direktori filesystem tempat app dibaca. Pada ext4 dengan `dir_index` itu urutan
//! hash htree (half-MD4 dengan `s_hash_seed` per filesystem), jadi oracle (lapisan image di filesystem root lewat
//! overlayfs) dan Karat (`var/apps` di `/home`) memakai urutan yang berbeda untuk nama file yang sama, dan urutan itu
//! bukan perilaku Frappe. Dua bentuk nilai upstream yang urutannya berasal dari `os.listdir`:
//!
//! - [`Form::Keys`]: objek yang key-nya disisipkan menurut `os.listdir`, mis. `__templates`
//!   (`desk/form/meta.py:FormMeta.add_html_templates`). Key diurutkan menurut code point; isi tiap key tetap
//!   dibandingkan.
//! - [`Form::JsTemplates`]: string `script` page (`core/doctype/page/page.py:Page.load_assets`), yang diawali satu baris
//!   `frappe.templates["<nama>"] = '<html>';\n` per template HTML (`bundler.py:html_to_js_template`; whitespace
//!   template dirapatkan `scrub_html_template` sehingga satu template = satu baris), ditambahkan di DEPAN `script`
//!   menurut `os.listdir`. Hanya deret baris template di awal string yang diurutkan; sisa `script` (JS page)
//!   tetap apa adanya.
//!
//! Normalisasi ini tidak menyembunyikan template yang hilang, template tambahan, atau isi yang berbeda: hanya urutan
//! yang dikanonikkan, jadi himpunan key/baris dan isinya tetap dibandingkan ketat. `raw` ikut ditulis ulang: member
//! objek dan baris template dipindah di teks JSON aslinya (pemisah, spasi, dan escape byte lain tetap), sehingga
//! perbandingan byte demi byte `raw` tetap berlaku untuk semua selain urutan itu.

use crate::path::{ExpectPath, Root, Seg};
use serde::Deserialize;
use serde_json::Value;

/// Bentuk nilai yang urutannya berasal dari `os.listdir`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// Objek: urutan key dikanonikkan (code point).
    Keys,
    /// String `script` page: deret baris `frappe.templates[...] = '...';` di awal diurutkan.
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

/// Path `listdir_order` yang sah: berakar `body`, tanpa `$keys`/`$len` (`[*]` boleh).
pub fn valid_path(p: &ExpectPath) -> bool {
    p.root == Root::Body && !p.is_derived() && !p.segs.is_empty()
}

/// `true` bila `a` sama dengan atau awalan `b` (dengan `[*]` cocok dengan segmen apa pun): dua entri seperti ini
/// bersarang dan ditolak `--check`.
pub fn nested(a: &[Seg], b: &[Seg]) -> bool {
    a.len() <= b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| matches!(x, Seg::All) || matches!(y, Seg::All) || x == y)
}

/// Satu baris template `frappe.templates["<nama>"] = '<html>';` (tanpa `\n`), bentuk
/// `bundler.py:html_to_js_template`.
pub fn is_template_line(line: &str) -> bool {
    line.strip_prefix("frappe.templates[\"")
        .and_then(|rest| rest.split_once("\"] = '"))
        .is_some_and(|(name, _)| !name.contains('"') && line.ends_with("';"))
}

/// Kanonikkan `script`: deret baris template di awal (setiap baris diakhiri `\n`) diurutkan menurut teksnya; sisa
/// string tetap. Mengembalikan `None` bila tidak ada yang berubah.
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

/// Satu entri yang sudah di-parse.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: ExpectPath,
    pub form: Form,
}

/// Terapkan semua entri ke `doc["body"]` dan `doc["raw"]`. Mengembalikan masalah (nilai di path bukan bentuk yang
/// disebut); nilai `null` dan path yang tidak ada dilewati.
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
                    "listdir_order `{}` ({}): nilainya {}, bukan {}",
                    e.path.text,
                    form.name(),
                    kind(other),
                    match form {
                        Form::Keys => "objek",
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
        Value::Number(_) => "angka",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "objek",
    }
}

/// Tulis ulang teks JSON `raw` untuk semua entri. `None` bila `raw` bukan satu nilai JSON utuh (body HTML, teks
/// terpotong): teksnya dibiarkan.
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

/// Satu member objek di teks: rentang `[key_start, value_end)` dan key ter-decode.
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
    /// > 0 di dalam nilai yang sudah cocok (entri bersarang tidak ditulis ulang dua kali).
    depth_in_match: usize,
    /// `(start, end, teks baru)` untuk rentang nilai yang cocok.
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

    /// String JSON mulai `"`; kembalikan teks mentah termasuk tanda kutip.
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

/// Objek `src[start..end)` dengan member diurutkan menurut key (sama dengan `Map::sort_keys` di body). Pemisah antar
/// member (koma dan spasi) tetap di posisinya. `None` bila urutannya sudah kanonik.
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

/// Token string JSON `"…"` (dengan kutip) yang isinya `script` page: potong di escape `\n`, urutkan deret baris
/// template di awal menurut teks ter-decode (sama dengan [`canonical_script`]), sisanya tetap byte demi byte.
fn reorder_script(token: &str) -> Option<String> {
    let inner = token.strip_prefix('"')?.strip_suffix('"')?;
    let b = inner.as_bytes();
    // Potongan mentah, masing-masing diakhiri escape `\n` kecuali yang terakhir.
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
    // (baris ter-decode beserta `\n`, potongan mentah): kunci urut sama dengan `canonical_script`.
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

    /// Kanonikkan kedua sisi lalu bandingkan `body` dan `raw` seperti runner.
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
        // Tanpa normalisasi berbeda (urutan key dan raw).
        assert!(!compare(&a, &b, &[]).is_empty());
        assert_eq!(compare(&a, &b, &e), Vec::<String>::new());
        // raw ditulis ulang dengan urutan kanonik; pemisah lain tetap.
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
        // Satu template hilang.
        let missing = templates(&[("audit_trail", "<div>a</div>")]);
        let d = compare(&base, &missing, &e);
        assert!(d.iter().any(|l| l.contains("rows")), "{d:?}");
        // Template tambahan.
        let extra = templates(&[
            ("rows", "<p>r</p>"),
            ("extra", "<b/>"),
            ("audit_trail", "<div>a</div>"),
        ]);
        let d = compare(&base, &extra, &e);
        assert!(d.iter().any(|l| l.contains("extra")), "{d:?}");
        // Isi berbeda.
        let changed = templates(&[("rows", "<p>R</p>"), ("audit_trail", "<div>a</div>")]);
        let d = compare(&base, &changed, &e);
        assert!(d.iter().any(|l| l.contains("rows")), "{d:?}");
        // Format byte lain (spasi setelah titik dua) tetap terlihat di raw.
        let spaced = base.replace("\"rows\":", "\"rows\": ");
        let d = compare(&base, &spaced, &e);
        assert!(d.iter().any(|l| l.starts_with("raw")), "{d:?}");
    }

    #[test]
    fn keys_keep_separators_and_whitespace() {
        let e = [entry("body.t", Form::Keys)];
        let mut d = doc(r#"{"t": {"b": 2, "c": {"z": 1, "a": 2}, "a": 1}, "u": 0}"#);
        apply(&mut d, &e);
        // Hanya objek di path; objek di dalamnya tidak diurutkan.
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
        // body dan raw tetap konsisten: raw hasil tulis ulang di-parse sama dengan body hasil kanonik.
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
        // Satu template hilang.
        let missing = page(&script(&[t[2], t[0]], JS));
        let d = compare(&base, &missing, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
        // Template tambahan.
        let extra = page(&script(&[t[2], ("d_extra", "<i/>"), t[1], t[0]], JS));
        let d = compare(&base, &extra, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
        // Isi satu template berbeda.
        let changed = page(&script(&[t[1], ("c_section", "<div>S</div>"), t[0]], JS));
        let d = compare(&base, &changed, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
        // JS page berbeda.
        let js = page(&script(&[t[2], t[1], t[0]], &JS.replace("x = 1", "x = 2")));
        let d = compare(&base, &js, &e);
        assert!(d.iter().any(|l| l.contains("script")), "{d:?}");
    }

    #[test]
    fn only_leading_template_lines_move() {
        // Baris template setelah JS page bukan hasil `load_assets` dan tidak dipindah.
        let s = script(
            &[("b", "<b/>"), ("a", "<a/>")],
            "x();\nfrappe.templates[\"z\"] = '<z/>';\nfrappe.templates[\"y\"] = '<y/>';\n",
        );
        let c = canonical_script(&s).unwrap();
        assert_eq!(
            c,
            "frappe.templates[\"a\"] = '<a/>';\nfrappe.templates[\"b\"] = '<b/>';\nx();\nfrappe.templates[\"z\"] = '<z/>';\nfrappe.templates[\"y\"] = '<y/>';\n"
        );
        // Satu template atau sudah kanonik: tidak berubah.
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
        assert!(p[0].contains("script") && p[0].contains("objek"), "{p:?}");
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
