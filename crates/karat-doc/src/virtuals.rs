//! Virtual child tables and virtual field values (M5-D1 c, M5-D12, K-G2-8): a small registry per
//! `(DocType, fieldname)`, and the virtual DocTypes of frappe that Karat ports ([`VirtualDocFn`], [`VirtualList`]; not
//! general Virtual DocTypes). The equivalent of the controller properties that
//! `BaseDocument.get_valid_dict`/`as_dict` read for `df.is_virtual` (`model/base_document.py`), e.g.
//! `User.active_sessions` (`core/doctype/user/user.py` 160-195, child `User Session Display`) and
//! `Scheduled Job Type.next_execution`.
//!
//! Use (S7): [`crate::load::get_doc_by`] computes registered virtual children when the document is loaded (upstream:
//! `cached_property`/`computed_ct_prop` evaluated by `as_dict`, `model/document.py:_update_computed_ct_prop`; the value
//! only depends on the document and `frappe.session`, so computing it earlier is not visible from outside) and the
//! values of registered virtual fields; [`crate::serialize::as_dict`] serialises the rows already computed; client rows
//! for a registered virtual child are ignored on save as in `update_child_table` (`df.is_virtual`) and
//! `get_all_children` (`_non_computed_table_fieldnames`). Virtual fields/children that are not registered stay D-4
//! (registry row S-DOC-16). S11 adds `Scheduled Job Type.next_execution` in [`VirtualRegistry::builtin`].

