//! `Document.insert` dan `Document.save` (`_save`) untuk action `Save` (FR-DOC-1, FR-DOC-6, FR-DOC-9). Urutan
//! langkah mengikuti `model/document.py` baris demi baris; langkah yang no-op tanpa controller tetap disebut
//! supaya M3 tinggal mengisi.

use crate::controller::Use;
use crate::shadow;
use crate::validate::{self, PyDatetime};
use crate::{DocState, db, defaults, guard, load, naming, num, pyval, version};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// `frappe.model.optional_fields`: dikosongkan untuk dokumen baru (`_validate`).
const OPTIONAL_FIELDS: [&str; 4] = ["_user_tags", "_assign", "_liked_by", "_seen"];

/// `doc.check_permission(ptype)` (`Document.check_permission`): dilewati bila `flags.ignore_permissions`; selain
/// itu `permissions.py:has_permission` nyata (`karat_perm::check_permission`, pesan dan flag upstream).
async fn check_permission(ctx: &mut Ctx, st: &DocState, ptype: &str) -> FrappeResult<()> {
    if st.ignore_permissions {
        return Ok(());
    }
    karat_perm::check_permission(ctx, &st.doc, ptype).await
}

/// `Document.validate_higher_perm_levels()` (dan `_restore_masked_fields_from_db` saat save): Administrator dan
/// `flags.ignore_permissions` tidak terkena. User lain dijawab D-4 (STUB S-DOC-02) sampai reset nilai field
/// permlevel tinggi jalur tulis di-port (M3, FR-PERM jalur tulis).
fn validate_higher_perm_levels(ctx: &Ctx, st: &DocState) -> FrappeResult<()> {
    if st.ignore_permissions || ctx.user == "Administrator" {
        return Ok(());
    }
    // STUB S-DOC-02: validate_higher_perm_levels/_restore_masked_fields_from_db untuk user selain Administrator.
    Err(FrappeError::not_implemented(format!(
        "simpan {} oleh user selain Administrator (validate_higher_perm_levels)",
        st.doc.doctype
    )))
}

/// `Document._set_defaults()`: dokumen baru -> `update_if_missing(frappe.new_doc(doctype, as_dict=True))`.
async fn set_defaults(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.is_new() {
        return Ok(());
    }
    let template = defaults::new_doc_template(ctx, &st.metas.parent.clone()).await?;
    for (key, value) in template {
        // `self.get("doctype")` adalah atribut kelas yang selalu terisi.
        if key == "doctype" || value.is_null() {
            continue;
        }
        if st.doc.get(&key).is_none_or(Value::is_null) {
            st.doc.set(key, value);
        }
    }
    Ok(())
}

/// `Document.set_user_and_timestamp()`.
fn set_user_and_timestamp(ctx: &Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.original_modified = st.doc.get("modified").cloned().unwrap_or(Value::Null);
    let now = defaults::now_str(ctx)?;
    st.doc.set("modified", Value::Str(now.clone()));
    st.doc.set("modified_by", Value::from(ctx.user.as_str()));
    if st.is_new() {
        st.doc.set("creation", Value::Str(now));
        st.doc.set("owner", Value::from(ctx.user.as_str()));
    }
    Ok(())
}

/// `docstatus` sebagai int (`DocStatus(value or 0)`).
fn docstatus(st: &DocState) -> i64 {
    num::cint(st.doc.get("docstatus").unwrap_or(&Value::Null))
}

/// `Document.set_docstatus()`: properti `docstatus` menormalkan nilainya ke int.
fn set_docstatus(st: &mut DocState) {
    let d = docstatus(st);
    st.doc.set("docstatus", Value::Int(d));
}

