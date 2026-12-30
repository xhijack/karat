//! `msgprint`/`throw` and `_server_messages` (FR-API-5). Port of `frappe/utils/messages.py:msgprint` and
//! `frappe/utils/response.py:_make_logs_v1`.
//!
//! One `message_log` entry is a `frappe._dict` whose keys are inserted in a fixed order:
//! `message`, `as_table` or `as_list`, `title`, `indicator`, `is_minimizable`, `alert`, `raise_exception`,
//! `__frappe_exc_id`, `primary_action`, `wide`. [`Message::to_json`] keeps that order.

use crate::error::ExcType;
use crate::json::orjson_dumps;
use crate::limits::MESSAGE_BYTES;
use serde_json::{Map, Value as Json};

/// One entry of `frappe.local.message_log`.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// A string, or a list (as_list) / list of lists (as_table).
    pub message: Json,
    /// `out.as_list` if `as_list`; otherwise `out.as_table` (always present for a string because `str` is a
    /// `Sequence`).
    pub as_list: Option<Json>,
    pub as_table: Option<bool>,
    pub title: String,
    pub indicator: Option<String>,
    pub is_minimizable: bool,
    pub alert: bool,
    pub raise_exception: bool,
    /// `__frappe_exc_id` (56 random hex digits) if `raise_exception`.
    pub exc_id: Option<String>,
    pub primary_action: Option<Json>,
    pub wide: bool,
}

impl Message {
    /// Message from `frappe.throw(msg)`: red, `raise_exception`, with a new `__frappe_exc_id`.
    pub fn thrown(message: &str) -> Self {
        MsgPrint::new(message)
            .raise(ExcType::ValidationError)
            .indicator("red")
            .build()
    }

    /// D-4 dialog. `detail` is the technical text that also goes to the log and `exception`; it may contain client
    /// input, so it is shown as text on a small line.
    pub(crate) fn not_implemented(detail: &str) -> Self {
        let mut detail = detail.to_owned();
        clip(&mut detail);
        let detail = crate::html::escape(&detail);
        MsgPrint::new(format!(
            "This action is not available in Karat yet.<br><small class=\"text-muted\">{detail}</small>"
        ))
        .title("Not supported by Karat yet")
        .raise(ExcType::NotImplementedError)
        .allow_dangerous_html()
        .build()
    }

    /// JSON representation with upstream's key order.
    pub fn to_json(&self) -> Json {
        let mut m = Map::new();
        m.insert("message".into(), self.message.clone());
        if let Some(v) = &self.as_list {
            m.insert("as_list".into(), v.clone());
        } else if let Some(v) = self.as_table {
            m.insert("as_table".into(), Json::Bool(v));
        }
        m.insert("title".into(), Json::String(self.title.clone()));
        if let Some(ind) = &self.indicator {
            m.insert("indicator".into(), Json::String(ind.clone()));
        }
        if self.is_minimizable {
            m.insert("is_minimizable".into(), Json::Bool(true));
        }
        if self.alert {
            m.insert("alert".into(), Json::from(1));
        }
        if self.raise_exception {
            m.insert("raise_exception".into(), Json::from(1));
        }
        if let Some(id) = &self.exc_id {
            m.insert("__frappe_exc_id".into(), Json::String(id.clone()));
        }
        if let Some(pa) = &self.primary_action {
            m.insert("primary_action".into(), pa.clone());
        }
        if self.wide {
            m.insert("wide".into(), Json::Bool(true));
        }
        Json::Object(m)
    }
}

/// Arguments of `msgprint(...)`. The defaults equal upstream: title `"Message"`, no indicator.
#[derive(Debug, Clone)]
pub struct MsgPrint {
    msg: Json,
    title: Option<String>,
    raise_exception: Option<ExcType>,
    as_table: bool,
    as_list: Option<Json>,
    indicator: Option<String>,
    alert: bool,
    primary_action: Option<Json>,
    is_minimizable: bool,
    wide: bool,
    allow_dangerous_html: bool,
}

impl MsgPrint {
    pub fn new(msg: impl Into<String>) -> Self {
        Self::with_value(Json::String(msg.into()))
    }

