//! Environment of the query engine for requests (FR-DB-1, M2-D6): [`QueryEnv`] for `Ctx`.
//!
//! - [`CtxEnv`] (`Ctx` as a `QueryEnv`; a newtype because of the orphan rule): meta through [`crate::get_meta`], table
//!   columns through [`crate::schema::table_columns`], the request transaction, no permissions (`perm()` = `None`, the
//!   counterpart of `ignore_permissions=True`).
//!
//! Paths with permissions (`frappe.get_list`, reportview, Notification Log, kanban) use `karat_perm::PermEnv`
//! (`QueryEnv` + `QueryPermission`, M2-D6), which delegates meta and table columns to [`CtxEnv`].

use crate::MetaError;
use karat_core::{BoxFuture, Ctx, DocMeta, FrappeError, Message, Tx};
use karat_db::query::{QueryEnv, QueryError, QueryPermission, QueryResult};
use std::sync::Arc;
use time::{PrimitiveDateTime, Weekday};

/// `frappe.get_meta(doctype)`: DocType does not exist -> `None` (the engine picks the upstream error).
async fn meta_of(ctx: &mut Ctx, doctype: &str) -> QueryResult<Option<Arc<DocMeta>>> {
    match crate::get_meta(ctx, doctype).await {
        Ok(m) => Ok(Some(m)),
        Err(MetaError::NotFound { doctype: dt, .. }) if dt == "DocType" => Ok(None),
        Err(e) => Err(QueryError::Frappe(FrappeError::from(e))),
    }
}

/// `frappe.db.get_table_columns(doctype)`: empty -> `None` (no such table).
async fn columns_of(ctx: &mut Ctx, doctype: &str) -> QueryResult<Option<Arc<Vec<String>>>> {
    let cols = crate::schema::table_columns(ctx, doctype).await?;
    Ok((!cols.is_empty()).then_some(cols))
}

/// `utils/data.py:get_first_day_of_the_week()`: System Settings `first_day_of_the_week` or `Sunday`.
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

/// `frappe.msgprint` that happens while a query is being built ([`QueryEnv::log_message`], nested filters in
/// `database/query.py:Engine.apply_filters`): the request's `message_log`, unless `flags.mute_messages`.
pub fn log_message(ctx: &mut Ctx, msg: Message) {
    if !ctx.flags.mute_messages {
        ctx.message_log.push(msg);
    }
}

/// `Ctx` as a [`QueryEnv`] without permissions (`frappe.get_all`, internal callers).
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
