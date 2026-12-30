//! Karat's answer for every point where Frappe runs a Server Script (M6 S2; U11 option A', M6-D18, DEV-4,
//! DEV-62): the same as a Frappe whose `server_script_enabled` is off, which is the `bench` default.
//!
//! Only for Server Script. `safe_eval` expressions and Python Code fields stay D-4 501 with their own IDs
//! (S-DOC-24, S-DOC-14; gaps V11).

use crate::ctx::Ctx;
use crate::error::{ExcType, FrappeError};
use crate::messages::MsgPrint;

/// Message of `frappe/utils/safe_exec.py:safe_exec` 105-109 (`msg` plus `docs_cta`).
pub const MESSAGE: &str = "Server Scripts are disabled. Please enable server scripts from bench configuration.<br>\
<a href='https://frappeframework.com/docs/user/en/desk/scripting/server-script' target='_blank' \
rel='noopener noreferrer'>Read the documentation to know more</a>";

/// Message title (`title="Server Scripts Disabled"`, without `_()` in upstream).
pub const TITLE: &str = "Server Scripts Disabled";

/// `frappe.throw(msg, ServerScriptNotEnabled, title="Server Scripts Disabled")` from `safe_exec` with the flag off:
/// 403, the message goes into `_server_messages`. Use `return Err(not_enabled(ctx))`.
pub fn not_enabled(ctx: &mut Ctx) -> FrappeError {
    ctx.throw_with(
        MsgPrint::new(MESSAGE)
            .title(TITLE)
            .raise(ExcType::ServerScriptNotEnabled)
            .indicator("red"),
    )
}

/// `frappe/utils/safe_exec.py:is_safe_exec_enabled`. Always false: `server_script_enabled` in
/// `common_site_config.json` is ignored, because Karat has no Python runtime (DEV-62).
pub fn is_enabled(_ctx: &Ctx) -> bool {
    false
}
