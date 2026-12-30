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

/// `name: str | int` after pydantic validation ([`ParamType::StrOrInt`]); None if falsy (`not name`). An int stays an
/// int up to the query: upstream binds it as a number (`WHERE name=3`), so MariaDB compares
/// numerically and a name like `3vgnpo020g` matches (observed in the oracle).
fn name_arg(v: Option<&Json>) -> Option<Value> {
    match v {
        Some(Json::String(s)) if !s.is_empty() => Some(Value::Str(s.clone())),
        Some(Json::Number(n)) => match (n.as_i64(), n.as_u64()) {
            (Some(0), _) => None,
            (Some(i), _) => Some(Value::Int(i)),
            // Above i64: cannot be bound as a signed BIGINT; compared as digit text.
            (None, Some(u)) => Some(Value::Str(u.to_string())),
            (None, None) => None,
        },
        _ => None,
    }
}

/// `run_onload(doc)` (`desk/form/load.py` 413-415): `__onload = _dict()`, then `doc.run_method("onload")` through the
/// registry ([`karat_doc::dispatch::run_method`]): the Rust controllers that claim `onload` (`set_onload` = write
/// `__onload`), D-4 (STUB S-DOC-12) if the core controller manifest records an `onload` (or `__setup__`/a base class)
/// that is not ported yet, then `doc_events` and the configuration guards (M5-D12, plan S7). Called by `getdoc` and,
/// since K-M5-43, by `savedocs` (`form/save.rs`, `desk/form/save.py:savedocs` -> `run_onload(doc)`).
pub async fn run_onload_dispatch(ctx: &mut Ctx, st: &mut karat_doc::DocState) -> FrappeResult<()> {
    st.doc
        .set("__onload", Value::Json(Json::Object(Map::new())));
    karat_doc::dispatch::run_method(ctx, st, controller::Event::Onload).await?;
    Ok(())
}

/// `get_title_values_for_link_and_dynamic_link_fields(doc)` + child tables: `{"<DocType>::<value>": title}` for a
/// Link to a DocType with `title_field` and `show_title_field_in_link`.
pub(crate) async fn link_titles(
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
        link_titles_of(ctx, d, &m, true, &mut out).await?;
    }
    Ok(out)
}

