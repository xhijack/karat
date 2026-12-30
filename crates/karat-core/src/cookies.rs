//! Per-request cookie queue, flushed at the end of the request (`frappe/auth.py:CookieManager`,
//! `frappe/app.py:process_response`), with the header format of `werkzeug.http.dump_cookie` 3.1.
//!
//! Format: `name=<quote(value)>` and then the attributes in the order
//! `Expires, Max-Age, Secure, HttpOnly, Path, SameSite`. `Expires` is computed as `now + max_age` if only `max_age` is
//! given. Deleted cookies are written after all cookies that were set: `name=; Expires=<now - 1 day>; Path=/` (without
//! `SameSite`/`HttpOnly`).

use indexmap::IndexMap;
use time::OffsetDateTime;

/// Attributes of one cookie that was set (`CookieManager.set_cookie`).
#[derive(Debug, Clone, PartialEq)]
pub struct CookieSpec {
    pub value: String,
    pub expires: Option<OffsetDateTime>,
    pub max_age: Option<i64>,
    pub secure: bool,
    pub httponly: bool,
    /// `"Lax"` is the upstream default; None for no attribute.
    pub samesite: Option<&'static str>,
}

/// `frappe.local.cookie_manager`.
#[derive(Debug, Clone, Default)]
pub struct CookieManager {
    cookies: IndexMap<String, CookieSpec>,
    to_delete: Vec<String>,
}

/// Options of `set_cookie` besides key and value.
#[derive(Debug, Clone, Default)]
pub struct SetCookie {
    pub expires: Option<OffsetDateTime>,
    pub max_age: Option<i64>,
    pub secure: bool,
    pub httponly: bool,
    pub deduplicate: bool,
}

impl CookieManager {
    /// `CookieManager.set_cookie(key, value, expires, secure, httponly, samesite="Lax", max_age, deduplicate)`.
    ///
    /// `secure` follows `request.scheme == "https"` by default. With `deduplicate` and without
    /// `expires`/`max_age`, the cookie is skipped if `unquote(request.cookies.get(key, "")) == value`.
    pub fn set_cookie(
        &mut self,
        request: &crate::request::RequestHead,
        key: &str,
        value: &str,
        opts: SetCookie,
    ) {
        let secure = opts.secure || request.scheme == "https";
        if opts.deduplicate
            && opts.expires.is_none()
            && opts.max_age.is_none()
            && unquote(request.cookie(key).unwrap_or("")) == value
        {
            return;
        }
        self.cookies.insert(
            key.to_owned(),
            CookieSpec {
                value: value.to_owned(),
                expires: opts.expires,
                max_age: opts.max_age,
                secure,
                httponly: opts.httponly,
                samesite: Some("Lax"),
            },
        );
    }

    /// `CookieManager.delete_cookie(keys)`.
    pub fn delete_cookie(&mut self, key: &str) {
        self.to_delete.push(key.to_owned());
    }

    pub fn get(&self, key: &str) -> Option<&CookieSpec> {
        self.cookies.get(key)
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.is_empty() && self.to_delete.is_empty()
    }

    /// `flush_cookies`: `Set-Cookie` header values in order. Upstream deletes through `set(self.to_delete)`
    /// (unstable order); here in order of first insertion, duplicates dropped.
    pub fn header_values(&self, now_utc: OffsetDateTime) -> Vec<String> {
        let mut out = Vec::with_capacity(self.cookies.len() + self.to_delete.len());
        for (key, spec) in &self.cookies {
            out.push(dump_cookie(key, &quote(&spec.value), spec, now_utc));
        }
        let yesterday = now_utc - time::Duration::days(1);
        let mut seen: Vec<&str> = Vec::new();
        for key in &self.to_delete {
            if seen.contains(&key.as_str()) {
                continue;
            }
            seen.push(key);
            let spec = CookieSpec {
                value: String::new(),
                expires: Some(yesterday),
                max_age: None,
                secure: false,
                httponly: false,
                samesite: None,
            };
            out.push(dump_cookie(key, "", &spec, now_utc));
        }
        out
    }
}

