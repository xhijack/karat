//! `frappe/desk/form/load.py:getdoc`, `run_onload`, `set_link_titles` (FR-DESK-3, document.md §2.3).

use crate::form::docinfo;
use karat_core::after_commit::{AfterCommit, Job};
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

/// `run_onload(doc)` (`desk/form/load.py` 413-415): `__onload = _dict()` lalu `doc.run_method("onload")` lewat
/// registri ([`karat_doc::dispatch::run_method`]): controller Rust yang mengklaim `onload` (`set_onload` = menulis
/// `__onload`), D-4 (STUB S-DOC-12) bila manifest controller inti mencatat `onload` (atau `__setup__`/kelas dasar)
/// yang belum di-port, lalu `doc_events` dan pagar konfigurasi (M5-D12, plan S7). Dipanggil `getdoc` dan, sejak
/// K-M5-43, `savedocs` (`form/save.rs`, `desk/form/save.py:savedocs` -> `run_onload(doc)`).
pub async fn run_onload_dispatch(ctx: &mut Ctx, st: &mut karat_doc::DocState) -> FrappeResult<()> {
    st.doc
        .set("__onload", Value::Json(Json::Object(Map::new())));
    karat_doc::dispatch::run_method(ctx, st, controller::Event::Onload).await?;
    Ok(())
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
        let opts = karat_doc::load::LoadOpts {
            for_update: false,
            defer_virtual_stub: true,
        };
        let Some(loaded) = karat_doc::load::get_doc_by_opts(ctx, &doctype, &name, opts).await?
        else {
            // `except DoesNotExistError: check_doctype_permission(doctype); frappe.clear_last_message(); return []`.
            karat_perm::check_doctype_permission(ctx, &doctype, "read").await?;
            ctx.clear_last_message();
            return Ok(Some(Json::Array(Vec::new())));
        };
        // `doc.check_permission("read")` (Document.check_permission, _handle_permission_failure), sebelum D-4 child
        // virtual tanpa penyedia (M5-D12: 403 seperti oracle, bukan 501).
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        if let Some(stub) = loaded.virtual_stub {
            return Err(stub);
        }
        let meta = loaded.meta().clone();
        if let controller::Status::Internal(uses) = controller::registry().status(&meta)
            && !uses.contains(&Use::Load)
        {
            // STUB S-DOC-12: DocType `Internal` tanpa pemakaian `Load` (status sempit, ADR 0004 butir 2).
            return Err(FrappeError::not_implemented(format!(
                "getdoc {doctype} (onload controller Python)"
            )));
        }
        // `frappe.get_doc` -> kelas controller: `__setup__` ([`DocState::from_loaded`]).
        let mut st = karat_doc::DocState::from_loaded(loaded.doc, loaded.metas);
        // K-M5-63 b (aturan ADR 0003 K-M5-52): `ErrorLog.onload` meng-commit `seen=1` di tengah request, jadi D-4
        // `get_docinfo` sesudahnya (markdown Comment S-DESK-09, hook `additional_timeline_content` S-DOC-10)
        // diperiksa sebelum commit itu.
        if meta.name == karat_doc::error_log::DOCTYPE
            && karat_doc::error_log::onload_commits(ctx, &st.doc)
        {
            docinfo::get_docinfo_d4_precheck(ctx, &st.doc).await?;
        }
        run_onload_dispatch(ctx, &mut st).await?;
        let mut loaded = karat_doc::Loaded {
            doc: st.doc,
            metas: st.metas,
            virtual_stub: None,
        };
        // `doc.apply_fieldlevel_read_permissions()`: field permlevel tinggi dibuang, field ber-mask diganti.
        let masked =
            karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        // `doc.add_viewed()`, `get_docinfo(doc)`, `doc.add_seen()` (S-DOC-10 bagian `track_views`/`track_seen`, S7).
        add_viewed(ctx, &loaded.doc, &meta).await?;
        let info = docinfo::get_docinfo(ctx, &loaded.doc, &meta).await?;
        ctx.set_response("docinfo", info);
        add_seen(ctx, &loaded.doc, &meta)?;
        let titles = link_titles(ctx, &loaded.doc, &loaded.metas).await?;
        ctx.set_response("_link_titles", Json::Object(titles));
        let mut d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true })?;
        restore_masked(&mut d, &loaded.doc, &masked);
        push_doc(ctx, Json::Object(d));
        Ok(None)
    })
}

/// Metode `commit_after_response` untuk log.
const COMMIT_AFTER_RESPONSE: &str = "frappe.database.utils.commit_after_response";

