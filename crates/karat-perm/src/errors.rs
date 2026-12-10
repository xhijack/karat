//! Exception permission (FR-PERM-1, docs/m2/perm.md 2.11): `permissions.py:check_doctype_permission`,
//! `frappe/__init__.py:has_permission(throw=True)`, `Document.check_permission`, `_handle_permission_failure`,
//! `raise_no_permission_to`.

use crate::bold;
use crate::check::{HasPerm, Target, has_permission};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult};

/// `raise frappe.PermissionError` (tanpa pesan, tanpa `msgprint`).
fn permission_error() -> FrappeError {
    FrappeError::new(ExcType::PermissionError, "")
}

/// `permissions.py:check_doctype_permission(doctype, ptype)`: simpan `message_log`, kosongkan, lalu
/// `frappe.has_permission(doctype, ptype, throw=True, ignore_share_permissions=True)`.
///
/// - Lolos: `message_log` dipulihkan (log yang terkumpul selama pemeriksaan dibuang).
/// - `PermissionError`: `flags.disable_traceback = True`, `message_log` berisi log izin baru (pesan lama hilang,
///   perm.md jebakan 18), `flags.error_message` = `No permission for <doctype>`.
/// - Exception lain menembus tanpa memulihkan `message_log`.
pub async fn check_doctype_permission(
    ctx: &mut Ctx,
    doctype: &str,
    ptype: &str,
) -> FrappeResult<()> {
    let saved = std::mem::take(&mut ctx.message_log);
    let req = HasPerm {
        ignore_share: true,
        ..HasPerm::new(doctype, ptype)
    };
    match has_permission_or_throw(ctx, req).await {
        Ok(_) => {
            ctx.message_log = saved;
            Ok(())
        }
        Err(e) => {
            if e.exc.is_a(ExcType::PermissionError) {
                ctx.flags.disable_traceback = true;
            }
            Err(e)
        }
    }
}

/// `frappe/__init__.py:has_permission(doctype, ptype, doc, user, throw=True, ...)`: `print_logs = throw`. Gagal: bila
/// ada dokumen, `check_doctype_permission(doctype, ptype)` dulu; lalu `flags.error_message = "No permission for
/// <doctype>[ <name>]"` dan `PermissionError` tanpa pesan. `req.print_logs` diabaikan (selalu True).
pub async fn has_permission_or_throw(ctx: &mut Ctx, req: HasPerm<'_>) -> FrappeResult<bool> {
    let req = HasPerm {
        print_logs: true,
        ..req
    };
    if has_permission(ctx, req).await? {
        return Ok(true);
    }
    let label = match req.target {
        Target::None => req.doctype.to_owned(),
        Target::Name(n) => format!("{} {n}", req.doctype),
        Target::Doc(d) => format!(
            "{} {}",
            req.doctype,
            d.get("name")
                .map(crate::sql::py_str)
                .unwrap_or_else(|| "None".into())
        ),
    };
    if !matches!(req.target, Target::None) {
        Box::pin(check_doctype_permission(ctx, req.doctype, req.ptype)).await?;
    }
    ctx.flags.error_message = Some(format!("No permission for {label}"));
    Err(permission_error())
}

/// `Document.check_permission(permtype)`: `Document.has_permission` (dilewati bila `flags.ignore_permissions`) lalu,
/// bila gagal, `_handle_permission_failure`: `check_doctype_permission(parenttype bila child, selain itu doctype,
/// ptype)` dan `raise_no_permission_to(ptype)` (`flags.error_message = "You need the '<ptype>' permission on
/// <strong><doctype></strong> <name> to perform this action."`, child memakai parent).
pub async fn check_permission(ctx: &mut Ctx, doc: &Document, ptype: &str) -> FrappeResult<()> {
    if doc.flags.ignore_permissions {
        return Ok(());
    }
    if has_permission(ctx, HasPerm::new(&doc.doctype, ptype).doc(doc)).await? {
        return Ok(());
    }
    let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
    let parenttype = if meta.istable() {
        doc.get("parenttype")
            .filter(|v| karat_core::meta::value_truthy(Some(v)))
            .map(crate::sql::py_str)
    } else {
        None
    };
    let check_dt = parenttype.clone().unwrap_or_else(|| doc.doctype.clone());
    check_doctype_permission(ctx, &check_dt, ptype).await?;
    Err(raise_no_permission_to(
        ctx,
        doc,
        parenttype.as_deref(),
        ptype,
    ))
}

/// `Document.raise_no_permission_to(perm_type)`.
fn raise_no_permission_to(
    ctx: &mut Ctx,
    doc: &Document,
    parenttype: Option<&str>,
    ptype: &str,
) -> FrappeError {
    ctx.flags.error_message = Some(no_permission_message(doc, parenttype, ptype));
    permission_error()
}

/// Teks `flags.error_message` `raise_no_permission_to`: `.format(_(perm_type), frappe.bold(_(doctype)), name or "")`
/// (`frappe/model/document.py`), jadi nama falsy (`None`, `0`, `0.0`, `False`, `""`) menjadi teks kosong (temuan
/// review L1a-23); child memakai `parent` induk.
fn no_permission_message(doc: &Document, parenttype: Option<&str>, ptype: &str) -> String {
    let (doctype, name) = match parenttype {
        Some(p) => (p.to_owned(), doc.get("parent")),
        None => (doc.doctype.clone(), doc.get("name")),
    };
    let name = name
        .filter(|v| karat_core::meta::value_truthy(Some(v)))
        .map(crate::sql::py_str)
        .unwrap_or_default();
    format!(
        "You need the '{ptype}' permission on {} {name} to perform this action.",
        bold(&doctype)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Value;
    use serde_json::json;

    /// L1a-23: `name or ""` (oracle: user_perm insert KT Simple name 0 -> `... <strong>KT Simple</strong>  to perform
    /// this action.`).
    #[test]
    fn nama_falsy_menjadi_kosong() {
        for v in [
            Value::Int(0),
            Value::Float(0.0),
            Value::Json(json!(false)),
            Value::from(""),
            Value::Null,
            Value::Json(json!([])),
        ] {
            let mut d = Document::new("KT Simple");
            d.set("name", v.clone());
            assert_eq!(
                no_permission_message(&d, None, "create"),
                "You need the 'create' permission on <strong>KT Simple</strong>  to perform this action.",
                "{v:?}"
            );
        }
        let mut d = Document::new("KT Simple");
        d.set("name", Value::Int(7));
        assert_eq!(
            no_permission_message(&d, None, "write"),
            "You need the 'write' permission on <strong>KT Simple</strong> 7 to perform this action."
        );
        let mut c = Document::new("KT Child");
        c.set("name", Value::from("row"));
        c.set("parent", Value::Json(json!(false)));
        assert_eq!(
            no_permission_message(&c, Some("KT Parent"), "write"),
            "You need the 'write' permission on <strong>KT Parent</strong>  to perform this action."
        );
        c.set("parent", Value::from("p-1"));
        assert_eq!(
            no_permission_message(&c, Some("KT Parent"), "write"),
            "You need the 'write' permission on <strong>KT Parent</strong> p-1 to perform this action."
        );
    }
}