/// `Document.check_docstatus_transition(to_docstatus)`. Hanya transisi ke `save` yang didukung M1.
fn check_docstatus_transition(st: &mut DocState, to: i64) -> FrappeResult<()> {
    shadow::reach(st, "check_docstatus_transition")?;
    let current = docstatus(st);
    let action = match (to, current) {
        (0, 0) => "save",
        (0, 1) => "submit",
        (0, 2) => {
            return Err(FrappeError::new(
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)",
            ));
        }
        (1, 1) => "update_after_submit",
        (1, 2) => "cancel",
        (1, 0) => {
            return Err(FrappeError::new(
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 1 (Submitted) to 0 (Draft)",
            ));
        }
        (2, _) => {
            return Err(FrappeError::new(
                ExcType::ValidationError,
                "Cannot edit cancelled document",
            ));
        }
        _ => {
            return Err(FrappeError::new(
                ExcType::ValidationError,
                "Invalid docstatus",
            ));
        }
    };
    if action != "save" {
        // STUB S-DOC-04: submit, cancel, update_after_submit.
        return Err(FrappeError::not_implemented(format!(
            "transisi docstatus {action}"
        )));
    }
    st.action = Some(action.to_owned());
    Ok(())
}

/// `Document.check_if_latest()` dengan `load_doc_before_save(raise_exception=True)`.
async fn check_if_latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.doc_before_save = None;
    if !st.is_new() {
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        let doctype = st.doc.doctype.clone();
        match load::get_doc(ctx, &doctype, &name, true).await? {
            Some(loaded) => st.doc_before_save = Some(loaded.doc),
            None => return Err(load::not_found(ctx, &doctype, &name)),
        }
    }
    if st.action.is_none() {
        st.action = Some("save".to_owned());
    }
    let Some(previous) = st.doc_before_save.clone() else {
        return check_docstatus_transition(st, 0);
    };
    let previous_modified = match previous.get("modified") {
        Some(v) if pyval::truthy(v) => validate::get_datetime(v)?,
        _ => None,
    };
    let original_modified = if pyval::truthy(&st.original_modified) {
        validate::get_datetime(&st.original_modified)?
    } else {
        None
    };
    if !same_datetime(previous_modified, original_modified) {
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        return Err(ctx.throw(
            ExcType::TimestampMismatchError,
            format!(
                "Error: {name} ({}) has been modified after you have opened it. Please refresh to get the latest document.",
                st.doc.doctype
            ),
        ));
    }
    if !st.meta().issingle() {
        let prev = num::cint(previous.get("docstatus").unwrap_or(&Value::Null));
        check_docstatus_transition(st, prev)?;
    }
    Ok(())
}

/// `a != b` untuk hasil `get_datetime`: naive vs aware tidak pernah sama.
fn same_datetime(a: Option<PyDatetime>, b: Option<PyDatetime>) -> bool {
    match (a, b) {
        (Some(PyDatetime::Aware(x, ox)), Some(PyDatetime::Aware(y, oy))) => {
            x - time::Duration::seconds(i64::from(ox)) == y - time::Duration::seconds(i64::from(oy))
        }
        (a, b) => a == b,
    }
}

/// `assert isinstance(docname, str | int), f"Unexpected value for field {df.fieldname}: {docname}"`
/// (`get_invalid_links`, temuan review DOC-7). `bool` lolos (subkelas `int`).
fn check_link_value_type(fieldname: &str, docname: &Value) -> FrappeResult<()> {
    let shown = match docname {
        Value::Str(_) | Value::Int(_) => return Ok(()),
        Value::Json(Json::Bool(_) | Json::String(_)) => return Ok(()),
        Value::Json(Json::Number(n)) if !n.is_f64() => return Ok(()),
        Value::Float(f) => karat_core::json::py_float_repr(*f),
        Value::Json(j) => match pyval::py_repr_json(j) {
            Some(r) => r,
            None => {
                // STUB S-DOC-04: repr Python string non-ASCII (escape `isprintable`) untuk pesan AssertionError.
                return Err(FrappeError::not_implemented(format!(
                    "pesan AssertionError Link {fieldname} dengan teks non-ASCII"
                )));
            }
        },
        // Nilai tanggal/waktu hanya datang dari DB, tidak pernah dari klien.
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) | Value::Null => pyval::cstr(docname),
    };
    Err(FrappeError::new(
        ExcType::AssertionError,
        format!("Unexpected value for field {fieldname}: {shown}"),
    ))
}

