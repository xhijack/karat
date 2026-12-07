//! `frappe/desk/listview.py:get_list_settings` (FR-DESK-3).

use karat_core::{BoxFuture, Ctx, Document, Value};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

/// `get_list_settings(doctype: str)`: `frappe.get_cached_doc("List View Settings", doctype)`; tidak ada ->
/// `frappe.clear_messages()` dan `None` (respons `{}` tanpa `message`).
fn get_list_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        // `Document.load_from_db` jalur cepat: `SELECT * FROM <tabel> WHERE name = %s`.
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT * FROM `tabList View Settings` WHERE `name` = ?",
            &[Value::from(doctype.as_str())],
        )
        .await?;
        let Some(row) = rows.into_iter().next() else {
            // `frappe.throw(DoesNotExistError)` lalu `except: frappe.clear_messages()`.
            ctx.clear_messages();
            return Ok(None);
        };
        // `__json__` = `Document.as_dict(no_nulls=True)` (serializer umum karat-doc).
        let metas = karat_doc::Metas::load(ctx, "List View Settings").await?;
        let mut doc = Document::new(metas.parent.name.clone());
        doc.fields = row;
        let d = karat_doc::as_dict(&doc, &metas, karat_doc::AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(d)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.listview.get_list_settings", get_list_settings)
            .params(&[Param::required("doctype", ParamType::Str)]),
    );
}
