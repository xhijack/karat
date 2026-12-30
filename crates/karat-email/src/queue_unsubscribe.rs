//! The unsubscribe link (`frappe/email/queue.py:unsubscribe`).

use karat_core::{BoxFuture, Ctx, ExcType, MsgPrint};
use karat_doc::DocState;
use karat_http::response::{WebPageOpts, respond_as_web_page};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.email.queue.unsubscribe", unsubscribe)
            .allow_guest()
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", ParamType::Str),
                Param::optional("email", ParamType::Str),
                Param::optional("token", ParamType::Str),
            ]),
    );
}

/// All arguments come from the signed query ([`karat_auth::verified_command::verify_request`]); a guest
/// cannot stop another person's emails without the link.
fn unsubscribe<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if !karat_auth::verified_command::verify_request(ctx).await? {
            return Ok(None);
        }
        let email = match args.str("token").filter(|t| !t.is_empty()) {
            Some(token) => decrypt(ctx, token).await?,
            None => args.str("email").unwrap_or("None").to_owned(),
        };
        let (doctype, name) = (
            args.str("doctype").unwrap_or_default(),
            args.str("name").unwrap_or_default(),
        );
        let mut st = DocState::new_doc(ctx, "Email Unsubscribe").await?;
        st.doc.set("email", email.as_str());
        st.doc.set("reference_doctype", doctype);
        st.doc.set("reference_name", name);
        st.flags.ignore_permissions = true;
        match karat_doc::lifecycle::insert(ctx, &mut st).await {
            Ok(()) => ctx.db.commit_and_chain().await?,
            Err(e) if e.exc == ExcType::DuplicateEntryError => {
                ctx.db.rollback_and_chain().await?;
            }
            Err(e) => return Err(e),
        }
        ctx.flush_after_commit().await;
        respond_as_web_page(
            ctx,
            "Unsubscribed",
            &format!("{email} has left the conversation in {doctype} {name}"),
            WebPageOpts {
                indicator_color: Some("green".into()),
                ..WebPageOpts::default()
            },
        );
        Ok(None)
    })
}

/// `frappe.utils.password.decrypt(token)`.
async fn decrypt(ctx: &mut Ctx, token: &str) -> karat_core::FrappeResult<String> {
    let key = karat_auth::crypto::get_encryption_key(ctx).await?;
    karat_auth::crypto::fernet_decrypt(token, &key).map_err(|_| {
        ctx.throw_with(
            MsgPrint::new("Encryption key is invalid! Please check site_config.json")
                .raise(ExcType::ValidationError)
                .indicator("red"),
        )
    })
}
