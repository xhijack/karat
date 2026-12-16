//! Child table virtual dan nilai field virtual (M5-D1 c, M5-D12, K-G2-8): registri kecil per `(DocType, fieldname)`,
//! bukan Virtual DocType umum. Padanan properti controller yang dibaca `BaseDocument.get_valid_dict`/`as_dict`
//! untuk `df.is_virtual` (`model/base_document.py`), mis. `User.active_sessions` (`core/doctype/user/user.py`
//! 160-195, child `User Session Display`) dan `Scheduled Job Type.next_execution`.
//!
//! Pemakaian (S7): [`crate::load::get_doc_by`] menghitung child virtual terdaftar saat dokumen dimuat (upstream:
//! `cached_property`/`computed_ct_prop` yang dievaluasi `as_dict`, `model/document.py:_update_computed_ct_prop`;
//! nilainya hanya bergantung pada dokumen dan `frappe.session`, jadi dihitung lebih awal tidak terlihat dari luar) dan
//! nilai field virtual terdaftar; [`crate::serialize::as_dict`] menserialkan baris yang sudah dihitung; baris klien
//! untuk child virtual terdaftar diabaikan saat simpan seperti `update_child_table` (`df.is_virtual`) dan
//! `get_all_children` (`_non_computed_table_fieldnames`). Field/child virtual yang tidak terdaftar tetap D-4 (baris
//! registri S-DOC-16). S11 menambah `Scheduled Job Type.next_execution` di [`VirtualRegistry::builtin`].

use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Pembangkit baris child virtual: `fn(ctx, induk) -> baris` (baris sudah ber-`parent`/`parentfield`/`parenttype`/
/// `idx`, padanan `_init_child`).
pub type VirtualChildFn =
    for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<Vec<Document>>>;

/// Pembangkit nilai field virtual: `fn(ctx, dokumen) -> nilai`.
pub type VirtualFieldFn =
    for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<Value>>;

/// Registri child dan field virtual yang di-port, kunci `(doctype, fieldname)`.
#[derive(Default, Clone)]
pub struct VirtualRegistry {
    children: HashMap<(String, String), VirtualChildFn>,
    fields: HashMap<(String, String), VirtualFieldFn>,
}

impl std::fmt::Debug for VirtualRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualRegistry")
            .field("children", &self.children.keys().collect::<Vec<_>>())
            .field("fields", &self.fields.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl VirtualRegistry {
    /// Registri bawaan Karat: `User.active_sessions` (S7, K-G2-8); S11 menambah `Scheduled Job Type.next_execution`.
    pub fn builtin() -> Self {
        let mut reg = Self::default();
        reg.child("User", "active_sessions", active_sessions);
        // M5 S11: properti `ScheduledJobType.next_execution` (`scheduled_job_type.py` 103-105).
        reg.field(
            "Scheduled Job Type",
            "next_execution",
            crate::scheduled_job_type::next_execution_field,
        );
        // M5 S20: properti `SubmissionQueue.created_at`/`enqueued_by` (`submission_queue.py` 36-42).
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
        reg
    }

    /// Daftarkan child table virtual `doctype.fieldname`.
    pub fn child(&mut self, doctype: &str, fieldname: &str, f: VirtualChildFn) -> &mut Self {
        self.children
            .insert((doctype.to_owned(), fieldname.to_owned()), f);
        self
    }

    /// Daftarkan field virtual `doctype.fieldname`.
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

/// Pasang registri proses ini (komposisi, sekali saat start). Gagal (registri dikembalikan) bila sudah terpasang atau
/// [`registry`] sudah dibaca.
pub fn install(reg: VirtualRegistry) -> Result<(), Box<VirtualRegistry>> {
    REGISTRY.set(reg).map_err(Box::new)
}

/// Registri terpasang, atau [`VirtualRegistry::builtin`] bila belum ada yang dipasang.
pub fn registry() -> &'static VirtualRegistry {
    REGISTRY.get_or_init(VirtualRegistry::builtin)
}

/// `User.active_sessions` (`core/doctype/user/user.py` 160-195, `cached_property`): kosong bila `self.name !=
/// frappe.session.user` ("sec: only allow users to see their sessions"); selain itu `SELECT user, sessiondata, sid
/// FROM tabSessions WHERE user = <name>` tanpa ORDER BY, satu baris per sesi `{name: sid, id: sid[:4] + "*" * 10,
/// owner, modified_by, ip_address: data.session_ip, last_updated: data.last_updated, is_current: sid ==
/// hash_sid(frappe.session.sid), session_created: data.creation, user_agent: data.user_agent}` (`frappe.parse_json`,
/// key yang tidak ada menjadi None). Baris dibungkus `_init_child` oleh pemanggil ([`crate::load`]).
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
            // `frappe.parse_json(session.sessiondata)` lalu `data.session_ip`: selain dict -> AttributeError.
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
    fn registri_kerangka() {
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
