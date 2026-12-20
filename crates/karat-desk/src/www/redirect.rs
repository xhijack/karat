//! `website/path_resolver.py:resolve_redirect`: hook `website_redirects` lalu Website Settings
//! `route_redirects` (www §2.2). Aturan regex Python: [`karat_core::pyre`] mem-parse pola (teks galat, nomor grup,
//! template), menerjemahkannya ke `fancy-regex`, dan [`karat_core::pyre::PyRegex`] meniru `re.match` (berjangkar di
//! awal) dan `re.sub` (semua kecocokan tanpa tumpang tindih, kecocokan kosong sesudah kecocokan tak kosong ikut
//! diganti, `must_advance` `sre` sesudah kecocokan kosong, grup yang tidak ikut menjadi teks kosong). Build pola
//! memakai fungsi yang sama dengan `validate_redirects` saat simpan (K-M5-68 (1)), dan hasilnya, termasuk
//! kegagalan, di-cache per teks pola ([`karat_core::pyre::compiled`], G4D-2). Korpus emas
//! `tests/data/redirect_regex_corpus.jsonl` (`oracle/scripts/gen_redirect_regex_corpus.py`). Cache Redis
//! `website_redirects[path or "/"]` (dict aturan yang cocok atau `False`) ditiru: dibaca sebelum loop, ditulis
//! sesudahnya, dibuang `clear_cache` (simpan Website Settings), jadi aturan rusak hanya dicatat sekali per path.

use super::page::Page;
use axum::http::StatusCode;
use karat_core::pyre::{self, PyReError, compiled};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use serde_json::Value as Json;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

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
    /// `idx` baris `tabWebsite Route Redirect` (`None` untuk hook `website_redirects`).
    pub row_idx: Option<i64>,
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
            row_idx: None,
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

/// Aturan yang evaluasinya berakhir di luar subset atau dengan pengecualian yang upstream biarkan menjadi 500.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    /// Indeks aturan di `rules` (hook lebih dulu, lalu baris Website Settings).
    pub index: usize,
    pub err: PyReError,
    pub scope: RuleScope,
}

/// Jangkauan D-4 sebuah [`RuleError`] (VW-3, K-M5-85): path mana yang ikut dijawab 501.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleScope {
    /// Pola tidak bisa dibangun (di luar subset, `re.error` di aturan pertama, OverflowError/ValueError
    /// `re.compile`) atau `source` NULL: setiap request website yang sampai ke aturan ini, yaitu semua halaman web
    /// kecuali yang cocok aturan sebelumnya (hook `/app/*`), ada di cache `website_redirects`, atau tidak lewat
    /// `resolve_redirect` (`/desk`, `/api/*`, `/assets`).
    Rule,
    /// Pola cocok tetapi `target` NULL atau galat template `re.sub`: hanya path yang cocok dengan aturan ini.
    Matching,
    /// Batas eksekusi `fancy-regex` ([`PyReError::Limit`]) saat mencocokkan path ini: hanya masukan seperti ini,
    /// pada pola yang sah dan bisa disimpan lewat UI (`(a*)*foo` dengan path 19 `a` atau lebih); bisa dipicu Guest.
    Path,
}

