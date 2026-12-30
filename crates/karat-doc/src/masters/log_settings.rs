//! Log Settings (`core/doctype/log_settings/log_settings.py`). The search for log DocTypes is in
//! `karat_desk::search::queries`.

use super::dbapi::{self, get_all};
use crate::controller::{ControllerRegistry, DocController, Event, core_manifest};
use crate::{DocState, child, guard, pyval};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, MsgPrint, Value};
use karat_db::query::ExecuteArgs;
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::sync::Arc;

pub const DOCTYPE: &str = "Log Settings";
const LOGS: &str = "logs_to_clear";

struct LogSettings;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(LogSettings));
}

pub fn register_http(reg: &mut Registry) {
    reg.method(MethodSpec::new(
        "frappe.core.doctype.log_settings.log_settings.has_unseen_error_log",
        has_unseen_error_log,
    ));
}

impl DocController for LogSettings {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::Validate {
                return Err(dbapi::unclaimed(DOCTYPE, ev));
            }
            remove_unsupported(ctx, st)?;
            deduplicate(st);
            add_defaults(ctx, st).await?;
            Ok(None)
        })
    }
}

/// `_supports_log_clearing`: core DocType classes that have `clear_old_logs`.
pub fn supports_log_clearing(doctype: &str) -> FrappeResult<bool> {
    let class = core_manifest()?.get(doctype);
    Ok(class.is_some_and(|c| c.fingerprints.contains_key("method:clear_old_logs")))
}

fn ref_doctype(row: &Document) -> String {
    row.get("ref_doctype").map(pyval::cstr).unwrap_or_default()
}

fn rows(st: &mut DocState) -> &mut Vec<Document> {
    st.doc.children.entry(LOGS.to_owned()).or_default()
}

/// `Document.remove(row)`: the row is dropped, the rest is renumbered.
fn retain(st: &mut DocState, keep: impl FnMut(&Document) -> bool) {
    let rows = rows(st);
    let before = rows.len();
    rows.retain(keep);
    if rows.len() != before {
        for (i, row) in (1_i64..).zip(rows.iter_mut()) {
            row.set("idx", Value::Int(i));
        }
    }
}

fn remove_unsupported(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let mut refused = BTreeSet::new();
    let doctypes: Vec<String> = rows(st).iter().map(ref_doctype).collect();
    for doctype in doctypes {
        if supports_log_clearing(&doctype)? {
            continue;
        }
        let mut message =
            format!("<strong>{doctype}</strong> does not support automated log clearing.");
        if ctx.site.config.truthy("developer_mode") {
            message
                .push_str("<br>Implement `clear_old_logs` method to enable auto error clearing.");
        }
        ctx.msgprint(MsgPrint::new(message).title("DocType not supported by Log Settings."))?;
        refused.insert(doctype);
    }
    retain(st, |row| !refused.contains(&ref_doctype(row)));
    Ok(())
}

fn deduplicate(st: &mut DocState) {
    let mut seen = BTreeSet::new();
    retain(st, |row| seen.insert(ref_doctype(row)));
}

/// `add_default_logtypes`: DocTypes from the `default_log_clearing_doctypes` hook that are not in the table yet.
async fn add_defaults(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let existing: BTreeSet<String> = rows(st).iter().map(ref_doctype).collect();
    let hooks = guard::hooks(ctx).await?;
    let Some(defaults) = hooks.dict("default_log_clearing_doctypes") else {
        return Ok(());
    };
    let mut added = Vec::new();
    for (doctype, days) in defaults {
        if existing.contains(doctype) || !supports_log_clearing(doctype)? {
            continue;
        }
        if !dbapi::exists(ctx, "DocType", &json!(doctype)).await? {
            continue;
        }
        // Dict hook values are merged across apps into a list; the last one wins.
        let days = days.as_array().and_then(|d| d.last()).unwrap_or(days);
        let days = crate::num::cint(&pyval::from_json(days));
        let row = Value::Json(json!({ "ref_doctype": doctype, "days": days }));
        child::append(&mut st.doc, &st.metas, LOGS, row)?;
        added.push(doctype.as_str());
    }
    if !added.is_empty() {
        let message = format!("Added default log doctypes: {}", added.join(","));
        ctx.msgprint(MsgPrint::new(message).alert())?;
    }
    Ok(())
}

fn has_unseen_error_log<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let args = ExecuteArgs::new()
            .set("filters", json!({ "seen": 0 }))
            .set("limit_page_length", json!(1));
        if get_all(ctx, crate::error_log::DOCTYPE, args)
            .await?
            .is_empty()
        {
            return Ok(None);
        }
        Ok(Some(json!({
            "show_alert": true,
            "message": "You have unseen <a href=\"/desk/List/Error%20Log/List\"> Error Logs </a>",
        })))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn doctype_log() {
        for doctype in ["Error Log", "Activity Log", "Route History"] {
            assert!(supports_log_clearing(doctype).unwrap(), "{doctype}");
        }
        for doctype in ["ToDo", "Bukan DocType"] {
            assert!(!supports_log_clearing(doctype).unwrap(), "{doctype}");
        }
    }
}
