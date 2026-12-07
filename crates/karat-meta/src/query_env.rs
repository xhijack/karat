//! Lingkungan mesin query untuk request (FR-DB-1, M2-D6): [`QueryEnv`] untuk `Ctx`.
//!
//! - [`CtxEnv`] (`Ctx` sebagai `QueryEnv`; newtype karena aturan orphan): meta lewat [`crate::get_meta`], kolom
//!   tabel lewat [`crate::schema::table_columns`], transaksi request, tanpa permission (`perm()` = `None`, padanan
//!   `ignore_permissions=True`).
//! - [`AdminQueryEnv`]: lingkungan yang sama dengan jawaban permission Administrator dari meta
//!   (`karat_db::query::administrator_doc_plan`). STUB S-QUERY-01: user lain dijawab D-4 sampai `karat-perm`
//!   (M2 S8/S9) menyediakan `QueryPermission` nyata.

use crate::MetaError;
use karat_core::{BoxFuture, Ctx, DocMeta, FrappeError, Message, Tx};
use karat_db::query::{
    CondPlan, CondRequest, DocPlan, DocPlanRequest, PermPlan, PermTable, PlanRequest, PlanType,
    QueryEnv, QueryError, QueryPermission, QueryResult, administrator_doc_plan_for,
};
use std::sync::Arc;
use time::{PrimitiveDateTime, Weekday};

/// `frappe.get_meta(doctype)`: DocType tidak ada -> `None` (mesin memilih error upstream).
async fn meta_of(ctx: &mut Ctx, doctype: &str) -> QueryResult<Option<Arc<DocMeta>>> {
    match crate::get_meta(ctx, doctype).await {
        Ok(m) => Ok(Some(m)),
        Err(MetaError::NotFound { doctype: dt, .. }) if dt == "DocType" => Ok(None),
        Err(e) => Err(QueryError::Frappe(FrappeError::from(e))),
    }
}

/// `frappe.get_meta(doctype)` untuk DocType yang tidak ada: `DoesNotExistError` 404 `DocType X not found`.
fn doctype_not_found(doctype: &str) -> QueryError {
    QueryError::Frappe(
        FrappeError::throw(
            karat_core::ExcType::DoesNotExistError,
            format!("DocType {doctype} not found"),
        )
        .with_doctype("DocType"),
    )
}

/// `frappe.db.get_table_columns(doctype)`: kosong -> `None` (tabel tidak ada).
async fn columns_of(ctx: &mut Ctx, doctype: &str) -> QueryResult<Option<Arc<Vec<String>>>> {
    let cols = crate::schema::table_columns(ctx, doctype).await?;
    Ok((!cols.is_empty()).then_some(cols))
}

/// `utils/data.py:get_first_day_of_the_week()`: System Settings `first_day_of_the_week` atau `Sunday`.
fn first_day(ctx: &Ctx) -> Weekday {
    match ctx
        .system_settings
        .get_str("first_day_of_the_week")
        .unwrap_or("")
    {
        "Monday" => Weekday::Monday,
        "Tuesday" => Weekday::Tuesday,
        "Wednesday" => Weekday::Wednesday,
        "Thursday" => Weekday::Thursday,
        "Friday" => Weekday::Friday,
        "Saturday" => Weekday::Saturday,
        _ => Weekday::Sunday,
    }
}

/// `frappe.msgprint` yang terjadi di tengah pembangunan query ([`QueryEnv::log_message`], filter bersarang
/// `database/query.py:Engine.apply_filters`): `message_log` request, kecuali `flags.mute_messages`.
pub fn log_message(ctx: &mut Ctx, msg: Message) {
    if !ctx.flags.mute_messages {
        ctx.message_log.push(msg);
    }
}

/// `Ctx` sebagai [`QueryEnv`] tanpa permission (`frappe.get_all`, pemanggil internal).
pub struct CtxEnv<'c> {
    ctx: &'c mut Ctx,
}

impl<'c> CtxEnv<'c> {
    pub fn new(ctx: &'c mut Ctx) -> Self {
        Self { ctx }
    }
}

