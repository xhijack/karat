//! M4 realtime publishing contract (M4-D1, M4-D10; FR-RT-3, FR-RT-4): the arguments of `frappe.publish_realtime` and
//! the publish mode. The types here have no behaviour; the publisher is the trait `karat_http::bridge::RealtimeSink`,
//! whose real implementation is written in stage S12 (room resolution `realtime/__init__.py:publish_realtime` 30-90,
//! dedup `_realtime_log`, `emit_via_redis` 106-122) and registered by `karat_realtime::register`; without that
//! registration (tests) `DiscardSink` discards.
//!
//! Usage (S9 `delete_bulk`, S10 attachment Comment, S12 `notify_update`):
//!
//! ```ignore
//! let msg = RealtimeMsg::new("progress", json!({"progress": [1, 5]})).user(&ctx.user);
//! karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
//! ```

use serde_json::Value as Json;

/// Arguments of `frappe.publish_realtime(event, message, room, user, doctype, docname, task_id)` before room resolution
/// (`realtime/__init__.py:publish_realtime` 30-90). `None` means that the argument was not given (upstream default
/// `None`); `after_commit` becomes [`PublishMode`].
///
/// Resolution (belongs to the `RealtimeSink` implementation): `message` None becomes `{}`; `event` None becomes
/// `task_progress` (if there is a `task_id`) or `global`; `msgprint` without `user` uses the session user;
/// `list_update` and `docinfo_update` override `room`; an empty room falls to `task_progress:<id>`, `user:<user>`,
/// `doc:<doctype>/<docname>`, and then `all`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RealtimeMsg {
    /// `event`.
    pub event: Option<String>,
    /// `message` (dict JSON upstream).
    pub message: Option<Json>,
    /// Explicit `room`.
    pub room: Option<String>,
    /// `user`: room `user:<user>`.
    pub user: Option<String>,
    /// `doctype`: room `doc:<doctype>/<docname>` if `docname` is truthy too; for `list_update` the room
    /// `doctype:<doctype>`.
    pub doctype: Option<String>,
    /// `docname` as text (`cstr(docname)`); an autoincrement name is written as a decimal number.
    pub docname: Option<String>,
    /// `task_id`: room `task_progress:<id>`, forces publishing at once (`after_commit = False`).
    pub task_id: Option<String>,
}

impl RealtimeMsg {
    /// `publish_realtime(event, message)`.
    pub fn new(event: impl Into<String>, message: Json) -> Self {
        Self {
            event: Some(event.into()),
            message: Some(message),
            ..Self::default()
        }
    }

    /// `room=...`.
    pub fn room(mut self, room: impl Into<String>) -> Self {
        self.room = Some(room.into());
        self
    }

    /// `user=...`.
    pub fn user(mut self, user: impl Into<String>) -> Self {
        self.user = Some(user.into());
        self
    }

    /// `doctype=..., docname=...`.
    pub fn doc(mut self, doctype: impl Into<String>, docname: impl Into<String>) -> Self {
        self.doctype = Some(doctype.into());
        self.docname = Some(docname.into());
        self
    }

    /// Only `doctype=...` (e.g. `list_update` with `message["doctype"]`).
    pub fn doctype(mut self, doctype: impl Into<String>) -> Self {
        self.doctype = Some(doctype.into());
        self
    }

    /// `task_id=...`.
    pub fn task_id(mut self, task_id: impl Into<String>) -> Self {
        self.task_id = Some(task_id.into());
        self
    }
}

/// The `after_commit` argument of `publish_realtime`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PublishMode {
    /// `after_commit=False` (upstream default): `emit_via_redis` when called, before the commit, and still sent
    /// even if the transaction is rolled back later (C10).
    #[default]
    Now,
    /// `after_commit=True`: queued in the transaction's `_realtime_log` (dedup `[event, message, room]`), published at
    /// the next commit (flush per commit, M4-D10, `Ctx::flush_after_commit`), discarded on rollback.
    AfterCommit,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builder_fills_arguments() {
        let m = RealtimeMsg::new("progress", json!({"progress": [1, 5]})).user("u@example.com");
        assert_eq!(m.event.as_deref(), Some("progress"));
        assert_eq!(m.user.as_deref(), Some("u@example.com"));
        assert_eq!(
            (m.room, m.doctype, m.docname, m.task_id),
            (None, None, None, None)
        );
        let d = RealtimeMsg::new("docinfo_update", json!({}))
            .doc("KT Simple", "kt-1")
            .room("x")
            .task_id("t");
        assert_eq!(d.doctype.as_deref(), Some("KT Simple"));
        assert_eq!(d.docname.as_deref(), Some("kt-1"));
        assert_eq!(d.room.as_deref(), Some("x"));
        assert_eq!(d.task_id.as_deref(), Some("t"));
        assert_eq!(
            RealtimeMsg::default()
                .doctype("KT Simple")
                .doctype
                .as_deref(),
            Some("KT Simple")
        );
        assert_eq!(PublishMode::default(), PublishMode::Now);
    }
}
