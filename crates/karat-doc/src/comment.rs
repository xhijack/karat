//! Comment controller `Ported` (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.3-2.4;
//! `core/doctype/comment/comment.py`). Formerly a narrow `Internal` controller (ADR 0004 variant D+ item 1, K6; M4
//! S10 attachments; M5 S14 `key_map`).
//!
//! Claimed events = the manifest hooks (`after_insert`, `on_trash`, `on_update`, `validate`; fingerprints pinned in
//! `tests/core_controllers.rs`):
//!
//! - `validate` (69-74): `comment_email` = session user when empty; `content` = `sanitize_html(content,
//!   always_sanitize=True, disallowed_tags=["form", "input", "button"])` (a non-string value as is).
//! - `after_insert` (59-67): `notify_mentions(reference_doctype, reference_name, content, source_doctype="Comment",
//!   source_name=name)` ([`crate::collab::mentions`]), then `notify_change("add")`.
//! - `on_update` (76-89; insert too): [`update_comment_in_doc`], `notify_change("update")` (`is_new()` is always
//!   False after `db_insert`, so an insert publishes `add`, then `update`), then `notify_mentions` with
//!   `previous_content` when `get_doc_before_save()` exists and `content` changed (new mentions only).
//! - `on_trash` (91-93): `remove_comment_from_cache` (rewrite the parent's `_comments` without this name, all
//!   types), then `notify_change("delete")`. `no_feed_on_delete = True` (no `Deleted` feed).
//!
//! `notify_change(action)` (94-113): `key_map` (`Like` -> `like_logs`, `Assigned`/`Assignment Completed` ->
//! `assignment_logs`, `Comment` -> `comments`, `Attachment`/`Attachment Removed` -> `attachment_logs`), other types
//! without an event; `docinfo_update` carries the Comment contents to the document room without checking membership
//! again, like upstream (K-M5-7, an extension of risk K-GATE2-8). The generic [`add_comment`] =
//! `Document.add_comment(comment_type, text, comment_email, comment_by)` (`model/document.py` 2065-2087), used by
//! ToDo, DocShare, attachments, Like, and `run_doc_method` `add_comment`.
//!
//! Remaining D-4 (STUB S-DOC-12): a `_comments` column of the referenced document that holds valid JSON but not a
//! list of dicts (upstream `AttributeError`/`TypeError` 500 in
//! `update_comment_in_doc`/`remove_comment_from_cache`).

use crate::DocState;
use crate::collab::mentions::{MentionSource, notify_mentions};
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::pyval;
use indexmap::IndexMap;
use karat_core::html::{COMMENT_DISALLOWED_TAGS, DisallowedTags, SanitizeOpts, sanitize_html_with};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "Comment";

/// Keys of `key_map` in `Comment.notify_change` (`comment.py` 95-102): the types that send realtime
/// `docinfo_update`.
pub const NOTIFY_CHANGE_TYPES: [&str; 6] = [
    "Like",
    "Assigned",
    "Assignment Completed",
    "Comment",
    "Attachment",
    "Attachment Removed",
];

/// `key_map.get(self.comment_type)` (`comment.py:notify_change` 95-102).
pub fn notify_change_key(comment_type: &str) -> Option<&'static str> {
    Some(match comment_type {
        "Like" => "like_logs",
        "Assigned" | "Assignment Completed" => "assignment_logs",
        "Comment" => "comments",
        "Attachment" | "Attachment Removed" => "attachment_logs",
        _ => return None,
    })
}

/// Comment controller (see the module documentation).
#[derive(Debug, Default, Clone, Copy)]
pub struct CommentController;

/// Events claimed by [`CommentController`] (= the manifest hooks).
pub const EVENTS: &[Event] = &[
    Event::Validate,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnTrash,
];

/// Registration of status `Ported` (one line in [`ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CommentController));
}

fn fv(st: &DocState, field: &str) -> Value {
    st.doc.get(field).cloned().unwrap_or(Value::Null)
}