/// Cocokkan `path` (sudah di-strip) dengan aturan berurutan (loop `resolve_redirect`). `Err` = pengecualian yang
/// upstream biarkan lolos menjadi 500 (atau di luar subset): D-4 S-WWW-13 di pemanggil.
pub fn match_rules(
    rules: &[RedirectRule],
    path: &str,
    query_string: &str,
) -> Result<Resolved, RuleError> {
    let mut out = Resolved::default();
    for (index, rule) in rules.iter().enumerate() {
        let at = |err: PyReError| RuleError {
            index,
            err,
            scope: RuleScope::Rule,
        };
        // Galat saat mencocokkan atau substitusi: batas eksekusi hanya untuk path ini, selain itu semua path yang
        // cocok dengan aturan.
        let at_match = |err: PyReError| RuleError {
            index,
            scope: match err {
                PyReError::Limit(_) => RuleScope::Path,
                _ => RuleScope::Matching,
            },
            err,
        };
        // `rule["source"].strip(...)`/`re.sub(pattern, None, ...)` pada NULL: AttributeError/TypeError (500) upstream.
        let null =
            || PyReError::Unsupported("Website Route Redirect dengan source/target NULL".into());
        let pattern = pyre::redirect_pattern(rule.source.as_deref().ok_or_else(|| at(null()))?);
        let mut to_match = path.to_owned();
        if !query_string.is_empty() && rule.match_with_query_string {
            to_match = format!("{path}?{query_string}");
        }
        let re = match compiled(&pattern) {
            Ok(re) => re,
            // `except re.error: frappe.log_error(...)`, lalu `if match:` membaca `match` iterasi sebelumnya, yang
            // selalu None (aturan yang cocok sudah raise Redirect). Di aturan pertama `match` belum terikat:
            // UnboundLocalError (500).
            Err(PyReError::Pattern(e)) if index > 0 => {
                out.broken.push((pattern, e));
                continue;
            }
            Err(PyReError::Pattern(e)) => {
                return Err(at(PyReError::Unsupported(format!(
                    "re.error di aturan redirect pertama (UnboundLocalError upstream): {e}"
                ))));
            }
            // OverflowError/ValueError tidak ditangkap `except re.error`.
            Err(e) => return Err(at(e)),
        };
        if !re.is_match(&to_match).map_err(at_match)? {
            continue;
        }
        // Galat template `re.sub` di luar `try`: lolos menjadi 500.
        let location = re
            .sub(
                rule.target.as_deref().ok_or_else(|| at_match(null()))?,
                &to_match,
            )
            .map_err(at_match)?;
        out.matched = Some(Matched {
            location,
            status: rule.status.filter(|s| *s != 0).unwrap_or(301),
            forward_query_parameters: rule.forward_query_parameters,
        });
        return Ok(out);
    }
    Ok(out)
}

/// K-M5-68 (4), VW-3 (K-M5-85): peringatan log (sekali per proses untuk setiap aturan, galat, dan jangkauan) bila
/// aturan tidak bisa dievaluasi dan request dijawab 501. Teksnya mengikuti [`RuleScope`]: pola yang tidak bisa dibangun
/// membuat semua halaman web 501, dan baris Website Settings seperti itu hanya bisa berasal dari data hasil migrasi
/// (`validate_redirects` melewatkannya saat `frappe.flags.in_migrate`), karena simpan lewat Karat memakai build yang
/// sama dan menolaknya sebelum tulisan. Batas eksekusi saat mencocokkan hanya mengenai path yang memicunya, dan bisa
/// dipicu Guest pada pola sah yang disimpan lewat UI; path tidak masuk kunci, jadi path berbeda tidak membanjiri log.
fn warn_unevaluable(site: &str, rule: &RedirectRule, err: &str, scope: RuleScope, path: &str) {
    static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let source = rule.source.as_deref().unwrap_or("NULL");
    let key = format!(
        "{site}\u{0}{:?}\u{0}{source}\u{0}{err}\u{0}{scope:?}",
        rule.row_idx
    );
    let fresh = WARNED
        .get_or_init(Mutex::default)
        .lock()
        .is_ok_and(|mut w| {
            if w.len() >= 512 {
                w.clear();
            }
            w.insert(key)
        });
    if !fresh {
        return;
    }
    let message = warn_message(rule, err, scope, path);
    match rule.row_idx {
        Some(idx) => tracing::warn!(site, idx, source, "{message}"),
        None => tracing::warn!(site, source, "{message}"),
    }
}

