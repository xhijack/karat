//! `frappe/core/doctype/session_default_settings/session_default_settings.py:get_session_default_values`
//! (docs/m1/misc-realtime.md §2.1, §4.1). Called by `desk.js:load_bootinfo` -> `toolbar.js:fetch_session_defaults`
//! on every full page load; the client calls `JSON.parse(data.message)`, so `message` must be a JSON **string**.

use crate::boot::defaults;
use crate::search::translate::Translator;
use karat_core::json::py_json_dumps;
use karat_core::{BoxFuture, Ctx, Value};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json};

/// Path method.
pub const METHOD: &str = "frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values";

/// `get_session_default_values()`: `frappe.get_single("Session Default Settings")`, one Link field per
/// `session_defaults` row (in `idx` order), then `json.dumps(fields)`.
fn get_session_default_values<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        // `Document._load_child_table_from_db`: `get_values(..., {"parent", "parenttype", "parentfield"},
        // order_by="idx asc")`. The function does not use the tabSingles values of this doc, so they are not read.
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
            let tr = Translator::load(ctx, "get_session_default_values").await?;
            let user = ctx.user.clone();
            let user_defaults = defaults::get_defaults(ctx, &user).await?;
            for row in rows {
                // `ref_doctype` NULL (Link `reqd`, only through a direct DB write): `frappe.scrub(None)` =
                // `cstr(None)` = `""`, `options` None, label `_("Default {0}").format(_(None))` = `"Default None"`
                // (`_()` returns the original `msg` None because `as_unicode(None)` = `""` has no translation), and
                // `get_user_default("")` (checked on the oracle: None for Administrator, user_limited, user_perm).
                let ref_doctype = match row.get("ref_doctype") {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                };
                let fieldname = karat_meta::modules::scrub(ref_doctype.as_deref().unwrap_or(""));
                // `frappe.defaults.get_user_default(fieldname)`: the default of the session user, filtered by User
                // Permission (`defaults.py:not_in_user_permission`, the `frappe.unscrub` quirk, perm.md pitfall 12).
                let default =
                    karat_perm::user_perm::get_user_default(ctx, &fieldname, &user, &user_defaults)
                        .await?;
                fields.push(field(&tr, ref_doctype.as_deref(), &fieldname, default));
            }
        }
        Ok(Some(Json::String(py_json_dumps(&Json::Array(fields)))))
    })
}

/// One `fields` entry: key order of the upstream dict literal; `default` = `frappe.defaults.get_user_default(key)`.
/// `ref_doctype` None: `options` null and label `"Default None"` (`str.format(None)`).
fn field(
    tr: &Translator,
    ref_doctype: Option<&str>,
    fieldname: &str,
    default: Option<Json>,
) -> Json {
    let doctype = ref_doctype.map_or_else(|| "None".to_owned(), |d| tr.tr(d));
    let mut f = Map::new();
    f.insert("fieldname".into(), Json::String(fieldname.to_owned()));
    f.insert("fieldtype".into(), Json::String("Link".into()));
    f.insert(
        "options".into(),
        ref_doctype.map_or(Json::Null, |d| Json::String(d.to_owned())),
    );
    f.insert(
        "label".into(),
        Json::String(tr.tr("Default {0}").replace("{0}", &doctype)),
    );
    f.insert("default".into(), default.unwrap_or(Json::Null));
    Json::Object(f)
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` without an HTTP method restriction; no parameters.
    reg.method(MethodSpec::new(METHOD, get_session_default_values));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_is_a_json_string() {
        assert_eq!(py_json_dumps(&json!([])), "[]");
    }

    #[test]
    fn field_like_upstream_dict() {
        let en = Translator::identity();
        let f = field(&en, Some("Company"), "company", Some(json!("Acme")));
        assert_eq!(
            py_json_dumps(&Json::Array(vec![f])),
            r#"[{"fieldname": "company", "fieldtype": "Link", "options": "Company", "label": "Default Company", "default": "Acme"}]"#
        );
        let f = field(&en, Some("Cost Center"), "cost_center", None);
        assert_eq!(f["default"], Json::Null);
        // `ref_doctype` None.
        assert_eq!(
            py_json_dumps(&field(&en, None, "", None)),
            r#"{"fieldname": "", "fieldtype": "Link", "options": null, "label": "Default None", "default": null}"#
        );
    }

    /// The tail of S-MISC-01 (S14) against a private Karat DB: a `Session Default` row without `ref_doctype` (only
    /// through a direct DB write, Link `reqd`) is answered like the oracle, not with D-4. The test transaction is
    /// rolled back.
    ///
    /// Snapshot v5 (G1 M5) has one row `kt5-session-default-1` (`KT Simple`, `idx` 1), so the test row uses
    /// `idx` 2 to keep the `ORDER BY idx` order fixed; the default of `KT Simple` = the global v3 DefaultValue
    /// `kt-simple-seed-2`.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib misc::session_defaults
    /// ```
    #[tokio::test]
    async fn row_without_ref_doctype_db() {
        #![allow(clippy::unwrap_used)]
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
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
