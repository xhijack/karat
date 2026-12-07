//! Normalisasi respons dan dump tabel sebelum dibandingkan.
//!
//! Aturan (SPEC "Normalisasi" + `docs/m1/gaps.md` §6, rinci di `docs/difftest.md`):
//!
//! 1. Body JSON di-parse; `_server_messages`/`_debug_messages` (string JSON berisi string
//!    JSON) di-parse dua lapis.
//! 2. Masker: `exc` → `<EXC>`, `__frappe_exc_id` → `<EXC_ID>`, nilai rahasia sisi (sid,
//!    token CSRF) → `<SID>`/`<CSRF>`, origin dan host sisi → `<ORIGIN>`/`<HOST>`.
//! 3. Token: timestamp `YYYY-MM-DD HH:MM:SS[.f]` → `<TSn>` (bernomor per nilai, bentuknya
//!    ikut di placeholder), HTTP-date → `<HTTPDATE>`, nama hash Frappe (10 karakter
//!    `[0-9a-v]`, atau hex 56) → `<Hn>`. Nomor dibagikan menurut urutan kemunculan per sisi
//!    (walk dengan key terurut, jadi tidak bergantung urutan emisi) dan bertahan selama
//!    satu skenario. Token yang muncul **di kedua sisi** pada langkah yang sama dibiarkan
//!    literal: nilai dari snapshot (nama DocField, `creation` seed) tetap dibandingkan persis.
//!
//! Nama hash dikenali dari string yang **seluruhnya** berbentuk hash, atau dari token di dalam
//! teks yang memuat angka dan huruf. Kata biasa sepuluh huruf `a-v` di dalam teks
//! (`must-revalidate`, `navigation`) tidak disamarkan. Nama hash tanpa angka (~1%) tetap
//! dikenali karena muncul sebagai nilai utuh (`"name"`), lalu dipetakan juga di `raw`.

use indexmap::{IndexMap, IndexSet};
use regex::{Captures, Regex};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum NormalizeError {
    #[error("regex internal tidak valid: {0}")]
    Regex(#[from] regex::Error),
}

struct Patterns {
    token: Regex,
    exc_raw: Regex,
    exc_id_raw: Regex,
}

const TOKEN_RE: &str = r"(?P<ts>\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?)|(?P<http>(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), \d{2}[ -](?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[ -]\d{4} \d{2}:\d{2}:\d{2} GMT)|(?P<word>[0-9A-Za-z_]+)";

fn patterns() -> Result<&'static Patterns, NormalizeError> {
    static P: OnceLock<Patterns> = OnceLock::new();
    if let Some(p) = P.get() {
        return Ok(p);
    }
    let p = Patterns {
        token: Regex::new(TOKEN_RE)?,
        exc_raw: Regex::new(r#""exc"\s*:\s*"(?:[^"\\]|\\.)*""#)?,
        exc_id_raw: Regex::new(r#"(__frappe_exc_id(?:\\)*"\s*:\s*(?:\\)*")[0-9a-f]+"#)?,
    };
    Ok(P.get_or_init(|| p))
}

/// Nama hash Frappe sebagai nilai utuh: `make_autoname("hash")` (10 karakter base32hex,
/// `model/naming.py: make_autoname`) atau `frappe.generate_hash()` (56 hex). Wajib memuat
/// huruf supaya angka 10 digit (epoch, `_version_number`) tidak ikut tersamarkan.
pub fn is_hash_like(w: &str) -> bool {
    let b = w.as_bytes();
    let has_letter = b.iter().any(u8::is_ascii_lowercase);
    match b.len() {
        10 => {
            has_letter
                && b.iter()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'v').contains(c))
        }
        56 => {
            has_letter
                && b.iter()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        }
        _ => false,
    }
}

/// Token hash di dalam teks: seperti [`is_hash_like`] dan wajib memuat angka.
pub fn is_hash_like_embedded(w: &str) -> bool {
    is_hash_like(w) && w.bytes().any(|c| c.is_ascii_digit())
}

/// Aturan pengenalan hash untuk satu sisi pada satu langkah.
struct HashRule<'a> {
    /// String yang seluruhnya berbentuk hash di dokumen ini.
    whole: HashSet<String>,
    /// Hash yang sudah dipetakan di langkah sebelumnya.
    known: &'a IndexMap<String, String>,
}

