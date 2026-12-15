//! Controller Has Role `Ported` (M5 S17, M5-D12; ADR 0004 varian D+): `frappe/core/doctype/has_role/has_role.py`.
//!
//! Satu hook, `before_insert`: hanya jalan bila Has Role di-`insert()` sebagai dokumen sendiri (mis.
//! `frappe.get_doc({"doctype": "Has Role", ...}).insert()`); baris child yang ikut disimpan bersama induknya
//! (`User.roles`, Role Profile, Custom Role, Page, Report) ditulis `db_insert` tanpa `before_insert`.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Has Role";

/// Event yang diklaim (manifest Has Role: `before_insert`).
pub const EVENTS: &[Event] = &[Event::BeforeInsert];

/// Controller Has Role.
pub struct HasRoleController;

/// Daftarkan Has Role `Ported` di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(HasRoleController));
}

impl DocController for HasRoleController {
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
                Event::BeforeInsert => before_insert(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "HasRoleController tidak mengklaim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Kondisi `frappe.db.exists` untuk satu kolom: None -> `IS NULL`, selain itu `= ?`.
fn cond(col: &str, v: &Value, params: &mut Vec<Value>) -> String {
    if matches!(v, Value::Null) {
        format!("`{col}` IS NULL")
    } else {
        params.push(v.clone());
        format!("`{col}` = ?")
    }
}

/// `str.format` satu nilai: None -> `"None"`, selain itu `cstr`.
fn py_format(v: &Value) -> String {
    if matches!(v, Value::Null) {
        "None".to_owned()
    } else {
        pyval::cstr(v)
    }
}

/// `before_insert` (23-25): `frappe.db.exists("Has Role", {"parent": self.parent, "role": self.role})` ->
/// "User '{0}' already has the role '{1}'" (`frappe.throw`, ValidationError).
async fn before_insert(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let parent = st.doc.get("parent").cloned().unwrap_or(Value::Null);
    let role = st.doc.get("role").cloned().unwrap_or(Value::Null);
    let mut params = Vec::new();
    let sql = format!(
        "SELECT `name` FROM `tabHas Role` WHERE {} AND {} LIMIT 1",
        cond("parent", &parent, &mut params),
        cond("role", &role, &mut params)
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    if rows.is_empty() {
        return Ok(());
    }
    Err(ctx.throw(
        ExcType::ValidationError,
        format!(
            "User '{}' already has the role '{}'",
            py_format(&parent),
            py_format(&role)
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kondisi_null_dan_nilai() {
        let mut params = Vec::new();
        assert_eq!(
            cond("parent", &Value::Null, &mut params),
            "`parent` IS NULL"
        );
        assert!(params.is_empty());
        assert_eq!(cond("role", &Value::from("X"), &mut params), "`role` = ?");
        assert_eq!(params.len(), 1);
    }

    #[test]
    fn registri_mengklaim_before_insert() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(HasRoleController.events(), EVENTS);
    }
}
