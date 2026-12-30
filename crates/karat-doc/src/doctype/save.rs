//! Saving a DocType through Desk (M6 S9, FR-DESK-10; `frappe/core/doctype/doctype/doctype.py`, v16.63.1):
//! `validate` (214-260), the `on_update` steps (560-608) that do not run during a file import, and
//! `check_pending_migration` (1144-1161).
//!
//! `validate` stores `can_change_name_type` and `flags.update_fields_to_fetch_queries` (upstream instance
//! attributes) in `ctx.ext` ([`Pending`]) until `on_update`. Upstream's `before_update` (`frappe.get_doc` in
//! `validate`) equals `doc_before_save`, which is loaded `FOR UPDATE` in the same transaction.

use super::precheck;
use crate::custom::custom_field::create_custom_field;
use crate::custom::customize_form::REBUILD_FOR_DOCTYPE;
use crate::doctype_validate::{FieldRow, FieldsHost, NewRow};
use crate::doctype_validate::{validate_doctype_head, validate_doctype_tail};
use crate::validate::{PyDatetime, get_datetime};
use crate::{DocState, child, defaults, pyval};
use indexmap::IndexMap;
use karat_core::jobs::EnqueueRequest;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::schema::type_map::VARCHAR_LEN;
use karat_db::schema::{SequenceOpts, create_sequence, sql_ddl};
use serde_json::{Map, Value as Json};
use std::collections::BTreeSet;

/// Result of `validate` for the `on_update` of DocType document `name`.
#[derive(Debug, Default)]
pub(super) struct Pending {
    name: String,
    pub(super) can_change_name_type: bool,
    pub(super) fetch_queries: Vec<String>,
}

/// Take (and clear) the `validate` result of `name`; with `flags.ignore_validate` there is none.
pub(super) fn take_pending(ctx: &mut Ctx, name: &str) -> Pending {
    ctx.ext
        .remove::<Pending>()
        .filter(|p| p.name == name)
        .unwrap_or_default()
}

fn on(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

/// `DocType.validate`.
pub(super) async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    precheck::before_first_write(ctx, st).await?;
    let before = st.doc_before_save.clone();
    let metas = st.metas.clone();
    let mut append = |doc: &mut Document, row: NewRow| -> FrappeResult<()> {
        child::append(doc, &metas, "fields", Value::Json(Json::Object(row)))?;
        Ok(())
    };
    let can_change_name_type =
        validate_doctype_head(ctx, &mut st.doc, before.as_ref(), &mut append).await?;
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    if on(&st.doc, "has_web_view") {
        // A `route` row that the pre-check did not recognise: still rejected before the document is written.
        return Err(precheck::web_view_not_implemented(&name));
    }
    // `check_developer_mode`: `if frappe.conf.developer_mode and not self.owner`.
    if !ctx.flags.in_patch && ctx.site.config.truthy("developer_mode") && !on(&st.doc, "owner") {
        st.doc.set("owner", Value::from("Administrator"));
        st.doc.set("modified_by", Value::from("Administrator"));
    }
    let fetch_queries = if st.is_new() {
        validate_doctype_tail(ctx, &mut st.doc, None)?
    } else {
        let old = karat_meta::loader::load_meta(ctx, &name).await?;
        let new = karat_meta::loader::meta_from_doc(ctx, &st.doc).await?;
        validate_doctype_tail(ctx, &mut st.doc, Some((&old, &new)))?
    };
    ctx.ext.insert(Pending {
        name,
        can_change_name_type,
        fetch_queries,
    });
    Ok(())
}

/// `setup_autoincrement_and_sequence` (621-631): the sequence for a switch to `autoincrement`, then the type of
/// column `name` (`frappe.db.change_column_type(name, "name", type, nullable=True)`). Every DDL is preceded by a
/// commit.
pub(super) async fn setup_autoincrement_and_sequence(
    ctx: &mut Ctx,
    st: &DocState,
    name: &str,
) -> FrappeResult<()> {
    let autoincrement = st.doc.get("autoname").and_then(pyval::as_str) == Some("autoincrement");
    let column_type = if autoincrement {
        let opts = SequenceOpts {
            check_not_exists: true,
            ..SequenceOpts::default()
        };
        create_sequence(ctx, name, opts).await?;
        "bigint".to_owned()
    } else {
        format!("varchar({VARCHAR_LEN})")
    };
    let table = karat_db::quote_ident(&karat_db::table_name(name));
    let sql = format!("ALTER TABLE {table} MODIFY `name` {column_type}"); // ddl: via sql_ddl
    sql_ddl(ctx, &sql).await
}

