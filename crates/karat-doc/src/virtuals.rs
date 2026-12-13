//! Child table virtual dan nilai field virtual (M5-D1 c, M5-D12, K-G2-8): registri kecil per `(DocType, fieldname)`,
//! bukan Virtual DocType umum. Padanan properti controller yang dibaca `BaseDocument.get_valid_dict`/`as_dict`
//! untuk `df.is_virtual` (`model/base_document.py`), mis. `User.active_sessions` (`core/doctype/user/user.py`
//! 160-195, child `User Session Display`) dan `Scheduled Job Type.next_execution`.
//!
//! Kerangka S1: tipe dan registri kosong, belum dibaca `load.rs`/`serialize.rs`/`child.rs`. Pengisian dan pemakaian
//! milik S7 (`active_sessions`) dan S11 (`next_execution`); field/child virtual lain tetap D-4 (baris registri
//! S-DOC-16).

use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use std::collections::HashMap;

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
    /// Registri bawaan Karat (kerangka S1: kosong; S7 dan S11 menambah barisnya).
    pub fn builtin() -> Self {
        Self::default()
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
        let mut reg = VirtualRegistry::builtin();
        assert!(reg.get_child("User", "active_sessions").is_none());
        reg.child("User", "active_sessions", rows);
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