/// `Document._validate_links()` (`get_invalid_links`): nilai Link diganti `name` dari DB (kanonisasi huruf),
/// yang tidak ada -> `LinkValidationError "Could not find {Label}: {value}"`.
async fn validate_links(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.ignore_links || st.action.as_deref() == Some("cancel") {
        return Ok(());
    }
    let meta = st.metas.parent.clone();
    let mut invalid: Vec<String> = Vec::new();
    let mut cancelled: Vec<String> = Vec::new();
    // `meta._link_fields_to_validate` = `get_link_fields() + get_dynamic_link_fields()`: semua Link dulu.
    let is_link_df =
        |df: &&karat_core::MetaRow| df.fieldtype() == "Link" && df.options() != Some("[Select]");
    let link_fields = meta.fields.iter().filter(is_link_df).chain(
        meta.fields
            .iter()
            .filter(|df| df.fieldtype() == "Dynamic Link"),
    );
    for df in link_fields {
        let options = df.options().unwrap_or_default();
        let is_link = df.fieldtype() == "Link";
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let docname = st.doc.get(fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&docname) {
            continue;
        }
        check_link_value_type(fieldname, &docname)?;
        let target = if is_link {
            if options.is_empty() {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("Options not set for link field {fieldname}"),
                ));
            }
            options.to_owned()
        } else {
            match st.doc.get(options).filter(|v| pyval::truthy(v)) {
                Some(v) => pyval::cstr(v),
                None => {
                    return Err(ctx.throw(
                        ExcType::ValidationError,
                        format!("{} must be set first", validate::get_label(&meta, options)),
                    ));
                }
            }
        };
        let link_meta = karat_meta::get_meta(ctx, &target).await?;
        let prefix = format!("{fieldname}.");
        if meta.fields.iter().any(|f| {
            f.get_str("fetch_from")
                .is_some_and(|ff| ff.starts_with(&prefix))
        }) {
            // STUB S-DOC-04: fetch_from (`set_fetch_from_value`).
            return Err(FrappeError::not_implemented(format!(
                "fetch_from dari {}.{fieldname}",
                meta.name
            )));
        }
        if link_meta.is_virtual() {
            // STUB S-DOC-04: Link ke DocType virtual.
            return Err(FrappeError::not_implemented(format!(
                "Link ke DocType virtual {target}"
            )));
        }
        let want_docstatus = meta.is_submittable() && link_meta.is_submittable();
        let text = pyval::cstr(&docname);
        let (found, linked_docstatus) = if link_meta.issingle() {
            (Some(link_meta.name.clone()), 0)
        } else {
            let sql = format!(
                "SELECT `name`{} FROM {} WHERE `name` = ? LIMIT 1",
                if want_docstatus { ", `docstatus`" } else { "" },
                karat_db::quote_ident(&karat_db::table_name(&link_meta.name))
            );
            let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(text.as_str())]).await?;
            match rows.first() {
                Some(r) => (
                    r.get("name").map(pyval::cstr),
                    num::cint(r.get("docstatus").unwrap_or(&Value::Null)),
                ),
                None => (None, 0),
            }
        };
        if !df.truthy("is_virtual") {
            st.doc
                .set(fieldname, found.clone().map_or(Value::Null, Value::Str));
        }
        let label = df.get_str("label").unwrap_or_default();
        let msg = format!("{label}: {text}");
        if found.is_none() {
            invalid.push(msg);
        } else if fieldname != "amended_from" && want_docstatus && linked_docstatus == 2 {
            cancelled.push(msg);
        }
    }
    if !invalid.is_empty() {
        return Err(ctx.throw(
            ExcType::LinkValidationError,
            format!("Could not find {}", invalid.join(", ")),
        ));
    }
    if !cancelled.is_empty() {
        return Err(ctx.throw(
            ExcType::CancelledLinkError,
            format!("Cannot link cancelled document: {}", cancelled.join(", ")),
        ));
    }
    Ok(())
}