/// Teks WARN [`warn_unevaluable`].
fn warn_message(rule: &RedirectRule, err: &str, scope: RuleScope, path: &str) -> String {
    let source = rule.source.as_deref().unwrap_or("NULL");
    let (what, fix) = match rule.row_idx {
        Some(idx) => (
            format!("aturan redirect Website Settings idx {idx} (source {source:?})"),
            "sampai baris itu diubah atau dihapus. Pemulihan: login lewat POST /api/method/login, lalu ubah atau \
             hapus baris route_redirects itu lewat PUT /api/resource/Website Settings/Website Settings",
        ),
        None => (
            format!("aturan hook website_redirects (source {source:?})"),
            "sampai hook app itu diubah",
        ),
    };
    match scope {
        RuleScope::Rule => format!(
            "S-WWW-13: {what} tidak bisa dievaluasi Karat ({err}); semua halaman web yang sampai ke aturan itu \
             menjawab 501 (/desk, /api, /assets dan path yang cocok aturan sebelumnya seperti /app/* tidak terkena) \
             {fix}"
        ),
        RuleScope::Matching => format!(
            "S-WWW-13: {what} cocok dengan path {path:?} tetapi target-nya tidak bisa dievaluasi Karat ({err}); \
             path yang cocok dengan aturan itu menjawab 501 {fix}"
        ),
        RuleScope::Path => format!(
            "S-WWW-13: {what} melampaui batas eksekusi saat mencocokkan path {path:?} ({err}); hanya path seperti \
             itu yang menjawab 501 (Python 3.14 eksponensial pada masukan ini, worker upstream tertahan), halaman \
             lain tetap dilayani. Peringatan ini ditulis sekali per proses untuk aturan ini; bila path seperti itu \
             sah, sederhanakan pola source-nya"
        ),
    }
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
        "select `idx`, `source`, `target`, `redirect_http_status`, `forward_query_parameters` from `tabWebsite Route Redirect` where `parent` = 'Website Settings' and `parenttype` = 'Website Settings' and `parentfield` = 'route_redirects' order by `idx`",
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
            row_idx: Some(int("idx")),
        });
    }
    let resolved = match match_rules(&rules, path, &query) {
        Ok(r) => r,
        Err(RuleError { index, err, scope }) => {
            let (PyReError::Pattern(e)
            | PyReError::Raise(e)
            | PyReError::Unsupported(e)
            | PyReError::Limit(e)) = err;
            if let Some(rule) = rules.get(index) {
                warn_unevaluable(&ctx.site.name, rule, &e, scope, path);
            }
            // STUB S-WWW-13: pola di luar subset `pyre` yang tersimpan lewat migrasi (`\N{...}`, nama grup non-ASCII,
            // sarang > 100, referensi grup dengan IGNORECASE, grup di pengulangan terbatas yang bisa kosong, iterasi
            // wajib kosong dan prefix charset flag lokal (K-M5-85), terjemahan yang ditolak `fancy-regex`), batas
            // backtrack saat request (hanya path itu, pola sah, VW-3), kolom NULL, dan pengecualian yang upstream
            // biarkan menjadi 500 (OverflowError/ValueError `re.compile`, galat template `re.sub`, `re.error` di
            // aturan pertama).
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
            row_idx: Some(1),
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
            Err(RuleError {
                index: 0,
                err: PyReError::Unsupported(_),
                scope: RuleScope::Rule
            })
        ));
        // OverflowError tidak ditangkap `except re.error`.
        let first = hook_rules().remove(0);
        assert!(matches!(
            match_rules(&[first.clone(), rule("a{99999999999}", "/x")], "a", ""),
            Err(RuleError {
                index: 1,
                err: PyReError::Raise(_),
                scope: RuleScope::Rule
            })
        ));
        // Galat template `re.sub` di luar `try`.
        assert!(matches!(
            match_rules(&[first, rule("/kt-t/(x)", r"/y/\g")], "kt-t/x", ""),
            Err(RuleError {
                index: 1,
                err: PyReError::Pattern(_),
                scope: RuleScope::Matching
            })
        ));
    }

    /// VW-3 (K-M5-85): batas eksekusi saat mencocokkan hanya mengenai path itu (pola sah yang lolos simpan, bisa
    /// dipicu Guest), dan teks WARN-nya tidak menyebut semua halaman web; pola yang tidak bisa dibangun dan kolom NULL
    /// tetap berjangkauan aturan. Ambang `(a*)*foo`: 19 `a` (review G4 W1d).
    #[test]
    fn jangkauan_d4_aturan_dan_teks_warn() {
        let rule = |s: Option<&str>, t: Option<&str>| RedirectRule {
            source: s.map(str::to_owned),
            target: t.map(str::to_owned),
            status: None,
            forward_query_parameters: false,
            match_with_query_string: false,
            row_idx: Some(1),
        };
        let redos = [rule(Some("(a*)*foo"), Some("/x"))];
        assert!(pyre::check_redirect(&Value::from("(a*)*foo"), &Value::from("/x")).is_ok());
        let long = "a".repeat(25);
        let e = match_rules(&redos, &long, "").unwrap_err();
        assert!(
            matches!(
                e,
                RuleError {
                    index: 0,
                    err: PyReError::Limit(_),
                    scope: RuleScope::Path
                }
            ),
            "{e:?}"
        );
        assert_eq!(
            match_rules(&redos, "aaafoo", "")
                .unwrap()
                .matched
                .map(|m| m.location),
            Some("/x".into())
        );
        assert_eq!(match_rules(&redos, "login", "").unwrap().matched, None);
        let PyReError::Limit(err) = &e.err else {
            unreachable!()
        };
        let path_msg = warn_message(&redos[0], err, RuleScope::Path, &long);
        assert!(!path_msg.contains("semua halaman web"), "{path_msg}");
        assert!(path_msg.contains("hanya path seperti itu"), "{path_msg}");
        assert!(path_msg.contains("idx 1"), "{path_msg}");
        // Pola tak terbangun (baris migrasi) dan source NULL: semua halaman web.
        for (r, path) in [
            (rule(Some("(?i)(a)\\1"), Some("/x")), "login"),
            (rule(None, Some("/x")), "login"),
        ] {
            let e = match_rules(std::slice::from_ref(&r), path, "").unwrap_err();
            assert_eq!(e.scope, RuleScope::Rule, "{e:?}");
            let msg = warn_message(&r, "x", e.scope, path);
            assert!(msg.contains("semua halaman web"), "{msg}");
        }
        // Target NULL: hanya path yang cocok.
        let r = rule(Some("kt-null"), None);
        assert_eq!(
            match_rules(std::slice::from_ref(&r), "login", "")
                .unwrap()
                .matched,
            None
        );
        let e = match_rules(std::slice::from_ref(&r), "kt-null", "").unwrap_err();
        assert_eq!(e.scope, RuleScope::Matching, "{e:?}");
        assert!(
            warn_message(&r, "x", e.scope, "kt-null").contains("path yang cocok dengan aturan itu")
        );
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
    /// `re.match` + `re.sub` seperti `resolve_redirect`, `Match.span` per grup (pengulangan yang isinya bisa kosong,
    /// IGNORECASE dengan lipatan Unicode), dan baris `validate_redirects`. Baris di luar subset (`Unsupported`, D-4
    /// S-WWW-13) hanya boleh berasal dari kelas yang terdaftar.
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
                // `re.match(p, x).span(g)` per grup (offset karakter Python).
                "g" => compiled(s("p")).and_then(|re| {
                    let x = s("x");
                    let chars = |b: usize| x[..b].chars().count();
                    let spans = re.match_spans(x)?.map(|v| {
                        v.into_iter()
                            .map(|sp| sp.map(|(a, b)| [chars(a), chars(b)]))
                            .collect::<Vec<_>>()
                    });
                    Ok(json!({ "g": spans }))
                }),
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
                Err(PyReError::Unsupported(why) | PyReError::Limit(why)) => {
                    unsupported.push(format!("{why} <- {line}"));
                    continue;
                }
            };
            if got != expected(&row) {
                diffs.push(format!("{line}\n   karat: {got}"));
            }
        }
        assert!(rows > 38_000, "{rows}");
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
                    "referensi grup dan flag IGNORECASE",
                    "\\N{",
                    "non-ASCII",
                    "bersarang",
                    "pengulangan terbatas yang bisa kosong",
                    // VW-1, VW-2 (K-M5-85, gelombang 5b).
                    "iterasi wajib kosong sre",
                    "prefix charset _compile_info",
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
        for k in [
            "referensi grup",
            "\\N{",
            "non-ASCII",
            "bersarang",
            "terbatas yang bisa kosong",
            "iterasi wajib kosong sre",
            "prefix charset _compile_info",
        ] {
            eprintln!(
                "  {k}: {}",
                unsupported.iter().filter(|u| u.contains(k)).count()
            );
        }
    }
}