impl HashRule<'_> {
    fn is_hash(&self, w: &str) -> bool {
        is_hash_like_embedded(w)
            || (is_hash_like(w) && (self.whole.contains(w) || self.known.contains_key(w)))
    }
}

fn whole_values(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::String(s) if is_hash_like(s) => {
            out.insert(s.clone());
        }
        Value::Array(a) => a.iter().for_each(|x| whole_values(x, out)),
        Value::Object(o) => o.values().for_each(|x| whole_values(x, out)),
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ts,
    Http,
    Hash,
}

/// Bentuk timestamp yang ikut di placeholder, supaya presisi yang salah tetap terlihat.
fn ts_shape(ts: &str) -> String {
    let sep = ts.as_bytes().get(10).copied().unwrap_or(b' ');
    let frac = ts.find('.').map_or(0, |i| ts.len() - i - 1);
    match (sep, frac) {
        (b' ', 6) => String::new(),
        (b' ', 0) => ":s".to_owned(),
        (b' ', n) => format!(":f{n}"),
        (_, n) => format!(":T{n}"),
    }
}

/// State normalisasi satu sisi selama satu skenario.
#[derive(Debug, Clone, Default)]
pub struct SideNorm {
    hashes: IndexMap<String, String>,
    stamps: IndexMap<String, String>,
    /// (nilai mentah, placeholder), diganti sebagai substring.
    masks: Vec<(String, String)>,
}

impl SideNorm {
    pub fn new(host: &str, origin: &str) -> Self {
        let mut s = Self::default();
        s.add_mask(origin, "<ORIGIN>");
        s.add_mask(host, "<HOST>");
        s
    }

    /// Daftarkan nilai rahasia (sid, CSRF). `Guest` dan string kosong bukan rahasia.
    pub fn add_secret(&mut self, value: &str, placeholder: &str) {
        if value != "Guest" {
            self.add_mask(value, placeholder);
        }
    }

    fn add_mask(&mut self, value: &str, placeholder: &str) {
        if value.is_empty() || self.masks.iter().any(|(v, _)| v == value) {
            return;
        }
        self.masks.push((value.to_owned(), placeholder.to_owned()));
        // Nilai terpanjang dulu supaya origin menang atas host.
        self.masks.sort_by_key(|(v, _)| std::cmp::Reverse(v.len()));
    }

    /// Nilai mentah di balik placeholder `<Hn>`/`<TSn…>` (untuk legenda laporan).
    pub fn raw_of(&self, placeholder: &str) -> Option<&str> {
        self.hashes
            .iter()
            .chain(&self.stamps)
            .find(|(_, p)| p.as_str() == placeholder)
            .map(|(r, _)| r.as_str())
    }

    fn hash_ph(&mut self, raw: &str) -> String {
        let n = self.hashes.len() + 1;
        self.hashes
            .entry(raw.to_owned())
            .or_insert_with(|| format!("<H{n}>"))
            .clone()
    }

    fn ts_ph(&mut self, raw: &str) -> String {
        let n = self.stamps.len() + 1;
        self.stamps
            .entry(raw.to_owned())
            .or_insert_with(|| format!("<TS{n}{}>", ts_shape(raw)))
            .clone()
    }

    fn mask_str(&self, s: &str) -> Option<String> {
        if !self.masks.iter().any(|(v, _)| s.contains(v.as_str())) {
            return None;
        }
        let mut out = s.to_owned();
        for (v, p) in &self.masks {
            out = out.replace(v.as_str(), p);
        }
        Some(out)
    }
}

