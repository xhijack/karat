//! `website/path_resolver.py:resolve_redirect`: the `website_redirects` hook, then Website Settings
//! `route_redirects` (www §2.2). Python regex rules: [`karat_core::pyre`] parses the pattern (error text, group
//! numbers, template) and translates it to `fancy-regex`, and [`karat_core::pyre::PyRegex`] replicates `re.match`
//! (anchored at the start) and `re.sub` (all non-overlapping matches, an empty match after a non-empty match is
//! replaced too, `sre`'s `must_advance` after an empty match, a group that did not take part becomes empty text).
//! Pattern building uses the same function as `validate_redirects` on save (K-M5-68 (1)), and its result, failures
//! included, is cached per pattern text ([`karat_core::pyre::compiled`], G4D-2). Golden corpus
//! `tests/data/redirect_regex_corpus.jsonl` (`oracle/scripts/gen_redirect_regex_corpus.py`). The Redis cache
//! `website_redirects[path or "/"]` (a dict of the matching rule, or `False`) is replicated: read before the loop,
//! written after it, dropped by `clear_cache` (saving Website Settings), so a broken rule is logged only once per
//! path.

use super::page::Page;
use axum::http::StatusCode;
use karat_core::pyre::{self, PyReError, compiled};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use serde_json::Value as Json;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

/// One redirect rule (`{"source", "target", "redirect_http_status", "forward_query_parameters",
/// "match_with_query_string"}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectRule {
    /// `None` for a NULL column in `tabWebsite Route Redirect`.
    pub source: Option<String>,
    pub target: Option<String>,
    pub status: Option<u16>,
    pub forward_query_parameters: bool,
    pub match_with_query_string: bool,
    /// `idx` of the `tabWebsite Route Redirect` row (`None` for the `website_redirects` hook).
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

/// Match result: the `re.sub` result (without query), the status, and `forward_query_parameters` (the shape of the
/// `website_redirects` cache dict).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matched {
    pub location: String,
    pub status: u16,
    pub forward_query_parameters: bool,
}

impl Matched {
    /// `raise_redirect`: `forward_query_params and query_string` -> append `?`/`&` + query string.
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

/// Result of the `resolve_redirect` loop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolved {
    pub matched: Option<Matched>,
    /// `(pattern, str(e))` in order, for rules whose `re.match` raises `re.error`: upstream calls
    /// `frappe.log_error("Broken Redirect: " + pattern)` and goes on to the next rule. Real example: `(?P<name>..)`
    /// and `\g<name>` pass `validate_redirects`, then `_sanitize_content` (after `validate`) strips `<name>`
    /// as an HTML tag before it is stored.
    pub broken: Vec<(String, String)>,
}

/// A rule whose evaluation ends outside the subset or with an exception that upstream lets become a 500.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    /// Index of the rule in `rules` (hooks first, then Website Settings rows).
    pub index: usize,
    pub err: PyReError,
    pub scope: RuleScope,
}

/// Reach of the D-4 of a [`RuleError`] (VW-3, K-M5-85): which paths also get a 501.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleScope {
    /// The pattern cannot be built (outside the subset, `re.error` in the first rule, OverflowError/ValueError from
    /// `re.compile`) or `source` is NULL: every website request that reaches this rule, that is, all web pages
    /// except those that match an earlier rule (the `/app/*` hook), are in the `website_redirects` cache, or do not go
    /// through `resolve_redirect` (`/desk`, `/api/*`, `/assets`).
    Rule,
    /// The pattern matches but `target` is NULL or the `re.sub` template fails: only paths that match this rule.
    Matching,
    /// The `fancy-regex` execution limit ([`PyReError::Limit`]) while matching this path: only input like this, on a
    /// pattern that is valid and can be saved through the UI (`(a*)*foo` with a path of 19 `a` or more); a Guest can
    /// trigger it.
    Path,
}

/// Matches `path` (already stripped) against the rules in order (the `resolve_redirect` loop). `Err` = an exception
/// that upstream lets through as a 500 (or outside the subset): D-4 S-WWW-13 in the caller.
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
        // Error while matching or substituting: the execution limit covers only this path, anything else covers all
        // paths that match the rule.
        let at_match = |err: PyReError| RuleError {
            index,
            scope: match err {
                PyReError::Limit(_) => RuleScope::Path,
                _ => RuleScope::Matching,
            },
            err,
        };
        // `rule["source"].strip(...)`/`re.sub(pattern, None, ...)` on NULL: AttributeError/TypeError (500) upstream.
        let null =
            || PyReError::Unsupported("Website Route Redirect with a NULL source/target".into());
        let pattern = pyre::redirect_pattern(rule.source.as_deref().ok_or_else(|| at(null()))?);
        let mut to_match = path.to_owned();
        if !query_string.is_empty() && rule.match_with_query_string {
            to_match = format!("{path}?{query_string}");
        }
        let re = match compiled(&pattern) {
            Ok(re) => re,
            // `except re.error: frappe.log_error(...)`, then `if match:` reads the `match` of the previous iteration,
            // which is always None (a rule that matched has already raised Redirect). In the first rule `match` is not
            // bound yet: UnboundLocalError (500).
            Err(PyReError::Pattern(e)) if index > 0 => {
                out.broken.push((pattern, e));
                continue;
            }
            Err(PyReError::Pattern(e)) => {
                return Err(at(PyReError::Unsupported(format!(
                    "re.error in the first redirect rule (UnboundLocalError upstream): {e}"
                ))));
            }
            // OverflowError/ValueError are not caught by `except re.error`.
            Err(e) => return Err(at(e)),
        };
        if !re.is_match(&to_match).map_err(at_match)? {
            continue;
        }
        // A `re.sub` template error is outside the `try`: it gets through as a 500.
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

