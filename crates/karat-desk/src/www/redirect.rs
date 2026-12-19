//! `website/path_resolver.py:resolve_redirect`: hook `website_redirects` lalu Website Settings
//! `route_redirects` (www §2.2). Aturan regex Python: [`karat_core::pyre`] mem-parse pola (teks galat, nomor grup,
//! template) dan menerjemahkannya ke `fancy-regex`; [`PyRegex`] meniru `re.match` (berjangkar di awal) dan `re.sub`
//! (semua kecocokan tanpa tumpang tindih, kecocokan kosong sesudah kecocokan tak kosong ikut diganti, `must_advance`
//! `sre` sesudah kecocokan kosong, grup yang tidak ikut menjadi teks kosong). Korpus emas
//! `tests/data/redirect_regex_corpus.jsonl` (`oracle/scripts/gen_redirect_regex_corpus.py`). Cache Redis
//! `website_redirects` tidak ada (D-1).

use super::page::Page;
use axum::http::StatusCode;
use karat_core::pyre::{self, PyReError, TItem};
use karat_core::{Ctx, FrappeResult, Value};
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

/// Hasil pencocokan: lokasi tujuan dan status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matched {
    pub location: String,
    pub status: u16,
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

/// Cocokkan `path` (sudah di-strip) dengan aturan berurutan (loop `resolve_redirect`).
pub fn match_rules(
    rules: &[RedirectRule],
    path: &str,
    query_string: &str,
) -> Result<Option<Matched>, PyReError> {
    // `rule["source"].strip(...)`/`re.sub(pattern, None, ...)` pada NULL: AttributeError/TypeError (500) upstream.
    let null = || PyReError::Unsupported("Website Route Redirect dengan source/target NULL".into());
    for rule in rules {
        let pattern = pyre::redirect_pattern(rule.source.as_deref().ok_or_else(null)?);
        let mut to_match = path.to_owned();
        if !query_string.is_empty() && rule.match_with_query_string {
            to_match = format!("{path}?{query_string}");
        }
        let re = compiled(&pattern)?;
        if !re.is_match(&to_match)? {
            continue;
        }
        let mut location = re.sub(rule.target.as_deref().ok_or_else(null)?, &to_match)?;
        if rule.forward_query_parameters && !query_string.is_empty() {
            let sep = if location.contains('?') { '&' } else { '?' };
            location.push(sep);
            location.push_str(query_string);
        }
        return Ok(Some(Matched {
            location,
            status: rule.status.filter(|s| *s != 0).unwrap_or(301),
        }));
    }
    Ok(None)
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
    let query = ctx.request.query.clone();
    match match_rules(&rules, path, &query) {
        Ok(Some(m)) => {
            let status = StatusCode::from_u16(m.status).unwrap_or(StatusCode::MOVED_PERMANENTLY);
            Ok(Some(Page::redirect(path, m.location, status)))
        }
        Ok(None) => Ok(None),
        Err(PyReError::Raise(e) | PyReError::Unsupported(e)) => {
            // STUB S-WWW-13: pola di luar subset `pyre` (IGNORECASE, `\N{...}`, nama grup non-ASCII, sarang > 100,
            // terjemahan yang ditolak `fancy-regex`, batas backtrack, `must_advance` pada pola yang bisa memilih
            // kosong), kolom NULL, dan galat `re` Python saat request (upstream `log_error("Broken Redirect: ...")`
            // lalu aturan berikutnya; data seperti itu hanya bisa ditulis di luar `validate_redirects`).
            Err(ctx.not_implemented(format!("regex redirect: {e}")))
        }
    }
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
            .map(|m| (m.location, m.status))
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

    /// Hanya `str(e)` yang terlihat (`frappe.throw` membungkus `str(e)`; galat saat request dijawab D-4).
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
                Err(PyReError::Raise(msg)) if s("k") == "v" => json!({ "str": msg }),
                Err(PyReError::Raise(msg)) => json!({"err": {"str": msg}}),
                Err(PyReError::Unsupported(why)) => {
                    unsupported.push(format!("{why} <- {line}"));
                    continue;
                }
            };
            if got != without_exc(&row["r"]) {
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