    /// A message that is a list (`as_list`) or a list of lists (`as_table`).
    pub fn with_value(msg: Json) -> Self {
        Self {
            msg,
            title: None,
            raise_exception: None,
            as_table: false,
            as_list: None,
            indicator: None,
            alert: false,
            primary_action: None,
            is_minimizable: false,
            wide: false,
            allow_dangerous_html: false,
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn indicator(mut self, indicator: impl Into<String>) -> Self {
        self.indicator = Some(indicator.into());
        self
    }
    pub fn alert(mut self) -> Self {
        self.alert = true;
        self
    }
    pub fn as_table(mut self) -> Self {
        self.as_table = true;
        self
    }
    pub fn as_list(self) -> Self {
        self.as_list_value(Json::Bool(true))
    }
    /// `as_list=value`: a truthy value is sent as is (e.g. `1`), a falsy value is the same as no `as_list`
    /// (`utils/messages.py`: `if as_list: out.as_list = as_list`).
    pub fn as_list_value(mut self, value: Json) -> Self {
        let falsy = matches!(value, Json::Null | Json::Bool(false)) || value == 0;
        self.as_list = (!falsy).then_some(value);
        self
    }
    pub fn primary_action(mut self, action: Json) -> Self {
        self.primary_action = Some(action);
        self
    }
    pub fn minimizable(mut self) -> Self {
        self.is_minimizable = true;
        self
    }
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
    pub fn allow_dangerous_html(mut self) -> Self {
        self.allow_dangerous_html = true;
        self
    }
    /// `raise_exception=exc`: the message gets `raise_exception: 1`, `__frappe_exc_id`, and a red indicator if
    /// it has none yet.
    pub fn raise(mut self, exc: ExcType) -> Self {
        self.raise_exception = Some(exc);
        self
    }

    pub fn raise_exception(&self) -> Option<ExcType> {
        self.raise_exception
    }

    /// `str(msg)` for the `str(e)` of the exception that is raised.
    pub fn message_text(&self) -> String {
        match &self.msg {
            Json::String(s) => s.clone(),
            other => orjson_dumps(other),
        }
    }

    /// Build the `message_log` entry (no side effects).
    pub fn build(mut self) -> Message {
        let marker = match &mut self.msg {
            Json::String(s) => cut(s),
            _ => None,
        };
        let is_sequence = matches!(self.msg, Json::String(_) | Json::Array(_));
        let (as_list, as_table) = if is_sequence {
            if self.as_list.is_some() {
                (self.as_list, None)
            } else {
                (None, Some(self.as_table))
            }
        } else {
            (None, None)
        };
        let mut message = if self.allow_dangerous_html {
            self.msg
        } else if as_list.is_some() {
            map_strings(self.msg, 1)
        } else if as_table == Some(true) {
            map_strings(self.msg, 2)
        } else {
            match self.msg {
                Json::String(s) => Json::String(clean_html(&s)),
                other => other,
            }
        };
        // After sanitising, so that the marker does not become part of a tag or comment that was cut and is dropped
        // with it.
        if let (Some(marker), Json::String(s)) = (marker, &mut message) {
            s.push_str(&marker);
        }
        let indicator = self
            .indicator
            .or_else(|| self.raise_exception.map(|_| "red".to_owned()));
        let raise_exception = self.raise_exception.is_some();
        Message {
            message,
            as_list,
            as_table,
            title: self.title.unwrap_or_else(|| "Message".to_owned()),
            indicator,
            is_minimizable: self.is_minimizable,
            alert: self.alert,
            raise_exception,
            exc_id: raise_exception.then(crate::random::exc_id),
            primary_action: self.primary_action,
            wide: self.wide,
        }
    }
}

/// Room below [`MESSAGE_BYTES`] for the marker and the exception name, so that text that has been cut is not cut
/// again and the marker still states the correct number of bytes.
const MARKER_ROOM: usize = 1024;

/// Shorten message text that is longer than [`MESSAGE_BYTES`] (DEV-82) and end it with a marker that states the number
/// of bytes that are not shown. For display text and logs, not stored data. [`MsgPrint::build`] only cuts messages that
/// are text; a caller that puts client input in a list or table cuts the cells itself.
pub fn clip(text: &mut String) {
    if let Some(marker) = cut(text) {
        text.push_str(&marker);
    }
}

/// Cut text that is longer than [`MESSAGE_BYTES`]; returns the marker, which is not attached yet.
fn cut(text: &mut String) -> Option<String> {
    if text.len() <= MESSAGE_BYTES {
        return None;
    }
    let at = text.floor_char_boundary(MESSAGE_BYTES - MARKER_ROOM);
    let omitted = text.len() - at;
    text.truncate(at);
    text.shrink_to_fit();
    Some(format!("... [{omitted} more bytes omitted]"))
}

/// `clean_html` for list cells (depth 1) or table rows (depth 2).
fn map_strings(v: Json, depth: u8) -> Json {
    match v {
        Json::Array(items) => Json::Array(
            items
                .into_iter()
                .map(|item| match (depth, item) {
                    (1, Json::String(s)) => Json::String(clean_html(&s)),
                    (2, row) => map_strings(row, 1),
                    (_, other) => other,
                })
                .collect(),
        ),
        other => other,
    }
}

/// `frappe/utils/html_utils.py:clean_html`, called by `msgprint` for every message (`utils/messages.py:msgprint`
/// 70-77). The implementation is [`crate::html::clean_html`] (ammonia, M3-D8).
pub fn clean_html(s: &str) -> String {
    crate::html::clean_html(s)
}

/// `_server_messages` v1: `orjson.dumps([orjson.dumps(d).decode() for d in message_log]).decode()`, a JSON
/// string that holds an array of JSON strings.
pub fn server_messages(log: &[Message]) -> String {
    let inner: Vec<Json> = log
        .iter()
        .map(|m| Json::String(orjson_dumps(&m.to_json())))
        .collect();
    orjson_dumps(&Json::Array(inner))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn saved_key_order() {
        let m = MsgPrint::new("Saved").indicator("green").alert().build();
        assert_eq!(
            orjson_dumps(&m.to_json()),
            r#"{"message":"Saved","as_table":false,"title":"Message","indicator":"green","alert":1}"#
        );
    }

    #[test]
    fn red_throw_with_exc_id() {
        let m = Message::thrown("Invalid Request");
        let j = m.to_json();
        let keys: Vec<&str> = j.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "message",
                "as_table",
                "title",
                "indicator",
                "raise_exception",
                "__frappe_exc_id"
            ]
        );
        assert_eq!(j["indicator"], "red");
        assert_eq!(j["__frappe_exc_id"].as_str().unwrap().len(), 56);
    }

