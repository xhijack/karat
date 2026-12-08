//! Orkestrasi `Document.insert` dan `Document.save` (`_save`) untuk action `Save` (FR-DOC-1, FR-DOC-6, FR-DOC-9).
//! Urutan langkah mengikuti `model/document.py` baris demi baris; langkah yang no-op tanpa controller tetap disebut
//! supaya M3 tinggal mengisi.
//!
//! Dipecah dari `save.rs` di tahap S1 M3 tanpa perubahan perilaku. Langkah milik modul lain dipanggil lewat
//! modulnya ([`links`], [`perm_write`], [`validate::run_validate`], [`naming`], [`version`], [`db`]); titik yang
//! diisi tahap M3 lain ditandai `// M3 <tahap>: <fungsi>` (daftar di `docs/m3/interfaces.md` bagian 10). File ini
//! milik S6 sejak gelombang 2.

use crate::controller::Use;
use crate::flags::Action;
use crate::shadow;
use crate::validate::{self, PyDatetime};
use crate::{DocState, db, defaults, guard, links, load, naming, num, perm_write, pyval, version};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// `doc.check_permission(ptype)` (`Document.check_permission`): dilewati bila `flags.ignore_permissions`; selain
/// itu `permissions.py:has_permission` nyata (`karat_perm::check_permission`, pesan dan flag upstream).
pub async fn check_permission(ctx: &mut Ctx, st: &DocState, ptype: &str) -> FrappeResult<()> {
    if st.flags.ignore_permissions {
        return Ok(());
    }
    karat_perm::check_permission(ctx, &st.doc, ptype).await
}

/// `Document._set_defaults()`: dokumen baru -> `update_if_missing(frappe.new_doc(doctype, as_dict=True))`.
async fn set_defaults(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.is_new() {
        return Ok(());
    }
    // M3 S9: defaults::new_doc_template (default `:DocType`, default user list, cache M3-D14).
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
    // M3 S8: child::set_children_defaults (template child `parent_doc`/`parentfield`).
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
    // M3 S6: timestamp dan docstatus baris child (lifecycle.md 2.12, `keep_user_and_timestamp`).
    Ok(())
}

/// `docstatus` sebagai int (`DocStatus(value or 0)`).
fn docstatus(st: &DocState) -> i64 {
    // M3 S6: docstatus::docstatus_from_value (semantik `int()` Python, M3-D6).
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
        (0, 0) => Action::Save,
        (0, 1) => Action::Submit,
        (0, 2) => {
            return Err(FrappeError::new(
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)",
            ));
        }
        (1, 1) => Action::UpdateAfterSubmit,
        (1, 2) => Action::Cancel,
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
    if action != Action::Save {
        // M3 S6: submit/cancel/update_after_submit, izin transisi ganda (M3 S9:
        // perm_write::check_transition_permission), cancel memanggil M3 S12: backlinks::check_no_back_links_exist
        // setelah on_cancel.
        // STUB S-DOC-04: submit, cancel, update_after_submit.
        return Err(FrappeError::not_implemented(format!(
            "transisi docstatus {}",
            action.as_str()
        )));
    }
    st.action = Some(action);
    Ok(())
}

