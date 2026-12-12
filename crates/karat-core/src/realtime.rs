//! Kontrak penerbitan realtime M4 (M4-D1, M4-D10; FR-RT-3, FR-RT-4): argumen `frappe.publish_realtime` dan mode
//! penerbitannya. Tipe di sini tanpa perilaku; penerbitnya adalah trait `karat_http::bridge::RealtimeSink`, yang
//! implementasi nyatanya ditulis tahap S12 (resolusi room `realtime/__init__.py:publish_realtime` 30-90, dedup
//! `_realtime_log`, `emit_via_redis` 106-122) dan didaftarkan `karat_realtime::register`; tanpa pendaftaran (uji)
//! `DiscardSink` membuang.
//!
//! Pemakaian (S9 `delete_bulk`, S10 Comment lampiran, S12 `notify_update`):
//!
//! ```ignore
//! let msg = RealtimeMsg::new("progress", json!({"progress": [1, 5]})).user(&ctx.user);
//! karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
//! ```

use serde_json::Value as Json;

/// Argumen `frappe.publish_realtime(event, message, room, user, doctype, docname, task_id)` sebelum resolusi room
/// (`realtime/__init__.py:publish_realtime` 30-90). `None` berarti argumen tidak diberikan (default upstream `None`);
/// `after_commit` menjadi [`PublishMode`].
///
/// Resolusi (milik implementasi `RealtimeSink`): `message` None menjadi `{}`; `event` None menjadi `task_progress`
/// (bila `task_id`) atau `global`; `msgprint` tanpa `user` memakai session user; `list_update` dan `docinfo_update`
/// menimpa `room`; room kosong jatuh ke `task_progress:<id>`, `user:<user>`, `doc:<doctype>/<docname>`, lalu `all`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RealtimeMsg {
    /// `event`.
    pub event: Option<String>,
    /// `message` (dict JSON upstream).
    pub message: Option<Json>,
    /// `room` eksplisit.
    pub room: Option<String>,
    /// `user`: room `user:<user>`.
    pub user: Option<String>,
    /// `doctype`: room `doc:<doctype>/<docname>` bila `docname` juga truthy; untuk `list_update` room
    /// `doctype:<doctype>`.
    pub doctype: Option<String>,
    /// `docname` sebagai teks (`cstr(docname)`); nama autoincrement ditulis sebagai angka desimal.
    pub docname: Option<String>,
    /// `task_id`: room `task_progress:<id>`, memaksa penerbitan langsung (`after_commit = False`).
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

    /// `doctype=...` saja (mis. `list_update` dengan `message["doctype"]`).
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

/// Argumen `after_commit` `publish_realtime`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PublishMode {
    /// `after_commit=False` (default upstream): `emit_via_redis` saat dipanggil, sebelum commit, dan tetap terkirim
    /// walau transaksi nanti di-rollback (C10).
    #[default]
    Now,
    /// `after_commit=True`: diantre di `_realtime_log` transaksi (dedup `[event, message, room]`), diterbitkan saat
    /// commit berikutnya (flush per commit, M4-D10, `Ctx::flush_after_commit`), dibuang saat rollback.
    AfterCommit,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builder_mengisi_argumen() {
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
