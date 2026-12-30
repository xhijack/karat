//! The referenced document of a Communication: the check before saving (`validate_reference`) and the update
//! afterwards (`update_parent_document_on_communication`).

use super::{DOCTYPE, fv, text};
use crate::guard::{Source, config_not_implemented};
use crate::lifecycle::{self, DbSetOpts};
use crate::validate::{PyDatetime, get_datetime};
use crate::{DocState, load, num, pyval};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::json;
use std::collections::HashSet;

/// `validate_reference()`.
pub(super) async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let (doctype, name) = (text(st, "reference_doctype"), fv(st, "reference_name"));
    if doctype.is_empty() || !pyval::truthy(&name) {
        return Ok(());
    }
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    if !pyval::truthy(&fv(st, "reference_owner")) {
        let (sql, name) = if meta.issingle() {
            let sql =
                "SELECT `value` AS `owner` FROM `tabSingles` WHERE `doctype`=? AND `field`='owner'";
            (sql.to_owned(), Value::from(doctype.as_str()))
        } else {
            let table = karat_db::quote_ident(&karat_db::table_name(&doctype));
            (format!("SELECT `owner` FROM {table} WHERE `name`=?"), name)
        };
        let rows = karat_db::sql(&mut ctx.db, &sql, &[name]).await?;
        let owner = rows.first().and_then(|r| r.get("owner")).cloned();
        st.doc.set("reference_owner", owner.unwrap_or(Value::Null));
    }
    if meta.istable() {
        let message = format!(
            "Cannot create a {} against a child document: {doctype}",
            text(st, "communication_type")
        );
        return Err(ctx.throw(ExcType::ValidationError, message));
    }
    if doctype == DOCTYPE && is_circular(ctx, st).await? {
        let message =
            "Please make sure the Reference Communication Docs are not circularly linked.";
        return Err(ctx.throw(ExcType::CircularLinkingError, message));
    }
    Ok(())
}

/// The chain of references between Communications is circular (DEV-117).
async fn is_circular(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let sql = "SELECT `reference_doctype`, `reference_name` FROM `tabCommunication` WHERE `name`=?";
    let mut seen = HashSet::from([text(st, "name")]);
    let mut next = text(st, "reference_name");
    // A direct reference to itself is checked at the next link of the chain.
    let mut is_first = true;
    loop {
        if !seen.insert(next.clone()) && !is_first {
            return Ok(true);
        }
        is_first = false;
        let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(next.as_str())]).await?;
        let Some(row) = rows.first() else {
            return Err(load::not_found(ctx, DOCTYPE, &next));
        };
        let part = |f: &str| row.get(f).map(pyval::cstr).unwrap_or_default();
        if part("reference_doctype") != DOCTYPE {
            return Ok(false);
        }
        next = part("reference_name");
    }
}

/// `get_parent_doc(doc)`.
pub async fn load_parent(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Option<DocState>> {
    let (doctype, name) = (text(st, "reference_doctype"), fv(st, "reference_name"));
    if doctype.is_empty() || !pyval::truthy(&name) {
        return Ok(None);
    }
    match load::get_doc_by(ctx, &doctype, &name, false).await? {
        Some(found) => Ok(Some(DocState::from_loaded(found.doc, found.metas))),
        None => Err(load::not_found(ctx, &doctype, &pyval::cstr(&name))),
    }
}

/// `update_parent_document_on_communication(doc)`. `on_communication_update`, `handle_hold_time`, and
/// `notify_communication` exist only in app controllers.
pub(super) async fn update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(mut parent) = load_parent(ctx, st).await? else {
        return Ok(());
    };
    let received = text(st, "sent_or_received") == "Received";
    let options = parent.meta().get_field("status").and_then(|f| f.options());
    let can_open = options.is_some_and(|o| o.lines().any(|o| o == "Open"));
    if can_open && received && text(&parent, "status") == "Replied" {
        let doctype = parent.doc.doctype.clone();
        if crate::dispatch::active_sources(ctx, &doctype)
            .await?
            .contains(&Source::AssignmentRule)
        {
            return Err(config_not_implemented(&doctype, Source::AssignmentRule));
        }
        set(ctx, &mut parent, "status", Value::from("Open")).await?;
    }
    first_response(ctx, &mut parent, st).await?;
    average_response(ctx, &mut parent, st).await?;
    lifecycle::notify_update(ctx, &parent);
    Ok(())
}

