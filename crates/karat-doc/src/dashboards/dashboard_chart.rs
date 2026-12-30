//! Controller Dashboard Chart `Ported` (`frappe/desk/doctype/dashboard_chart/dashboard_chart.py`, v16.63.1; M6 S34).

use super::{invalid, on, refuse_export, text, validate_options};
use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Dashboard Chart";

/// Claimed events (Dashboard Chart manifest).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate];

/// Controller Dashboard Chart.
pub struct DashboardChartController;

/// Register Dashboard Chart as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(DashboardChartController));
}

impl DocController for DashboardChartController {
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
                Event::OnUpdate => {
                    refuse_export(ctx, st)?;
                    let key = format!("chart-data:{}", text(st, "name"));
                    crate::cache_keys::delete(ctx, &[&key]).await?;
                }
                _ => {
                    return Err(FrappeError::internal(format!(
                        "DashboardChartController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

async fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if on(st, "is_standard") && !ctx.site.config.truthy("developer_mode") {
        return Err(invalid(ctx, "Cannot edit Standard charts"));
    }
    if !matches!(text(st, "chart_type").as_str(), "Custom" | "Report") {
        check_source(ctx, st).await?;
    }
    validate_options(ctx, st, "custom_options")?;
    refuse_export(ctx, st)
}

/// `check_required_field`, then `check_document_type`.
async fn check_source(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !on(st, "document_type") {
        return Err(invalid(
            ctx,
            "Document type is required to create a dashboard chart",
        ));
    }
    let meta = karat_meta::get_meta(ctx, &text(st, "document_type")).await?;
    let missing = if meta.istable() && !on(st, "parent_document_type") {
        Some("Parent document type is required to create a dashboard chart")
    } else {
        missing_field(st)
    };
    let single = meta
        .issingle()
        .then_some("You cannot create a dashboard chart from single DocTypes");
    match missing.or(single) {
        Some(message) => Err(invalid(ctx, message)),
        None => Ok(()),
    }
}

fn missing_field(st: &DocState) -> Option<&'static str> {
    let aggregate = |kind: &str| matches!(text(st, kind).as_str(), "Sum" | "Average");
    if text(st, "chart_type") == "Group By" {
        if !on(st, "group_by_based_on") {
            return Some("Group By field is required to create a dashboard chart");
        }
        return (aggregate("group_by_type") && !on(st, "aggregate_function_based_on"))
            .then_some("Aggregate Function field is required to create a dashboard chart");
    }
    if !on(st, "based_on") {
        return Some("Time series based on is required to create a dashboard chart");
    }
    (aggregate("chart_type") && !on(st, "value_based_on"))
        .then_some("Value Based On field is required to create a dashboard chart")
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
            &["on_update", "validate"],
            &[
                ("hook:on_update", "ad97ebe5baf387dd"),
                ("hook:validate", "c0ca67fb15fe1803"),
                ("method:check_document_type", "427d8dd4a750ab67"),
                ("method:check_required_field", "a98031353936da0d"),
                ("method:validate_custom_options", "3a8db2f9b77976d7"),
                ("module:add_chart_to_dashboard", "385badc1dc05b40d"),
                ("module:create_dashboard_chart", "9b7b0c0f284be902"),
                ("module:create_report_chart", "8f42325d79f92cdd"),
                ("module:get_charts_for_user", "90f9c329f1fffefc"),
                ("module:get_parent_doctypes", "8ed1ff87549d8a07"),
            ],
        );
    }
}
