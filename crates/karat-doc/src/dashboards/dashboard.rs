//! Dashboard controller `Ported` (`frappe/desk/doctype/dashboard/dashboard.py`, v16.63.1; M6 S34).
//!
//! - `onload` offers an Insights board only for a standard dashboard whose app file names `insights_dashboard`;
//!   frappe ships no such file. Insights is out of scope for Karat, so the offer is never sent and the classic view
//!   is always used (DEV-105).
//! - `clear_cache` calls `clear_computed_base_for`, which has no effect in Karat (`sidebar_computed_base` is not
//!   cached).

use super::{invalid, on, refuse_export, text, validate_options};
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::validate::bold;
use crate::{DocState, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_perm::PermEnv;
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Dashboard";

/// Claimed events (Dashboard manifest).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate, Event::Onload];

/// Controller Dashboard.
pub struct DashboardController;

/// Register Dashboard as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(DashboardController));
}

impl DocController for DashboardController {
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
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::Onload => {}
                _ => {
                    return Err(FrappeError::internal(format!(
                        "DashboardController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// A standard dashboard may hold only standard charts and cards. One that passes the check is still rejected by
/// [`refuse_export`], except during a fixture import.
async fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if on(st, "is_standard") {
        if !ctx.site.config.truthy("developer_mode") {
            return Err(invalid(ctx, "Cannot edit Standard Dashboards"));
        }
        let charts = non_standard(ctx, st, ("charts", "chart"), "Dashboard Chart").await?;
        let cards = non_standard(ctx, st, ("cards", "card"), "Number Card").await?;
        if !charts.is_empty() || !cards.is_empty() {
            let message =
                non_standard_message(&[("Dashboard Chart", charts), ("Number Card", cards)]);
            let message = MsgPrint::new(message)
                .title("Standard Not Set")
                .minimizable()
                .raise(ExcType::ValidationError);
            return Err(ctx.throw_with(message));
        }
    }
    validate_options(ctx, st, "chart_options")?;
    refuse_export(ctx, st)
}

/// `get_non_standard_charts_in_dashboard` and `get_non_standard_cards_in_dashboard`: the contents of table `table`
/// in the table's own order, limited to those that `frappe.get_list(doctype, {"is_standard": 0})` lists.
async fn non_standard(
    ctx: &mut Ctx,
    st: &DocState,
    (table, field): (&str, &str),
    doctype: &str,
) -> FrappeResult<Vec<String>> {
    let args = ExecuteArgs::new().set("filters", json!({"is_standard": 0}));
    let found = DatabaseQuery { doctype }
        .execute_dicts(&mut PermEnv::new(ctx, None), &args)
        .await?;
    let found: Vec<&Value> = found.iter().filter_map(|r| r.get("name")).collect();
    let rows = st.doc.children.get(table).into_iter().flatten();
    Ok(rows
        .filter_map(|row| row.get(field))
        .filter(|name| found.contains(name))
        .map(pyval::cstr)
        .collect())
}

/// `get_non_standard_warning_message(non_standard_docs_map)`.
fn non_standard_message(docs: &[(&str, Vec<String>)]) -> String {
    let mut message =
        String::from("Please set the following documents in this Dashboard as standard first.<br>");
    for (doctype, names) in docs.iter().filter(|(_, names)| !names.is_empty()) {
        message.push_str(&format!("<p>{}</p>", bold(doctype)));
        for name in names {
            message.push_str(&format!(
                "<div><a href=\"/desk/Form/{doctype}/{name}\">{name}</a></div>"
            ));
        }
        message.push_str("<br>");
    }
    message
}

async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    refuse_export(ctx, st)?;
    if on(st, "is_default") {
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabDashboard` SET `is_default` = 0 WHERE `name` <> ?",
            &[Value::Str(text(st, "name"))],
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_and_fingerprint_is_pinned() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
        super::super::assert_pinned(
            DOCTYPE,
            &["on_update", "onload", "validate"],
            &[
                ("hook:on_update", "400c3450a41cfc44"),
                ("hook:onload", "78565285e2de6b23"),
                ("hook:validate", "c8c80b020e3f7f3e"),
                ("method:has_insights_version", "559e3c0f7e8e2474"),
                ("method:validate_custom_options", "6a67295467fb9701"),
                ("module:get_permitted_cards", "17220da0c5424389"),
                ("module:get_permitted_charts", "9b7c4f72345a6fa0"),
            ],
        );
    }
}
