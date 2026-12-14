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
            if ctx.lang != "en" {
                // STUB S-MISC-01: label terjemahan `_("Default {0}").format(_(ref_doctype))` untuk bahasa selain en.
                return Err(ctx.not_implemented(
                    "get_session_default_values dengan Session Default untuk bahasa selain en",
                ));
            }
            let user = ctx.user.clone();
            let user_defaults = defaults::get_defaults(ctx, &user).await?;
            for row in rows {
                // `ref_doctype` NULL (Link `reqd`, hanya lewat tulis DB langsung): `frappe.scrub(None)` =
                // `cstr(None)` = `""`, `options` None, label `_("Default {0}").format(_(None))` = `"Default None"`
                // (`_()` mengembalikan `msg` asli None karena `as_unicode(None)` = `""` tidak punya terjemahan), dan
                // `get_user_default("")` (diperiksa di oracle: None untuk Administrator, user_limited, user_perm).
                let ref_doctype = match row.get("ref_doctype") {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                };
                let fieldname = karat_meta::modules::scrub(ref_doctype.as_deref().unwrap_or(""));
                // `frappe.defaults.get_user_default(fieldname)`: default session user, disaring User Permission
                // (`defaults.py:not_in_user_permission`, quirk `frappe.unscrub`, perm.md jebakan 12).
                let default =
                    karat_perm::user_perm::get_user_default(ctx, &fieldname, &user, &user_defaults)
                        .await?;
                fields.push(field(ref_doctype.as_deref(), &fieldname, default));
            }
        }
        Ok(Some(Json::String(py_json_dumps(&Json::Array(fields)))))
    })
}

/// Satu entri `fields`: urutan key dict literal upstream; `default` = `frappe.defaults.get_user_default(key)`.
/// `ref_doctype` None: `options` null dan label `"Default None"` (`str.format(None)`).
fn field(ref_doctype: Option<&str>, fieldname: &str, default: Option<Json>) -> Json {
    let mut f = Map::new();
    f.insert("fieldname".into(), Json::String(fieldname.to_owned()));
    f.insert("fieldtype".into(), Json::String("Link".into()));
    f.insert(
        "options".into(),
        ref_doctype.map_or(Json::Null, |d| Json::String(d.to_owned())),
    );
    f.insert(
        "label".into(),
        Json::String(format!("Default {}", ref_doctype.unwrap_or("None"))),
    );
    f.insert("default".into(), default.unwrap_or(Json::Null));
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
        let f = field(Some("Company"), "company", Some(json!("Acme")));
        assert_eq!(
            py_json_dumps(&Json::Array(vec![f])),
            r#"[{"fieldname": "company", "fieldtype": "Link", "options": "Company", "label": "Default Company", "default": "Acme"}]"#
        );
        let f = field(Some("Cost Center"), "cost_center", None);
        assert_eq!(f["default"], Json::Null);
        // Ekor S-MISC-01: `ref_doctype` None.
        assert_eq!(
            py_json_dumps(&field(None, "", None)),
            r#"{"fieldname": "", "fieldtype": "Link", "options": null, "label": "Default None", "default": null}"#
        );
    }

    /// Ekor S-MISC-01 (S14) terhadap DB Karat pribadi: baris `Session Default` tanpa `ref_doctype` (hanya lewat
    /// tulis DB langsung, Link `reqd`) dijawab seperti oracle, bukan D-4. Transaksi uji di-rollback.
    ///
    /// Snapshot v5 (G1 M5) punya satu baris `kt5-session-default-1` (`KT Simple`, `idx` 1), jadi baris uji memakai
    /// `idx` 2 supaya urutan `ORDER BY idx` tetap; default `KT Simple` = DefaultValue global v3 `kt-simple-seed-2`.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib misc::session_defaults
    /// ```
    #[tokio::test]
    async fn baris_tanpa_ref_doctype_db() {
        #![allow(clippy::unwrap_used)]
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("user_limited@example.com", Some("System User".into()));
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSession Default` (`name`, `creation`, `modified`, `modified_by`, `owner`, \
             `docstatus`, `idx`, `ref_doctype`, `parent`, `parentfield`, `parenttype`) VALUES \
             ('s14-sd-1', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 2, NULL, \
             'Session Default Settings', 'session_defaults', 'Session Default Settings')",
            &[],
        )
        .await
        .unwrap();
        let out = get_session_default_values(&mut ctx, Args::default())
            .await
            .unwrap();
        assert_eq!(
            out,
            Some(json!(
                "[{\"fieldname\": \"kt_simple\", \"fieldtype\": \"Link\", \"options\": \"KT Simple\", \"label\": \
                 \"Default KT Simple\", \"default\": \"kt-simple-seed-2\"}, {\"fieldname\": \"\", \"fieldtype\": \
                 \"Link\", \"options\": null, \"label\": \"Default None\", \"default\": null}]"
            ))
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