/// `Document.run_before_save_methods()` tanpa controller: `reset_seen`, event controller (no-op), lalu
/// `set_title_field`.
async fn run_before_save_methods(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    shadow::reach(st, "set_title_field")?;
    let meta = st.metas.parent.clone();
    if meta.truthy("track_seen") && !meta.issingle() && !st.is_new() {
        // reset_seen: `frappe.db.set_value(doctype, name, "_seen", json.dumps([user]), update_modified=False)`.
        let seen =
            karat_core::json::py_json_dumps(&Json::Array(vec![Json::String(ctx.user.clone())]));
        let sql = format!(
            "UPDATE {} SET `_seen` = ? WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(&meta.name))
        );
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        karat_db::execute(&mut ctx.db, &sql, &[Value::Str(seen), Value::Str(name)]).await?;
    }
    // before_validate, validate, before_save: controller kosong (controller::is_plain).
    if meta.get_str("title_field") == Some("title")
        && let Some(df) = meta.get_field("title")
    {
        let current = st.doc.get("title").cloned().unwrap_or(Value::Null);
        let has_default = df.get_str("default").is_some_and(|d| !d.is_empty());
        if df.options().is_some_and(|o| !o.is_empty())
            || (st.is_new() && !pyval::truthy(&current) && has_default)
        {
            // STUB S-DOC-04: `set_title_field` dengan template `options`/`default`.
            return Err(FrappeError::not_implemented(
                "set_title_field dengan template",
            ));
        }
    }
    Ok(())
}

/// `Document._validate()`.
fn run_validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // `shadow::reach` sebelum setiap langkah yang bisa gagal: key klien yang menutupi method dijawab TypeError di
    // posisi panggilan upstream (DOC-9).
    shadow::reach(st, "_get_missing_mandatory_fields")?;
    validate::validate_mandatory(ctx, st)?;
    shadow::reach(st, "_validate_data_fields")?;
    validate::validate_data_fields(st)?;
    shadow::reach(st, "_validate_selects")?;
    validate::validate_selects(ctx, st)?;
    shadow::reach(st, "_validate_non_negative")?;
    validate::validate_non_negative(ctx, st)?;
    validate::fix_rating_value(st);
    shadow::reach(st, "_validate_code_fields")?;
    validate::validate_code_fields(st)?;
    // _sync_autoname_field: autoname `field:` ditolak lebih dulu oleh naming (S-DOC-03).
    // _extract_images_from_text_editor: `<img src="data:...">` punya tag HTML, ditolak sanitasi D-8.
    shadow::reach(st, "_sanitize_content")?;
    validate::sanitize_content(st)?;
    shadow::reach(st, "_save_passwords")?;
    validate::save_passwords(st)?;
    // validate_workflow: Workflow aktif ditolak guard (S-DOC-08).
    shadow::reach(st, "_validate_length")?;
    validate::validate_length(ctx, st)?;
    if st.is_new() {
        for f in OPTIONAL_FIELDS {
            st.doc.set(f, Value::Null);
        }
    } else {
        shadow::reach(st, "validate_set_only_once")?;
        validate::validate_set_only_once(ctx, st)?;
    }
    Ok(())
}

/// `Document.run_post_save_methods()`: `on_update`/`on_change` (no-op tanpa controller), `clear_cache` (Karat
/// tidak meng-cache dokumen), `notify_update` (STUB S-DOC-09), `update_global_search` (guard), `save_version`.
async fn run_post_save_methods(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    shadow::reach(st, "save_version")?;
    // STUB S-DOC-09: notify_update -> publish_realtime doc_update/list_update setelah commit tidak dikirim.
    version::save_version(ctx, st).await?;
    // run_method("on_change") setelah save_version.
    shadow::reach(st, "on_change")
}

/// `frappe.get_cached_value("User", user, "follow_created_documents")`.
async fn follow_created_documents(ctx: &mut Ctx) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `follow_created_documents` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("follow_created_documents"))
        .is_some_and(pyval::truthy))
}

