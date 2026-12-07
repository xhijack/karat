//! `frappe/core/doctype/session_default_settings/session_default_settings.py:get_session_default_values`
//! (docs/m1/misc-realtime.md §2.1, §4.1). Dipanggil `desk.js:load_bootinfo` -> `toolbar.js:fetch_session_defaults`
//! di setiap full page load; client memanggil `JSON.parse(data.message)`, jadi `message` wajib **string** JSON.

use crate::boot::defaults;
use karat_core::json::py_json_dumps;
use karat_core::{BoxFuture, Ctx, Value};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json};

/// Path method.
pub const METHOD: &str = "frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values";

/// `get_session_default_values()`: `frappe.get_single("Session Default Settings")`, satu field Link per baris
/// `session_defaults` (urut `idx`), lalu `json.dumps(fields)`.
fn get_session_default_values<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        // `Document._load_child_table_from_db`: `get_values(..., {"parent", "parenttype", "parentfield"},
        // order_by="idx asc")`. Nilai tabSingles doc ini tidak dipakai fungsi, jadi tidak dibaca.
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `ref_doctype` FROM `tabSession Default` WHERE `parent` = ? AND `parenttype` = ? \
             AND `parentfield` = ? ORDER BY `idx` ASC",
            &[
                Value::from("Session Default Settings"),
                Value::from("Session Default Settings"),
                Value::from("session_defaults"),
            ],
        )
        .await?;
        let mut fields = Vec::with_capacity(rows.len());
        if !rows.is_empty() {
            let user = ctx.user.clone();
            if user != "Administrator" || ctx.lang != "en" {
                // STUB S-MISC-01: `get_user_default` untuk user dengan User Permission
                // (`defaults.py:not_in_user_permission`, `get_user_permissions`) dan label terjemahan
                // (`_("Default {0}")` bahasa selain en) belum di-port.
                return Err(ctx.not_implemented(
                    "get_session_default_values dengan Session Default untuk user selain Administrator atau bahasa selain en",
                ));
            }
            let user_defaults = defaults::get_defaults(ctx, &user).await?;
            for row in rows {
                let Some(Value::Str(ref_doctype)) = row.get("ref_doctype").cloned() else {
                    // `frappe.scrub(None)` -> AttributeError di upstream.
                    // STUB S-MISC-01
                    return Err(ctx.not_implemented("Session Default tanpa ref_doctype"));
                };
                let fieldname = karat_meta::modules::scrub(&ref_doctype);
                fields.push(field(&ref_doctype, &fieldname, &user_defaults));
            }
        }
        Ok(Some(Json::String(py_json_dumps(&Json::Array(fields)))))
    })
}

/// Satu entri `fields`: urutan key dict literal upstream. `default` = `frappe.defaults.get_user_default(key)` untuk
/// Administrator: `get_defaults(user)[key]`, elemen pertama bila list (`is_a_user_permission_key` selalu salah
/// karena `key == scrub(key)`; `get_user_permissions` Administrator `{}`).
fn field(ref_doctype: &str, fieldname: &str, user_defaults: &Map<String, Json>) -> Json {
    let mut f = Map::new();
    f.insert("fieldname".into(), Json::String(fieldname.to_owned()));
    f.insert("fieldtype".into(), Json::String("Link".into()));
    f.insert("options".into(), Json::String(ref_doctype.to_owned()));
    f.insert(
        "label".into(),
        Json::String(format!("Default {ref_doctype}")),
    );
    f.insert(
        "default".into(),
        defaults::first_of(user_defaults.get(fieldname)).unwrap_or(Json::Null),
    );
    Json::Object(f)
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` tanpa batasan method HTTP; tanpa parameter.
    reg.method(MethodSpec::new(METHOD, get_session_default_values));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kosong_adalah_string_json() {
        assert_eq!(py_json_dumps(&json!([])), "[]");
    }

    #[test]
    fn field_seperti_dict_upstream() {
        let mut d = Map::new();
        d.insert("company".into(), json!(["Acme", "Beta"]));
        let f = field("Company", "company", &d);
        assert_eq!(
            py_json_dumps(&Json::Array(vec![f])),
            r#"[{"fieldname": "company", "fieldtype": "Link", "options": "Company", "label": "Default Company", "default": "Acme"}]"#
        );
        let f = field("Cost Center", "cost_center", &Map::new());
        assert_eq!(f["default"], Json::Null);
    }
}