use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::Row;
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Builder of virtual child rows: `fn(ctx, parent) -> rows` (the rows already have `parent`/`parentfield`/`parenttype`/
/// `idx`, the equivalent of `_init_child`).
pub type VirtualChildFn =
    for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<Vec<Document>>>;

/// Builder of a virtual field value: `fn(ctx, document) -> value`.
pub type VirtualFieldFn =
    for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<Value>>;

/// `controller.load_from_db` of a virtual DocType: `fn(ctx, name) -> document` with its children, `None` =
/// `DoesNotExistError`.
pub type VirtualDocFn =
    for<'a> fn(&'a mut Ctx, &'a Value) -> BoxFuture<'a, FrappeResult<Option<Document>>>;

/// `controller.get_list(args=args, **args)`: the arguments are those of `reportview.get`.
pub type VirtualListFn =
    for<'a> fn(&'a mut Ctx, &'a Map<String, Json>) -> BoxFuture<'a, FrappeResult<Vec<Row>>>;

/// `controller.get_count(args=args, **args)`.
pub type VirtualCountFn =
    for<'a> fn(&'a mut Ctx, &'a Map<String, Json>) -> BoxFuture<'a, FrappeResult<usize>>;

/// `controller.delete()`; the caller has checked the `delete` permission.
pub type VirtualDeleteFn = for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<()>>;

/// The list of a virtual DocType. `get_stats` of every ported controller returns `{}`.
#[derive(Clone, Copy)]
pub struct VirtualList {
    pub get_list: VirtualListFn,
    pub get_count: VirtualCountFn,
    pub delete: VirtualDeleteFn,
}

/// Registry of ported virtual documents, children, and fields, keyed by `doctype` or `(doctype, fieldname)`.
#[derive(Default, Clone)]
pub struct VirtualRegistry {
    docs: HashMap<String, VirtualDocFn>,
    lists: HashMap<String, VirtualList>,
    children: HashMap<(String, String), VirtualChildFn>,
    fields: HashMap<(String, String), VirtualFieldFn>,
}

impl std::fmt::Debug for VirtualRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualRegistry")
            .field("docs", &self.docs.keys().collect::<Vec<_>>())
            .field("lists", &self.lists.keys().collect::<Vec<_>>())
            .field("children", &self.children.keys().collect::<Vec<_>>())
            .field("fields", &self.fields.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl VirtualRegistry {
    /// Karat's built-in registry: `User.active_sessions` (S7, K-G2-8); S11 adds `Scheduled Job Type.next_execution`.
    pub fn builtin() -> Self {
        let mut reg = Self::default();
        reg.child("User", "active_sessions", active_sessions);
        // M5 S11: property `ScheduledJobType.next_execution` (`scheduled_job_type.py` 103-105).
        reg.field(
            "Scheduled Job Type",
            "next_execution",
            crate::scheduled_job_type::next_execution_field,
        );
        // M5 S20: properties `SubmissionQueue.created_at`/`enqueued_by` (`submission_queue.py` 36-42).
        reg.field(
            crate::submission_queue::DOCTYPE,
            "created_at",
            crate::submission_queue::created_at_field,
        );
        reg.field(
            crate::submission_queue::DOCTYPE,
            "enqueued_by",
            crate::submission_queue::enqueued_by_field,
        );
        reg.doc(
            crate::system_health_report::DOCTYPE,
            crate::system_health_report::load_from_db,
        );
        reg.doc(crate::rq_job::DOCTYPE, crate::rq_job::load_from_db);
        reg.list(
            crate::rq_job::DOCTYPE,
            VirtualList {
                get_list: crate::rq_job::get_list,
                get_count: crate::rq_job::get_count,
                delete: crate::rq_job::delete,
            },
        );
        reg.doc(crate::rq_worker::DOCTYPE, crate::rq_worker::load_from_db);
        reg.list(
            crate::rq_worker::DOCTYPE,
            VirtualList {
                get_list: crate::rq_worker::get_list,
                get_count: crate::rq_worker::get_count,
                delete: crate::rq_worker::delete,
            },
        );
        reg
    }

    /// Register the virtual DocType `doctype`.
    pub fn doc(&mut self, doctype: &str, f: VirtualDocFn) -> &mut Self {
        self.docs.insert(doctype.to_owned(), f);
        self
    }

    pub fn get_doc(&self, doctype: &str) -> Option<VirtualDocFn> {
        self.docs.get(doctype).copied()
    }

    /// Register the list of the virtual DocType `doctype`.
    pub fn list(&mut self, doctype: &str, list: VirtualList) -> &mut Self {
        self.lists.insert(doctype.to_owned(), list);
        self
    }

    pub fn get_list(&self, doctype: &str) -> Option<VirtualList> {
        self.lists.get(doctype).copied()
    }

    /// Register the virtual child table `doctype.fieldname`.
    pub fn child(&mut self, doctype: &str, fieldname: &str, f: VirtualChildFn) -> &mut Self {
        self.children
            .insert((doctype.to_owned(), fieldname.to_owned()), f);
        self
    }

    /// Register the virtual field `doctype.fieldname`.
    pub fn field(&mut self, doctype: &str, fieldname: &str, f: VirtualFieldFn) -> &mut Self {
        self.fields
            .insert((doctype.to_owned(), fieldname.to_owned()), f);
        self
    }

    pub fn get_child(&self, doctype: &str, fieldname: &str) -> Option<VirtualChildFn> {
        self.children
            .get(&(doctype.to_owned(), fieldname.to_owned()))
            .copied()
    }

    pub fn get_field(&self, doctype: &str, fieldname: &str) -> Option<VirtualFieldFn> {
        self.fields
            .get(&(doctype.to_owned(), fieldname.to_owned()))
            .copied()
    }
}

static REGISTRY: OnceLock<VirtualRegistry> = OnceLock::new();

/// Install the registry of this process (composition, once at start). Fails (the registry is returned) when one is
/// already installed or [`registry`] has already been read.
pub fn install(reg: VirtualRegistry) -> Result<(), Box<VirtualRegistry>> {
    REGISTRY.set(reg).map_err(Box::new)
}

/// The installed registry, or [`VirtualRegistry::builtin`] when none has been installed.
pub fn registry() -> &'static VirtualRegistry {
    REGISTRY.get_or_init(VirtualRegistry::builtin)
}

/// `User.active_sessions` (`core/doctype/user/user.py` 160-195, `cached_property`): empty when `self.name !=
/// frappe.session.user` ("sec: only allow users to see their sessions"); otherwise `SELECT user, sessiondata, sid
/// FROM tabSessions WHERE user = <name>` without ORDER BY, one row per session `{name: sid, id: sid[:4] + "*" * 10,
/// owner, modified_by, ip_address: data.session_ip, last_updated: data.last_updated, is_current: sid ==
/// hash_sid(frappe.session.sid), session_created: data.creation, user_agent: data.user_agent}` (`frappe.parse_json`,
/// missing keys become None). The caller ([`crate::load`]) wraps the rows with `_init_child`.
fn active_sessions<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
) -> BoxFuture<'a, FrappeResult<Vec<Document>>> {
    Box::pin(async move {
        let name = doc.get("name").map(crate::pyval::cstr).unwrap_or_default();
        if name != ctx.user {
            return Ok(Vec::new());
        }
        let current = ctx
            .ext
            .get::<karat_auth::session::Session>()
            .map(karat_auth::session::Session::sid_hash);
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `user`, `sessiondata`, `sid` FROM `tabSessions` WHERE `user` = ?",
            &[Value::from(name.as_str())],
        )
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let sid = row.get("sid").map(crate::pyval::cstr).unwrap_or_default();
            let user = row.get("user").cloned().unwrap_or(Value::Null);
            // `frappe.parse_json(session.sessiondata)`, then `data.session_ip`: anything other than a dict ->
            // AttributeError.
            let raw = row.get("sessiondata").map_or(Json::Null, Value::to_json);
            let data = match karat_core::json::parse_json(&raw)? {
                Json::Object(m) => m,
                other => {
                    return Err(karat_core::FrappeError::new(
                        karat_core::ExcType::AttributeError,
                        format!(
                            "'{}' object has no attribute 'session_ip'",
                            crate::pyval::py_type_name(&Value::Json(other))
                        ),
                    ));
                }
            };
            let get = |k: &str| data.get(k).map_or(Value::Null, crate::pyval::from_json);
            let id: String = sid.chars().take(4).collect::<String>() + &"*".repeat(10);
            let mut d = Document::new("User Session Display");
            d.set("name", Value::from(sid.as_str()));
            d.set("id", Value::from(id.as_str()));
            d.set("owner", user.clone());
            d.set("modified_by", user);
            d.set("ip_address", get("session_ip"));
            d.set("last_updated", get("last_updated"));
            d.set(
                "is_current",
                Value::Json(Json::Bool(current.as_deref() == Some(sid.as_str()))),
            );
            d.set("session_created", get("creation"));
            d.set("user_agent", get("user_agent"));
            out.push(d);
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<'a>(
        _ctx: &'a mut Ctx,
        _doc: &'a Document,
    ) -> BoxFuture<'a, FrappeResult<Vec<Document>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn val<'a>(_ctx: &'a mut Ctx, _doc: &'a Document) -> BoxFuture<'a, FrappeResult<Value>> {
        Box::pin(async { Ok(Value::Null) })
    }

    #[test]
    fn registry_skeleton() {
        let mut reg = VirtualRegistry::default();
        assert!(reg.get_child("User", "active_sessions").is_none());
        reg.child("User", "active_sessions", rows);
        assert!(
            VirtualRegistry::builtin()
                .get_child("User", "active_sessions")
                .is_some()
        );
        reg.field("Scheduled Job Type", "next_execution", val);
        assert!(reg.get_child("User", "active_sessions").is_some());
        assert!(reg.get_child("User", "roles").is_none());
        assert!(
            reg.get_field("Scheduled Job Type", "next_execution")
                .is_some()
        );
        assert!(format!("{reg:?}").contains("active_sessions"));
    }
}
