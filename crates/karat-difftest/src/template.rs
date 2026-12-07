//! Template `${nama}` di request. Nilai variabel berbeda per sisi (hasil `capture`).
//!
//! String yang isinya persis `${nama}` diganti nilai JSON apa adanya (angka tetap angka);
//! selain itu nilai disisipkan sebagai teks. `$${` menulis `${` literal.

use indexmap::IndexMap;
use serde_json::Value;

/// Variabel satu sisi.
pub type Vars = IndexMap<String, Value>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TemplateError {
    #[error("variabel `${{{0}}}` tidak ada")]
    Missing(String),
    #[error("`${{` tanpa penutup `}}` di `{0}`")]
    Unclosed(String),
}

enum Piece<'a> {
    Text(&'a str),
    Var(&'a str),
}

fn pieces(s: &str) -> Result<Vec<Piece<'_>>, TemplateError> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        let after = &rest[i + 1..];
        if let Some(tail) = after.strip_prefix("${") {
            out.push(Piece::Text(&rest[..i]));
            out.push(Piece::Text("${"));
            rest = tail;
        } else if let Some(tail) = after.strip_prefix('{') {
            let end = tail
                .find('}')
                .ok_or_else(|| TemplateError::Unclosed(s.to_owned()))?;
            out.push(Piece::Text(&rest[..i]));
            out.push(Piece::Var(&tail[..end]));
            rest = &tail[end + 1..];
        } else {
            out.push(Piece::Text(&rest[..=i]));
            rest = after;
        }
    }
    out.push(Piece::Text(rest));
    Ok(out)
}

/// Nama variabel yang dirujuk string (untuk validasi).
pub fn vars_in(s: &str) -> Vec<String> {
    pieces(s)
        .map(|ps| {
            ps.into_iter()
                .filter_map(|p| match p {
                    Piece::Var(v) => Some(v.to_owned()),
                    Piece::Text(_) => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Nama variabel di seluruh nilai JSON (string di dalamnya; key tidak di-template).
pub fn vars_in_value(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.extend(vars_in(s)),
        Value::Array(a) => a.iter().for_each(|x| vars_in_value(x, out)),
        Value::Object(o) => o.values().for_each(|x| vars_in_value(x, out)),
        _ => {}
    }
}

/// Teks sebuah nilai saat disisipkan ke string.
pub fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Render string menjadi string.
pub fn render_str(s: &str, vars: &Vars) -> Result<String, TemplateError> {
    let mut out = String::with_capacity(s.len());
    for p in pieces(s)? {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Var(name) => {
                let v = vars
                    .get(name)
                    .ok_or_else(|| TemplateError::Missing(name.to_owned()))?;
                out.push_str(&value_text(v));
            }
        }
    }
    Ok(out)
}

/// Render nilai JSON secara rekursif.
pub fn render_value(v: &Value, vars: &Vars) -> Result<Value, TemplateError> {
    Ok(match v {
        Value::String(s) => {
            let ps = pieces(s)?;
            if let [Piece::Text(""), Piece::Var(name), Piece::Text("")] = ps.as_slice() {
                vars.get(*name)
                    .cloned()
                    .ok_or_else(|| TemplateError::Missing((*name).to_owned()))?
            } else {
                Value::String(render_str(s, vars)?)
            }
        }
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| render_value(x, vars))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| Ok((k.clone(), render_value(x, vars)?)))
                .collect::<Result<_, TemplateError>>()?,
        ),
        other => other.clone(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn vars() -> Vars {
        let mut v = Vars::new();
        v.insert("name".into(), json!("abc123defg"));
        v.insert("qty".into(), json!(5));
        v
    }

    #[test]
    fn whole_value_keeps_type() {
        let out = render_value(&json!({"qty": "${qty}", "n": "x-${name}"}), &vars()).unwrap();
        assert_eq!(out, json!({"qty": 5, "n": "x-abc123defg"}));
    }

    #[test]
    fn escape_and_plain_dollar() {
        assert_eq!(render_str("a$${b}$c", &vars()).unwrap(), "a${b}$c");
        assert_eq!(vars_in("a$${b}${name}"), ["name"]);
    }

    #[test]
    fn missing_and_unclosed() {
        assert_eq!(
            render_str("${nope}", &vars()),
            Err(TemplateError::Missing("nope".into()))
        );
        assert!(matches!(
            render_str("${name", &vars()),
            Err(TemplateError::Unclosed(_))
        ));
    }
}
