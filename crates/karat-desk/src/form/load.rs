//! `frappe/desk/form/load.py:getdoc`, `run_onload`, `set_link_titles` (FR-DESK-3, document.md §2.3).

use crate::form::docinfo;
use karat_core::{BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::controller::{self, Use};
use karat_doc::{AsDict, Metas, pyval};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::fields::MaskedNames;
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// `name: str | int` setelah validasi pydantic ([`ParamType::StrOrInt`]); None bila falsy (`not name`). Int tetap
/// int sampai ke query: upstream mengikatnya sebagai angka (`WHERE name=3`), sehingga MariaDB membandingkan
/// secara numerik dan nama seperti `3vgnpo020g` cocok (diamati di oracle).
fn name_arg(v: Option<&Json>) -> Option<Value> {
    match v {
        Some(Json::String(s)) if !s.is_empty() => Some(Value::Str(s.clone())),
        Some(Json::Number(n)) => match (n.as_i64(), n.as_u64()) {
            (Some(0), _) => None,
            (Some(i), _) => Some(Value::Int(i)),
            // Di atas i64: tidak bisa diikat sebagai BIGINT bertanda; dibandingkan sebagai teks digit.
            (None, Some(u)) => Some(Value::Str(u.to_string())),
            (None, None) => None,
        },
        _ => None,
    }
}

/// `run_onload(doc)`: `__onload = _dict()` lalu `run_method("onload")` (controller kosong).
pub fn run_onload(doc: &mut Document) {
    doc.set("__onload", Value::Json(Json::Object(Map::new())));
}

/// `get_title_values_for_link_and_dynamic_link_fields(doc)` + child table: `{"<DocType>::<nilai>": judul}` untuk
/// Link ke DocType dengan `title_field` dan `show_title_field_in_link`.
async fn link_titles(
    ctx: &mut Ctx,
    doc: &Document,
    metas: &Metas,
) -> FrappeResult<Map<String, Json>> {
    let mut out = Map::new();
    let mut docs: Vec<&Document> = vec![doc];
    let meta = metas.meta_of(&doc.doctype)?.clone();
    for df in meta.table_fields(true) {
        if let Some(rows) = df.fieldname().and_then(|f| doc.children.get(f)) {
            docs.extend(rows.iter());
        }
    }
    for d in docs {
        let m = metas.meta_of(&d.doctype)?.clone();
        link_titles_of(ctx, d, &m, &mut out).await?;
    }
    Ok(out)
}

async fn link_titles_of(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    out: &mut Map<String, Json>,
) -> FrappeResult<()> {
    for df in &meta.fields {
        let fieldtype = df.fieldtype();
        let options = df.options().unwrap_or_default();
        let is_link = fieldtype == "Link" && options != "[Select]";
        if !is_link && fieldtype != "Dynamic Link" {
            continue;
        }
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let Some(value) = doc.get(fieldname).filter(|v| pyval::truthy(v)) else {
            continue;
        };
        let target = if is_link {
            options.to_owned()
        } else {
            doc.get(options).map(pyval::cstr).unwrap_or_default()
        };
        if target.is_empty() {
            continue;
        }
        let link_meta = karat_meta::get_meta(ctx, &target).await?;
        let Some(title_field) = link_meta.get_str("title_field").filter(|t| !t.is_empty()) else {
            continue;
        };
        if !link_meta.truthy("show_title_field_in_link") {
            continue;
        }
        if link_meta.issingle() || !link_meta.has_field(title_field) && title_field != "name" {
            // STUB S-DOC-10: judul link dari Single atau title_field di luar meta.
            return Err(FrappeError::not_implemented(format!(
                "judul link {target}.{title_field}"
            )));
        }
        let sql = format!(
            "SELECT {} FROM {} WHERE `name` = ? LIMIT 1",
            karat_db::quote_ident(title_field),
            karat_db::quote_ident(&karat_db::table_name(&link_meta.name))
        );
        let value_text = pyval::cstr(value);
        let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(value_text.as_str())]).await?;
        let title = rows
            .first()
            .and_then(|r| r.get(title_field))
            .filter(|v| pyval::truthy(v))
            .map_or_else(|| value.to_json(), Value::to_json);
        out.insert(format!("{target}::{value_text}"), title);
    }
    Ok(())
}