/// `frappe.database.utils.commit_after_response(func)` (`database/utils.py` 202-222) di dalam request: `func`
/// dijalankan sesudah transaksi request selesai di transaksi sendiri, lalu commit; galat callback tidak mengubah
/// respons (upstream: savepoint, rollback ke savepoint, `log_error`; Karat: rollback dan log, seperti job
/// after-commit). Karat memakai antrean after-commit ([`AfterCommit::Job`], dijalankan runner `karat-http` sesudah
/// commit, sebelum respons dikirim; preseden DEV-29) dan menandai request untuk commit (`frappe.local.flags.commit`,
/// `app.py:sync_database`) supaya antrean itu tidak dibuang oleh rollback akhir request GET. Callback upstream
/// berjalan sesudah respons dikirim; yang terlihat dari luar sama (dokumen di respons belum memuat tulisan itu).
fn commit_after_response<F>(ctx: &mut Ctx, run: F)
where
    F: for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync + 'static,
{
    let job = Job::new(COMMIT_AFTER_RESPONSE, ctx.user.clone(), run);
    ctx.db.after_commit(AfterCommit::Job(job));
    ctx.flags.commit = true;
}

/// `Document.add_viewed(user=None, force=False, unique_views=False)` (`model/document.py` 2106-2132), dari
/// `getdoc`: hanya DocType `track_views`; `frappe.get_doc({"doctype": "View Log", "viewed_by", "reference_doctype",
/// "reference_name"})` lalu `commit_after_response(view_log.insert(ignore_permissions=True))`. Maintenance mode
/// (`frappe.flags.read_only`): `view_log.deferred_insert()` (`model/document.py` 2310-2325, sejak G4-fix-u
/// handoff-wave4 bagian 10 butir 6): `RPUSH` antrean Redis `insert_queue_for_View Log` lewat
/// [`karat_doc::error_log::deferred_insert`] (dipindah ke DB oleh job `deferred_insert.save_to_db`), tanpa tulisan DB.
async fn add_viewed(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    if !meta.truthy("track_views") {
        return Ok(());
    }
    let user = ctx.user.clone();
    let reference_doctype = doc.doctype.clone();
    let reference_name = doc.get("name").cloned().unwrap_or(Value::Null);
    let view_log_values = move || {
        let mut values = indexmap::IndexMap::new();
        values.insert("viewed_by".to_owned(), Value::Str(user));
        values.insert(
            "reference_doctype".to_owned(),
            Value::Str(reference_doctype),
        );
        values.insert("reference_name".to_owned(), reference_name);
        values
    };
    if ctx.flags.read_only {
        let mut st = karat_doc::DocState::from_values(ctx, "View Log", view_log_values()).await?;
        return karat_doc::error_log::deferred_insert(ctx, &mut st).await;
    }
    commit_after_response(ctx, move |ctx| {
        Box::pin(async move {
            let mut st =
                karat_doc::DocState::from_values(ctx, "View Log", view_log_values()).await?;
            st.flags.ignore_permissions = true;
            karat_doc::lifecycle::insert(ctx, &mut st).await
        })
    });
    Ok(())
}

/// `Document.add_seen(user=None)` (`model/document.py` 2089-2104), dari `getdoc`: DocType `track_seen` bukan Single,
/// di luar maintenance mode: `_seen = frappe.parse_json(self.get("_seen") or [])`; bila user belum ada, ditambahkan
/// lalu `commit_after_response(frappe.db.set_value(doctype, name, "_seen", json.dumps(_seen),
/// update_modified=False))` (read-modify-write; dua pembaca bersamaan bisa saling menimpa, ditiru).
fn add_seen(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    if !meta.truthy("track_seen") || ctx.flags.read_only || meta.issingle() {
        return Ok(());
    }
    let user = ctx.user.clone();
    let mut seen = match doc.get("_seen").filter(|v| pyval::truthy(v)) {
        None => Vec::new(),
        Some(v) => match karat_core::json::parse_json(&v.to_json())? {
            Json::Array(items) => items,
            other => {
                // STUB S-DOC-10: `_seen` berisi JSON bukan list (`in`/`append` atas str/dict/angka Python).
                return Err(FrappeError::not_implemented(format!(
                    "add_seen: _seen bertipe {}",
                    pyval::py_type_name(&Value::Json(other))
                )));
            }
        },
    };
    if seen.iter().any(|v| v.as_str() == Some(user.as_str())) {
        return Ok(());
    }
    seen.push(Json::String(user));
    let value = karat_core::json::py_json_dumps(&Json::Array(seen));
    let table = karat_db::quote_ident(&karat_db::table_name(&meta.name));
    let name = doc.get("name").map(pyval::cstr).unwrap_or_default();
    commit_after_response(ctx, move |ctx| {
        Box::pin(async move {
            let sql = format!("UPDATE {table} SET `_seen` = ? WHERE `name` = ?");
            karat_db::execute(&mut ctx.db, &sql, &[Value::Str(value), Value::Str(name)]).await?;
            Ok(())
        })
    });
    Ok(())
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