/// `make_repeatable` (1001-1018): Custom Field `auto_repeat` for `allow_auto_repeat`. Its rows are read from the
/// newly written document, so they equal `tabDocField`.
pub(super) async fn make_repeatable(ctx: &mut Ctx, st: &DocState, name: &str) -> FrappeResult<()> {
    if !on(&st.doc, "allow_auto_repeat") || precheck::has_auto_repeat(ctx, st, name).await? {
        return Ok(());
    }
    let insert_after = FieldsHost::rows(&st.doc)
        .last()
        .and_then(|r| r.get("fieldname").cloned())
        .unwrap_or(Value::Null);
    let df = IndexMap::from([
        ("fieldname".to_owned(), Value::from("auto_repeat")),
        ("label".to_owned(), Value::from("Auto Repeat")),
        ("fieldtype".to_owned(), Value::from("Link")),
        ("options".to_owned(), Value::from("Auto Repeat")),
        ("insert_after".to_owned(), insert_after),
        ("read_only".to_owned(), Value::Int(1)),
        ("no_copy".to_owned(), Value::Int(1)),
        ("print_hide".to_owned(), Value::Int(1)),
    ]);
    Box::pin(create_custom_field(ctx, name, df, true, true)).await?;
    Ok(())
}

/// `change_modified_of_parent` (491-499): `modified` of DocTypes that use this DocType as a table. The caller skips
/// it for `in_import`.
pub(super) async fn change_modified_of_parent(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let parents = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent` FROM `tabDocField` WHERE `fieldtype` IN ('Table', 'Table MultiSelect') AND `options` = ? \
         ORDER BY `creation` DESC",
        &[Value::from(name)],
    )
    .await?;
    for row in parents {
        let parent = row.get("parent").cloned().unwrap_or(Value::Null);
        let now = Value::Str(defaults::now_str(ctx)?);
        let user = Value::from(ctx.user.as_str());
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabDocType` SET `modified` = ?, `modified_by` = ? WHERE `name` = ?",
            &[now, user, parent],
        )
        .await?;
    }
    Ok(())
}

/// `update_fields_to_fetch`: fill fields that have just got a `fetch_from` (not Single).
pub(super) async fn update_fields_to_fetch(
    ctx: &mut Ctx,
    st: &DocState,
    queries: &[String],
) -> FrappeResult<()> {
    if on(&st.doc, "issingle") {
        return Ok(());
    }
    for query in queries {
        karat_db::execute(&mut ctx.db, query, &[]).await?;
    }
    Ok(())
}

/// The set of fields that go into global search (`sync_global_search`), including `name`.
fn global_search_fields(doc: &Document) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = FieldsHost::rows(doc)
        .iter()
        .map(FieldRow::values)
        .filter(|r| r.get("in_global_search").is_some_and(pyval::truthy))
        .map(|r| r.get("fieldname").map(pyval::cstr).unwrap_or_default())
        .collect();
    if on(doc, "show_name_in_global_search") {
        out.insert("name".to_owned());
    }
    out
}

/// `sync_global_search` (633-651): rebuild `__global_search` when the set of fields changes. `now` for processes
/// without a request (job, patch, migration); a request enqueues it immediately (upstream
/// `enqueue_after_commit=False`).
pub(super) async fn sync_global_search(
    ctx: &mut Ctx,
    st: &DocState,
    name: &str,
) -> FrappeResult<()> {
    let Some(before) = st.doc_before_save.as_ref() else {
        return Ok(());
    };
    if global_search_fields(before) == global_search_fields(&st.doc) {
        return Ok(());
    }
    if ctx.job().is_some() || ctx.flags.in_patch || ctx.flags.in_migrate {
        return crate::global_search::rebuild_for_doctype(ctx, name).await;
    }
    let mut job = EnqueueRequest::new(REBUILD_FOR_DOCTYPE);
    job.kwargs
        .insert("doctype".into(), Json::String(name.to_owned()));
    ctx.enqueue(job).await?;
    Ok(())
}

