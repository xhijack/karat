//! `msgprint`/`throw` dan `_server_messages` (FR-API-5). Port `frappe/utils/messages.py:msgprint` dan
//! `frappe/utils/response.py:_make_logs_v1`.
//!
//! Satu entri `message_log` adalah `frappe._dict` yang key-nya disisipkan dalam urutan tetap:
//! `message`, `as_table` atau `as_list`, `title`, `indicator`, `is_minimizable`, `alert`, `raise_exception`,
//! `__frappe_exc_id`, `primary_action`, `wide`. [`Message::to_json`] mempertahankan urutan itu.

use crate::error::ExcType;
use crate::json::orjson_dumps;
use serde_json::{Map, Value as Json};

/// Satu entri `frappe.local.message_log`.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// String, atau list (as_list) / list of list (as_table).
    pub message: Json,
    /// `out.as_list` bila `as_list`; selain itu `out.as_table` (selalu ada untuk string karena `str` adalah
    /// `Sequence`).
    pub as_list: Option<bool>,
    pub as_table: Option<bool>,
    pub title: String,
    pub indicator: Option<String>,
    pub is_minimizable: bool,
    pub alert: bool,
    pub raise_exception: bool,
    /// `__frappe_exc_id` (56 hex acak) bila `raise_exception`.
    pub exc_id: Option<String>,
    pub primary_action: Option<Json>,
    pub wide: bool,
}

impl Message {
    /// Pesan dari `frappe.throw(msg)`: merah, `raise_exception`, dengan `__frappe_exc_id` baru.
    pub fn thrown(message: &str) -> Self {
        MsgPrint::new(message)
            .raise(ExcType::ValidationError)
            .indicator("red")
            .build()
    }

    /// Representasi JSON dengan urutan key upstream.
    pub fn to_json(&self) -> Json {
        let mut m = Map::new();
        m.insert("message".into(), self.message.clone());
        if let Some(v) = self.as_list {
            m.insert("as_list".into(), Json::Bool(v));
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

/// Argumen `msgprint(...)`. Default sama dengan upstream: title `"Message"`, tanpa indicator.
#[derive(Debug, Clone)]
pub struct MsgPrint {
    msg: Json,
    title: Option<String>,
    raise_exception: Option<ExcType>,
    as_table: bool,
    as_list: bool,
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

    /// Pesan berupa list (`as_list`) atau list of list (`as_table`).
    pub fn with_value(msg: Json) -> Self {
        Self {
            msg,
            title: None,
            raise_exception: None,
            as_table: false,
            as_list: false,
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
    pub fn as_list(mut self) -> Self {
        self.as_list = true;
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
    /// `raise_exception=exc`: pesan diberi `raise_exception: 1`, `__frappe_exc_id`, dan indicator merah bila
    /// belum ada.
    pub fn raise(mut self, exc: ExcType) -> Self {
        self.raise_exception = Some(exc);
        self
    }

    pub fn raise_exception(&self) -> Option<ExcType> {
        self.raise_exception
    }

    /// `str(msg)` untuk `str(e)` exception yang dilempar.
    pub fn message_text(&self) -> String {
        match &self.msg {
            Json::String(s) => s.clone(),
            other => orjson_dumps(other),
        }
    }

    /// Bentuk entri `message_log` (tanpa efek samping).
    pub fn build(self) -> Message {
        let is_sequence = matches!(self.msg, Json::String(_) | Json::Array(_));
        let (as_list, as_table) = if is_sequence {
            if self.as_list {
                (Some(true), None)
            } else {
                (None, Some(self.as_table))
            }
        } else {
            (None, None)
        };
        let message = if self.allow_dangerous_html {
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

/// `clean_html` untuk sel list (depth 1) atau baris tabel (depth 2).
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

/// `frappe/utils/html_utils.py:clean_html` versi M1.
///
/// Teks tanpa `<`, `>`, dan `&` dikembalikan apa adanya (sama dengan nh3). Selain itu: tag di daftar izin
/// upstream tanpa atribut (`<p>`, `<div>`, `<strong>`, `<b>`, …) dipertahankan, entitas yang sudah ada
/// dipertahankan, dan `<`, `>`, `&` lainnya di-escape. nh3 membuang tag lain (mis. `<script>` beserta isinya);
/// versi ini meng-escape-nya. Selisih itu dicatat sebagai deviasi sampai port `ammonia` (M3).
pub fn clean_html(s: &str) -> String {
    // STUB S-HTTP-15: tag di luar daftar izin di-escape, bukan dibuang (nh3/ammonia M3).
    if !s.contains(['<', '>', '&']) {
        return s.to_owned();
    }
    const ALLOWED: &[&str] = &[
        "div", "p", "br", "ul", "ol", "li", "strong", "b", "em", "i", "u", "table", "thead",
        "tbody", "td", "tr", "a",
    ];
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        match c {
            '<' => {
                let tag_end = rest.find('>');
                let kept = tag_end.and_then(|end| {
                    let inner = &rest[1..end];
                    let name = inner
                        .strip_prefix('/')
                        .unwrap_or(inner)
                        .trim_end_matches('/');
                    ALLOWED.contains(&name).then(|| &rest[..=end])
                });
                match kept {
                    Some(tag) => {
                        out.push_str(tag);
                        rest = &rest[tag.len()..];
                    }
                    None => {
                        out.push_str("&lt;");
                        rest = &rest[1..];
                    }
                }
            }
            '>' => {
                out.push_str("&gt;");
                rest = &rest[1..];
            }
            '&' => {
                let entity_len = rest[1..]
                    .find(';')
                    .filter(|&n| {
                        n > 0
                            && n <= 10
                            && rest[1..=n]
                                .chars()
                                .all(|ch| ch.is_ascii_alphanumeric() || ch == '#')
                    })
                    .map(|n| n + 2);
                match entity_len {
                    Some(n) => {
                        out.push_str(&rest[..n]);
                        rest = &rest[n..];
                    }
                    None => {
                        out.push_str("&amp;");
                        rest = &rest[1..];
                    }
                }
            }
            c => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// `_server_messages` v1: `orjson.dumps([orjson.dumps(d).decode() for d in message_log]).decode()`, string
/// JSON berisi array string JSON.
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
    fn urutan_key_saved() {
        let m = MsgPrint::new("Saved").indicator("green").alert().build();
        assert_eq!(
            orjson_dumps(&m.to_json()),
            r#"{"message":"Saved","as_table":false,"title":"Message","indicator":"green","alert":1}"#
        );
    }

    #[test]
    fn throw_merah_dengan_exc_id() {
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
    fn msgprint_tanpa_indicator() {
        let m = MsgPrint::new("Error: Value missing for KT Simple: Title").build();
        assert_eq!(
            orjson_dumps(&m.to_json()),
            r#"{"message":"Error: Value missing for KT Simple: Title","as_table":false,"title":"Message"}"#
        );
    }
}
