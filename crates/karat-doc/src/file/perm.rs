//! `core/doctype/file/file.py:has_permission(doc, ptype, user)` (1129-1166), the File `has_permission` hook. Used
//! by the controller (`validate_private_file_access`) and `handler.upload_file` (`library_file_name`); its
//! registration in `karat_sdk::perm_hooks` for the general `frappe.has_permission("File", ...)` belongs to S11
//! (`karat_perm::hooks`).

use crate::pyval;
use karat_core::{Ctx, Document, ExcType, FrappeResult, Value};
use karat_perm::HasPerm;

/// Hook result for the File `doc` (`user` None = session user).
pub async fn has_permission(
    ctx: &mut Ctx,
    doc: &Document,
    ptype: &str,
    user: Option<&str>,
) -> FrappeResult<bool> {
    let user = user.map_or_else(|| ctx.user.clone(), str::to_owned);
    if user == "Administrator" {
        return Ok(true);
    }
    let get = |f: &str| doc.get(f).cloned().unwrap_or(Value::Null);
    if !pyval::truthy(&get("is_private")) && matches!(ptype, "read" | "select") {
        return Ok(true);
    }
    if user != "Guest" && pyval::cstr(&get("owner")) == user {
        return Ok(true);
    }
    if user != "Guest" && matches!(ptype, "read" | "write" | "share" | "submit") {
        let name = pyval::cstr(&get("name"));
        let shared =
            karat_perm::share::get_shared(ctx, "File", &user, &[ptype], Some(&name), None).await?;
        if !shared.is_empty() {
            return Ok(true);
        }
    }
    let (dt, dn) = (get("attached_to_doctype"), get("attached_to_name"));
    if !(pyval::truthy(&dt) && pyval::truthy(&dn)) {
        return Ok(false);
    }
    let (dt, dn) = (pyval::cstr(&dt), pyval::cstr(&dn));
    let ref_doc = match crate::load::get_doc(ctx, &dt, &dn, false).await {
        Ok(Some(loaded)) => loaded.doc,
        Ok(None) => {
            // `except frappe.DoesNotExistError: frappe.clear_last_message()`.
            ctx.clear_last_message();
            return Ok(false);
        }
        Err(e) if matches!(e.exc, ExcType::ImportError | ExcType::ModuleNotFoundError) => {
            return Ok(false);
        }
        Err(e) if e.exc == ExcType::DoesNotExistError => {
            ctx.clear_last_message();
            return Ok(false);
        }
        Err(e) => return Err(e),
    };
    let rtype = if matches!(ptype, "write" | "create" | "delete") {
        "write"
    } else {
        "read"
    };
    karat_perm::has_permission(ctx, HasPerm::new(&dt, rtype).doc(&ref_doc).user(&user)).await
}