/// `Comment.validate()`.
fn validate(ctx: &Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.doc.get("comment_email").is_some_and(pyval::truthy) {
        st.doc.set("comment_email", Value::from(ctx.user.as_str()));
    }
    // `sanitize_html` returns a non-string value as is.
    if let Some(Value::Str(content)) = st.doc.get("content") {
        let clean = sanitize_html_with(
            content,
            SanitizeOpts {
                always_sanitize: true,
                disallowed_tags: Some(DisallowedTags::Tags(COMMENT_DISALLOWED_TAGS)),
            },
        )?;
        st.doc.set("content", Value::Str(clean));
    }
    Ok(())
}

/// Attachment Comment types created by the File controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentComment {
    Attachment,
    AttachmentRemoved,
}

impl AttachmentComment {
    pub fn as_str(self) -> &'static str {
        match self {
            AttachmentComment::Attachment => "Attachment",
            AttachmentComment::AttachmentRemoved => "Attachment Removed",
        }
    }
}

/// `file.py:File.add_comment_in_reference_doc(comment_type, text)` (1034-1040) -> `Document.add_comment`
/// (`model/document.py` 2066-2087): a document that does not exist is swallowed (`frappe.clear_messages()`);
/// `reference_doctype`/`reference_name` are taken from the loaded document.
pub async fn add_attachment_comment(
    ctx: &mut Ctx,
    attached_to_doctype: &str,
    attached_to_name: &str,
    kind: AttachmentComment,
    text: &str,
) -> FrappeResult<()> {
    let loaded = match crate::load::get_doc(ctx, attached_to_doctype, attached_to_name, false).await
    {
        Ok(Some(l)) => l,
        Ok(None) => {
            ctx.clear_messages();
            return Ok(());
        }
        Err(e) if e.exc == ExcType::DoesNotExistError => {
            ctx.clear_messages();
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let name = loaded.doc.get("name").cloned().unwrap_or(Value::Null);
    let text = (!text.is_empty()).then_some(text);
    add_comment(
        ctx,
        &loaded.doc.doctype,
        &name,
        kind.as_str(),
        text,
        None,
        None,
    )
    .await?;
    Ok(())
}

/// `Document.add_comment(comment_type="Comment", text=None, comment_email=None, comment_by=None)`
/// (`model/document.py` 2065-2087) for the document `reference_doctype`/`reference_name` that the caller already
/// loaded: `frappe.get_doc({"doctype": "Comment", "comment_type", "comment_email": comment_email or
/// frappe.session.user, "comment_by", "reference_doctype", "reference_name", "content": text or
/// comment_type}).insert( ignore_permissions=True)`. The insert uses the internal path (`Use::InternalInsert`;
/// since M5 S19 Comment is `Ported`, the marker is still set for tracing).
pub async fn add_comment(
    ctx: &mut Ctx,
    reference_doctype: &str,
    reference_name: &Value,
    comment_type: &str,
    text: Option<&str>,
    comment_email: Option<&str>,
    comment_by: Option<&str>,
) -> FrappeResult<DocState> {
    let mut values = IndexMap::new();
    values.insert("comment_type".to_owned(), Value::from(comment_type));
    let email = comment_email
        .filter(|e| !e.is_empty())
        .map_or_else(|| ctx.user.clone(), str::to_owned);
    values.insert("comment_email".to_owned(), Value::from(email.as_str()));
    values.insert(
        "comment_by".to_owned(),
        comment_by.map_or(Value::Null, Value::from),
    );
    values.insert(
        "reference_doctype".to_owned(),
        Value::from(reference_doctype),
    );
    values.insert("reference_name".to_owned(), reference_name.clone());
    let content = text.filter(|t| !t.is_empty()).unwrap_or(comment_type);
    values.insert("content".to_owned(), Value::from(content));
    let mut st = DocState::from_values(ctx, "Comment", values).await?;
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    crate::lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// `Comment.notify_change(action)` (94-113): `docinfo_update`
/// `{"doc": as_dict(), "key": key_map[comment_type], "action": action}` to the room of the referenced document,
/// `after_commit=True`; types outside `key_map` publish nothing.
async fn notify_change(ctx: &mut Ctx, st: &DocState, action: &str) -> FrappeResult<()> {
    let typ = st
        .doc
        .get("comment_type")
        .map(pyval::cstr)
        .unwrap_or_default();
    let Some(key) = notify_change_key(&typ) else {
        return Ok(());
    };
    let mut doc = crate::as_dict(&st.doc, &st.metas, crate::AsDict::default())?;
    // `__islocal` is already False after `db_insert` (`as_dict` copies only private properties that are truthy).
    doc.shift_remove("__islocal");
    let msg = RealtimeMsg::new(
        "docinfo_update",
        json!({"doc": doc, "key": key, "action": action}),
    )
    .doc(
        st.doc
            .get("reference_doctype")
            .map(pyval::cstr)
            .unwrap_or_default(),
        st.doc
            .get("reference_name")
            .map(pyval::cstr)
            .unwrap_or_default(),
    );
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    Ok(())
}

/// `get_comments_from_parent(doc)` (240-263): `_comments` of the referenced document as a list (`"[]"` for a
/// virtual DocType, a table or column that does not exist, an empty value, and invalid JSON). Valid JSON that is
/// not a list of dicts: D-4 (see the module documentation).
pub async fn get_comments_from_parent(
    ctx: &mut Ctx,
    reference_doctype: &Value,
    reference_name: &Value,
) -> FrappeResult<Vec<Json>> {
    // `frappe.db.get_value(None/"", ...)` and a falsy name find no row (the Single path without a field).
    if !pyval::truthy(reference_doctype) || !pyval::truthy(reference_name) {
        return Ok(Vec::new());
    }
    let dt = pyval::cstr(reference_doctype);
    let (_, virtual_) = doctype_flags(ctx, &dt).await?;
    if virtual_ {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT `_comments` AS v FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(&dt))
    );
    let raw = match karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(reference_name)).await {
        Ok(rows) => rows
            .first()
            .and_then(|r| r.get("v"))
            .filter(|v| pyval::truthy(v))
            .map(pyval::cstr),
        Err(e) if e.is_missing_table_or_column() => None,
        Err(e) => return Err(e.into()),
    };
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    // `json.loads` fails (`ValueError`) -> `[]`.
    let Ok(parsed) = serde_json::from_str::<Json>(&raw) else {
        return Ok(Vec::new());
    };
    match parsed {
        Json::Array(items) if items.iter().all(Json::is_object) => Ok(items),
        other => {
            // STUB S-DOC-12: `_comments` holds valid JSON that is not a list of dicts (upstream
            // `AttributeError`/`TypeError` 500 at `c.get("name")`/`list(None)`).
            Err(FrappeError::not_implemented(format!(
                "Comment: _comments {dt} is not a list of dicts ({})",
                match other {
                    Json::Array(_) => "list with an element that is not a dict",
                    Json::Object(_) => "dict",
                    Json::String(_) => "str",
                    Json::Null => "None",
                    _ => "number/bool",
                }
            )))
        }
    }
}

/// `frappe.db.get_value("DocType", dt, ["issingle", "is_virtual"])` (`is_virtual_doctype` is cached upstream; a
/// DocType that does not exist -> both false).
async fn doctype_flags(ctx: &mut Ctx, dt: &str) -> FrappeResult<(bool, bool)> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `issingle`, `is_virtual` FROM `tabDocType` WHERE `name` = ?",
        &[Value::from(dt)],
    )
    .await?;
    let flag = |f: &str| {
        rows.first()
            .and_then(|r| r.get(f))
            .is_some_and(pyval::truthy)
    };
    Ok((flag("issingle"), flag("is_virtual")))
}