/// Link titles of one document or child row. An empty title becomes the document name if `or_name`
/// (`link_title or doc_fieldvalue`), otherwise it is sent as it is
/// (`www/printview.py:set_title_values_for_link_and_dynamic_link_fields`).
pub(crate) async fn link_titles_of(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    or_name: bool,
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
            // STUB S-DOC-10: link title from a Single or a title_field outside the meta.
            return Err(FrappeError::not_implemented(format!(
                "link title {target}.{title_field}"
            )));
        }
        let sql = format!(
            "SELECT {} FROM {} WHERE `name` = ? LIMIT 1",
            karat_db::quote_ident(title_field),
            karat_db::quote_ident(&karat_db::table_name(&link_meta.name))
        );
        let value_text = pyval::cstr(value);
        let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(value_text.as_str())]).await?;
        let title = match rows.first().and_then(|r| r.get(title_field)) {
            Some(title) if !or_name || pyval::truthy(title) => title.to_json(),
            _ if or_name => value.to_json(),
            _ => Json::Null,
        };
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
                // STUB S-DOC-12: unknown DocType (upstream: ImportError of the controller module, 500).
                return Err(FrappeError::not_implemented(format!(
                    "getdoc unknown DocType {doctype}"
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
        // `doc.check_permission("read")` (Document.check_permission, _handle_permission_failure), before the D-4 of a
        // virtual child without a provider (M5-D12: 403 like the oracle, not 501).
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        if let Some(stub) = loaded.virtual_stub {
            return Err(stub);
        }
        let meta = loaded.meta().clone();
        if let controller::Status::Internal(uses) = controller::registry().status(&meta)
            && !uses.contains(&Use::Load)
        {
            // STUB S-DOC-12: an `Internal` DocType without the `Load` use (narrow status, ADR 0004 item 2).
            return Err(FrappeError::not_implemented(format!(
                "getdoc {doctype} (onload Python controller)"
            )));
        }
        // `frappe.get_doc` -> controller class: `__setup__` ([`DocState::from_loaded`]).
        let mut st = karat_doc::DocState::from_loaded(loaded.doc, loaded.metas);
        // K-M5-63 b (the rule of ADR 0003 K-M5-52): `ErrorLog.onload` (`seen=1`) and `Communication.onload` (Email Flag
        // Queue) commit in the middle of the request, so the D-4 of the `get_docinfo` after it (Comment markdown
        // S-DESK-09, hook `additional_timeline_content` S-DOC-10) is checked before that commit.
        let mut comments = docinfo::CommentHtml::default();
        let commits = match meta.name.as_str() {
            karat_doc::error_log::DOCTYPE => karat_doc::error_log::onload_commits(ctx, &st.doc),
            karat_doc::communication::DOCTYPE => karat_doc::communication::onload_commits(&st.doc),
            _ => false,
        };
        if commits {
            comments = docinfo::get_docinfo_d4_precheck(ctx, &st.doc).await?;
        }
        run_onload_dispatch(ctx, &mut st).await?;
        let mut loaded = karat_doc::Loaded {
            doc: st.doc,
            metas: st.metas,
            virtual_stub: None,
        };
        // `doc.apply_fieldlevel_read_permissions()`: fields of a high permlevel are dropped, masked fields are
        // replaced.
        let masked =
            karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut loaded.doc).await?;
        // `doc.add_viewed()`, `get_docinfo(doc)`, `doc.add_seen()` (the `track_views`/`track_seen` part of S-DOC-10,
        // S7).
        add_viewed(ctx, &loaded.doc, &meta).await?;
        let info = docinfo::get_docinfo(ctx, &loaded.doc, &meta, comments).await?;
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

/// The `commit_after_response` method for logs.
const COMMIT_AFTER_RESPONSE: &str = "frappe.database.utils.commit_after_response";

/// `frappe.database.utils.commit_after_response(func)` (`database/utils.py` 202-222) inside a request: `func` runs
/// after the request transaction is finished, in its own transaction, then commits; an error in the callback does not
/// change the response (upstream: savepoint, rollback to the savepoint, `log_error`; Karat: rollback and log, like an
/// after-commit job). Karat uses the after-commit queue ([`AfterCommit::Job`], run by the `karat-http` runner after the
/// commit, before the response is sent; precedent DEV-29) and marks the request for commit
/// (`frappe.local.flags.commit`, `app.py:sync_database`), so that the final rollback of a GET request does not drop
/// that queue. Upstream's callback runs after the response is sent; what is visible from outside is the same (the
/// document in the response does not hold that write yet).
pub fn commit_after_response<F>(ctx: &mut Ctx, run: F)
where
    F: for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync + 'static,
{
    let job = Job::new(COMMIT_AFTER_RESPONSE, ctx.user.clone(), run);
    ctx.db.after_commit(AfterCommit::Job(job));
    ctx.flags.commit = true;
}

/// `Document.add_viewed(user=None, force=False, unique_views=False)` (`model/document.py` 2106-2132), from `getdoc`:
/// only DocTypes with `track_views`;
/// `frappe.get_doc({"doctype": "View Log", "viewed_by", "reference_doctype", "reference_name"})`, then
/// `commit_after_response(view_log.insert(ignore_permissions=True))`. Maintenance mode (`frappe.flags.read_only`):
/// `view_log.deferred_insert()` (`model/document.py` 2310-2325, since G4-fix-u handoff-wave4 section 10 item 6):
/// `RPUSH` to the Redis queue `insert_queue_for_View Log` through [`karat_doc::error_log::deferred_insert`] (moved to
/// the DB by the job `deferred_insert.save_to_db`), without a DB write.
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

/// `Document.add_seen(user=None)` (`model/document.py` 2089-2104), from `getdoc`: a `track_seen` DocType that is not a
/// Single, outside maintenance mode: `_seen = frappe.parse_json(self.get("_seen") or [])`; if the user is not in it
/// yet, it is added, then
/// `commit_after_response(frappe.db.set_value(doctype, name, "_seen", json.dumps(_seen), update_modified=False))`
/// (read-modify-write; two concurrent readers can overwrite each other, replicated).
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
                // STUB S-DOC-10: `_seen` holds JSON that is not a list (Python's `in`/`append` on str/dict/number).
                return Err(FrappeError::not_implemented(format!(
                    "add_seen: _seen of type {}",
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

/// `Document.get_valid_dict`: truthy values of masked fields (`flags.masked_fieldnames`) are sent as they are, without
/// fieldtype coercion (the placeholder `XXXXXXXX` of a numeric field does not become 0). `as_dict` already wrote the
/// keys in the right position (a coerced value is never None), so overwriting them is enough.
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

    /// `get_valid_dict`: a truthy mask placeholder is not coerced by fieldtype (Currency does not become 0.0); a falsy
    /// value stays the serializer's result.
    #[test]
    fn mask_value_is_not_coerced() {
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
    fn name_from_argument() {
        assert_eq!(name_arg(Some(&json!("x"))), Some("x".into()));
        assert_eq!(name_arg(Some(&json!(""))), None);
        assert_eq!(name_arg(Some(&json!(5))), Some(Value::Int(5)));
        assert_eq!(name_arg(Some(&json!(0))), None);
        assert_eq!(name_arg(None), None);
    }
}