impl QueryEnv for CtxEnv<'_> {
    fn meta<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>> {
        Box::pin(meta_of(self.ctx, doctype))
    }

    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>> {
        Box::pin(columns_of(self.ctx, doctype))
    }

    fn tx(&mut self) -> &mut Tx {
        &mut self.ctx.db
    }

    fn session_user(&self) -> &str {
        &self.ctx.user
    }

    fn now(&self) -> QueryResult<PrimitiveDateTime> {
        Ok(self.ctx.now()?)
    }

    fn first_day_of_week(&self) -> Weekday {
        first_day(self.ctx)
    }

    fn perm(&mut self) -> Option<&mut dyn QueryPermission> {
        None
    }

    fn log_message(&mut self, msg: Message) {
        log_message(self.ctx, msg);
    }
}

/// [`QueryEnv`] request dengan jawaban permission Administrator (STUB S-QUERY-01).
pub struct AdminQueryEnv<'c> {
    ctx: &'c mut Ctx,
}

impl<'c> AdminQueryEnv<'c> {
    pub fn new(ctx: &'c mut Ctx) -> Self {
        Self { ctx }
    }
}

impl QueryEnv for AdminQueryEnv<'_> {
    fn meta<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>> {
        Box::pin(meta_of(self.ctx, doctype))
    }

    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>> {
        Box::pin(columns_of(self.ctx, doctype))
    }

    fn tx(&mut self) -> &mut Tx {
        &mut self.ctx.db
    }

    fn session_user(&self) -> &str {
        &self.ctx.user
    }

    fn now(&self) -> QueryResult<PrimitiveDateTime> {
        Ok(self.ctx.now()?)
    }

    fn first_day_of_week(&self) -> Weekday {
        first_day(self.ctx)
    }

    fn perm(&mut self) -> Option<&mut dyn QueryPermission> {
        Some(self)
    }

    fn log_message(&mut self, msg: Message) {
        log_message(self.ctx, msg);
    }
}

impl QueryPermission for AdminQueryEnv<'_> {
    fn user(&self) -> &str {
        &self.ctx.user
    }

    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>> {
        Box::pin(async move {
            if self.ctx.user != "Administrator" {
                // STUB S-QUERY-01: permission jalur baca (role, permlevel, User Permission, if_owner, share,
                // permission_query_conditions) untuk user selain Administrator belum di-port.
                return Err(QueryError::unsupported(format!(
                    "permission query list untuk user selain Administrator ({})",
                    self.ctx.user
                )));
            }
            let istable = match meta_of(self.ctx, req.doctype).await? {
                Some(m) => m.istable(),
                None => false,
            };
            // `parent_doctype if parent_doctype and frappe.is_table(doctype)`: permission dari parent, JOIN tabel
            // parent kecuali parent Single (`Engine.add_permission_conditions`).
            let parent = req.parent_doctype.filter(|_| istable);
            // `has_child_permission`: `frappe.get_meta(parent_doctype)` (tidak ada -> 404).
            let permission_table = match parent {
                None => PermTable::Own,
                Some(p) => match meta_of(self.ctx, p).await? {
                    Some(m) if m.issingle() => PermTable::SingleParent,
                    Some(_) => PermTable::JoinParent,
                    None => return Err(doctype_not_found(p)),
                },
            };
            Ok(PermPlan {
                user: self.ctx.user.clone(),
                doctype: req.doctype.to_owned(),
                parent_doctype: parent.map(str::to_owned),
                has_select: true,
                permission_doctype: parent.unwrap_or(req.doctype).to_owned(),
                permission_table,
                ptype: PlanType::Read,
                ignore_user_permissions: req.ignore_user_permissions,
                reference_doctype: req.reference_doctype.map(str::to_owned),
            })
        })
    }

    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>> {
        Box::pin(async move {
            let Some(meta) = meta_of(self.ctx, req.doctype).await? else {
                return Err(doctype_not_found(req.doctype));
            };
            // Child table dengan `parenttype`: field menurut DocPerm parent (`get_permitted_fields(parenttype=)`).
            let parent = match req.parenttype {
                Some(p) if meta.istable() => meta_of(self.ctx, p).await?,
                _ => None,
            };
            let mut plan = administrator_doc_plan_for(&meta, req.doctype, parent.as_deref());
            plan.parenttype = req.parenttype.map(str::to_owned);
            Ok(Arc::new(plan))
        })
    }

    fn conditions<'a>(&'a mut self, _req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>> {
        // Administrator: role penuh, tanpa User Permission dan tanpa hook (`allow_everything`).
        Box::pin(async move { Ok(CondPlan::Unrestricted) })
    }
}
