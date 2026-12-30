//! `frappe/flow/doctype/flow_tool/flow_tool.py:unavailable_tools` (K-M7-4). Called by the list view and the form of Flow
//! Tool and by the form of Flow Agent (`flow_tool_list.js`, `flow_tool.js`, `flow_agent.js`) when they load. The rest
//! of Flow is not ported: its agents run Python code.

use crate::client::frappe_get_list;
use karat_core::{BoxFuture, Ctx};
use karat_doc::masters::dbapi;
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// Path method.
pub const METHOD: &str = "frappe.flow.doctype.flow_tool.flow_tool.unavailable_tools";

/// `builtin_name(EXECUTE_SLUG)` (`flow/tools/builtins.py`).
const EXECUTE: &str = "frappe/execute";

/// `unavailable_tools()`: the tools that cannot run while server scripts are off, which they always are in Karat
/// (`karat_doc::server_script`): `execute` and every Script tool. A user who cannot read tools gets those on the agents
/// they can read.
fn unavailable_tools<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let scripts = dbapi::pluck(ctx, "Flow Tool", json!({"type": "Script"}), "name").await?;
        let tools: Vec<String> = std::iter::once(EXECUTE.to_owned()).chain(scripts).collect();
        if karat_perm::has_permission(ctx, HasPerm::new("Flow Tool", "read").quiet()).await? {
            return Ok(Some(json!(tools)));
        }
        let pluck = Map::from_iter([("pluck".to_owned(), Json::from("name"))]);
        let agents = frappe_get_list(ctx, "Flow Agent", pluck).await?.into_json();
        let args = karat_db::query::ExecuteArgs::new()
            .set(
                "filters",
                json!({"parent": ["in", agents], "tool": ["in", tools]}),
            )
            .set("fields", json!(["tool"]))
            .set("distinct", json!(true));
        let rows = dbapi::get_all(ctx, "Flow Agent Tool", args).await?;
        let used: Vec<String> = rows.iter().filter_map(|r| dbapi::text(r, "tool")).collect();
        Ok(Some(json!(used)))
    })
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` without an HTTP method restriction; no parameters.
    reg.method(MethodSpec::new(METHOD, unavailable_tools));
}
