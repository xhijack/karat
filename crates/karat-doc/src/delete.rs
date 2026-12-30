//! Delete documents (the delete part of FR-DOC-1, FR-DOC-11; docs/m3/delete.md 2.2, 2.6–2.11, 2.13): port of
//! `frappe/model/delete_doc.py:delete_doc`, `add_to_deleted_document`, `delete_from_table`, `update_flags`,
//! `check_permission_and_not_submitted`, `delete_dynamic_links`, `delete_references`, `clear_references`,
//! `clear_timeline_references`, `insert_feed`, `frappe/utils/password.py:delete_all_passwords_for`,
//! `frappe/utils/global_search.py:delete_for_document`, `frappe/desk/doctype/tag/tag.py:delete_tags_for_document`,
//! and `frappe/desk/reportview.py:delete_bulk`.
//!
//! Order per name (delete.md 2.2): meta (`is_virtual_doctype` = `get_meta`), `exists`, lock `FOR UPDATE NOWAIT`,
//! `get_doc`, `delete` permission (skipped for Administrator) and rejection of submitted documents, Karat's guard
//! ([`crate::dispatch::check_guard`], before any effect), `on_trash` + `on_change` (`flags.in_delete`), static,
//! then dynamic link checks ([`backlinks`], the "You can disable" variant), series revert, DELETE of parent and
//! children (Single: `tabSingles`), `after_delete`, attachments (`remove_all`, [`crate::file::attach::remove_all`],
//! S10), job `delete_dynamic_links` through the `enqueue_after_commit` queue (M5 S10, M5-D9 a: run by a worker
//! after the commit), DELETE from `__Auth`/`__global_search`/`tabTag Link`, Deleted Document (`db_insert` only),
//! `notify_update`, `Deleted` Comment feed (internal insert through the narrow Comment controller, skipped for
//! `no_feed_on_delete`).
//!
//! `for_reload` (M6 S7a, the file importer `modules/import_file.py:delete_old_doc`) skips permissions, `on_trash`,
//! link checks, the job `delete_dynamic_links`, and Deleted Document.
//!
//! DocType `DocType` ([`delete_doctype`]; M6 S9, FR-DESK-10) has its own branch upstream: no lock, document events,
//! link checks, or attachments, and no `DROP TABLE`. A standard DocType is rejected except with `developer_mode`, a
//! patch, or `force`.
//!
//! Not ported (D-4): virtual DocTypes (S-DOC-12) and `delete_controllers` (S-DOC-23).

use crate::backlinks::{self, LinkMethod};
use crate::controller::{self, Event, Use};
use crate::dispatch::run_method;
use crate::serialize::{AsDict, as_dict};
use crate::virtuals::VirtualDeleteFn;
use crate::{DocState, Metas, db, lifecycle, load, naming, pyval};
use indexmap::IndexMap;
use karat_core::jobs::EnqueueRequest;
use karat_core::messages::MsgPrint;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// The arguments of `frappe.delete_doc(...)` that Karat uses. [`Default`] equals the upstream defaults: all `False`
/// except `ignore_missing=True`; the HTTP entry points (`frappe.client.delete`, REST v1/v2) use
/// `ignore_missing: false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteOpts {
    /// Skip the link checks (`check_if_doc_is_linked`, `..._dynamically_linked`).
    pub force: bool,
    /// Child DocTypes whose rows are not DELETEd.
    pub ignore_doctypes: Vec<String>,
    /// `doc.flags.ignore_permissions` (the `delete` permission check is skipped).
    pub ignore_permissions: bool,
    /// Skip `on_trash` and `on_change`.
    pub ignore_on_trash: bool,
    /// A document that does not exist: `Ok(Deleted::Missing)` instead of `DoesNotExistError`.
    pub ignore_missing: bool,
    /// Without a Deleted Document.
    pub delete_permanently: bool,
    /// The document will be written again from the app file (`for_reload`); also sets `delete_permanently`.
    pub for_reload: bool,
}

impl Default for DeleteOpts {
    fn default() -> Self {
        Self {
            force: false,
            ignore_doctypes: Vec::new(),
            ignore_permissions: false,
            ignore_on_trash: false,
            ignore_missing: true,
            delete_permanently: false,
            for_reload: false,
        }
    }
}

/// Result of `delete_doc`: `Missing` = upstream `return False` (the document does not exist, `ignore_missing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    Missing,
    Done,
}

/// The `frappe.throw` message when the `NOWAIT` lock fails (delete_doc.py 170–176).
pub const LOCKED_MESSAGE: &str = "This document can not be deleted right now as it's being modified by another user. Please try again after some time.";

/// Path job `delete_dynamic_links` (`frappe.enqueue(...)`).
pub const DELETE_DYNAMIC_LINKS: &str = "frappe.model.delete_doc.delete_dynamic_links";

/// `frappe.delete_doc(doctype, name, ...)`. A `name` list is processed in order (upstream `names`); a name that
/// does not exist with `ignore_missing` stops the loop with `Missing`, like `return False`. DEV-46: a name that is
/// not [`naming::name_comparable`] is treated as not existing before `exists` (without a query).
///
/// One call = one level of [`karat_core::ctx::MAX_NESTED`]: a File attached to a File is deleted in a chain
/// (`file/attach.rs:remove_all`).
pub async fn delete_doc(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<Deleted> {
    ctx.enter_nested()?;
    let out = delete_names(ctx, doctype, name, opts).await;
    ctx.leave_nested();
    out
}

/// `delete_doc` of a virtual DocType: permission, then `controller.delete()`. Boxed: its state must not make the future
/// of [`delete_names`] larger, which recurses.
fn delete_virtual<'a>(
    ctx: &'a mut Ctx,
    doctype: &'a str,
    name: &'a Value,
    ignore_permissions: bool,
    delete: VirtualDeleteFn,
) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async move {
        let Some(loaded) = load::get_doc_by(ctx, doctype, name, false).await? else {
            return Err(FrappeError::new(ExcType::DoesNotExistError, ""));
        };
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        st.flags.ignore_permissions = ignore_permissions;
        check_permission_and_not_submitted(ctx, &st).await?;
        delete(ctx, &st.doc).await
    })
}