/// `Document.check_if_latest()` dengan `load_doc_before_save(raise_exception=True)`.
async fn check_if_latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.doc_before_save = None;
    if !st.is_new() {
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        let doctype = st.doc.doctype.clone();
        // M3 S8: load::get_doc memuat child `ORDER BY idx` dan `FOR UPDATE` per Table.
        match load::get_doc(ctx, &doctype, &name, true).await? {
            Some(loaded) => st.doc_before_save = Some(loaded.doc),
            None => return Err(load::not_found(ctx, &doctype, &name)),
        }
    }
    if st.action.is_none() {
        st.action = Some(Action::Save);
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
    // M3 S6: dispatch::run_method per action (lifecycle.md 2.5), `flags.ignore_validate`.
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

/// `Document.run_post_save_methods()`: `on_update`/`on_change` (no-op tanpa controller), `clear_cache` (Karat
/// tidak meng-cache dokumen), `notify_update` (STUB S-DOC-09), `update_global_search` (guard), `save_version`.
async fn run_post_save_methods(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    shadow::reach(st, "save_version")?;
    // M3 S6: notify_update diantrekan `ctx.db.after_commit(AfterCommit::Realtime(..))` (pengiriman M4).
    // STUB S-DOC-09: notify_update -> publish_realtime doc_update/list_update setelah commit tidak dikirim.
    // M3 S11: version::save_version (diff child, amend, judul Link).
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
    let use_ = if st.flags.ignore_permissions && st.meta().name == "Version" {
        Use::InternalInsert
    } else {
        Use::Save
    };
    shadow::reach(st, "insert")?;
    // M3 S6: guard memakai cache/`karat_db::detached` sebelum penamaan (M3-D5).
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
    links::validate_links(ctx, st).await?;
    // run_method("before_insert"): controller kosong.
    // set_new_name memanggil run_method("before_naming") dan run_method("autoname").
    // M3 S6: dispatch::run_method(BeforeInsert), lalu BeforeNaming/Autoname sebelum naming.
    shadow::reach(st, "autoname")?;
    if !st.flags.name_set {
        let meta = st.metas.parent.clone();
        // M3 S7: naming::set_new_name (seri, autoincrement, UUID, DNR, `format:`, amend).
        naming::set_new_name(ctx, &mut st.doc, &meta).await?;
        st.flags.name_set = true;
    }
    // set_parent_in_children: tanpa child (S-DOC-07).
    // M3 S8: child::set_parent_in_children.
    // M3 S9: perm_write::validate_higher_perm_levels.
    perm_write::validate_higher_perm_levels(ctx, st).await?;
    st.flags.in_insert = true;
    run_before_save_methods(ctx, st).await?;
    // M3 S10: validate::run_validate (induk lalu tiap child).
    validate::run_validate(ctx, st).await?;
    set_docstatus(st);
    st.flags.in_insert = false;
    let meta = st.metas.parent.clone();
    if meta.issingle() {
        // M3 S6: single::update_single.
        // STUB S-DOC-07: update_single (tabSingles).
        return Err(FrappeError::not_implemented(format!(
            "simpan Single {}",
            meta.name
        )));
    }
    shadow::reach(st, "db_insert")?;
    // M3 S7: db::db_insert (DuplicateEntryError/UniqueValidationError, M3-D9); M3 S8: db_insert tiap baris child.
    db::db_insert(ctx, &mut st.doc, &meta).await?;
    // run_method("after_insert"): controller kosong; hook `flow.triggers.dispatch` dijaga guard.
    st.flags.in_insert = true;
    // relink_mismatched_files: tanpa field Attach (guard).
    run_post_save_methods(ctx, st).await?;
    st.flags.in_insert = false;
    st.doc.fields.shift_remove("__islocal");
    st.doc.fields.shift_remove("__unsaved");
    if follow_created_documents(ctx).await? {
        // M3 S6: S-DOC-19 menggantikan baris ini.
        // STUB S-DOC-04: `_follow_document` (Document Follow) untuk user dengan follow_created_documents.
        return Err(FrappeError::not_implemented("follow_created_documents"));
    }
    Ok(())
}

/// `Document.save()` / `_save()`.
pub async fn save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.flags.ignore_version = false;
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
    // M3 S9: perm_write::restore_masked_fields_from_db.
    shadow::reach(st, "has_permission")?;
    check_permission(ctx, st, "write").await?;
    shadow::reach(st, "set_user_and_timestamp")?;
    set_user_and_timestamp(ctx, st)?;
    shadow::reach(st, "set_docstatus")?;
    set_docstatus(st);
    shadow::reach(st, "load_doc_before_save")?;
    check_if_latest(ctx, st).await?;
    // set_parent_in_children, set_name_in_children: tanpa child.
    // M3 S8: child::set_parent_in_children, child::set_name_in_children.
    // M3 S9: perm_write::validate_higher_perm_levels.
    perm_write::validate_higher_perm_levels(ctx, st).await?;
    shadow::reach(st, "get_invalid_links")?;
    links::validate_links(ctx, st).await?;
    run_before_save_methods(ctx, st).await?;
    if st.action != Some(Action::Cancel) {
        // M3 S10: validate::run_validate.
        validate::run_validate(ctx, st).await?;
    }
    // M3 S10: validate::validate_update_after_submit bila action UpdateAfterSubmit (dipanggil S6).
    set_docstatus(st);
    let meta = st.metas.parent.clone();
    if meta.issingle() {
        // M3 S6: single::update_single.
        // STUB S-DOC-07: update_single (tabSingles).
        return Err(FrappeError::not_implemented(format!(
            "simpan Single {}",
            meta.name
        )));
    }
    shadow::reach(st, "db_update")?;
    // M3 S7: db::db_update (Value Too Long, M3-D9).
    db::db_update(ctx, &st.doc, &meta).await?;
    // update_children: tanpa child. reset_computed_child_tables: tanpa child virtual.
    // M3 S8: child::update_children (DEV-25).
    run_post_save_methods(ctx, st).await?;
    st.doc.fields.shift_remove("__unsaved");
    Ok(())
}
