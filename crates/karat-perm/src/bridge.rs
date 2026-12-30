//! Implementation of `karat_http::PermBridge` (M2-D7): permission services for the crates below `karat-perm`
//! (`karat-http` `handle_does_not_exist_error`, kanban and `masked_fields` of `karat-meta` form meta). `karat-cli`
//! registers it with `reg.perm_bridge(Arc::new(karat_perm::Bridge))`.

use crate::errors;
use crate::query::PermEnv;
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_http::PermBridge;
use serde_json::Value as Json;

/// `karat_http::PermBridge` on top of `karat-perm`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Bridge;

impl PermBridge for Bridge {
    fn check_doctype_permission<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        doctype: &'a str,
        ptype: &'a str,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(errors::check_doctype_permission(ctx, doctype, ptype))
    }

    fn list_values<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        doctype: &'a str,
        fields: &'a [&'a str],
        filters: &'a Json,
    ) -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>> {
        Box::pin(list_values(ctx, doctype, fields, filters))
    }

    fn masked_fields<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        meta: &'a DocMeta,
        parenttype: Option<&'a str>,
    ) -> BoxFuture<'a, FrappeResult<Vec<String>>> {
        Box::pin(async move {
            Ok(crate::fields::masked_fields(ctx, meta, parenttype)
                .await?
                .iter()
                .filter_map(|df| df.fieldname().map(str::to_owned))
                .collect())
        })
    }
}

/// `frappe.get_list(doctype, fields=fields, filters=filters)` with the permissions of the session user.
/// `PermissionError` is swallowed (`Ok(None)`); its `frappe.throw` message stays in `message_log` as upstream
/// (`desk/form/meta.py:load_kanban_column_fields`).
pub async fn list_values(
    ctx: &mut Ctx,
    doctype: &str,
    fields: &[&str],
    filters: &Json,
) -> FrappeResult<Option<Vec<karat_db::Row>>> {
    let args = ExecuteArgs::new()
        .set(
            "fields",
            Json::Array(
                fields
                    .iter()
                    .map(|f| Json::String((*f).to_owned()))
                    .collect(),
            ),
        )
        .set("filters", filters.clone());
    let result = {
        let mut env = PermEnv::new(ctx, None);
        DatabaseQuery { doctype }
            .execute_dicts(&mut env, &args)
            .await
    };
    match result {
        Ok(rows) => Ok(Some(rows)),
        Err(e) => {
            let mut err = FrappeError::from(e);
            if err.exc.is_a(ExcType::PermissionError) {
                ctx.absorb_pending_message(&mut err);
                return Ok(None);
            }
            Err(err)
        }
    }
}