async fn delete_names(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<Deleted> {
    // `is_virtual_doctype(doctype)` = `getattr(frappe.get_meta(doctype), "is_virtual", False)`: a DocType that does
    // not exist raises `DoesNotExistError` "DocType <dt> not found" here.
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let virtual_delete = if meta.is_virtual() {
        let Some(list) = crate::virtuals::registry().get_list(&meta.name) else {
            // STUB S-DOC-12: virtual DocType (`controller.delete()` or "must implement its own delete() method").
            return Err(FrappeError::not_implemented(format!(
                "deleting {doctype} (virtual DocType)"
            )));
        };
        Some(list.delete)
    } else {
        None
    };
    // `names = name` (str/int wrapped in a list); `for name in names or []`: `None` deletes nothing.
    let names: Vec<Value> = match name {
        Value::Json(Json::Array(items)) => items.iter().map(pyval::from_json).collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    };
    for name in &names {
        if let Some(delete) = virtual_delete {
            delete_virtual(ctx, doctype, name, opts.ignore_permissions, delete).await?;
            continue;
        }
        if !naming::name_comparable(&meta, name) {
            // DEV-46 (U5 K1): a name that is not a `str` on a DocType with a text `name` = a document that does not
            // exist, without a query (the upstream branch `if not frappe.db.exists(doctype, name)`). Upstream binds the
            // number, so MariaDB compares `name` numerically and deletes in bulk ([`naming::name_comparable`]).
            tracing::warn!(
                doctype,
                name = ?name,
                "DEV-46: a name that is not a str on a DocType with a text name is treated as a missing document"
            );
            if !opts.ignore_missing {
                return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype(doctype));
            }
            return Ok(Deleted::Missing);
        }
        if delete_one(ctx, doctype, name, opts).await? == Deleted::Missing {
            return Ok(Deleted::Missing);
        }
    }
    Ok(Deleted::Done)
}

/// Python's `dt == dn` (`frappe.db.exists`, the Single path of `get_value`, `delete_from_table`): only a `str` can
/// equal the DocType name.
fn name_is_doctype(doctype: &str, name: &Value) -> bool {
    matches!(name, Value::Str(s) if s == doctype)
}

/// MariaDB server error number.
fn server_errno(e: &karat_db::DbError) -> Option<u16> {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| m.number()),
        _ => None,
    }
}

/// MariaDB 1146 (`ER_NO_SUCH_TABLE`): `frappe.db.is_table_missing`.
fn is_table_missing(e: &karat_db::DbError) -> bool {
    server_errno(e) == Some(1146)
}

/// MariaDB 1054 (`ER_BAD_FIELD_ERROR`): `frappe.db.is_missing_column`.
fn is_missing_column(e: &karat_db::DbError) -> bool {
    server_errno(e) == Some(1054)
}

/// `frappe.db.exists(doctype, name)` (database.py 1314–1347): `dt == dn` always exists (without a query), otherwise
/// `SELECT name ... LIMIT 1` with `ignore=True` (no table = does not exist).
async fn exists(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<bool> {
    if doctype != "DocType" && name_is_doctype(doctype, name) {
        return Ok(true);
    }
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name`=? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    match karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await {
        Ok(rows) => Ok(!rows.is_empty()),
        Err(e) if is_table_missing(&e) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// `frappe.db.get_value(doctype, name, for_update=True, wait=False)`: `FOR UPDATE NOWAIT`; a failed lock
/// (`QueryTimeoutError`/`QueryDeadlockError`) becomes `frappe.throw(LOCKED_MESSAGE, exc=type(error))`. When
/// `name == doctype`, upstream reads `tabSingles` without a lock (`get_values_from_single`); that read has no
/// effect and is skipped.
async fn lock_nowait(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
    if name_is_doctype(doctype, name) {
        return Ok(());
    }
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name`=? ORDER BY `creation` DESC LIMIT 1 FOR UPDATE NOWAIT",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    if let Err(e) = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await {
        let e: FrappeError = e.into();
        if matches!(
            e.exc,
            ExcType::QueryTimeoutError | ExcType::QueryDeadlockError
        ) {
            return Err(ctx.throw(e.exc, LOCKED_MESSAGE));
        }
        return Err(e);
    }
    Ok(())
}

/// msgprint text for a submitted document (delete_doc.py 314–323).
pub fn submitted_message(doctype: &str, name: &str) -> String {
    format!(
        "{doctype} {name}: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."
    )
}

/// `check_permission_and_not_submitted(doc)`. A standard DocType is rejected for all users except Administrator,
/// regardless of the `delete` permission (306-312).
async fn check_permission_and_not_submitted(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !st.flags.ignore_permissions && ctx.user != "Administrator" {
        if st.doc.doctype == "DocType" && !st.doc.get("custom").is_some_and(pyval::truthy) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Only the Administrator can delete a standard DocType.",
            ));
        }
        lifecycle::check_permission(ctx, st, "delete").await?;
    }
    let docstatus = st
        .doc
        .get("docstatus")
        .map(crate::docstatus::docstatus_from_value)
        .transpose()?
        .unwrap_or(0);
    if st.meta().is_submittable() && docstatus == 1 {
        let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
        ctx.msgprint(
            MsgPrint::new(submitted_message(&st.doc.doctype, &name))
                .raise(ExcType::ValidationError)
                .indicator("red"),
        )?;
    }
    Ok(())
}

