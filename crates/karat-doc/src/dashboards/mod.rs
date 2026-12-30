//! Controllers of Number Card, Dashboard Chart, Dashboard, Dashboard Chart Source, and Custom HTML Block
//! (`frappe/desk/doctype/`, v16.63.1; M6 S34, K-M6-115). Their whitelisted methods are in
//! `karat-desk/src/nav/dashboards.rs`.
//!
//! In `developer_mode` upstream writes standard documents to app files (`export_to_files`). That is not ported yet
//! and is rejected in `validate`, before the first write ([`refuse_export`]).

pub mod chart_source;
pub mod dashboard;
pub mod dashboard_chart;
pub mod html_block;
pub mod number_card;

use crate::controller::ControllerRegistry;
use crate::{DocState, pyval};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};

/// DocTypes with an empty `Document` class.
const PLAIN: [&str; 4] = [
    "Dashboard Chart Field",
    "Dashboard Chart Link",
    "Dashboard Settings",
    "Number Card Link",
];

/// Register the DocTypes of this module in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    number_card::register(reg);
    dashboard_chart::register(reg);
    dashboard::register(reg);
    chart_source::register(reg);
    html_block::register(reg);
    for doctype in PLAIN {
        reg.plain(doctype);
    }
}

/// `bool(self.<field>)`.
pub(crate) fn on(st: &DocState, field: &str) -> bool {
    st.doc.get(field).is_some_and(pyval::truthy)
}

/// `cstr(self.<field>)`, empty for None.
pub(crate) fn text(st: &DocState, field: &str) -> String {
    st.doc
        .get(field)
        .filter(|v| !v.is_null())
        .map(pyval::cstr)
        .unwrap_or_default()
}

pub(crate) fn invalid(ctx: &mut Ctx, message: impl Into<String>) -> FrappeError {
    ctx.throw(ExcType::ValidationError, message)
}

/// `frappe.conf.developer_mode and self.is_standard`: the app file that `export_to_files` would write; it writes
/// nothing during an import (`flags.in_import`).
pub(crate) fn refuse_export(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if on(st, "is_standard") && ctx.site.config.truthy("developer_mode") && !ctx.flags.in_import {
        let doctype = &st.doc.doctype;
        // STUB S-DESK-13: `export_to_files` of standard Desk documents.
        return Err(ctx.not_implemented(format!("saving a standard {doctype} (developer_mode)")));
    }
    Ok(())
}

/// `validate_custom_options`: `json.loads` of the chart options text.
pub(crate) fn validate_options(ctx: &mut Ctx, st: &DocState, field: &str) -> FrappeResult<()> {
    let Some(options) = st.doc.get(field).filter(|v| pyval::truthy(v)) else {
        return Ok(());
    };
    let Some(options) = pyval::as_str(options) else {
        let kind = pyval::py_type_name(options);
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("the JSON object must be str, bytes or bytearray, not {kind}"),
        ));
    };
    match karat_meta::user_settings::json_loads_stdlib(options) {
        Err(e) if matches!(e.exc, ExcType::JSONDecodeError | ExcType::ValueError) => {
            let message = format!("Invalid json added in the custom options: {}", e.message);
            Err(invalid(ctx, message))
        }
        other => other.map(drop),
    }
}

/// Fingerprints of the ported logic (ADR 0004 variant D+ item 2): a changed upstream body fails the test.
#[cfg(test)]
pub(crate) fn assert_pinned(doctype: &str, hooks: &[&str], pins: &[(&str, &str)]) {
    let found = crate::controller::core_manifest()
        .ok()
        .and_then(|m| m.get(doctype).cloned());
    let Some(found) = found else {
        panic!("{doctype} is not in the manifest");
    };
    assert_eq!(found.hooks, hooks, "{doctype}");
    for (key, want) in pins {
        assert_eq!(
            found.fingerprints.get(*key).map(String::as_str),
            Some(*want),
            "{doctype} {key}"
        );
    }
}
