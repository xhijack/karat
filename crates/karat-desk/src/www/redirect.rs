//! `website/path_resolver.py:resolve_redirect`: hook `website_redirects` lalu Website Settings
//! `route_redirects` (www §2.2). Aturan regex Python: [`karat_core::pyre`] mem-parse pola (teks galat, nomor grup,
//! template) dan menerjemahkannya ke `fancy-regex`; [`PyRegex`] meniru `re.match` (berjangkar di awal) dan `re.sub`
//! (semua kecocokan tanpa tumpang tindih, kecocokan kosong sesudah kecocokan tak kosong ikut diganti, `must_advance`
//! `sre` sesudah kecocokan kosong, grup yang tidak ikut menjadi teks kosong). Korpus emas
//! `tests/data/redirect_regex_corpus.jsonl` (`oracle/scripts/gen_redirect_regex_corpus.py`). Cache Redis
//! `website_redirects[path or "/"]` (dict aturan yang cocok atau `False`) ditiru: dibaca sebelum loop, ditulis
//! sesudahnya, dibuang `clear_cache` (simpan Website Settings), jadi aturan rusak hanya dicatat sekali per path.

use super::page::Page;
use axum::http::StatusCode;
use karat_core::pyre::{self, PyReError, TItem};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Satu aturan redirect (`{"source", "target", "redirect_http_status", "forward_query_parameters",
/// "match_with_query_string"}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectRule {
    /// `None` untuk kolom NULL di `tabWebsite Route Redirect`.
    pub source: Option<String>,
    pub target: Option<String>,
    pub status: Option<u16>,
    pub forward_query_parameters: bool,
    pub match_with_query_string: bool,
}

impl RedirectRule {
    fn from_hook(v: &Json) -> Option<Self> {
        let o = v.as_object()?;
        let s = |k: &str| o.get(k).and_then(Json::as_str).map(str::to_owned);
        Some(Self {
            source: Some(s("source")?),
            target: Some(s("target")?),
            status: o
                .get("redirect_http_status")
                .and_then(Json::as_u64)
                .and_then(|n| u16::try_from(n).ok()),
            forward_query_parameters: o
                .get("forward_query_parameters")
                .is_some_and(karat_core::pystr::truthy),
            match_with_query_string: o
                .get("match_with_query_string")
                .is_some_and(karat_core::pystr::truthy),
        })
    }
}

/// Hasil pencocokan: hasil `re.sub` (tanpa query), status, dan `forward_query_parameters` (bentuk dict cache
/// `website_redirects`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matched {
    pub location: String,
    pub status: u16,
    pub forward_query_parameters: bool,
}

impl Matched {
    /// `raise_redirect`: `forward_query_params and query_string` -> tambah `?`/`&` + query string.
    pub fn location_with_query(&self, query_string: &str) -> String {
        let mut location = self.location.clone();
        if self.forward_query_parameters && !query_string.is_empty() {
            location.push(if location.contains('?') { '&' } else { '?' });
            location.push_str(query_string);
        }
        location
    }

    fn to_cache(&self) -> Json {
        serde_json::json!({
            "path": self.location,
            "status_code": self.status,
            "forward_query_parameters": self.forward_query_parameters,
        })
    }

    fn from_cache(v: &Json) -> Option<Self> {
        Some(Self {
            location: v.get("path")?.as_str()?.to_owned(),
            status: v
                .get("status_code")
                .and_then(Json::as_u64)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(301),
            forward_query_parameters: v
                .get("forward_query_parameters")
                .is_some_and(karat_core::pystr::truthy),
        })
    }
}

/// Hasil loop `resolve_redirect`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolved {
    pub matched: Option<Matched>,
    /// `(pola, str(e))` berurutan untuk aturan yang `re.match`-nya melempar `re.error`: upstream
    /// `frappe.log_error("Broken Redirect: " + pattern)` lalu lanjut ke aturan berikutnya. Contoh nyata: `(?P<nama>..)`
    /// dan `\g<nama>` lolos `validate_redirects`, lalu `_sanitize_content` (sesudah `validate`) membuang `<nama>`
    /// sebagai tag HTML sebelum disimpan.
    pub broken: Vec<(String, String)>,
}

/// Pola `re` Python yang sudah dikompilasi ke `fancy-regex`.
#[derive(Debug)]
pub struct PyRegex {
    re: fancy_regex::Regex,
    /// `(?:pola)(?!\G)` (dicari berjangkar; `\G...(?!\G)` keliru gagal di `fancy-regex` 0.21 lewat jalan pintas
    /// `at_start`): kecocokan tidak kosong berprioritas tertinggi yang mulai tepat di posisi pencarian
    /// (`must_advance` `sre` sesudah kecocokan kosong).
    nonempty: fancy_regex::Regex,
    pattern: pyre::Pattern,
}

fn runtime(e: fancy_regex::Error) -> PyReError {
    PyReError::Unsupported(format!("batas eksekusi fancy-regex: {e}"))
}

impl PyRegex {
    /// `re.compile(pattern)`; terjemahan yang ditolak `fancy-regex` (mis. ukuran NFA) di luar subset.
    pub fn new(pattern: &str) -> Result<Self, PyReError> {
        let pattern = pyre::compile(pattern)?;
        let translated = pattern.translate()?;
        let build = |src: &str| {
            fancy_regex::Regex::new(src).map_err(|e| {
                PyReError::Unsupported(format!("terjemahan regex ditolak fancy-regex: {e}"))
            })
        };
        Ok(Self {
            re: build(&translated)?,
            nonempty: build(&format!("(?:{translated})(?!\\G)"))?,
            pattern,
        })
    }

    /// `re.match(pattern, text) is not None`: kecocokan paling kiri `fancy-regex` sama dengan kecocokan `sre` di
    /// posisi itu (prioritas cabang/kuantor), jadi cukup diperiksa mulainya di 0.
    pub fn is_match(&self, text: &str) -> Result<bool, PyReError> {
        let found = self.re.find_from_pos(text, 0).map_err(runtime)?;
        Ok(found.is_some_and(|m| m.start() == 0))
    }

    /// `re.sub(pattern, repl, text)` (`_sre` `pattern_subx`).
    pub fn sub(&self, repl: &str, text: &str) -> Result<String, PyReError> {
        let template = if repl.contains('\\') {
            self.pattern.parse_template(repl)?
        } else {
            vec![TItem::Lit(repl.to_owned())]
        };
        let (mut out, mut last, mut pos, mut must_advance) = (String::new(), 0, 0, false);
        while pos <= text.len() {
            let Some(mut caps) = self.re.captures_from_pos(text, pos).map_err(runtime)? else {
                break;
            };
            if must_advance
                && caps
                    .get(0)
                    .is_some_and(|m| m.start() == pos && m.end() == pos)
            {
                // `sre` mencari kecocokan tidak kosong di `pos` dulu, baru maju satu karakter.
                let input = fancy_regex::RegexInput::new(text)
                    .from_pos(pos)
                    .anchored(true);
                match self.nonempty.captures_input(input).map_err(runtime)? {
                    Some(c) => caps = c,
                    None => {
                        let Some(c) = text[pos..].chars().next() else {
                            break;
                        };
                        (pos, must_advance) = (pos + c.len_utf8(), false);
                        continue;
                    }
                }
            }
            let Some(m) = caps.get(0) else { break };
            out.push_str(&text[last..m.start()]);
            for item in &template {
                match item {
                    TItem::Lit(s) => out.push_str(s),
                    TItem::Group(g) => out.push_str(caps.get(*g).map_or("", |g| g.as_str())),
                }
            }
            (last, pos, must_advance) = (m.end(), m.end(), m.start() == m.end());
        }
        out.push_str(&text[last..]);
        Ok(out)
    }
}

/// `re._compile` memakai cache; di sini cache proses per teks pola (dikosongkan di 512 entri seperti `_MAXCACHE`).
fn compiled(pattern: &str) -> Result<Arc<PyRegex>, PyReError> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<PyRegex>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some(re) = cache.lock().ok().and_then(|c| c.get(pattern).cloned()) {
        return Ok(re);
    }
    let re = Arc::new(PyRegex::new(pattern)?);
    if let Ok(mut c) = cache.lock() {
        if c.len() >= 512 {
            c.clear();
        }
        c.insert(pattern.to_owned(), Arc::clone(&re));
    }
    Ok(re)
}

/// Cocokkan `path` (sudah di-strip) dengan aturan berurutan (loop `resolve_redirect`). `Err` = pengecualian yang
/// upstream biarkan lolos menjadi 500 (atau di luar subset): D-4 S-WWW-13 di pemanggil.
pub fn match_rules(
    rules: &[RedirectRule],
    path: &str,
    query_string: &str,
) -> Result<Resolved, PyReError> {
    // `rule["source"].strip(...)`/`re.sub(pattern, None, ...)` pada NULL: AttributeError/TypeError (500) upstream.
    let null = || PyReError::Unsupported("Website Route Redirect dengan source/target NULL".into());
    let mut out = Resolved::default();
    for (i, rule) in rules.iter().enumerate() {
        let pattern = pyre::redirect_pattern(rule.source.as_deref().ok_or_else(null)?);
        let mut to_match = path.to_owned();
        if !query_string.is_empty() && rule.match_with_query_string {
            to_match = format!("{path}?{query_string}");
        }
        let re = match compiled(&pattern) {
            Ok(re) => re,
            // `except re.error: frappe.log_error(...)`, lalu `if match:` membaca `match` iterasi sebelumnya, yang
            // selalu None (aturan yang cocok sudah raise Redirect). Di aturan pertama `match` belum terikat:
            // UnboundLocalError (500).
            Err(PyReError::Pattern(e)) if i > 0 => {
                out.broken.push((pattern, e));
                continue;
            }
            Err(PyReError::Pattern(e)) => {
                return Err(PyReError::Unsupported(format!(
                    "re.error di aturan redirect pertama (UnboundLocalError upstream): {e}"
                )));
            }
            // OverflowError/ValueError tidak ditangkap `except re.error`.
            Err(e) => return Err(e),
        };
        if !re.is_match(&to_match)? {
            continue;
        }
        // Galat template `re.sub` di luar `try`: lolos menjadi 500.
        let location = re.sub(rule.target.as_deref().ok_or_else(null)?, &to_match)?;
        out.matched = Some(Matched {
            location,
            status: rule.status.filter(|s| *s != 0).unwrap_or(301),
            forward_query_parameters: rule.forward_query_parameters,
        });
        return Ok(out);
    }
    Ok(out)
}

/// `resolve_redirect(path, request.query_string)` -> `RedirectPage(path, status)`.
pub async fn resolve_redirect(
    ctx: &mut Ctx,
    hooks: &Hooks,
    path: &str,
) -> FrappeResult<Option<Page>> {
    let mut rules: Vec<RedirectRule> = hooks
        .list("website_redirects")
        .iter()
        .filter_map(RedirectRule::from_hook)
        .collect();
    let query = ctx.request.query.clone();
    // `use_cache = not (query_string and any(rule.get("match_with_query_string") for rule in redirects))` atas hook
    // saja; kunci `path or "/"`.
    let use_cache = query.is_empty() || !rules.iter().any(|r| r.match_with_query_string);
    let key = if path.is_empty() { "/" } else { path };
    let cache = ctx.site.cache.clone();
    let cache_err = |e: karat_core::cache::CacheError| {
        FrappeError::internal(format!("cache website_redirects: {e}"))
    };
    if use_cache {
        match cache
            .hget::<Json>("website_redirects", key)
            .await
            .map_err(cache_err)?
        {
            Some(Json::Bool(false)) => return Ok(None),
            Some(v) => {
                if let Some(m) = Matched::from_cache(&v) {
                    return Ok(Some(redirect_page(path, &m, &query)));
                }
            }
            None => {}
        }
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `source`, `target`, `redirect_http_status`, `forward_query_parameters` from `tabWebsite Route Redirect` where `parent` = 'Website Settings' and `parenttype` = 'Website Settings' and `parentfield` = 'route_redirects' order by `idx`",
        &[],
    )
    .await?;
    for r in rows {
        let s = |k: &str| match r.get(k) {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        };
        // redirect_http_status bertipe Select (varchar).
        let int = |k: &str| match r.get(k) {
            Some(Value::Int(i)) => *i,
            Some(Value::Str(s)) => karat_core::pystr::cint_str(s),
            _ => 0,
        };
        rules.push(RedirectRule {
            source: s("source"),
            target: s("target"),
            status: u16::try_from(int("redirect_http_status")).ok(),
            forward_query_parameters: int("forward_query_parameters") != 0,
            match_with_query_string: false,
        });
    }
    let resolved = match match_rules(&rules, path, &query) {
        Ok(r) => r,
        Err(PyReError::Pattern(e) | PyReError::Raise(e) | PyReError::Unsupported(e)) => {
            // STUB S-WWW-13: pola di luar subset `pyre` (IGNORECASE, `\N{...}`, nama grup non-ASCII, sarang > 100,
            // grup penangkap di pengulangan yang bisa kosong, terjemahan yang ditolak `fancy-regex`, batas
            // backtrack), kolom NULL, dan pengecualian yang upstream biarkan menjadi 500 (OverflowError/ValueError
            // `re.compile`, galat template `re.sub`, `re.error` di aturan pertama).
            return Err(ctx.not_implemented(format!("regex redirect: {e}")));
        }
    };
    for (pattern, msg) in &resolved.broken {
        let err = FrappeError::new(ExcType::PatternError, msg.as_str());
        karat_doc::error_log::log_error(ctx, &format!("Broken Redirect: {pattern}"), &err).await?;
    }
    if use_cache {
        let value = resolved
            .matched
            .as_ref()
            .map_or(Json::Bool(false), Matched::to_cache);
        cache
            .hset("website_redirects", key, &value)
            .await
            .map_err(cache_err)?;
    }
    Ok(resolved.matched.map(|m| redirect_page(path, &m, &query)))
}

/// `raise_redirect(...)` -> `RedirectPage(path, status)`.
fn redirect_page(path: &str, m: &Matched, query: &str) -> Page {
    let status = StatusCode::from_u16(m.status).unwrap_or(StatusCode::MOVED_PERMANENTLY);
    Page::redirect(path, m.location_with_query(query), status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hook_rules() -> Vec<RedirectRule> {
        // hooks.py frappe v16.63.1 website_redirects.
        [
            json!({"source": r"/app/(.*)", "target": r"/desk/\1", "forward_query_parameters": true}),
            json!({"source": "/apps", "target": "/desk"}),
            json!({"source": "/app", "target": "/desk"}),
        ]
        .iter()
        .filter_map(RedirectRule::from_hook)
        .collect()
    }

    fn m(path: &str, q: &str) -> Option<(String, u16)> {
        match_rules(&hook_rules(), path, q)
            .unwrap()
            .matched
            .map(|m| (m.location_with_query(q), m.status))
    }

    #[test]
    fn redirect_hook_seperti_oracle() {
        assert_eq!(m("app", ""), Some(("/desk".into(), 301)));
        assert_eq!(m("apps", ""), Some(("/desk".into(), 301)));
        assert_eq!(
            m("app/kt-simple", "x=1&y=2"),
            Some(("/desk/kt-simple?x=1&y=2".into(), 301))
        );
        // Tanpa forward_query_parameters query tidak ikut.
        assert_eq!(m("app", "x=1"), Some(("/desk".into(), 301)));
        assert_eq!(m("login", ""), None);
        assert_eq!(m("xapp", ""), None);
        assert_eq!(m("application", ""), None);
    }

    /// `except re.error: frappe.log_error("Broken Redirect: " + pattern)` lalu aturan berikutnya; pengecualian lain
    /// lolos (D-4). Probe image oracle: `(?P<nama>\w+)` tersimpan sebagai `(?P\w+)` sesudah `sanitize_html`.
    #[test]
    fn aturan_rusak_dicatat_lalu_dilewati() {
        let rule = |s: &str, t: &str| RedirectRule {
            source: Some(s.into()),
            target: Some(t.into()),
            status: None,
            forward_query_parameters: false,
            match_with_query_string: false,
        };
        let mut rules = hook_rules();
        rules.push(rule(r"/kt-named/(?P\w+)", r"/kt-named-baru/\g"));
        rules.push(rule(r"/kt-named/(\w+)", r"/kt-named-dua/\1"));
        let r = match_rules(&rules, "kt-named/abc", "").unwrap();
        assert_eq!(
            r.matched,
            Some(Matched {
                location: "/kt-named-dua/abc".into(),
                status: 301,
                forward_query_parameters: false
            })
        );
        assert_eq!(
            r.broken,
            [(
                r"kt-named/(?P\w+)$".to_owned(),
                r"unknown extension ?P\w at position 10".to_owned()
            )]
        );
        let r = match_rules(&rules, "login", "").unwrap();
        assert_eq!((r.matched, r.broken.len()), (None, 1));
        // Hook /app cocok lebih dulu: aturan rusak tidak tersentuh.
        assert!(match_rules(&rules, "app", "").unwrap().broken.is_empty());
        // re.error di aturan pertama: `match` belum terikat (UnboundLocalError) -> D-4.
        assert!(matches!(
            match_rules(&[rule("(", "/x")], "a", ""),
            Err(PyReError::Unsupported(_))
        ));
        // OverflowError tidak ditangkap `except re.error`.
        let first = hook_rules().remove(0);
        assert!(matches!(
            match_rules(&[first.clone(), rule("a{99999999999}", "/x")], "a", ""),
            Err(PyReError::Raise(_))
        ));
        // Galat template `re.sub` di luar `try`.
        assert!(matches!(
            match_rules(&[first, rule("/kt-t/(x)", r"/y/\g")], "kt-t/x", ""),
            Err(PyReError::Pattern(_))
        ));
    }

    /// Dict cache `website_redirects` menyimpan hasil `re.sub` tanpa query; query diteruskan saat dibaca
    /// (`raise_redirect` dipanggil ulang dengan query request yang baru).
    #[test]
    fn cache_website_redirects_bolak_balik() {
        let m = Matched {
            location: "/desk/x?a=1".into(),
            status: 302,
            forward_query_parameters: true,
        };
        let v = m.to_cache();
        assert_eq!(
            v,
            json!({"path": "/desk/x?a=1", "status_code": 302, "forward_query_parameters": true})
        );
        let back = Matched::from_cache(&v).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.location_with_query("b=2"), "/desk/x?a=1&b=2");
        assert_eq!(back.location_with_query(""), "/desk/x?a=1");
        // `redirect_to.get("status_code", 301)`.
        assert_eq!(
            Matched::from_cache(&json!({"path": "/y"})).unwrap().status,
            301
        );
        assert!(Matched::from_cache(&json!(false)).is_none());
    }

    /// Nilai dokumen dari JSON korpus (`None`, int, float, str; selain itu JSON apa adanya).
    fn value(v: &Json) -> Value {
        match v {
            Json::Null => Value::Null,
            Json::String(s) => Value::Str(s.clone()),
            Json::Number(n) if n.is_i64() => Value::Int(n.as_i64().unwrap()),
            Json::Number(n) if n.is_f64() => Value::Float(n.as_f64().unwrap()),
            other => Value::Json(other.clone()),
        }
    }

    /// Hanya `str(e)` yang terlihat (`frappe.throw` membungkus `str(e)`), ditambah pembeda `re.error` dan pengecualian
    /// lain (hanya `re.error` yang ditangkap `resolve_redirect`).
    fn expected(row: &Json) -> Json {
        let mut r = without_exc(&row["r"]);
        if row["k"] != "v"
            && let Some(exc) = row["r"]["err"]["exc"].as_str()
        {
            let kind = if exc == "PatternError" { exc } else { "lain" };
            r["err"]["exc"] = json!(kind);
        }
        r
    }

    fn without_exc(v: &Json) -> Json {
        match v {
            Json::Object(o) => Json::Object(
                o.iter()
                    .filter(|(k, _)| *k != "exc")
                    .map(|(k, v)| (k.clone(), without_exc(v)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    /// Korpus emas `oracle/scripts/gen_redirect_regex_corpus.py` (Python 3.14.8, image oracle): `re.compile`,
    /// `re.match` + `re.sub` seperti `resolve_redirect`, dan baris `validate_redirects`. Baris di luar subset
    /// (`Unsupported`, D-4 S-WWW-13) hanya boleh berasal dari kelas yang terdaftar.
    #[test]
    fn korpus_regex_python_sama_dengan_oracle() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/redirect_regex_corpus.jsonl"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let (mut rows, mut unsupported, mut diffs) = (0, Vec::new(), Vec::new());
        for line in text.lines() {
            let row: Json = serde_json::from_str(line).unwrap();
            let s = |k: &str| row[k].as_str().unwrap_or_default();
            let got = match s("k") {
                "c" => pyre::compile(s("p"))
                    .map(|p| json!({"ok": {"groups": p.groups, "groupindex": p.groupindex}})),
                "s" => compiled(s("p")).and_then(|re| {
                    let m = re.is_match(s("x"))?;
                    Ok(json!({"m": m, "sub": re.sub(s("t"), s("x"))?}))
                }),
                "v" => pyre::check_redirect(&value(&row["src"]), &value(&row["tgt"]))
                    .map(|()| Json::Null),
                _ => continue,
            };
            rows += 1;
            let got = match got {
                Ok(v) => v,
                Err(PyReError::Pattern(msg) | PyReError::Raise(msg)) if s("k") == "v" => {
                    json!({ "str": msg })
                }
                Err(PyReError::Pattern(msg)) => json!({"err": {"exc": "PatternError", "str": msg}}),
                Err(PyReError::Raise(msg)) => json!({"err": {"exc": "lain", "str": msg}}),
                Err(PyReError::Unsupported(why)) => {
                    unsupported.push(format!("{why} <- {line}"));
                    continue;
                }
            };
            if got != expected(&row) {
                diffs.push(format!("{line}\n   karat: {got}"));
            }
        }
        assert!(rows > 17_000, "{rows}");
        assert!(
            diffs.is_empty(),
            "{} beda:\n{}",
            diffs.len(),
            diffs[..diffs.len().min(25)].join("\n")
        );
        let unexpected: Vec<_> = unsupported
            .iter()
            .filter(|u| {
                ![
                    "IGNORECASE",
                    "\\N{",
                    "non-ASCII",
                    "bersarang",
                    "bisa kosong",
                    "error building NFA",
                ]
                .iter()
                .any(|k| u.contains(k))
            })
            .collect();
        assert!(
            unexpected.is_empty(),
            "{} di luar subset tak terduga:\n{unexpected:#?}",
            unexpected.len()
        );
        eprintln!(
            "korpus regex: {rows} baris, {} di luar subset (D-4)",
            unsupported.len()
        );
    }

    /// `$` Python = akhir teks atau sebelum `\n` terakhir; `re.sub` mengganti kecocokan kosong di akhir juga.
    #[test]
    fn semantik_sre() {
        let re = PyRegex::new("(.*)$").unwrap();
        assert_eq!(re.sub(r"/x/\1", "abc").unwrap(), "/x/abc/x/");
        assert_eq!(
            PyRegex::new("x*").unwrap().sub("-", "abxd").unwrap(),
            "-a-b--d-"
        );
        assert!(PyRegex::new("app$").unwrap().is_match("app\n").unwrap());
        assert!(!PyRegex::new("app$").unwrap().is_match("app\n\n").unwrap());
        assert!(!PyRegex::new("b").unwrap().is_match("ab").unwrap());
    }
}