/// Static, then dynamic link checks for Delete, with the `LinkExistsError` variant "You can disable this {dt}
/// instead of deleting it." for DocTypes with an `enabled`/`disabled` field (the first message stays in
/// `message_log`).
async fn check_links(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let res = match backlinks::check_if_doc_is_linked(ctx, st, LinkMethod::Delete).await {
        Ok(()) => backlinks::check_if_doc_is_dynamically_linked(ctx, st, LinkMethod::Delete).await,
        Err(e) => Err(e),
    };
    match res {
        Err(e) if e.exc == ExcType::LinkExistsError => {
            let meta = st.metas.parent.clone();
            if meta.has_field("enabled") || meta.has_field("disabled") {
                return Err(ctx.throw(
                    ExcType::LinkExistsError,
                    format!(
                        "You can disable this {} instead of deleting it.",
                        st.doc.doctype
                    ),
                ));
            }
            Err(e)
        }
        other => other,
    }
}

/// Unique child DocTypes (field order) whose rows are deleted too: non-computed Table fields whose meta is not
/// virtual, minus `ignore_doctypes`.
async fn child_doctypes(
    ctx: &mut Ctx,
    st: &DocState,
    ignore_doctypes: &[String],
) -> FrappeResult<Vec<String>> {
    let meta = st.metas.parent.clone();
    let mut out: Vec<String> = Vec::new();
    for df in meta.table_fields(false) {
        let Some(child) = df.options().filter(|o| !o.is_empty()) else {
            continue;
        };
        let child_meta = karat_meta::get_meta(ctx, child).await?;
        if child_meta.is_virtual()
            || ignore_doctypes.iter().any(|d| d == child)
            || out.iter().any(|d| d == child)
        {
            continue;
        }
        out.push(child.to_owned());
    }
    Ok(out)
}

