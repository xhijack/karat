//! Request language: port of `frappe/translate.py:get_language`, `get_parent_language`, `get_lang_code`, and
//! Werkzeug's `Accept-Language` parser (`http.parse_accept_header` + `LanguageAccept`).

use karat_core::{Ctx, FrappeResult, Value};

/// `HTTPRequest.set_lang`: `frappe.local.lang = get_language()`.
pub async fn set_lang(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.lang = get_language(ctx).await?;
    Ok(())
}

/// `translate.py:get_language`. Order: `form_dict._lang`, the session language (logged-in user), the
/// `preferred_language` cookie, `Accept-Language`, `language` of System Settings, `"en"`.
pub async fn get_language(ctx: &mut Ctx) -> FrappeResult<String> {
    if let Some(lang) = ctx
        .form_dict
        .get("_lang")
        .filter(|v| karat_core::pystr::truthy(v))
        .map(crate::util::cstr)
        && let Some(code) = get_lang_code(ctx, &lang).await?
    {
        return Ok(code);
    }
    if !ctx.is_guest() {
        return Ok(ctx.lang.clone());
    }
    let preferred = ctx
        .request
        .cookie("preferred_language")
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let accepted = parse_accept_language(ctx.request.header("accept-language"));
    if preferred.is_some() || !accepted.is_empty() {
        let enabled = enabled_languages(ctx).await?;
        if let Some(found) = choose_language(preferred.as_deref(), &accepted, &enabled) {
            return Ok(found);
        }
    }
    Ok(ctx
        .system_settings
        .get_str("language")
        .filter(|s| !s.is_empty())
        .unwrap_or("en")
        .to_owned())
}

/// The pure part of `get_language` for guests: the cookie, then `Accept-Language`, each with its parent language.
pub fn choose_language(
    preferred: Option<&str>,
    accepted: &[String],
    enabled: &[String],
) -> Option<String> {
    let has = |l: &str| enabled.iter().any(|e| e == l);
    if let Some(p) = preferred {
        if has(p) {
            return Some(p.to_owned());
        }
        if let Some(parent) = get_parent_language(p)
            && has(parent)
        {
            return Some(parent.to_owned());
        }
    }
    for lang in accepted {
        if has(lang) {
            return Some(lang.clone());
        }
        if let Some(parent) = get_parent_language(lang)
            && has(parent)
        {
            return Some(parent.to_owned());
        }
    }
    None
}

/// `get_parent_language`: `zh-TW` -> `zh`, `sr_BA` -> `sr`; None if it is not a variant.
pub fn get_parent_language(lang: &str) -> Option<&str> {
    for sep in ['_', '-'] {
        if let Some((parent, _)) = lang.split_once(sep) {
            return Some(parent);
        }
    }
    None
}