/// `Document.insert()`.
pub async fn insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let use_ = if st.ignore_permissions && st.meta().name == "Version" {
        Use::InternalInsert
    } else {
        Use::Save
    };
    shadow::reach(st, "insert")?;
    guard::check_save(ctx, &st.metas.parent.clone(), use_).await?;
    st.doc.set("__islocal", Value::Json(Json::Bool(true)));
    shadow::reach(st, "_set_defaults")?;
    set_defaults(ctx, st).await?;
    shadow::reach(st, "set_user_and_timestamp")?;
    set_user_and_timestamp(ctx, st)?;
    shadow::reach(st, "set_docstatus")?;
    set_docstatus(st);
    shadow::reach(st, "has_permission")?;
    check_permission(ctx, st, "create").await?;
    shadow::reach(st, "load_doc_before_save")?;
    check_if_latest(ctx, st).await?;
    shadow::reach(st, "get_invalid_links")?;
    validate_links(ctx, st).await?;
    // run_method("before_insert"): controller kosong.
    // set_new_name memanggil run_method("before_naming") dan run_method("autoname").
    shadow::reach(st, "autoname")?;
    if !st.name_set {
        let meta = st.metas.parent.clone();
        naming::set_new_name(ctx, &mut st.doc, &meta).await?;
        st.name_set = true;
    }
    // set_parent_in_children: tanpa child (S-DOC-07).
    validate_higher_perm_levels(ctx, st)?;
    st.in_insert = true;
    run_before_save_methods(ctx, st).await?;
    run_validate(ctx, st)?;
    set_docstatus(st);
    st.in_insert = false;
    let meta = st.metas.parent.clone();
    if meta.issingle() {
        // STUB S-DOC-07: update_single (tabSingles).
        return Err(FrappeError::not_implemented(format!(
            "simpan Single {}",
            meta.name
        )));
    }
    shadow::reach(st, "db_insert")?;
    db::db_insert(ctx, &mut st.doc, &meta).await?;
    // run_method("after_insert"): controller kosong; hook `flow.triggers.dispatch` dijaga guard.
    st.in_insert = true;
    // relink_mismatched_files: tanpa field Attach (guard).
    run_post_save_methods(ctx, st).await?;
    st.in_insert = false;
    st.doc.fields.shift_remove("__islocal");
    st.doc.fields.shift_remove("__unsaved");
    if follow_created_documents(ctx).await? {
        // STUB S-DOC-04: `_follow_document` (Document Follow) untuk user dengan follow_created_documents.
        return Err(FrappeError::not_implemented("follow_created_documents"));
    }
    Ok(())
}

/// `Document.save()` / `_save()`.
pub async fn save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.ignore_version = false;
    shadow::reach(st, "_save")?;
    let has_name = st.doc.get("name").is_some_and(pyval::truthy);
    if st.is_new() || !has_name {
        return insert(ctx, st).await;
    }
    guard::check_save(ctx, &st.metas.parent.clone(), Use::Save).await?;
    // check_if_locked: Karat tidak punya lock antrean dokumen (submit di background, M5).
    shadow::reach(st, "_set_defaults")?;
    set_defaults(ctx, st).await?;
    // _restore_masked_fields_from_db: lihat validate_higher_perm_levels.
    shadow::reach(st, "has_permission")?;
    check_permission(ctx, st, "write").await?;
    shadow::reach(st, "set_user_and_timestamp")?;
    set_user_and_timestamp(ctx, st)?;
    shadow::reach(st, "set_docstatus")?;
    set_docstatus(st);
    shadow::reach(st, "load_doc_before_save")?;
    check_if_latest(ctx, st).await?;
    // set_parent_in_children, set_name_in_children: tanpa child.
    validate_higher_perm_levels(ctx, st)?;
    shadow::reach(st, "get_invalid_links")?;
    validate_links(ctx, st).await?;
    run_before_save_methods(ctx, st).await?;
    if st.action.as_deref() != Some("cancel") {
        run_validate(ctx, st)?;
    }
    set_docstatus(st);
    let meta = st.metas.parent.clone();
    if meta.issingle() {
        // STUB S-DOC-07: update_single (tabSingles).
        return Err(FrappeError::not_implemented(format!(
            "simpan Single {}",
            meta.name
        )));
    }
    shadow::reach(st, "db_update")?;
    db::db_update(ctx, &st.doc, &meta).await?;
    // update_children: tanpa child. reset_computed_child_tables: tanpa child virtual.
    run_post_save_methods(ctx, st).await?;
    st.doc.fields.shift_remove("__unsaved");
    Ok(())
}