/// `delete_from_table(doctype, name, ignore_doctypes, doc)`.
async fn delete_from_table(
    ctx: &mut Ctx,
    st: &DocState,
    doctype: &str,
    name: &Value,
    ignore_doctypes: &[String],
) -> FrappeResult<()> {
    if doctype != "DocType" && name_is_doctype(doctype, name) {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabSingles` WHERE `doctype`=?",
            std::slice::from_ref(name),
        )
        .await?;
        // `doc.clear_cache()` (`model/document.py:clear_document_cache`): `value_cache.pop` now, Redis after
        // commit and rollback (L5-02); Karat: the Single L1 of this process now, all processes after the transaction.
        karat_db::singles::invalidate(&ctx.site, doctype);
        crate::single::invalidate_after_tx(ctx, doctype);
    } else {
        let sql = format!(
            "DELETE FROM {} WHERE `name`=?",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        karat_db::execute(&mut ctx.db, &sql, std::slice::from_ref(name)).await?;
    }
    for child in child_doctypes(ctx, st, ignore_doctypes).await? {
        let sql = format!(
            "DELETE FROM {} WHERE `parenttype`=? AND `parent`=?",
            karat_db::quote_ident(&karat_db::table_name(&child))
        );
        karat_db::execute(&mut ctx.db, &sql, &[Value::from(doctype), name.clone()]).await?;
    }
    Ok(())
}

/// Errors that [`delete_where`] swallows: `delete_all_passwords_for` swallows a missing column
/// (`frappe.db.is_missing_column`), `delete_tags_for_document` skips a table that does not exist
/// (`frappe.db.table_exists("Tag Link")`), `delete_for_document` swallows nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Swallow {
    Nothing,
    MissingColumn,
    MissingTable,
}

/// `frappe.db.delete(<table>, {a: x, b: y})`.
async fn delete_where(
    ctx: &mut Ctx,
    table: &str,
    cols: [&str; 2],
    params: [Value; 2],
    swallow: Swallow,
) -> FrappeResult<()> {
    let sql = format!(
        "DELETE FROM {} WHERE {}=? AND {}=?",
        karat_db::quote_ident(table),
        karat_db::quote_ident(cols[0]),
        karat_db::quote_ident(cols[1])
    );
    match karat_db::execute(&mut ctx.db, &sql, &params).await {
        Ok(_) => Ok(()),
        Err(e) if swallow == Swallow::MissingColumn && is_missing_column(&e) => Ok(()),
        Err(e) if swallow == Swallow::MissingTable && is_table_missing(&e) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// `add_to_deleted_document(doc)`: `frappe.get_doc(doctype="Deleted Document", deleted_doctype, deleted_name,
/// data=doc.as_json(), owner=session.user).db_insert()` (no lifecycle; hash name, `creation`/`modified`/
/// `modified_by` filled by `db_insert`).
///
/// Not written while installing frappe (`frappe.flags.in_install != "frappe"`, 254).
pub(crate) async fn add_to_deleted_document(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.doc.doctype == "Deleted Document" || crate::dispatch::installing_frappe(&ctx.flags) {
        return Ok(());
    }
    let mut data = as_dict(&st.doc, &st.metas, AsDict::default())?;
    if ctx.flags.in_migrate || ctx.flags.in_install.is_some() {
        with_table_columns(&mut data, &st.doc, &st.metas)?;
    }
    let data = karat_core::json::as_json(&Json::Object(data));
    let mut values = IndexMap::new();
    values.insert(
        "deleted_doctype".to_owned(),
        Value::from(st.doc.doctype.as_str()),
    );
    values.insert(
        "deleted_name".to_owned(),
        st.doc.get("name").cloned().unwrap_or(Value::Null),
    );
    values.insert("data".to_owned(), Value::Str(data));
    values.insert("owner".to_owned(), Value::from(ctx.user.as_str()));
    let mut deleted = DocState::from_values(ctx, "Deleted Document", values).await?;
    let meta = deleted.metas.parent.clone();
    // `db_insert` -> `set_new_name(doc)`: `before_naming`, then `autoname` (without a Document Naming Rule for
    // Deleted Document), then hash (`naming::set_new_name` in `db_insert`).
    run_method(ctx, &mut deleted, Event::BeforeNaming).await?;
    run_method(ctx, &mut deleted, Event::Autoname).await?;
    db::db_insert(ctx, &mut deleted.doc, &meta).await
}

/// `model/meta.py:Meta._valid_fields` (279-281): during install and migrate, the fields of a special doctype
/// (DocType and its children) are all columns of its table, including `_comments`, `_assign`, and old columns that
/// are not a DocField. The `data` that [`as_dict`] returns holds only DocFields. The key order does not matter:
/// `as_json` sorts the keys.
///
/// `db_insert` and `db_update` do not need this: those columns are NULL or default in a new row, and for a row
/// loaded from the DB Frappe writes the same value back. Child rows in Version use it during migrate
/// (`version.rs:child_row`).
pub(crate) fn with_table_columns(
    data: &mut Map<String, Json>,
    doc: &Document,
    metas: &Metas,
) -> FrappeResult<()> {
    let meta = metas.meta_of(&doc.doctype)?;
    let Some(columns) = meta.table_columns.as_ref().filter(|_| meta.is_special()) else {
        return Ok(());
    };
    for field in meta.valid_fields() {
        if !columns.contains(&field) {
            data.remove(&field);
        }
    }
    for column in columns.iter() {
        if !data.contains_key(column) {
            let value = doc.get(column).map_or(Json::Null, Value::to_json);
            data.insert(column.clone(), value);
        }
    }
    for (fieldname, children) in &doc.children {
        let Some(Json::Array(rows)) = data.get_mut(fieldname) else {
            continue;
        };
        for (row, child) in rows.iter_mut().zip(children) {
            if let Json::Object(row) = row {
                with_table_columns(row, child, metas)?;
            }
        }
    }
    Ok(())
}

/// `insert_feed(doc)`: a `Deleted` Comment through `insert(ignore_permissions=True)` (narrow Comment controller,
/// `Use::InternalInsert`), unless the controller class has `no_feed_on_delete`. `full_name=get_fullname(doc.owner)`
/// is not a Comment column (`db_insert` drops it), so it is not read. There is no feed while an app is installed or
/// uninstalled, or during an import (596-601).
async fn insert_feed(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let flags = &ctx.flags;
    if flags.in_install.is_some()
        || flags.in_uninstall
        || flags.in_import
        || controller::no_feed_on_delete(&st.doc.doctype)?
    {
        return Ok(());
    }
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let mut values = IndexMap::new();
    values.insert("comment_type".to_owned(), Value::from("Deleted"));
    values.insert(
        "reference_doctype".to_owned(),
        Value::from(st.doc.doctype.as_str()),
    );
    values.insert(
        "subject".to_owned(),
        Value::Str(format!("{} {name}", st.doc.doctype)),
    );
    let mut feed = DocState::from_values(ctx, "Comment", values).await?;
    feed.flags.ignore_permissions = true;
    feed.flags.internal_use = Some(Use::InternalInsert);
    lifecycle::insert(ctx, &mut feed).await
}

/// The DocType branch of `delete_doc` (delete_doc.py 121-165) up to its cache; `None` = the document does not
/// exist.
///
/// Through Desk: reject a standard DocType, permissions, then the table Custom Fields that use this DocType, and
/// `__global_search`. `for_reload` runs only `before_reload`. There are no document events, so S-DOC-08
/// configuration on DocType is not involved.
async fn delete_doctype(
    ctx: &mut Ctx,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<Option<DocState>> {
    let Some(loaded) = load::get_doc_by(ctx, "DocType", name, false).await? else {
        return Ok(None);
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let mut custom_field_parents = Vec::new();
    if opts.for_reload {
        crate::doctype::before_reload(ctx, &st).await?;
    } else {
        let custom = st.doc.get("custom").is_some_and(pyval::truthy);
        let developer_mode = ctx.site.config.truthy("developer_mode");
        if !(custom || developer_mode || ctx.flags.in_patch || opts.force) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Standard DocType can not be deleted.",
            ));
        }
        st.flags.ignore_permissions |= opts.ignore_permissions;
        check_permission_and_not_submitted(ctx, &st).await?;
        let f = &ctx.flags;
        if developer_mode && !custom && !(f.in_migrate || f.in_install.is_some() || f.in_uninstall)
        {
            // STUB S-DOC-23: `delete_controllers` (removes the DocType folder from the app source).
            return Err(FrappeError::not_implemented(format!(
                "deleting standard DocType {} (developer_mode)",
                pyval::cstr(name)
            )));
        }
        custom_field_parents = delete_custom_table_fields(ctx, name).await?;
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `__global_search` WHERE `doctype`=?",
            std::slice::from_ref(name),
        )
        .await?;
    }
    delete_doctype_rows(ctx, name, &opts.ignore_doctypes).await?;
    custom_field_parents.insert(0, pyval::cstr(name));
    for doctype in &custom_field_parents {
        crate::custom::clear_cache_for(ctx, Some(doctype)).await?;
    }
    Ok(Some(st))
}

/// `Table`/`Table MultiSelect` Custom Fields that use DocType `name` are dropped; the result is their parent
/// DocTypes (`dt`).
async fn delete_custom_table_fields(ctx: &mut Ctx, name: &Value) -> FrappeResult<Vec<String>> {
    const WHERE: &str = "WHERE `options`=? AND `fieldtype` IN ('Table', 'Table MultiSelect')";
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT DISTINCT `dt` FROM `tabCustom Field` {WHERE}"),
        std::slice::from_ref(name),
    )
    .await?;
    karat_db::execute(
        &mut ctx.db,
        &format!("DELETE FROM `tabCustom Field` {WHERE}"),
        std::slice::from_ref(name),
    )
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("dt").map(pyval::cstr))
        .collect())
}