/// `update_comments_in_parent(reference_doctype, reference_name, _comments)` (266-301): skipped without a
/// reference, and for Single and virtual DocTypes; the last 100 entries whose `name` is truthy become
/// `[{"name": ...}]` (default `json.dumps`), `frappe.db.set_value(..., update_modified=False)`. A missing column
/// inside a request is swallowed (`is_missing_column(e) and frappe.local.request`). Then `clear_cache(route)` when
/// the document has a `route`.
pub async fn update_comments_in_parent(
    ctx: &mut Ctx,
    reference_doctype: &Value,
    reference_name: &Value,
    comments: &[Json],
) -> FrappeResult<()> {
    if !pyval::truthy(reference_doctype) || !pyval::truthy(reference_name) {
        return Ok(());
    }
    let dt = pyval::cstr(reference_doctype);
    let (single, virtual_) = doctype_flags(ctx, &dt).await?;
    if single || virtual_ {
        return Ok(());
    }
    let value = karat_core::json::py_json_dumps(&Json::Array(trim_comments(comments)));
    let table = karat_db::quote_ident(&karat_db::table_name(&dt));
    let sql = format!("UPDATE {table} SET `_comments` = ? WHERE `name` = ?");
    match karat_db::execute(
        &mut ctx.db,
        &sql,
        &[Value::from(value.as_str()), reference_name.clone()],
    )
    .await
    {
        Ok(_) => {}
        Err(e) if is_missing_column(&e) => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    clear_route_cache(ctx, &dt, reference_name).await
}

/// MariaDB 1054 (`frappe.db.is_missing_column`).
fn is_missing_column(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| m.number() == 1054),
        _ => false,
    }
}