    #[test]
    fn as_list_values_sent_verbatim() {
        let list = || MsgPrint::with_value(serde_json::json!(["a", "b"]));
        for (message, expected) in [
            (list().as_list(), serde_json::json!({"as_list": true})),
            (
                list().as_list_value(1.into()),
                serde_json::json!({"as_list": 1}),
            ),
            (
                list().as_list_value(0.into()),
                serde_json::json!({"as_table": false}),
            ),
            (MsgPrint::new("a"), serde_json::json!({"as_table": false})),
        ] {
            let json = message.build().to_json();
            for key in ["as_list", "as_table"] {
                assert_eq!(json.get(key), expected.get(key), "{expected}");
            }
        }
    }

    /// The `clean_html` of msgprint equals nh3 (full corpus in `tests/html_oracle.rs`).
    #[test]
    fn msgprint_clean_html_ammonia() {
        let m = MsgPrint::new("Could not find User: <script>x</script><i>nobody</i> & 1 < 2\r\n")
            .build();
        assert_eq!(
            m.message,
            Json::String("Could not find User: <i>nobody</i> &amp; 1 &lt; 2\n".into())
        );
        let list = MsgPrint::with_value(Json::Array(vec![Json::String(
            "<b>a</b><style>x</style>".into(),
        )]))
        .as_list()
        .build();
        assert_eq!(
            list.message,
            Json::Array(vec![Json::String("<b>a</b>".into())])
        );
        let raw = MsgPrint::new("<script>x</script>")
            .allow_dangerous_html()
            .build();
        assert_eq!(raw.message, Json::String("<script>x</script>".into()));
    }

    /// Messages up to the limit stay whole; above it the first part plus the marker, and the UTF-8 stays valid.
    #[test]
    fn long_message_gets_marker() {
        let build = |s: String| match MsgPrint::new(s).build().message {
            Json::String(s) => s,
            other => panic!("{other}"),
        };
        let fit = "x".repeat(MESSAGE_BYTES);
        assert_eq!(build(fit.clone()), fit);
        let head = &fit[MARKER_ROOM..];
        let cut = format!("{head}... [{} more bytes omitted]", MARKER_ROOM + 2);
        assert_eq!(build(format!("{fit}yy")), cut);
        // Character boundary: an `é` at the cutting point is dropped as a whole.
        let text = format!("{}é{fit}", &head[1..]);
        let marker = format!("x... [{} more bytes omitted]", MESSAGE_BYTES + 2);
        assert!(build(text).ends_with(&marker));
        // A cut that falls inside a tag or comment: sanitising drops its content, but not the marker.
        for open in ["<b title='", "<!-- ", "<script>"] {
            let marker = format!("... [{} more bytes omitted]", MARKER_ROOM + 5 + open.len());
            assert_eq!(build(format!("awal {open}{fit}")), format!("awal {marker}"));
        }
        // Text that has been cut, with the exception name in front of it, is not cut again.
        let mut once = format!("{fit}{fit}");
        clip(&mut once);
        let line = format!("frappe.exceptions.ValidationError: {once}");
        let mut twice = line.clone();
        clip(&mut twice);
        assert_eq!(twice, line);
    }

    #[test]
    fn msgprint_without_indicator() {
        let m = MsgPrint::new("Error: Value missing for KT Simple: Title").build();
        assert_eq!(
            orjson_dumps(&m.to_json()),
            r#"{"message":"Error: Value missing for KT Simple: Title","as_table":false,"title":"Message"}"#
        );
    }
}