/// Dokumen respons: `{body, cookies, headers, raw, status}`.
///
/// `headers` berisi nama huruf kecil → array nilai sesuai urutan; `set-cookie` diurutkan
/// (dibandingkan sebagai multiset: urutan cookie hapus Frappe berasal dari `set()`).
/// `cookies` adalah isi jar setelah respons diterapkan.
pub fn build_doc(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
    cookies: Value,
) -> Result<Value, NormalizeError> {
    let mut hmap: Map<String, Value> = Map::new();
    for (name, value) in headers {
        let entry = hmap
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(a) = entry {
            a.push(Value::String(value.clone()));
        }
    }
    if let Some(Value::Array(cookies_set)) = hmap.get_mut("set-cookie") {
        let p = patterns()?;
        cookies_set.sort_by_cached_key(|v| {
            let s = v.as_str().unwrap_or_default();
            let masked = p.token.replace_all(s, |c: &Captures| {
                if c.name("http").is_some() {
                    "<HTTPDATE>".to_owned()
                } else {
                    c[0].to_owned()
                }
            });
            mask_sid_cookie(&masked)
        });
    }
    let raw = String::from_utf8_lossy(body).into_owned();
    let is_json = hmap
        .get("content-type")
        .and_then(|v| v.get(0))
        .and_then(Value::as_str)
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("json"));
    let mut body_v = if is_json {
        serde_json::from_str(&raw).unwrap_or_else(|_| Value::String(raw.clone()))
    } else {
        Value::String(raw.clone())
    };
    expand_embedded(&mut body_v);
    let mut doc = Map::new();
    doc.insert("body".into(), body_v);
    if !is_json && let Some((boot, shell)) = desk_boot(&raw) {
        doc.insert("boot".into(), boot);
        doc.insert("shell".into(), Value::String(shell));
    }
    doc.insert("cookies".into(), cookies);
    doc.insert("headers".into(), Value::Object(hmap));
    doc.insert("raw".into(), Value::String(raw));
    doc.insert("status".into(), Value::from(status));
    Ok(Value::Object(doc))
}

/// Awal dan akhir JSON boot di HTML `/desk` (`www/desk.html:66-67`).
const BOOT_START: &str = "frappe.boot = ";
const BOOT_END: &str = ";\n\t\t\tfrappe._messages";

/// Boot Desk dari HTML `/desk` (docs/m1/boot.md §5.4): JSON antara `frappe.boot = ` dan
/// `;\n\t\t\tfrappe._messages`, lalu varian cache dibuang (`from_cache`, `change_log`,
/// `user.recent`: oracle meng-cache boot per user dan agen lain yang login membersihkannya, jadi
/// varian yang diterima tidak deterministik) dan `metadata_version` (hash acak per instans)
/// menjadi `<METADATA_VERSION>` bila berupa string. Tipe nilai lain tidak dinormalisasi.
///
/// Mengembalikan `(boot, shell)`; `shell` adalah HTML dengan JSON boot diganti `<BOOT>`. `None` bila
/// halaman bukan shell Desk atau JSON tidak bisa di-parse (perbedaannya tetap terlihat di `raw`).
pub fn desk_boot(raw: &str) -> Option<(Value, String)> {
    let start = raw.find(BOOT_START)? + BOOT_START.len();
    let len = raw[start..].find(BOOT_END)?;
    let text = &raw[start..start + len];
    let mut boot: Value = serde_json::from_str(text).ok()?;
    if let Value::Object(b) = &mut boot {
        b.shift_remove("from_cache");
        b.shift_remove("change_log");
        if let Some(Value::Object(user)) = b.get_mut("user") {
            user.shift_remove("recent");
        }
        if let Some(v @ Value::String(_)) = b.get_mut("metadata_version") {
            *v = Value::String("<METADATA_VERSION>".into());
        }
    }
    let shell = format!("{}<BOOT>{}", &raw[..start], &raw[start + len..]);
    Some((boot, shell))
}

fn mask_sid_cookie(s: &str) -> String {
    match s.strip_prefix("sid=") {
        Some(rest) => {
            let (val, attrs) = rest.split_once(';').unwrap_or((rest, ""));
            if val.is_empty() || val == "Guest" {
                s.to_owned()
            } else {
                format!("sid=<SID>;{attrs}")
            }
        }
        None => s.to_owned(),
    }
}

/// Parse `_server_messages`/`_debug_messages`: string JSON berisi array string JSON.
/// Bila bentuknya lain, nilainya dibungkus `{"<bukan-string>": …}` supaya tetap berbeda.
pub fn expand_embedded(body: &mut Value) {
    let Value::Object(obj) = body else { return };
    for key in ["_server_messages", "_debug_messages"] {
        let Some(v) = obj.get_mut(key) else { continue };
        let parsed = match &mut *v {
            Value::String(s) => match serde_json::from_str::<Value>(s) {
                Ok(Value::Array(items)) => Value::Array(
                    items
                        .into_iter()
                        .map(|it| match it {
                            Value::String(inner) => {
                                serde_json::from_str(&inner).unwrap_or(Value::String(inner))
                            }
                            other => wrap_not_string(other),
                        })
                        .collect(),
                ),
                Ok(other) => wrap_not_string(other),
                Err(_) => continue,
            },
            other => wrap_not_string(other.take()),
        };
        *v = parsed;
    }
}