/// `delete_from_table("DocType", name, ignore_doctypes, None)`: children from the `tabDocField` rows of DocType
/// `DocType`, not from meta.
async fn delete_doctype_rows(
    ctx: &mut Ctx,
    name: &Value,
    ignore_doctypes: &[String],
) -> FrappeResult<()> {
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabDocType` WHERE `name`=?",
        std::slice::from_ref(name),
    )
    .await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT DISTINCT `options` FROM `tabDocField` WHERE `fieldtype` IN ('Table', 'Table MultiSelect') \
         AND `parent` = 'DocType'",
        &[],
    )
    .await?;
    for row in rows {
        let Some(child) = row.get("options").and_then(pyval::as_str) else {
            continue;
        };
        if ignore_doctypes.iter().any(|d| d == child) {
            continue;
        }
        let sql = format!(
            "DELETE FROM {} WHERE `parenttype`='DocType' AND `parent`=?",
            karat_db::quote_ident(&karat_db::table_name(child))
        );
        karat_db::execute(&mut ctx.db, &sql, std::slice::from_ref(name)).await?;
    }
    Ok(())
}

/// `delete_all_passwords_for(doctype, name)`, `delete_for_document(doc)`, and `delete_tags_for_document(doc)`
/// (delete_doc.py 227-234), the path of all DocTypes.
async fn delete_side_tables(
    ctx: &mut Ctx,
    st: &DocState,
    doctype: &str,
    name: &Value,
) -> FrappeResult<()> {
    delete_where(
        ctx,
        "__Auth",
        ["doctype", "name"],
        [Value::from(doctype), name.clone()],
        Swallow::MissingColumn,
    )
    .await?;
    // `doc.clear_cache()`: Karat does not cache documents; Single is dropped in delete_from_table.
    if let Some(c) = crate::controller::controller_of(st.meta()) {
        c.clear_cache(ctx).await?;
    }
    let doc_name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doc_doctype = Value::from(st.doc.doctype.as_str());
    delete_where(
        ctx,
        "__global_search",
        ["doctype", "name"],
        [doc_doctype.clone(), doc_name.clone()],
        Swallow::Nothing,
    )
    .await?;
    delete_where(
        ctx,
        "tabTag Link",
        ["document_type", "document_name"],
        [doc_doctype, doc_name],
        Swallow::MissingTable,
    )
    .await
}

/// One name of `delete_doc` (normal DocTypes and Single).
async fn delete_one(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<Deleted> {
    if !exists(ctx, doctype, name).await? {
        if !opts.ignore_missing {
            // `raise frappe.DoesNotExistError(doctype=doctype)`: without a message.
            return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype(doctype));
        }
        return Ok(Deleted::Missing);
    }
    if doctype == "DocType" {
        let Some(st) = delete_doctype(ctx, name, opts).await? else {
            return Err(load::not_found(ctx, doctype, &pyval::cstr(name)));
        };
        finish_delete(ctx, &st, doctype, name, opts).await?;
        return Ok(Deleted::Done);
    }
    lock_nowait(ctx, doctype, name).await?;
    let Some(loaded) = load::get_doc_by(ctx, doctype, name, false).await? else {
        return Err(load::not_found(ctx, doctype, &pyval::cstr(name)));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    if !opts.for_reload {
        // update_flags.
        if opts.ignore_permissions {
            st.flags.ignore_permissions = true;
        }
        check_permission_and_not_submitted(ctx, &st).await?;
        // Karat's guard before the first effect (`on_trash`): controller status + automation configuration.
        let meta = st.metas.parent.clone();
        crate::dispatch::check_guard(ctx, &meta, Use::Delete).await?;
        st.flags.force_delete = opts.force;
        if !opts.ignore_on_trash {
            run_method(ctx, &mut st, Event::OnTrash).await?;
            st.flags.in_delete = true;
            run_method(ctx, &mut st, Event::OnChange).await?;
        }
        if !opts.force {
            check_links(ctx, &st).await?;
        }
    }
    naming::update_naming_series(ctx, &st).await?;
    delete_from_table(ctx, &st, doctype, name, &opts.ignore_doctypes).await?;
    run_method(ctx, &mut st, Event::AfterDelete).await?;
    // `remove_all(doctype, name, from_delete=True, delete_permanently=...)` (delete_doc.py 208-209).
    crate::file::attach::remove_all(ctx, doctype, name, opts.delete_permanently).await?;
    if !opts.for_reload {
        enqueue_delete_dynamic_links(ctx, &st).await?;
    }
    finish_delete(ctx, &st, doctype, name, opts).await?;
    Ok(Deleted::Done)
}

/// The tail of `delete_doc` for all DocTypes (delete_doc.py 226-250).
async fn finish_delete(
    ctx: &mut Ctx,
    st: &DocState,
    doctype: &str,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<()> {
    delete_side_tables(ctx, st, doctype, name).await?;
    if !(opts.delete_permanently || opts.for_reload) {
        add_to_deleted_document(ctx, st).await?;
    }
    if !(opts.for_reload || ctx.flags.in_patch) {
        lifecycle::notify_update(ctx, st);
        insert_feed(ctx, st).await?;
    }
    Ok(())
}

/// The job `delete_dynamic_links` after the commit, or directly during app installation, migration, and the setup
/// wizard (`now=`).
async fn enqueue_delete_dynamic_links(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let flags = &ctx.flags;
    if flags.in_install.is_some() || flags.in_migrate || flags.in_setup_wizard {
        let doctype = Value::from(st.doc.doctype.as_str());
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        return delete_dynamic_links(ctx, &doctype, &name).await;
    }
    // `frappe.enqueue("frappe.model.delete_doc.delete_dynamic_links", doctype=doc.doctype, name=doc.name,
    // now=frappe.in_test or ..., enqueue_after_commit=True)` (delete_doc.py 211-225): through the queue (M5-D9 a,
    // DEV-29 narrowed), pushed after the commit and run by a worker; dropped on rollback.
    let mut job = EnqueueRequest::new(DELETE_DYNAMIC_LINKS);
    job.enqueue_after_commit = true;
    job.kwargs
        .insert("doctype".into(), Json::String(st.doc.doctype.clone()));
    job.kwargs.insert(
        "name".into(),
        st.doc.get("name").map_or(Json::Null, Value::to_json),
    );
    ctx.enqueue(job).await?;
    Ok(())
}

/// Tables of `delete_references`/`clear_references` in the job `delete_dynamic_links` (delete_doc.py 542–558), in
/// order.
pub const DYNAMIC_LINK_DELETES: [(&str, &str, &str); 10] = [
    ("Submission Queue", "ref_doctype", "ref_docname"),
    ("ToDo", "reference_type", "reference_name"),
    ("Email Unsubscribe", "reference_doctype", "reference_name"),
    ("DocShare", "share_doctype", "share_name"),
    ("Version", "ref_doctype", "docname"),
    ("Comment", "reference_doctype", "reference_name"),
    ("View Log", "reference_doctype", "reference_name"),
    ("Document Follow", "ref_doctype", "ref_docname"),
    ("Notification Log", "document_type", "document_name"),
    ("Communication Link", "link_doctype", "link_name"),
];

/// `clear_references` after the DELETEs (references are set to NULL).
pub const DYNAMIC_LINK_CLEARS: [(&str, &str, &str); 3] = [
    ("Communication", "reference_doctype", "reference_name"),
    ("Activity Log", "reference_doctype", "reference_name"),
    ("Activity Log", "timeline_doctype", "timeline_name"),
];

/// Register the `karat-doc` jobs in the composition registry (`karat_cli::registry`): `delete_dynamic_links`.
pub fn register_jobs(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        DELETE_DYNAMIC_LINKS,
        delete_dynamic_links_job,
    ));
}

