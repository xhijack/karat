//! Template `${name}` in requests. Variable values differ per side (the result of `capture`).
//!
//! A string that is exactly `${name}` is replaced with the JSON value as is (a number stays a number);
//! otherwise the value is inserted as text. `$${` writes a literal `${`.

use indexmap::IndexMap;
use serde_json::Value;

/// Variables of one side.
pub type Vars = IndexMap<String, Value>;

/// SMTP sink variables of this run ([`SmtpSink`]).
pub const SMTP_HOST_VAR: &str = "smtp_host";
pub const SMTP_PORT_VAR: &str = "smtp_port";

/// The SMTP sink of one run (docs/m6/interfaces.md section 14). Its values are the same on both sides, because they
/// are stored in `tabEmail Account` and compared; the caller sets a different port per CI lane through env (M6-D6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpSink {
    pub host: String,
    pub port: u16,
}

impl SmtpSink {
    /// `DIFFTEST_SMTP_HOST` and `DIFFTEST_SMTP_PORT`: both or neither. Only local addresses (loopback or a private
    /// network, e.g. the gateway of the oracle container network) and unprivileged ports, so that test emails never
    /// reach a real SMTP server.
    pub fn parse(host: Option<&str>, port: Option<&str>) -> Result<Option<Self>, String> {
        let (host, port) = match (host, port) {
            (None, None) => return Ok(None),
            (Some(h), Some(p)) => (h, p),
            _ => {
                return Err(
                    "DIFFTEST_SMTP_HOST and DIFFTEST_SMTP_PORT must be set together".into(),
                );
            }
        };
        let local = host == "localhost"
            || host
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|ip| ip.is_loopback() || ip.is_private());
        if !local {
            return Err(format!(
                "DIFFTEST_SMTP_HOST=`{host}`: the SMTP sink is only allowed on loopback or a private network"
            ));
        }
        match port.parse::<u16>() {
            Ok(p) if p >= 1024 => Ok(Some(Self {
                host: host.to_owned(),
                port: p,
            })),
            _ => Err(format!(
                "DIFFTEST_SMTP_PORT=`{port}`: must be 1024-65535 (a privileged port = a real SMTP server)"
            )),
        }
    }

    /// `${smtp_host}` and `${smtp_port}`; the port is text, like the Data column `Email Account.smtp_port`.
    pub fn add_vars(&self, vars: &mut Vars) {
        vars.insert(SMTP_HOST_VAR.into(), Value::String(self.host.clone()));
        vars.insert(SMTP_PORT_VAR.into(), Value::String(self.port.to_string()));
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TemplateError {
    #[error("variable `${{{0}}}` does not exist")]
    Missing(String),
    #[error("`${{` without a closing `}}` in `{0}`")]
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

/// Names of the variables a string refers to (for validation).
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

/// Names of the variables in a whole JSON value (the strings in it; keys are not templated).
pub fn vars_in_value(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.extend(vars_in(s)),
        Value::Array(a) => a.iter().for_each(|x| vars_in_value(x, out)),
        Value::Object(o) => o.values().for_each(|x| vars_in_value(x, out)),
        _ => {}
    }
}

/// Text of a value when it is inserted into a string.
pub fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Render a string to a string.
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

/// Render a JSON value recursively.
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
    fn smtp_sink_is_local_only() {
        let ok = |h: &str, p: &str| SmtpSink::parse(Some(h), Some(p)).unwrap().unwrap();
        assert_eq!(SmtpSink::parse(None, None), Ok(None));
        for h in [
            "127.0.0.1",
            "127.0.0.2",
            "172.18.0.1",
            "10.0.0.5",
            "localhost",
        ] {
            assert_eq!(ok(h, "20083").host, h);
        }
        let mut v = Vars::new();
        ok("172.18.0.1", "20084").add_vars(&mut v);
        assert_eq!(
            render_value(&json!({"h": "${smtp_host}", "p": "${smtp_port}"}), &v).unwrap(),
            json!({"h": "172.18.0.1", "p": "20084"})
        );
        for (h, p) in [
            ("8.8.8.8", "20083"),
            ("smtp.example.com", "20083"),
            ("localhost.example.com", "20083"),
            ("", "20083"),
            ("127.0.0.1", "25"),
            ("127.0.0.1", "587"),
            ("127.0.0.1", "0"),
            ("127.0.0.1", "70000"),
            ("127.0.0.1", "x"),
        ] {
            assert!(SmtpSink::parse(Some(h), Some(p)).is_err(), "{h}:{p}");
        }
        assert!(SmtpSink::parse(Some("127.0.0.1"), None).is_err());
        assert!(SmtpSink::parse(None, Some("20083")).is_err());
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