async fn set(ctx: &mut Ctx, parent: &mut DocState, field: &str, v: Value) -> FrappeResult<()> {
    lifecycle::db_set(ctx, parent, &[(field, v)], DbSetOpts::default()).await
}

/// `time_diff_in_seconds(a, b)`, rounded to two digits.
fn seconds(a: &Value, b: &Value) -> FrappeResult<f64> {
    match (get_datetime(a)?, get_datetime(b)?) {
        (Some(PyDatetime::Naive(a)), Some(PyDatetime::Naive(b))) => {
            Ok(num::py_round((a - b).as_seconds_f64(), 2))
        }
        _ => Err(FrappeError::internal("Communication time without a value")),
    }
}

/// `update_first_response_time(parent, communication)`.
async fn first_response(ctx: &mut Ctx, parent: &mut DocState, st: &DocState) -> FrappeResult<()> {
    if !parent.meta().has_field("first_response_time")
        || pyval::truthy(&fv(parent, "first_response_time"))
        || text(st, "sent_or_received") != "Sent"
        || text(st, "communication_type") != "Communication"
    {
        return Ok(());
    }
    let sql = "SELECT `name` FROM `tabUser` WHERE `user_type`='System User' \
               AND ((`email`=? AND `enabled`=1) OR `name`=?) LIMIT 1";
    let sender = Some(fv(st, "sender")).filter(pyval::truthy);
    let user = Value::from(ctx.user.as_str());
    let params = [sender.unwrap_or_else(|| user.clone()), user];
    if karat_db::sql(&mut ctx.db, sql, &params).await?.is_empty() {
        return Ok(());
    }
    let created = fv(st, "creation");
    if parent.meta().has_field("first_responded_on") {
        set(ctx, parent, "first_responded_on", created.clone()).await?;
    }
    let time = seconds(&created, &fv(parent, "creation"))?;
    set(ctx, parent, "first_response_time", Value::Float(time)).await
}

/// `set_avg_response_time(parent, communication)`: the average time from a received email to the next reply. The
/// first row is compared with the last row (`communications[-1]`), like upstream.
async fn average_response(ctx: &mut Ctx, parent: &mut DocState, st: &DocState) -> FrappeResult<()> {
    if !parent.meta().has_field("avg_response_time") || text(st, "sent_or_received") != "Sent" {
        return Ok(());
    }
    let filters = json!({
        "reference_doctype": parent.doc.doctype,
        "reference_name": fv(parent, "name").to_json(),
    });
    let fields = ["sent_or_received", "name", "creation"];
    let rows = karat_perm::bridge::list_values(ctx, DOCTYPE, &fields, &filters).await?;
    let mut rows: Vec<(bool, Value)> = rows
        .unwrap_or_default()
        .iter()
        .map(|r| {
            let sent = r.get("sent_or_received").map(pyval::cstr).as_deref() == Some("Sent");
            (sent, r.get("creation").cloned().unwrap_or(Value::Null))
        })
        .collect();
    rows.sort_by_key(|(_, creation)| pyval::cstr(creation));
    let mut times = Vec::new();
    for (i, (sent, creation)) in rows.iter().enumerate() {
        let before = i.checked_sub(1).unwrap_or(rows.len() - 1);
        let (before_sent, before) = &rows[before];
        if *sent && !before_sent {
            let time = seconds(creation, before)?;
            if time > 0.0 {
                times.push(time);
            }
        }
    }
    if times.is_empty() {
        return Ok(());
    }
    let average = times.iter().sum::<f64>() / times.len() as f64;
    set(ctx, parent, "avg_response_time", Value::Float(average)).await
}