/// Handler of the job `frappe.model.delete_doc.delete_dynamic_links(doctype, name)` (run by a worker with the job's
/// `Ctx`: new transaction, the enqueuing user). JSON arguments as is ([`pyval::from_json`]; `doc.name` is an int
/// for an autoincrement DocType, like the Python value that upstream pickles).
pub fn delete_dynamic_links_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let arg = |k: &str| {
            kwargs.get(k).map(pyval::from_json).ok_or_else(|| {
                FrappeError::new(
                    ExcType::TypeError,
                    format!("delete_dynamic_links() missing 1 required positional argument: '{k}'"),
                )
            })
        };
        let (doctype, name) = (arg("doctype")?, arg("name")?);
        delete_dynamic_links(ctx, &doctype, &name).await?;
        Ok(None)
    })
}

/// `delete_dynamic_links(doctype, name)` (delete_doc.py 542-558): raw SQL without controllers.
pub async fn delete_dynamic_links(
    ctx: &mut Ctx,
    doctype: &Value,
    name: &Value,
) -> FrappeResult<()> {
    let params = [doctype.clone(), name.clone()];
    for (dt, dt_field, name_field) in DYNAMIC_LINK_DELETES {
        let sql = format!(
            "DELETE FROM {} WHERE {}=? AND {}=?",
            karat_db::quote_ident(&karat_db::table_name(dt)),
            karat_db::quote_ident(dt_field),
            karat_db::quote_ident(name_field)
        );
        karat_db::execute(&mut ctx.db, &sql, &params).await?;
    }
    for (dt, dt_field, name_field) in DYNAMIC_LINK_CLEARS {
        let (f1, f2) = (
            karat_db::quote_ident(dt_field),
            karat_db::quote_ident(name_field),
        );
        let sql = format!(
            "UPDATE {} SET {f1}=NULL, {f2}=NULL WHERE {f1}=? AND {f2}=?",
            karat_db::quote_ident(&karat_db::table_name(dt))
        );
        karat_db::execute(&mut ctx.db, &sql, &params).await?;
    }
    Ok(())
}

/// Step per `delete_bulk` round: the result of one item before the commit/rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkStep {
    Deleted,
    Failed,
}

/// The plan of a `delete_bulk` round after one pass: `Some(rest)` = recurse with the failed items (messages are
/// cleared first), `None` = done (`undeleted` is returned as is, empty when all succeeded).
pub fn bulk_next<T: Clone>(items: &[T], undeleted: &[T]) -> Option<Vec<T>> {
    if !undeleted.is_empty() && items.len() != undeleted.len() {
        Some(undeleted.to_vec())
    } else {
        None
    }
}

/// Target of `frappe.delete_doc(doctype, d)` for one `delete_bulk` item (W10, S9).
#[derive(Debug, Clone, PartialEq)]
pub enum BulkTarget {
    /// A text DocType and the `name` argument as is (str, int/bool, None, list, dict, float).
    Doc { doctype: String, name: Json },
    /// The error that `frappe.delete_doc` raises before the document is touched (`is_virtual_doctype(doctype)` for a
    /// DocType that is unknown or not text). `thrown`: through `frappe.throw` (the message enters `message_log`).
    Fail {
        exc: ExcType,
        message: String,
        thrown: bool,
    },
}

impl BulkTarget {
    fn error(exc: ExcType, message: &str, thrown: bool) -> FrappeError {
        if thrown {
            FrappeError::throw(exc, message)
        } else {
            FrappeError::new(exc, message)
        }
    }
}

