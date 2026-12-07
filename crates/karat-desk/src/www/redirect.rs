//! `website/path_resolver.py:resolve_redirect`: hook `website_redirects` lalu Website Settings
//! `route_redirects` (www §2.2). Aturan regex Python dicocokkan dengan crate `regex` (pola hook frappe:
//! `app/(.*)$`, `apps$`, `app$`). Cache Redis `website_redirects` tidak ada (D-1).

use super::page::Page;
use axum::http::StatusCode;
use karat_core::{Ctx, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use serde_json::Value as Json;

/// Satu aturan redirect (`{"source", "target", "redirect_http_status", "forward_query_parameters",
/// "match_with_query_string"}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectRule {
    pub source: String,
    pub target: String,
    pub status: Option<u16>,
    pub forward_query_parameters: bool,
    pub match_with_query_string: bool,
}

impl RedirectRule {
    fn from_hook(v: &Json) -> Option<Self> {
        let o = v.as_object()?;
        let s = |k: &str| o.get(k).and_then(Json::as_str).map(str::to_owned);
        Some(Self {
            source: s("source")?,
            target: s("target")?,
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

/// Ubah template pengganti Python (`\1`, `\g<1>`, `\g<name>`) ke sintaks crate `regex` (`${1}`).
fn python_template(target: &str) -> String {
    let mut out = String::with_capacity(target.len());
    let mut chars = target.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' => out.push_str("$$"),
            '\\' => match chars.peek().copied() {
                Some(d) if d.is_ascii_digit() => {
                    let mut n = String::new();
                    while let Some(d) = chars.peek().copied().filter(char::is_ascii_digit) {
                        n.push(d);
                        chars.next();
                        if n.len() == 2 {
                            break;
                        }
                    }
                    out.push_str(&format!("${{{n}}}"));
                }
                Some('g') => {
                    chars.next();
                    if chars.peek() == Some(&'<') {
                        chars.next();
                        let name: String = chars.by_ref().take_while(|c| *c != '>').collect();
                        out.push_str(&format!("${{{name}}}"));
                    } else {
                        out.push_str("\\g");
                    }
                }
                Some('n') => {
                    chars.next();
                    out.push('\n');
                }
                Some('t') => {
                    chars.next();
                    out.push('\t');
                }
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                }
                _ => out.push('\\'),
            },
            other => out.push(other),
        }
    }
    out
}

/// Cocokkan `path` (sudah di-strip) dengan aturan berurutan. Error berisi pola yang tidak bisa dikompilasi.
pub fn match_rules(
    rules: &[RedirectRule],
    path: &str,
    query_string: &str,
) -> Result<Option<Matched>, String> {
    for rule in rules {
        let pattern = format!("{}$", rule.source.trim_matches(|c| c == '/' || c == ' '));
        let mut to_match = path.to_owned();
        if !query_string.is_empty() && rule.match_with_query_string {
            to_match = format!("{path}?{query_string}");
        }
        // re.match: berjangkar di awal string.
        let anchored =
            regex::Regex::new(&format!("^(?:{pattern})")).map_err(|_| pattern.clone())?;
        if !anchored.is_match(&to_match) {
            continue;
        }
        // re.sub(pattern, target, path_to_match): semua kecocokan tanpa jangkar.
        let sub = regex::Regex::new(&pattern).map_err(|_| pattern.clone())?;
        let mut location = sub
            .replace_all(&to_match, python_template(&rule.target).as_str())
            .into_owned();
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
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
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
        Err(pattern) => {
            // Upstream: re.error -> log_error("Broken Redirect") lalu lanjut; pola Python yang tidak didukung
            // crate regex (mis. lookaround) dijawab D-4.
            // STUB S-WWW-09.
            Err(ctx.not_implemented(format!("pola redirect {pattern:?}")))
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

    #[test]
    fn template_python_ke_regex() {
        assert_eq!(python_template(r"/desk/\1"), "/desk/${1}");
        assert_eq!(python_template(r"/x/\g<name>/\g<2>"), "/x/${name}/${2}");
        assert_eq!(python_template("/a$b"), "/a$$b");
    }
}