/// `werkzeug.http.dump_cookie` for a value that Frappe has already quoted (always matches `_cookie_no_quote_re`).
fn dump_cookie(key: &str, quoted: &str, spec: &CookieSpec, now_utc: OffsetDateTime) -> String {
    let mut s = format!("{key}={quoted}");
    let expires = spec.expires.or_else(|| {
        spec.max_age
            .map(|age| now_utc + time::Duration::seconds(age))
    });
    if let Some(exp) = expires {
        s.push_str("; Expires=");
        s.push_str(&http_date(exp));
    }
    if let Some(age) = spec.max_age {
        s.push_str(&format!("; Max-Age={age}"));
    }
    if spec.secure {
        s.push_str("; Secure");
    }
    if spec.httponly {
        s.push_str("; HttpOnly");
    }
    s.push_str("; Path=/");
    if let Some(ss) = spec.samesite {
        s.push_str("; SameSite=");
        s.push_str(ss);
    }
    s
}

/// IMF-fixdate (`email.utils.format_datetime(usegmt=True)`): `Mon, 14 Dec 2026 05:51:46 GMT`.
pub fn http_date(t: OffsetDateTime) -> String {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let t = t.to_offset(time::UtcOffset::UTC);
    let day = DAYS[usize::from(t.weekday().number_days_from_monday())];
    let month = MONTHS[usize::from(u8::from(t.month()) - 1)];
    format!(
        "{day}, {:02} {month} {:04} {:02}:{:02}:{:02} GMT",
        t.day(),
        t.year(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// `urllib.parse.quote(value.encode("utf-8"))` with `safe="/"`: letters, digits, `_.-~/` are not encoded.
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'~' | b'/') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `urllib.parse.unquote` (UTF-8, error `replace`).
pub fn unquote(value: &str) -> String {
    if !value.contains('%') {
        return value.to_owned();
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::RequestHead;
    use time::macros::datetime;

    #[test]
    fn format_like_oracle() {
        let now = datetime!(2026-12-07 05:01:37 UTC);
        let req = RequestHead::for_test("GET", "/api/method/ping", &[]);
        let mut cm = CookieManager::default();
        cm.set_cookie(
            &req,
            "sid",
            "Guest",
            SetCookie {
                max_age: Some(612000),
                httponly: true,
                ..SetCookie::default()
            },
        );
        cm.set_cookie(&req, "full_name", "Guest", SetCookie::default());
        cm.delete_cookie("sid");
        cm.delete_cookie("sid");
        assert_eq!(
            cm.header_values(now),
            [
                "sid=Guest; Expires=Mon, 14 Dec 2026 07:01:37 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
                "full_name=Guest; Path=/; SameSite=Lax",
                "sid=; Expires=Sun, 06 Dec 2026 05:01:37 GMT; Path=/",
            ]
        );
    }

    #[test]
    fn dedup_from_request_cookie() {
        let req = RequestHead::for_test(
            "GET",
            "/",
            &[("cookie", "user_lang=en; full_name=Jane%20Doe")],
        );
        let mut cm = CookieManager::default();
        let dedup = || SetCookie {
            deduplicate: true,
            ..SetCookie::default()
        };
        cm.set_cookie(&req, "user_lang", "en", dedup());
        cm.set_cookie(&req, "full_name", "Jane Doe", dedup());
        cm.set_cookie(&req, "user_image", "", dedup());
        cm.set_cookie(&req, "user_id", "jane", dedup());
        assert!(cm.get("user_lang").is_none());
        assert!(cm.get("full_name").is_none());
        assert!(cm.get("user_image").is_none());
        assert!(cm.get("user_id").is_some());
    }

    #[test]
    fn quote_like_urllib() {
        assert_eq!(quote("Jane Doe"), "Jane%20Doe");
        assert_eq!(quote("a/b~c_d.e-f"), "a/b~c_d.e-f");
        assert_eq!(quote("é"), "%C3%A9");
        assert_eq!(unquote("%C3%A9%2"), "é%2");
    }
}