fn wrap_not_string(v: Value) -> Value {
    let mut m = Map::new();
    m.insert("<bukan-string>".into(), v);
    Value::Object(m)
}

/// Masker tahap 2 (lihat dokumentasi modul).
pub fn mask(doc: &mut Value, side: &SideNorm) -> Result<(), NormalizeError> {
    let p = patterns()?;
    if let Some(Value::Object(body)) = doc.get_mut("body")
        && let Some(exc) = body.get_mut("exc")
    {
        *exc = Value::String("<EXC>".into());
    }
    if let Some(Value::String(raw)) = doc.get_mut("raw") {
        let r = p.exc_raw.replace_all(raw, r#""exc":"<EXC>""#);
        let r = p.exc_id_raw.replace_all(&r, "${1}<EXC_ID>").into_owned();
        *raw = r;
    }
    mask_value(doc, side);
    Ok(())
}

fn mask_value(v: &mut Value, side: &SideNorm) {
    match v {
        Value::String(s) => {
            if let Some(m) = side.mask_str(s) {
                *s = m;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| mask_value(x, side)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                if k == "__frappe_exc_id" {
                    x = Value::String("<EXC_ID>".into());
                } else {
                    mask_value(&mut x, side);
                }
                let k = side.mask_str(&k).unwrap_or(k);
                o.insert(k, x);
            }
        }
        _ => {}
    }
}

/// Token tahap 3 untuk sepasang nilai (respons atau dump tabel) dari kedua sisi.
pub fn normalize_pair(
    a: &mut Value,
    b: &mut Value,
    sa: &mut SideNorm,
    sb: &mut SideNorm,
) -> Result<(), NormalizeError> {
    let p = patterns()?;
    let tokens = |v: &Value, side: &SideNorm| {
        let mut rule = HashRule {
            whole: HashSet::new(),
            known: &side.hashes,
        };
        whole_values(v, &mut rule.whole);
        let mut out = IndexMap::new();
        collect(v, p, &rule, &mut out);
        out
    };
    let ta = tokens(a, sa);
    let tb = tokens(b, sb);
    let shared: HashSet<String> = ta.keys().filter(|k| tb.contains_key(*k)).cloned().collect();
    assign(&ta, &shared, sa);
    assign(&tb, &shared, sb);
    rewrite(a, p, &shared, sa);
    rewrite(b, p, &shared, sb);
    Ok(())
}

fn scan(s: &str, p: &Patterns, rule: &HashRule<'_>, out: &mut IndexMap<String, Kind>) {
    for c in p.token.captures_iter(s) {
        let (tok, kind) = if let Some(m) = c.name("ts") {
            (m.as_str(), Kind::Ts)
        } else if let Some(m) = c.name("http") {
            (m.as_str(), Kind::Http)
        } else if let Some(m) = c.name("word").filter(|m| rule.is_hash(m.as_str())) {
            (m.as_str(), Kind::Hash)
        } else {
            continue;
        };
        if !out.contains_key(tok) {
            out.insert(tok.to_owned(), kind);
        }
    }
}

/// Walk kanonik: key objek terurut, array berurutan.
fn collect(v: &Value, p: &Patterns, rule: &HashRule<'_>, out: &mut IndexMap<String, Kind>) {
    match v {
        Value::String(s) => scan(s, p, rule, out),
        Value::Array(a) => a.iter().for_each(|x| collect(x, p, rule, out)),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for k in keys {
                scan(k, p, rule, out);
                if let Some(x) = o.get(k) {
                    collect(x, p, rule, out);
                }
            }
        }
        _ => {}
    }
}

fn assign(tokens: &IndexMap<String, Kind>, shared: &HashSet<String>, side: &mut SideNorm) {
    for (tok, kind) in tokens {
        if shared.contains(tok) {
            continue;
        }
        match kind {
            Kind::Hash => {
                side.hash_ph(tok);
            }
            Kind::Ts => {
                side.ts_ph(tok);
            }
            Kind::Http => {}
        }
    }
}

fn rewrite_str(s: &str, p: &Patterns, shared: &HashSet<String>, side: &mut SideNorm) -> String {
    p.token
        .replace_all(s, |c: &Captures| {
            let whole = &c[0];
            if shared.contains(whole) {
                return whole.to_owned();
            }
            if c.name("ts").is_some() {
                side.ts_ph(whole)
            } else if c.name("http").is_some() {
                "<HTTPDATE>".to_owned()
            } else {
                // Hanya token yang sudah dikenali `assign` (aturan HashRule) yang diganti.
                side.hashes
                    .get(whole)
                    .cloned()
                    .unwrap_or_else(|| whole.to_owned())
            }
        })
        .into_owned()
}