/// `check_pending_migration(self)` (whitelisted, called by `doctype.js` when the form is opened): `true` with a
/// yellow alert when the app JSON is newer than the document; new documents and custom DocTypes are not checked.
pub(super) fn check_pending_migration<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        if st.is_new() || on(&st.doc, "custom") {
            return Ok(None);
        }
        let module = st.doc.get("module").map(pyval::cstr).unwrap_or_default();
        let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
        let Some(shipped) = shipped_modified(ctx, &module, &name).await? else {
            return Ok(None);
        };
        let shipped = get_datetime(&Value::Str(shipped))?;
        let current = match st.doc.get("modified").filter(|v| pyval::truthy(v)) {
            Some(v) => get_datetime(v)?,
            None => None,
        };
        let pending = match (current, shipped) {
            (Some(PyDatetime::Naive(c)), Some(PyDatetime::Naive(s))) => c < s,
            // `getdoc` and app JSON never have a zone; otherwise Python's `<` raises.
            (Some(_), Some(_)) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "can't compare offset-naive and offset-aware datetimes",
                ));
            }
            _ => false,
        };
        if !pending {
            return Ok(None);
        }
        ctx.msgprint(
            MsgPrint::new(
                "This doctype has pending migrations, run 'bench migrate' before modifying the doctype to avoid losing changes.",
            )
            .alert()
            .indicator("yellow"),
        )?;
        Ok(Some(Json::Bool(true)))
    })
}

/// `content["modified"]` of the DocType JSON in the app source (`import_file.py:get_file_path`).
async fn shipped_modified(ctx: &mut Ctx, module: &str, name: &str) -> FrappeResult<Option<String>> {
    let Some(app) = crate::module_def::module_app(ctx, module).await? else {
        return Err(karat_meta::MetaError::ModuleNotFound(module.to_owned()).into());
    };
    let paths = karat_http::ServerPaths::of(ctx).ok_or_else(|| {
        FrappeError::internal("ServerPaths is missing from ctx.ext (app DocType JSON)")
    })?;
    let scrub = karat_meta::modules::scrub;
    let (module, name) = (scrub(module), scrub(name));
    let rel = format!("{module}/doctype/{name}/{name}.json");
    let bytes = paths
        .apps
        .read(&app, &rel)
        .map_err(|e| FrappeError::internal(e.to_string()))?
        .ok_or_else(|| {
            FrappeError::new(
                ExcType::FileNotFoundError,
                format!("[Errno 2] No such file or directory: '{app}/{rel}'"),
            )
        })?;
    let content: Json = serde_json::from_slice(&bytes)
        .map_err(|e| FrappeError::internal(format!("{app}/{rel}: {e}")))?;
    Ok(content
        .get("modified")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(fields: &[(&str, i64)], name: i64) -> Document {
        let mut d = Document::new("DocType");
        d.set("show_name_in_global_search", Value::Int(name));
        let rows = fields
            .iter()
            .map(|(f, on)| {
                let mut r = Document::new("DocField");
                r.set("fieldname", Value::from(*f));
                r.set("in_global_search", Value::Int(*on));
                r
            })
            .collect();
        d.children.insert("fields".to_owned(), rows);
        d
    }

    /// `set(before) != set(after)`: order and fields outside search have no effect, `name` is counted.
    #[test]
    fn global_search_set() {
        let a = global_search_fields(&doc(&[("x", 1), ("y", 0), ("z", 1)], 0));
        assert_eq!(a, global_search_fields(&doc(&[("z", 1), ("x", 1)], 0)));
        assert_ne!(a, global_search_fields(&doc(&[("x", 1), ("z", 1)], 1)));
        assert_ne!(a, global_search_fields(&doc(&[("x", 1)], 0)));
        assert!(global_search_fields(&Document::new("DocType")).is_empty());
    }
}