/// The `delete_doc` name from the JSON value of an item: a Python `bool` is an `int` (`isinstance(True, int)`, the
/// branch `names = [name]`), so `true`/`false` become `Int` 1/0 as pymysql sends them (`converters.escape_bool`).
/// Upstream then compares the text column `name` with a number in all name queries (`frappe.db.exists`, `get_doc`,
/// `delete_from_table` `frappe.db.delete(doctype, {"name": name})`, child `parent = name`, `__Auth`, attachments):
/// MariaDB converts the names to numbers, so one item `true` deletes the first matching document (a Deleted
/// Document only for that one), then ALL rows whose name has the value `1` (`1-...`, hash names that start with
/// `1`), and `false`/`0` almost all names that start with a letter, without a permission check except for the first
/// document. Since M5 Karat does not replicate this (DEV-46, K-GATE2-10): [`delete_doc`] treats an `Int` on a
/// DocType with a text `name` as a document that does not exist ([`naming::name_comparable`]); for an autoincrement
/// DocType (bigint column) the number is still passed on.
fn delete_name(j: &Json) -> Value {
    match j {
        Json::Bool(b) => Value::Int(i64::from(*b)),
        other => pyval::from_json(other),
    }
}

/// `frappe.delete_doc(doctype, name)` for any JSON `name` argument (`model/delete_doc.py:delete_doc`): str/int
/// (including `bool`, [`delete_name`]) are wrapped in a list, None deletes nothing, a list per element, a dict per
/// key, a float `TypeError` (not iterable). `is_virtual_doctype(doctype)` (meta) always comes first.
async fn delete_doc_json(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<()> {
    let is_float =
        |v: &Json| matches!(v, Json::Number(n) if n.as_i64().is_none() && n.as_u64().is_none());
    let names: Vec<Json> = match name {
        Json::Object(m) => m.keys().map(|k| Json::String(k.clone())).collect(),
        Json::Array(items) => items.clone(),
        v if is_float(v) => {
            karat_meta::get_meta(ctx, doctype).await?;
            return Err(FrappeError::new(
                ExcType::TypeError,
                "'float' object is not iterable",
            ));
        }
        other => {
            delete_doc(ctx, doctype, &delete_name(other), &DeleteOpts::default()).await?;
            return Ok(());
        }
    };
    karat_meta::get_meta(ctx, doctype).await?;
    // `for name in names`: a name that does not exist stops the loop (`return False`); a float name fails in
    // `frappe.db.exists` (`get_values`: `Unsupported filters type: float`).
    for n in &names {
        if is_float(n) {
            return Err(FrappeError::new(
                ExcType::ValueError,
                "Unsupported filters type: float",
            ));
        }
        let single = match n {
            Json::Array(_) | Json::Object(_) => Value::Json(Json::Array(vec![n.clone()])),
            other => delete_name(other),
        };
        if delete_doc(ctx, doctype, &single, &DeleteOpts::default()).await? == Deleted::Missing {
            break;
        }
    }
    Ok(())
}

/// Python's `", ".join(items)`: the first element that is not a `str` ->
/// `TypeError: sequence item {i}: expected str instance, {type} found` (`Objects/unicodeobject.c:PyUnicode_Join`;
/// the `elif undeleted_items:` branch of `delete_bulk`).
pub fn py_join(items: &[Json]) -> FrappeResult<String> {
    if let Some(i) = items.iter().position(|v| !v.is_string()) {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "sequence item {i}: expected str instance, {} found",
                karat_db::query::py::type_name(&items[i])
            ),
        ));
    }
    Ok(items.iter().map(py_str).collect::<Vec<_>>().join(", "))
}

/// Python's `str(x)` for the message text of `delete_bulk` (`description`, `", ".join`).
fn py_str(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => pyval::cstr(&pyval::from_json(other)),
    }
}

/// `frappe.msgprint(msg, realtime=True, title=...)` (`utils/messages.py:msgprint`): published as a `msgprint` event
/// to the room of the session user (`publish_realtime`), does not enter `message_log`; `flags.mute_messages`
/// silences it.
async fn msgprint_realtime(ctx: &mut Ctx, text: String, title: &str) {
    if ctx.flags.mute_messages {
        return;
    }
    let message = MsgPrint::new(text).title(title).build().to_json();
    karat_http::bridge::publish_realtime(
        ctx,
        karat_core::realtime::RealtimeMsg::new("msgprint", message),
        karat_core::realtime::PublishMode::Now,
    )
    .await;
}

