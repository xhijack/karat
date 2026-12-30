//! Masking of secret values in the setup wizard arguments before they are recorded, for the Error Log metadata
//! ([`crate::error_log`]) and `logs/setup-wizard.log`. Other methods use the equivalent of
//! `utils/logger.py:sanitized_dict`; the wizard arguments are a dict inside one JSON text.

use karat_core::Ctx;
use serde_json::{Map, Value as Json};

/// Replacement value for secrets, the same as `sanitized_dict`.
const MASK: &str = "********";

/// The keywords of `sanitized_dict`; here case-insensitive and also applied in nested dicts.
const SECRET_WORDS: [&str; 6] = ["password", "passwd", "secret", "token", "key", "pwd"];

/// Prefix of the `setup_wizard.py` method names.
const WIZARD: &str = "frappe.desk.page.setup_wizard.setup_wizard.";

/// Arguments whose content is the wizard dict: text that is not JSON can also contain secrets.
const WIZARD_ARGS: [&str; 3] = ["args", "system_settings_data", "user_data"];

/// Text longer than this is masked as a whole without being read.
const MAX_TEXT: usize = 64 * 1024;

fn is_secret(key: &str) -> bool {
    let key = key.to_lowercase();
    SECRET_WORDS.iter().any(|w| key.contains(w))
}

/// A copy of `value` with every value under a secret key masked, also in nested dicts and lists.
pub fn redacted(value: &Json) -> Json {
    match value {
        Json::Object(map) => Json::Object(
            map.iter()
                .map(|(k, v)| {
                    let v = if is_secret(k) {
                        Json::from(MASK)
                    } else {
                        redacted(v)
                    };
                    (k.clone(), v)
                })
                .collect(),
        ),
        Json::Array(items) => Json::Array(items.iter().map(redacted).collect()),
        other => other.clone(),
    }
}

/// The masked `form_dict` when the request calls a setup wizard method, otherwise `None`. The method is recognised from
/// `cmd` or the path (`/api/v2` does not fill `cmd`), so it also applies to errors before the handler runs, e.g. a
/// required argument that was not sent.
pub fn wizard_form(ctx: &Ctx) -> Option<Map<String, Json>> {
    let cmd = ctx.form_dict.get("cmd").and_then(Json::as_str);
    if !cmd.is_some_and(|c| c.contains(WIZARD)) && !ctx.request.path.contains(WIZARD) {
        return None;
    }
    let form = ctx.form_dict.iter();
    Some(form.map(|(k, v)| (k.clone(), form_value(k, v))).collect())
}

/// One form value. JSON text without secrets is left as it is.
fn form_value(key: &str, value: &Json) -> Json {
    if is_secret(key) {
        return Json::from(MASK);
    }
    let Json::String(text) = value else {
        return redacted(value);
    };
    if text.len() > MAX_TEXT {
        return Json::from(MASK);
    }
    match karat_meta::user_settings::json_loads_stdlib(text) {
        Ok(v) if v.is_object() || v.is_array() => {
            let masked = redacted(&v);
            if masked == v {
                value.clone()
            } else {
                Json::String(masked.to_string())
            }
        }
        Ok(v) if !v.is_string() => value.clone(),
        _ if text.is_empty() || !WIZARD_ARGS.contains(&key) => value.clone(),
        _ => Json::from(MASK),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nested_secrets_are_masked() {
        let v = json!({
            "country": "India",
            "Password": "a",
            "app": { "api_key": "b", "list": [{ "client_secret": "c", "nama": "d" }] },
        });
        assert_eq!(
            redacted(&v),
            json!({
                "country": "India",
                "Password": MASK,
                "app": { "api_key": MASK, "list": [{ "client_secret": MASK, "nama": "d" }] },
            })
        );
    }

    #[test]
    fn form_values_are_masked() {
        let text = json!(r#"{"country": "India", "password": "a"}"#);
        for key in WIZARD_ARGS.into_iter().chain(["lain"]) {
            assert_eq!(
                form_value(key, &text),
                json!(r#"{"country":"India","password":"********"}"#),
                "{key}"
            );
        }
        for unchanged in [
            json!(r#"{"country": "India"}"#),
            json!(""),
            json!("5"),
            json!([1]),
            json!(null),
        ] {
            assert_eq!(form_value("args", &unchanged), unchanged);
        }
        for broken in [r#"{"password": "a""#, r#""a""#, "a"] {
            assert_eq!(
                form_value("user_data", &json!(broken)),
                json!(MASK),
                "{broken}"
            );
        }
        assert_eq!(form_value("country", &json!("India")), json!("India"));
        assert_eq!(form_value("Password", &json!("a")), json!(MASK));
        assert_eq!(
            form_value("args", &json!({ "password": "a" })),
            json!({ "password": MASK })
        );
        let full_length = json!("x".repeat(MAX_TEXT + 1));
        assert_eq!(form_value("country", &full_length), json!(MASK));
    }
}
