//! `frappe/share.py` (M5 S14, C1 pemilik tunggal DocShare, M5-D13): `add_docshare` (dipakai `assign_to._add`,
//! S17 `share_with_self`, S19), `set_docshare_permission`, `check_share_permission`, `validate_user_access`,
//! `get_share_name`, `notify_assignment` share. Method whitelisted (`frappe.share.add`, `set_permission`,
//! `get_users`) ada di `karat-desk/src/timeline/share.rs`; controller DocShare di [`crate::docshare`].

use crate::DocState;
use karat_core::{Ctx, Document, FrappeResult, Value};

/// Hak yang diberikan `add_docshare` (argumen bernama `read, write, submit, share, everyone, notify`). `read` selalu
/// 1 di upstream ("always add read, since you are adding!").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocShareArgs {
    pub read: bool,
    pub write: bool,
    pub submit: bool,
    pub share: bool,
    pub everyone: bool,
    pub notify: bool,
}

/// `add_docshare(doctype, name, user=None, read=1, write=0, submit=0, share=0, everyone=0, flags=None, notify=0)`
/// (`share.py` 60-101); `ignore_permissions` = `flags={"ignore_share_permission": True}`.
pub async fn add_docshare(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    user: Option<&str>,
    args: DocShareArgs,
    ignore_permissions: bool,
) -> FrappeResult<Document> {
    let user = match user {
        Some(u) if !u.is_empty() => u.to_owned(),
        _ => ctx.user.clone(),
    };
    let mut st = DocState::new_doc(ctx, "DocShare").await?;
    st.doc.set("user", Value::from(user.as_str()));
    st.doc.set("share_doctype", Value::from(doctype));
    st.doc.set("share_name", Value::from(name));
    st.doc.set("everyone", Value::Int(i64::from(args.everyone)));
    st.doc.set("read", Value::Int(1));
    st.doc.set("write", Value::Int(i64::from(args.write)));
    st.doc.set("submit", Value::Int(i64::from(args.submit)));
    st.doc.set("share", Value::Int(i64::from(args.share)));
    // Badan sementara commit pertama S14 (M5-D7 a): DocShare masih `Unported`, jadi insert dijawab D-4 lewat
    // pagar status controller; `ignore_permissions` (flag `ignore_share_permission`) dipakai controller DocShare.
    let _ = ignore_permissions;
    st.flags.ignore_permissions = true;
    crate::lifecycle::insert(ctx, &mut st).await?;
    Ok(st.doc)
}