/// `[{"name": c["name"]} for c in _comments[-100:] if c.get("name")]`.
pub fn trim_comments(comments: &[Json]) -> Vec<Json> {
    let from = comments.len().saturating_sub(100);
    comments[from..]
        .iter()
        .filter_map(|c| c.get("name"))
        .filter(|n| karat_core::pystr::truthy(n))
        .map(|n| json!({"name": n}))
        .collect()
}

/// `if route := frappe.get_cached_value(dt, dn, "route"): clear_cache(route)`
/// (`website/utils.py:clear_cache(path)`: the general website keys, `website_redirects[path]`,
/// `website_page::<path>`). A document that does not exist or a DocType without a `route` field -> None.
async fn clear_route_cache(ctx: &mut Ctx, dt: &str, dn: &Value) -> FrappeResult<()> {
    let meta = match karat_meta::get_meta(ctx, dt).await {
        Ok(m) => m,
        Err(karat_meta::MetaError::NotFound { .. }) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    if !meta.has_field("route") {
        return Ok(());
    }
    let sql = format!(
        "SELECT `route` AS v FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(dt))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(dn)).await?;
    let Some(route) = rows
        .first()
        .and_then(|r| r.get("v"))
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
    else {
        return Ok(());
    };
    let cache = ctx.site.cache.clone();
    let page_key = format!("website_page::{route}");
    // `clear_routing_cache()` (`home_page`), then the general keys of `clear_cache(path)`.
    let keys = [
        "home_page",
        "website_generator_routes",
        "website_pages",
        "website_full_index",
        "languages_with_name",
        "languages",
        "website_404",
        page_key.as_str(),
    ];
    let res = async {
        cache.delete(&keys).await?;
        cache.hdel_names(&["website_redirects"], &route).await
    }
    .await;
    res.map_err(|e| FrappeError::internal(format!("cache website: {e}")))?;
    crate::cache_keys::repeat(ctx, &keys);
    crate::cache_keys::repeat(ctx, &["website_redirects"]);
    Ok(())
}

/// `update_comment_in_doc(doc)` (217-237): Communication, and Comment of type `Comment`, with a reference and
/// content; a name that is already recorded is not written again.
pub async fn update_comment_in_doc(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.doc.doctype == DOCTYPE && pyval::cstr(&fv(st, "comment_type")) != "Comment" {
        return Ok(());
    }
    let (rdt, rdn, content) = (
        fv(st, "reference_doctype"),
        fv(st, "reference_name"),
        fv(st, "content"),
    );
    if !(pyval::truthy(&rdt) && pyval::truthy(&rdn) && pyval::truthy(&content)) {
        return Ok(());
    }
    let mut comments = get_comments_from_parent(ctx, &rdt, &rdn).await?;
    let name = fv(st, "name").to_json();
    if comments.iter().any(|c| c.get("name") == Some(&name)) {
        return Ok(());
    }
    comments.push(json!({"name": name}));
    update_comments_in_parent(ctx, &rdt, &rdn, &comments).await
}

/// `Comment.remove_comment_from_cache()` (115-121).
async fn remove_comment_from_cache(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let (rdt, rdn) = (fv(st, "reference_doctype"), fv(st, "reference_name"));
    let mut comments = get_comments_from_parent(ctx, &rdt, &rdn).await?;
    let name = fv(st, "name").to_json();
    // `_comments.remove(c)` for every entry with the same name (a copy of the list is iterated).
    comments.retain(|c| c.get("name") != Some(&name));
    update_comments_in_parent(ctx, &rdt, &rdn, &comments).await
}

/// Mention source for Notification Log (`source_doctype=self.doctype`, `source_name=self.name`).
async fn mentions(ctx: &mut Ctx, st: &DocState, previous: Option<&Value>) -> FrappeResult<()> {
    let name = fv(st, "name");
    notify_mentions(
        ctx,
        &fv(st, "reference_doctype"),
        &fv(st, "reference_name"),
        &fv(st, "content"),
        MentionSource {
            doctype: DOCTYPE,
            name: &name,
        },
        previous,
    )
    .await
}

/// `Comment.on_update()`.
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    update_comment_in_doc(ctx, st).await?;
    // `if not self.is_new()`: upstream `db_insert` has already cleared `__islocal`, so it is always true here (Karat
    // drops `__islocal` only at the end of `insert`).
    notify_change(ctx, st, "update").await?;
    if let Some(prev) = &st.doc_before_save {
        let previous = prev.get("content").cloned().unwrap_or(Value::Null);
        if !pyval::py_eq(&previous, &fv(st, "content")) {
            mentions(ctx, st, Some(&previous)).await?;
        }
    }
    Ok(())
}

impl DocController for CommentController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(ctx, st)?,
                Event::AfterInsert => {
                    mentions(ctx, st, None).await?;
                    notify_change(ctx, st, "add").await?;
                }
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => {
                    remove_comment_from_cache(ctx, st).await?;
                    notify_change(ctx, st, "delete").await?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "CommentController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_map_notify_change() {
        assert_eq!(notify_change_key("Assigned"), Some("assignment_logs"));
        assert_eq!(
            notify_change_key("Assignment Completed"),
            Some("assignment_logs")
        );
        assert_eq!(notify_change_key("Like"), Some("like_logs"));
        assert_eq!(notify_change_key("Comment"), Some("comments"));
        assert_eq!(notify_change_key("Shared"), None);
        for t in NOTIFY_CHANGE_TYPES {
            assert!(notify_change_key(t).is_some(), "{t}");
        }
    }

    /// `_comments[-100:]`, entries without a truthy `name` are dropped, other keys are dropped, the `name` value as is.
    #[test]
    fn trim_comments_last_100_only_name() {
        let mut list: Vec<Json> = (0..105)
            .map(|i| json!({"name": format!("c{i}"), "comment": "x"}))
            .collect();
        list.push(json!({"name": ""}));
        list.push(json!({"comment": "tanpa nama"}));
        list.push(json!({"name": 7}));
        let out = trim_comments(&list);
        assert_eq!(out.len(), 98);
        assert_eq!(out[0], json!({"name": "c8"}));
        assert_eq!(out[96], json!({"name": "c104"}));
        assert_eq!(out[97], json!({"name": 7}));
        assert_eq!(
            karat_core::json::py_json_dumps(&Json::Array(out[..2].to_vec())),
            "[{\"name\": \"c8\"}, {\"name\": \"c9\"}]"
        );
    }

    #[test]
    fn claimed_events_match_manifest() {
        let c = CommentController;
        assert_eq!(
            c.events(),
            &[
                Event::Validate,
                Event::AfterInsert,
                Event::OnUpdate,
                Event::OnTrash
            ]
        );
    }
}