fn rewrite(v: &mut Value, p: &Patterns, shared: &HashSet<String>, side: &mut SideNorm) {
    match v {
        Value::String(s) => *s = rewrite_str(s, p, shared, side),
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite(x, p, shared, side)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                rewrite(&mut x, p, shared, side);
                o.insert(rewrite_str(&k, p, shared, side), x);
            }
        }
        _ => {}
    }
}

/// Urutkan array di path `unordered` (dibandingkan sebagai multiset).
pub fn sort_unordered(doc: &mut Value, path: &crate::path::ExpectPath) {
    if let Some(Value::Array(a)) = path.get_mut(doc) {
        a.sort_by_cached_key(Value::to_string);
    }
}

/// Semua placeholder `<Hn>`/`<TSn…>` di teks (untuk legenda).
pub fn placeholders_in(text: &str) -> IndexSet<String> {
    let mut out = IndexSet::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let tail = &rest[i..];
        let Some(end) = tail.find('>') else { break };
        let ph = &tail[..=end];
        let inner = &ph[1..ph.len() - 1];
        let is_ph = inner
            .strip_prefix("TS")
            .or_else(|| inner.strip_prefix('H'))
            .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        if is_ph {
            out.insert(ph.to_owned());
        }
        rest = &tail[1..];
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn hdrs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    fn full(a: (u16, &[(&str, &str)], &str), b: (u16, &[(&str, &str)], &str)) -> (Value, Value) {
        let mut sa = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
        let mut sb = SideNorm::new("karat.localhost", "http://karat.localhost:8022");
        let mut da = build_doc(a.0, &hdrs(a.1), a.2.as_bytes(), json!({})).unwrap();
        let mut db = build_doc(b.0, &hdrs(b.1), b.2.as_bytes(), json!({})).unwrap();
        mask(&mut da, &sa).unwrap();
        mask(&mut db, &sb).unwrap();
        normalize_pair(&mut da, &mut db, &mut sa, &mut sb).unwrap();
        (da, db)
    }

    const CT: (&str, &str) = ("Content-Type", "application/json");

    #[test]
    fn desk_boot_dinormalisasi() {
        let html = "<script>\n\t\t\tfrappe.boot = {\"user\":{\"name\":\"Administrator\",\"recent\":\"null\"},\"sitename\":\"oracle.localhost\",\"change_log\":[],\"metadata_version\":\"886cdfd5975a32d7b129ecb526db587a5c5cb0fe0f5eeea082124908\",\"from_cache\":1,\"x\":0.0};\n\t\t\tfrappe._messages = frappe.boot[\"__messages\"];</script>";
        let (boot, shell) = desk_boot(html).unwrap();
        assert_eq!(
            boot,
            json!({"user": {"name": "Administrator"}, "sitename": "oracle.localhost",
                   "metadata_version": "<METADATA_VERSION>", "x": 0.0})
        );
        assert_eq!(
            shell,
            "<script>\n\t\t\tfrappe.boot = <BOOT>;\n\t\t\tfrappe._messages = frappe.boot[\"__messages\"];</script>"
        );
        assert!(desk_boot("<html>tanpa boot</html>").is_none());
        // Dokumen HTML /desk punya akar boot dan shell; host sisi tersamarkan di sitename.
        let (da, db) = full(
            (200, &[("Content-Type", "text/html; charset=utf-8")], html),
            (
                200,
                &[("Content-Type", "text/html; charset=utf-8")],
                &html.replace("oracle.localhost", "karat.localhost"),
            ),
        );
        assert_eq!(da["boot"], db["boot"]);
        assert_eq!(da["boot"]["sitename"], json!("<HOST>"));
        assert_eq!(da["shell"], db["shell"]);
    }

    #[test]
    fn hash_like_rules() {
        assert!(is_hash_like("d6135g609s"));
        assert!(is_hash_like("rd288apio2"));
        assert!(!is_hash_like("1796609268")); // epoch 10 digit
        assert!(!is_hash_like("kt-simple-"));
        assert!(!is_hash_like("abcdefghiw")); // w di luar base32hex
        assert!(is_hash_like(&"ab".repeat(28)));
        assert!(!is_hash_like(&"AB".repeat(28)));
    }

    #[test]
    fn insert_response_normalizes_name_and_timestamps() {
        let a = r#"{"docs":[{"name":"d6135g609s","creation":"2026-12-07 11:39:21.778023","modified":"2026-12-07 11:39:21.778023","title":"t","localname":"new-kt-simple-1"}]}"#;
        let b = r#"{"docs":[{"name":"e0snaj39kt","creation":"2026-12-07 11:39:22.000001","modified":"2026-12-07 11:39:22.000001","title":"t","localname":"new-kt-simple-1"}]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["body"]["docs"][0]["name"], "<H1>");
        assert_eq!(da["body"]["docs"][0]["creation"], "<TS1>");
        assert_eq!(da["body"]["docs"][0]["modified"], "<TS1>");
    }

    #[test]
    fn creation_modified_relation_is_kept() {
        // Karat yang salah membuat creation != modified pada insert harus tertangkap.
        let a = r#"{"c":"2026-12-07 11:39:21.778023","m":"2026-12-07 11:39:21.778023"}"#;
        let b = r#"{"c":"2026-12-07 11:39:22.000001","m":"2026-12-07 11:39:22.000002"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_ne!(da["body"], db["body"]);
    }

    #[test]
    fn precision_shape_is_visible() {
        let a = r#"{"m":"2026-12-07 11:39:21.778023"}"#;
        let b = r#"{"m":"2026-12-07 11:39:21"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["m"], "<TS1>");
        assert_eq!(db["body"]["m"], "<TS1:s>");
    }

    #[test]
    fn shared_tokens_stay_literal() {
        let a = r#"{"fields":[{"name":"rd288apio2"}],"seed":"2026-12-07 07:49:49.081963"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], a));
        assert_eq!(da["body"]["fields"][0]["name"], "rd288apio2");
        assert_eq!(da["body"]["seed"], "2026-12-07 07:49:49.081963");
        assert_eq!(da, db);
    }

    #[test]
    fn different_snapshot_value_is_not_hidden() {
        // Nilai shared tetap literal, jadi DocField yang hilang di satu sisi terlihat.
        let a = r#"{"f":["rd288apio2","rd2qjuijg3"]}"#;
        let b = r#"{"f":["rd288apio2"]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["f"], json!(["rd288apio2", "<H1>"]));
        assert_eq!(db["body"]["f"], json!(["rd288apio2"]));
    }

    #[test]
    fn server_messages_exc_and_exc_id() {
        let msg = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, hq5ojahlv2]: title","exc_type":"MandatoryError","exc":"[\"Traceback...\"]","_server_messages":"[\"{\\\"message\\\":\\\"x\\\",\\\"__frappe_exc_id\\\":\\\"e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6\\\"}\"]"}"#;
        let msg_b = msg
            .replace("hq5ojahlv2", "aaaaaaaaa1")
            .replace("Traceback...", "lain")
            .replace("e9845d9a6b", "0000000000");
        let (da, db) = full((417, &[CT], msg), (417, &[CT], &msg_b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(
            da["body"]["_server_messages"],
            json!([{"message": "x", "__frappe_exc_id": "<EXC_ID>"}])
        );
        assert_eq!(da["body"]["exc"], "<EXC>");
        assert_eq!(
            da["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
    }

    #[test]
    fn server_messages_type_change_is_visible() {
        let a = r#"{"_server_messages":"[\"{\\\"m\\\":1}\"]"}"#;
        let b = r#"{"_server_messages":[{"m":1}]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_ne!(da["body"], db["body"]);
    }

    #[test]
    fn cookies_sid_expires_host_and_multiset() {
        let a: &[(&str, &str)] = &[
            CT,
            (
                "Set-Cookie",
                "sid=b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee; Expires=Mon, 14 Dec 2026 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
            ),
            (
                "Set-Cookie",
                "user_lang=; Expires=Sun, 06 Dec 2026 05:02:49 GMT; Path=/",
            ),
            (
                "Set-Cookie",
                "full_name=; Expires=Sun, 06 Dec 2026 05:02:49 GMT; Path=/",
            ),
            (
                "WWW-Authenticate",
                "Bearer resource_metadata=\"http://oracle.localhost/.well-known/x\"",
            ),
        ];
        let b: &[(&str, &str)] = &[
            CT,
            (
                "set-cookie",
                "full_name=; Expires=Sun, 06 Dec 2026 05:02:50 GMT; Path=/",
            ),
            (
                "set-cookie",
                "sid=c0ffee40eb5dc93077dc1696db5c0495639e3390434e010e5de02eee; Expires=Mon, 14 Dec 2026 07:02:50 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
            ),
            (
                "set-cookie",
                "user_lang=; Expires=Sun, 06 Dec 2026 05:02:50 GMT; Path=/",
            ),
            (
                "www-authenticate",
                "Bearer resource_metadata=\"http://karat.localhost/.well-known/x\"",
            ),
        ];
        let (da, db) = full((200, a, "{}"), (200, b, "{}"));
        assert_eq!(da["headers"], db["headers"]);
        // Diurutkan: full_name, sid, user_lang. Di runner nilai sid sudah jadi <SID> (secret).
        assert_eq!(
            da["headers"]["set-cookie"][1],
            "sid=<H1>; Expires=<HTTPDATE>; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax"
        );
        assert_eq!(
            da["headers"]["www-authenticate"][0],
            "Bearer resource_metadata=\"http://<HOST>/.well-known/x\""
        );
    }

    #[test]
    fn secrets_are_masked_before_tokens() {
        let mut sa = SideNorm::new("h", "http://h");
        sa.add_secret(
            "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee",
            "<SID>",
        );
        sa.add_secret("Guest", "<SID>");
        let mut d = build_doc(
            200,
            &hdrs(&[CT]),
            br#"{"x":"sid b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee","g":"Guest"}"#,
            json!({"sid": "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee"}),
        )
        .unwrap();
        mask(&mut d, &sa).unwrap();
        assert_eq!(d["body"]["x"], "sid <SID>");
        assert_eq!(d["body"]["g"], "Guest");
        assert_eq!(d["cookies"]["sid"], "<SID>");
    }

    #[test]
    fn numbering_ignores_key_emission_order() {
        let a = r#"{"a":"d6135g609s","b":"e0snaj39kt"}"#;
        let b = r#"{"b":"vvvvvvvvv2","a":"uuuuuuuuu1"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["a"], db["body"]["a"]);
        assert_eq!(da["body"]["b"], db["body"]["b"]);
        // Urutan key tetap seperti emisi (dibandingkan terpisah oleh diff).
        let keys: Vec<_> = db["body"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["b", "a"]);
    }

    #[test]
    fn non_json_body_stays_text() {
        let (da, _) = full(
            (
                200,
                &[("Content-Type", "text/html; charset=utf-8")],
                "<p>2026-12-07 01:02:03</p>",
            ),
            (200, &[("Content-Type", "text/html")], "<p>x</p>"),
        );
        assert_eq!(da["body"], "<p><TS1:s></p>");
    }

    #[test]
    fn words_in_text_are_not_hashes() {
        // "revalidate" dan "navigation" berhuruf a-v, tetapi bukan nama: tidak boleh jadi <Hn>.
        let a: &[(&str, &str)] = &[CT, ("Cache-Control", "no-store,must-revalidate")];
        let b: &[(&str, &str)] = &[CT];
        let (da, _) = full(
            (200, a, r#"{"html":"<nav class=\"navigation\">"}"#),
            (200, b, r#"{"html":"<nav>"}"#),
        );
        assert_eq!(
            da["headers"]["cache-control"][0],
            "no-store,must-revalidate"
        );
        assert_eq!(da["body"]["html"], "<nav class=\"navigation\">");
        assert!(is_hash_like_embedded("d6135g609s"));
        assert!(!is_hash_like_embedded("revalidate"));
    }

    #[test]
    fn digitless_name_is_hash_as_whole_value_and_in_raw() {
        // ~1% nama hash tidak memuat angka; dikenali sebagai nilai utuh, lalu ikut di raw.
        let a = r#"{"name":"abcdefghij","msg":"Saved abcdefghij"}"#;
        let b = r#"{"name":"klmnopqrst","msg":"Saved klmnopqrst"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"], json!({"name": "<H1>", "msg": "Saved <H1>"}));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
    }

    #[test]
    fn placeholders_found_in_text() {
        let ph = placeholders_in("a <H1> b <TS2:s> <SID> <HTTPDATE> <H12>");
        assert_eq!(
            ph.into_iter().collect::<Vec<_>>(),
            ["<H1>", "<TS2:s>", "<H12>"]
        );
    }
}