/// `frappe.desk.reportview.delete_bulk(doctype, items)` (`desk/reportview.py:delete_bulk` 819-859) for any JSON
/// items: `frappe.delete_doc` per item (default `ignore_missing=True`); when `len(items) >= 5`, a `progress` event
/// (`{"description": d, "progress": [i+1, n], "title": "Deleting <doctype>"}`, room of the session user) goes out
/// before the commit; a commit per successful item followed by [`Ctx::flush_after_commit`] (M4-D10: the item's
/// `list_update` goes out before the next `progress`), a rollback per failed item; when some fail, the messages are
/// cleared and the failed items are tried again. At the end msgprint `realtime=True` "Bulk Operation Failed"/"Bulk
/// Operation Successful". Returns the failed items (`[]` when all succeeded); a failed item that is not text makes
/// `", ".join(...)` raise `TypeError` before the msgprint. `doctype` = the original `doctype` argument as text
/// (`str(doctype)`, title and messages). The only `karat_doc` function that commits by itself (M3-D4). A D-4 is not
/// swallowed: the item's transaction is rolled back and the error is passed on.
pub async fn delete_bulk_items(
    ctx: &mut Ctx,
    doctype: &str,
    items: Vec<(Json, BulkTarget)>,
) -> FrappeResult<Vec<Json>> {
    let mut items = items;
    loop {
        let n = items.len();
        let mut undeleted: Vec<(Json, BulkTarget)> = Vec::new();
        for (i, (d, target)) in items.iter().enumerate() {
            let res = match target {
                BulkTarget::Doc { doctype: dt, name } => delete_doc_json(ctx, dt, name).await,
                BulkTarget::Fail {
                    exc,
                    message,
                    thrown,
                } => Err(BulkTarget::error(*exc, message, *thrown)),
            };
            let step = match res {
                Ok(()) => {
                    if n >= 5 {
                        let msg = serde_json::json!({
                            "progress": [i + 1, n],
                            "title": format!("Deleting {doctype}"),
                            "description": d,
                        });
                        let user = ctx.user.clone();
                        karat_http::bridge::publish_realtime(
                            ctx,
                            karat_core::realtime::RealtimeMsg::new("progress", msg).user(user),
                            karat_core::realtime::PublishMode::Now,
                        )
                        .await;
                    }
                    // A failed commit is also caught by upstream's `except Exception`.
                    match ctx.db.commit_and_chain().await {
                        Ok(()) => {
                            ctx.flush_after_commit().await;
                            BulkStep::Deleted
                        }
                        Err(_) => BulkStep::Failed,
                    }
                }
                Err(mut e) => {
                    ctx.absorb_pending_message(&mut e);
                    if e.exc == ExcType::NotImplementedError {
                        ctx.db
                            .rollback_and_chain()
                            .await
                            .map_err(FrappeError::from)?;
                        return Err(e);
                    }
                    BulkStep::Failed
                }
            };
            if step == BulkStep::Failed {
                undeleted.push((d.clone(), target.clone()));
                ctx.db
                    .rollback_and_chain()
                    .await
                    .map_err(FrappeError::from)?;
            }
        }
        if let Some(rest) = bulk_next(&items, &undeleted) {
            ctx.clear_messages();
            items = rest;
            continue;
        }
        if undeleted.is_empty() {
            msgprint_realtime(
                ctx,
                format!("Deleted {n} records from {doctype} doctype"),
                "Bulk Operation Successful",
            )
            .await;
            return Ok(Vec::new());
        }
        let failed: Vec<Json> = undeleted.into_iter().map(|(d, _)| d).collect();
        let joined = py_join(&failed)?;
        msgprint_realtime(
            ctx,
            format!("Failed to delete {} documents: {joined}", failed.len()),
            "Bulk Operation Failed",
        )
        .await;
        return Ok(failed);
    }
}

/// [`delete_bulk_items`] for a text DocType and text names (M3 contract, `docs/m3/interfaces.md`).
pub async fn delete_bulk(
    ctx: &mut Ctx,
    doctype: &str,
    items: Vec<String>,
) -> FrappeResult<Vec<String>> {
    let targets = items
        .into_iter()
        .map(|d| {
            let target = BulkTarget::Doc {
                doctype: doctype.to_owned(),
                name: Json::String(d.clone()),
            };
            (Json::String(d), target)
        })
        .collect();
    let failed = delete_bulk_items(ctx, doctype, targets).await?;
    Ok(failed.iter().map(py_str).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A `bool` in `delete_items` is a Python `int` and pymysql sends it as a number (`True` -> `1`), not as the JSON
    /// text `true`; str/int/None stay as in `pyval::from_json`.
    #[test]
    fn bool_name_bound_as_number() {
        assert_eq!(delete_name(&json!(true)), Value::Int(1));
        assert_eq!(delete_name(&json!(false)), Value::Int(0));
        assert_eq!(delete_name(&json!("x")), Value::Str("x".into()));
        assert_eq!(delete_name(&json!(7)), Value::Int(7));
        assert_eq!(delete_name(&json!(null)), Value::Null);
    }

    #[test]
    fn default_options_like_upstream() {
        let o = DeleteOpts::default();
        assert!(o.ignore_missing);
        assert!(!o.force && !o.ignore_permissions && !o.ignore_on_trash && !o.delete_permanently);
        assert!(o.ignore_doctypes.is_empty());
    }

    #[test]
    fn name_equal_to_doctype_only_str() {
        assert!(name_is_doctype("KT Single", &Value::from("KT Single")));
        assert!(!name_is_doctype("KT Single", &Value::from("kt single")));
        assert!(!name_is_doctype("5", &Value::Int(5)));
    }

    #[test]
    fn submitted_messages() {
        assert_eq!(
            submitted_message("KT Submittable", "KTS-00008"),
            "KT Submittable KTS-00008: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."
        );
    }

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| (*x).to_owned()).collect()
    }

    /// `", ".join(undeleted_items)` (`reportview.py:delete_bulk`, branch `elif undeleted_items:`).
    #[test]
    fn join_non_str_items() {
        assert_eq!(py_join(&[json!("a"), json!("b")]).unwrap(), "a, b");
        assert_eq!(py_join(&[]).unwrap(), "");
        assert_eq!(
            py_join(&[json!(7), json!(3)])
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: sequence item 0: expected str instance, int found".into())
        );
        assert_eq!(
            py_join(&[json!("a"), json!(3)])
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: sequence item 1: expected str instance, int found".into())
        );
    }

    #[test]
    fn bulk_delete_plan() {
        // All succeed.
        assert_eq!(bulk_next(&v(&["c", "b", "a"]), &[]), None);
        // Some fail: recurse with those that failed.
        assert_eq!(bulk_next(&v(&["c", "b", "a"]), &v(&["b"])), Some(v(&["b"])));
        // All fail: stop, return those that failed.
        assert_eq!(bulk_next(&v(&["b"]), &v(&["b"])), None);
        assert_eq!(bulk_next(&v(&["c", "b"]), &v(&["c", "b"])), None);
    }

    #[test]
    fn delete_dynamic_links_job_tables() {
        let tables: Vec<&str> = DYNAMIC_LINK_DELETES.iter().map(|t| t.0).collect();
        assert_eq!(
            tables,
            [
                "Submission Queue",
                "ToDo",
                "Email Unsubscribe",
                "DocShare",
                "Version",
                "Comment",
                "View Log",
                "Document Follow",
                "Notification Log",
                "Communication Link"
            ]
        );
        assert_eq!(DYNAMIC_LINK_CLEARS[0].0, "Communication");
        assert_eq!(DYNAMIC_LINK_CLEARS[2].1, "timeline_doctype");
    }
}