/// `get_lang_code(lang)`: the Language with that `name`, then the one with that `language_name`.
async fn get_lang_code(ctx: &mut Ctx, lang: &str) -> FrappeResult<Option<String>> {
    for sql in [
        "select `name` from `tabLanguage` where `name` = ? limit 1",
        "select `name` from `tabLanguage` where `language_name` = ? limit 1",
    ] {
        let rows = karat_db::sql(&mut ctx.db, sql, &[Value::Str(lang.to_owned())]).await?;
        if let Some(Value::Str(name)) = rows.into_iter().next().and_then(|r| r.get("name").cloned())
            && !name.is_empty()
        {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// `get_all_languages()`: `name` of every `enabled` Language. Upstream caches it in `client_cache`; M1 reads the DB
/// only for guest requests that carry a `preferred_language` cookie or `Accept-Language`.
async fn enabled_languages(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabLanguage` where `enabled` = 1",
        &[],
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect())
}

/// `request.accept_languages.values()`: items are separated by commas (outside quotes), a `q` outside 0..1 or invalid
/// is dropped, then a stable sort by (`!= "*"`, q) descending.
pub fn parse_accept_language(header: Option<&str>) -> Vec<String> {
    let Some(header) = header.filter(|h| !h.is_empty()) else {
        return Vec::new();
    };
    let mut items: Vec<(String, f64)> = Vec::new();
    for item in split_list_header(header) {
        let mut parts = item.split(';');
        let value = parts.next().unwrap_or("").trim().to_owned();
        let mut q = 1.0;
        let mut extra: Vec<String> = Vec::new();
        let mut valid = true;
        for opt in parts {
            let (k, v) = opt.split_once('=').unwrap_or((opt, ""));
            let k = k.trim().to_ascii_lowercase();
            if k.is_empty() {
                continue;
            }
            if k == "q" {
                let v = v.trim_matches([' ', '\t']);
                match parse_q(v) {
                    Some(parsed) if (0.0..=1.0).contains(&parsed) => q = parsed,
                    _ => {
                        valid = false;
                        break;
                    }
                }
            } else {
                extra.push(format!("{k}={}", v.trim()));
            }
        }
        if !valid {
            continue;
        }
        // Other options are joined again (`dump_options_header`); their value will not match a language code.
        let value = if extra.is_empty() {
            value
        } else {
            format!("{value}; {}", extra.join("; "))
        };
        items.push((value, q));
    }
    items.sort_by(|a, b| {
        let ka = (a.0 != "*", a.1);
        let kb = (b.0 != "*", b.1);
        kb.partial_cmp(&ka).unwrap_or(std::cmp::Ordering::Equal)
    });
    items.into_iter().map(|(v, _)| v).collect()
}

/// `_q_value_re = r"-?\d+(\.\d+)?"` (fullmatch).
fn parse_q(s: &str) -> Option<f64> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(int) || frac.is_some_and(|f| !digits(f)) {
        return None;
    }
    s.parse().ok()
}

/// `urllib.request.parse_http_list` + the quote removal of `parse_list_header`.
fn split_list_header(s: &str) -> Vec<String> {
    let mut res = Vec::new();
    let mut part = String::new();
    let (mut escape, mut quote) = (false, false);
    for c in s.chars() {
        if escape {
            part.push(c);
            escape = false;
            continue;
        }
        if quote {
            if c == '\\' {
                escape = true;
                continue;
            } else if c == '"' {
                quote = false;
            }
            part.push(c);
            continue;
        }
        if c == ',' {
            res.push(std::mem::take(&mut part));
            continue;
        }
        if c == '"' {
            quote = true;
        }
        part.push(c);
    }
    if !part.is_empty() {
        res.push(part);
    }
    res.into_iter()
        .map(|p| {
            let p = p.trim().to_owned();
            if p.len() >= 2 && p.starts_with('"') && p.ends_with('"') {
                p[1..p.len() - 1].to_owned()
            } else {
                p
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn accept_language_sorted_by_q() {
        assert_eq!(
            parse_accept_language(Some("en-US,en;q=0.9,id;q=0.8")),
            langs(&["en-US", "en", "id"])
        );
        assert_eq!(
            parse_accept_language(Some("da, en-gb;q=0.8, en;q=0.7, *;q=1")),
            langs(&["da", "en-gb", "en", "*"])
        );
        // Same q: the original order is kept; an invalid q is dropped.
        assert_eq!(
            parse_accept_language(Some("fr;q=0.5,de;q=0.5,xx;q=2,yy;q=abc")),
            langs(&["fr", "de"])
        );
        assert!(parse_accept_language(None).is_empty());
        assert!(parse_accept_language(Some("")).is_empty());
    }

    #[test]
    fn picks_guest_language() {
        let enabled = langs(&["en", "zh", "zh-TW", "pt-BR"]);
        // en-US is not enabled in the oracle: its parent `en` is used.
        assert_eq!(
            choose_language(None, &langs(&["en-US", "en"]), &enabled),
            Some("en".into())
        );
        assert_eq!(
            choose_language(None, &langs(&["zh-TW"]), &enabled),
            Some("zh-TW".into())
        );
        assert_eq!(choose_language(None, &langs(&["id"]), &enabled), None);
        assert_eq!(
            choose_language(Some("pt-BR"), &langs(&["en"]), &enabled),
            Some("pt-BR".into())
        );
        assert_eq!(
            choose_language(Some("zh_CN"), &[], &enabled),
            Some("zh".into())
        );
        assert_eq!(get_parent_language("en"), None);
    }
}