/// `@frappe.whitelist() def getdoc(doctype: str, name: str | int)`.
fn getdoc<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = name_arg(args.get("name"));
        let (false, Some(name)) = (doctype.is_empty(), name) else {
            return Err(FrappeError::new(
                ExcType::Exception,
                "doctype and name required!",
            ));
        };
        if let Err(e) = karat_meta::get_meta(ctx, &doctype).await {
            let e: FrappeError = e.into();
            if e.exc == ExcType::DoesNotExistError {
                // STUB S-DOC-12: DocType tidak dikenal (upstream: ImportError modul controller, 500).
                return Err(FrappeError::not_implemented(format!(
                    "getdoc DocType tidak dikenal {doctype}"
                )));
            }
            return Err(e);
        }
        let Some(mut loaded) = karat_doc::load::get_doc_by(ctx, &doctype, &name, false).await?
        else {
            // `except DoesNotExistError: check_doctype_permission(doctype); frappe.clear_last_message(); return []`.
            karat_perm::check_doctype_permission(ctx, &doctype, "read").await?;
            ctx.clear_last_message();
            return Ok(Some(Json::Array(Vec::new())));
        };
        // `doc.check_permission("read")` (Document.check_permission, _handle_permission_failure).
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        let meta = loaded.meta().clone();
        if !controller::is_plain(&meta, Use::Load) {
            // STUB S-DOC-12: `onload` controller Python belum di-port.
            return Err(FrappeError::not_implemented(format!(
                "getdoc {doctype} (onload controller Python)"
            )));
        }
        run_onload(&mut loaded.doc);
        // `doc.apply_fieldlevel_read_permissions()`: field permlevel tinggi dibuang, field ber-mask diganti.
        let masked =
            karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        if meta.truthy("track_views") || meta.truthy("track_seen") {
            // STUB S-DOC-10: add_viewed (View Log) dan add_seen (`_seen`).
            return Err(FrappeError::not_implemented(format!(
                "getdoc {doctype} dengan track_views/track_seen"
            )));
        }
        let info = docinfo::get_docinfo(ctx, &loaded.doc, &meta).await?;
        ctx.set_response("docinfo", info);
        let titles = link_titles(ctx, &loaded.doc, &loaded.metas).await?;
        ctx.set_response("_link_titles", Json::Object(titles));
        let mut d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true })?;
        restore_masked(&mut d, &loaded.doc, &masked);
        push_doc(ctx, Json::Object(d));
        Ok(None)
    })
}

/// `Document.get_valid_dict`: nilai field ber-mask yang truthy (`flags.masked_fieldnames`) dikirim apa adanya,
/// tanpa koersi fieldtype (placeholder `XXXXXXXX` field numerik tidak menjadi 0). `as_dict` sudah menulis key-nya
/// di posisi yang benar (nilai hasil koersi tidak pernah None), jadi cukup ditimpa.
pub fn restore_masked(d: &mut Map<String, Json>, doc: &Document, masked: &MaskedNames) {
    let put = |out: &mut Map<String, Json>, row: &Document, names: &HashSet<String>| {
        for name in names {
            if let Some(v) = row.get(name).filter(|v| pyval::truthy(v))
                && let Some(slot) = out.get_mut(name)
            {
                *slot = v.to_json();
            }
        }
    };
    put(d, doc, &masked.parent);
    for (table_field, names) in &masked.children {
        let (Some(Json::Array(rows)), Some(children)) =
            (d.get_mut(table_field), doc.children.get(table_field))
        else {
            continue;
        };
        for (out, row) in rows.iter_mut().zip(children) {
            if let Json::Object(out) = out {
                put(out, row, names);
            }
        }
    }
}

/// `frappe.response.docs.append(d)`.
pub fn push_doc(ctx: &mut Ctx, d: Json) {
    match ctx.response.get_mut("docs") {
        Some(Json::Array(docs)) => docs.push(d),
        _ => ctx.set_response("docs", Json::Array(vec![d])),
    }
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.form.load.getdoc", getdoc).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", ParamType::StrOrInt),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `get_valid_dict`: placeholder mask yang truthy tidak dikoersi fieldtype (Currency tidak menjadi 0.0); nilai
    /// falsy tetap hasil serializer.
    #[test]
    fn nilai_mask_tidak_dikoersi() {
        let mut doc = Document::new("KT Types");
        doc.set("amount", Value::from("XXXXXXXX"));
        doc.set("note", Value::Null);
        let mut row = Document::new("KT Types Tag");
        row.set("qty", Value::from("XXXXXXXX"));
        doc.children.insert("tags".into(), vec![row]);
        let mut masked = MaskedNames::default();
        masked.parent.insert("amount".into());
        masked.parent.insert("note".into());
        masked
            .children
            .insert("tags".into(), HashSet::from(["qty".to_owned()]));
        let mut d: Map<String, Json> = serde_json::from_value(json!({
            "name": "ktt-1", "amount": 0.0, "doctype": "KT Types", "tags": [{"qty": 0.0, "doctype": "KT Types Tag"}]
        }))
        .unwrap();
        restore_masked(&mut d, &doc, &masked);
        assert_eq!(
            Json::Object(d),
            json!({"name": "ktt-1", "amount": "XXXXXXXX", "doctype": "KT Types",
                   "tags": [{"qty": "XXXXXXXX", "doctype": "KT Types Tag"}]})
        );
    }

    #[test]
    fn name_dari_argumen() {
        assert_eq!(name_arg(Some(&json!("x"))), Some("x".into()));
        assert_eq!(name_arg(Some(&json!(""))), None);
        assert_eq!(name_arg(Some(&json!(5))), Some(Value::Int(5)));
        assert_eq!(name_arg(Some(&json!(0))), None);
        assert_eq!(name_arg(None), None);
    }
}