/// K-M5-68 (4), VW-3 (K-M5-85): log warning (once per process for each rule, error, and reach) when a rule cannot
/// be evaluated and the request is answered with 501. The text follows [`RuleScope`]: a pattern that cannot be
/// built makes every web page a 501, and a Website Settings row like that can only come from migrated data
/// (`validate_redirects` skips it while `frappe.flags.in_migrate`), because saving through Karat uses the same
/// build and rejects it before any write. The execution limit while matching only affects the path that triggers
/// it, and a Guest can trigger it on a valid pattern saved through the UI; the path is not part of the key, so
/// different paths do not flood the log.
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

/// WARN text of [`warn_unevaluable`].
fn warn_message(rule: &RedirectRule, err: &str, scope: RuleScope, path: &str) -> String {
    let source = rule.source.as_deref().unwrap_or("NULL");
    let (what, fix) = match rule.row_idx {
        Some(idx) => (
            format!("Website Settings redirect rule idx {idx} (source {source:?})"),
            "until that row is changed or deleted. Recovery: log in with POST /api/method/login, then change or \
             delete that route_redirects row with PUT /api/resource/Website Settings/Website Settings",
        ),
        None => (
            format!("website_redirects hook rule (source {source:?})"),
            "until that app hook is changed",
        ),
    };
    match scope {
        RuleScope::Rule => format!(
            "S-WWW-13: Karat cannot evaluate {what} ({err}); all web pages that reach that rule \
             answer 501 (/desk, /api, /assets and paths that match an earlier rule such as /app/* are not affected) \
             {fix}"
        ),
        RuleScope::Matching => format!(
            "S-WWW-13: {what} matches path {path:?} but Karat cannot evaluate its target ({err}); \
             paths that match that rule answer 501 {fix}"
        ),
        RuleScope::Path => format!(
            "S-WWW-13: {what} exceeded the execution limit while matching path {path:?} ({err}); only paths like \
             that answer 501 (Python 3.14 is exponential on this input, the upstream worker is held up), other \
             pages are still served. This warning is written once per process for this rule; if such a path is \
             valid, simplify the source pattern"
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
    // `use_cache = not (query_string and any(rule.get("match_with_query_string") for rule in redirects))` over the
    // hooks only; key `path or "/"`.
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
        // redirect_http_status is a Select (varchar).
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
            // STUB S-WWW-13: patterns outside the `pyre` subset that were stored by a migration (`\N{...}`, non-ASCII
            // group names, nesting > 100, group references with IGNORECASE, groups in a bounded repeat that can be
            // empty, mandatory empty iterations and charset prefixes with local flags (K-M5-85), translations that
            // `fancy-regex` rejects), the backtrack limit at request time (that path only, valid pattern, VW-3), NULL
            // columns, and exceptions that upstream lets become a 500 (OverflowError/ValueError from `re.compile`,
            // `re.sub` template errors, `re.error` in the first rule).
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
    fn redirect_hook_like_oracle() {
        assert_eq!(m("app", ""), Some(("/desk".into(), 301)));
        assert_eq!(m("apps", ""), Some(("/desk".into(), 301)));
        assert_eq!(
            m("app/kt-simple", "x=1&y=2"),
            Some(("/desk/kt-simple?x=1&y=2".into(), 301))
        );
        // Without forward_query_parameters the query is not carried over.
        assert_eq!(m("app", "x=1"), Some(("/desk".into(), 301)));
        assert_eq!(m("login", ""), None);
        assert_eq!(m("xapp", ""), None);
        assert_eq!(m("application", ""), None);
    }

    /// `except re.error: frappe.log_error("Broken Redirect: " + pattern)` then the next rule; other exceptions get
    /// through (D-4). Oracle image probe: `(?P<name>\w+)` is stored as `(?P\w+)` after `sanitize_html`.
    #[test]
    fn broken_rules_logged_then_skipped() {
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
        // The /app hook matches first: the broken rule is never reached.
        assert!(match_rules(&rules, "app", "").unwrap().broken.is_empty());
        // re.error in the first rule: `match` is not bound yet (UnboundLocalError) -> D-4.
        assert!(matches!(
            match_rules(&[rule("(", "/x")], "a", ""),
            Err(RuleError {
                index: 0,
                err: PyReError::Unsupported(_),
                scope: RuleScope::Rule
            })
        ));
        // OverflowError is not caught by `except re.error`.
        let first = hook_rules().remove(0);
        assert!(matches!(
            match_rules(&[first.clone(), rule("a{99999999999}", "/x")], "a", ""),
            Err(RuleError {
                index: 1,
                err: PyReError::Raise(_),
                scope: RuleScope::Rule
            })
        ));
        // `re.sub` template error outside the `try`.
        assert!(matches!(
            match_rules(&[first, rule("/kt-t/(x)", r"/y/\g")], "kt-t/x", ""),
            Err(RuleError {
                index: 1,
                err: PyReError::Pattern(_),
                scope: RuleScope::Matching
            })
        ));
    }

    /// VW-3 (K-M5-85): the execution limit while matching only affects that path (a valid pattern that passes save, a
    /// Guest can trigger it), and its WARN text does not mention all web pages; patterns that cannot be built and NULL
    /// columns keep the reach of the rule. Threshold for `(a*)*foo`: 19 `a` (review G4 W1d).
    #[test]
    fn d4_rule_scope_and_warn_text() {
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
        assert!(!path_msg.contains("all web pages"), "{path_msg}");
        assert!(path_msg.contains("only paths like that"), "{path_msg}");
        assert!(path_msg.contains("idx 1"), "{path_msg}");
        // Pattern that cannot be built (migrated row) and NULL source: all web pages.
        for (r, path) in [
            (rule(Some("(?i)(a)\\1"), Some("/x")), "login"),
            (rule(None, Some("/x")), "login"),
        ] {
            let e = match_rules(std::slice::from_ref(&r), path, "").unwrap_err();
            assert_eq!(e.scope, RuleScope::Rule, "{e:?}");
            let msg = warn_message(&r, "x", e.scope, path);
            assert!(msg.contains("all web pages"), "{msg}");
        }
        // NULL target: only the matching path.
        let r = rule(Some("kt-null"), None);
        assert_eq!(
            match_rules(std::slice::from_ref(&r), "login", "")
                .unwrap()
                .matched,
            None
        );
        let e = match_rules(std::slice::from_ref(&r), "kt-null", "").unwrap_err();
        assert_eq!(e.scope, RuleScope::Matching, "{e:?}");
        assert!(warn_message(&r, "x", e.scope, "kt-null").contains("paths that match that rule"));
    }

    /// The `website_redirects` cache dict stores the `re.sub` result without the query; the query is forwarded on read
    /// (`raise_redirect` is called again with the query of the new request).
    #[test]
    fn website_redirects_cache_round_trip() {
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

    /// Document value from the corpus JSON (`None`, int, float, str; anything else is the JSON as is).
    fn value(v: &Json) -> Value {
        match v {
            Json::Null => Value::Null,
            Json::String(s) => Value::Str(s.clone()),
            Json::Number(n) if n.is_i64() => Value::Int(n.as_i64().unwrap()),
            Json::Number(n) if n.is_f64() => Value::Float(n.as_f64().unwrap()),
            other => Value::Json(other.clone()),
        }
    }

    /// Only `str(e)` is visible (`frappe.throw` wraps `str(e)`), plus a distinction between `re.error` and other
    /// exceptions (`resolve_redirect` catches only `re.error`).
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

    /// Golden corpus `oracle/scripts/gen_redirect_regex_corpus.py` (Python 3.14.8, oracle image): `re.compile`,
    /// `re.match` + `re.sub` as in `resolve_redirect`, `Match.span` per group (repeats whose content can be empty,
    /// IGNORECASE with Unicode folding), and `validate_redirects` rows. Rows outside the subset (`Unsupported`, D-4
    /// S-WWW-13) may only come from the listed classes.
    #[test]
    fn python_regex_corpus_matches_oracle() {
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
                // `re.match(p, x).span(g)` per group (Python character offsets).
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
            "{} differ:\n{}",
            diffs.len(),
            diffs[..diffs.len().min(25)].join("\n")
        );
        let unexpected: Vec<_> = unsupported
            .iter()
            .filter(|u| {
                ![
                    "group reference and the IGNORECASE flag",
                    "\\N{",
                    "non-ASCII",
                    "nested",
                    "bounded repeat that can be empty",
                    // VW-1, VW-2 (K-M5-85, wave 5b).
                    "mandatory empty iteration of sre",
                    "prefix charset _compile_info",
                ]
                .iter()
                .any(|k| u.contains(k))
            })
            .collect();
        assert!(
            unexpected.is_empty(),
            "{} unexpectedly outside the subset:\n{unexpected:#?}",
            unexpected.len()
        );
        eprintln!(
            "regex corpus: {rows} rows, {} outside the subset (D-4)",
            unsupported.len()
        );
        for k in [
            "group reference",
            "\\N{",
            "non-ASCII",
            "nested",
            "bounded repeat that can be empty",
            "mandatory empty iteration of sre",
            "prefix charset _compile_info",
        ] {
            eprintln!(
                "  {k}: {}",
                unsupported.iter().filter(|u| u.contains(k)).count()
            );
        }
    }
}
