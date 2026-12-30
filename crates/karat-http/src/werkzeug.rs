//! HTML pages of Werkzeug 3.1 exceptions (`werkzeug/exceptions.py:HTTPException.get_body`), used when
//! upstream answers through `e.get_response(environ)`: unknown site (`IncorrectSitePath`), a non-API route
//! that does not exist (`NotFound`), body too large (`RequestEntityTooLarge`).

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

pub const NOT_FOUND_DESCRIPTION: &str = "The requested URL was not found on the server. If you entered the URL manually please check your spelling and try again.";
pub const TOO_LARGE_DESCRIPTION: &str = "The data value transmitted exceeds the capacity limit.";
pub const METHOD_NOT_ALLOWED_DESCRIPTION: &str = "The method is not allowed for the requested URL.";
pub const INTERNAL_ERROR_DESCRIPTION: &str = "The server encountered an internal error and was unable to complete your request. Either the server is overloaded or there is an error in the application.";

/// `markupsafe.escape`.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The body of `HTTPException.get_body`: the description is escaped, newlines become `<br>`.
pub fn body(code: u16, name: &str, description: &str) -> String {
    let desc = escape(description).replace('\n', "<br>");
    format!(
        "<!doctype html>\n<html lang=en>\n<title>{code} {}</title>\n<h1>{}</h1>\n<p>{desc}</p>\n",
        escape(name),
        escape(name)
    )
}

/// The response of `HTTPException.get_response`: `Content-Type: text/html; charset=utf-8`.
pub fn response(status: StatusCode, name: &str, description: &str) -> Response {
    let mut res = Response::new(Body::from(body(status.as_u16(), name, description)));
    *res.status_mut() = status;
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    res
}

pub fn not_found(description: &str) -> Response {
    response(StatusCode::NOT_FOUND, "Not Found", description)
}

/// `MethodNotAllowed(valid_methods)`: the 405 page with the header `Allow` (`", ".join(valid_methods)`). The upstream
/// order of `valid_methods` comes from a Python `set` (`StateMachineMatcher.match`, `have_match_for`); Karat uses the
/// order of the rules (DEV-18).
pub fn method_not_allowed(valid_methods: &[&str]) -> Response {
    let mut res = response(
        StatusCode::METHOD_NOT_ALLOWED,
        "Method Not Allowed",
        METHOD_NOT_ALLOWED_DESCRIPTION,
    );
    if !valid_methods.is_empty()
        && let Ok(v) = HeaderValue::from_str(&valid_methods.join(", "))
    {
        res.headers_mut().insert(header::ALLOW, v);
    }
    res
}

pub fn too_large() -> Response {
    response(
        StatusCode::PAYLOAD_TOO_LARGE,
        "Request Entity Too Large",
        TOO_LARGE_DESCRIPTION,
    )
}

pub fn internal_error() -> Response {
    response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Internal Server Error",
        INTERNAL_ERROR_DESCRIPTION,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_site_120_bytes() {
        let b = body(404, "Not Found", "unknown.localhost does not exist.");
        assert_eq!(
            b,
            "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>unknown.localhost does not exist.</p>\n"
        );
        assert_eq!(b.len(), 120);
    }

    #[test]
    fn method_not_allowed_153_byte() {
        let res = method_not_allowed(&["GET", "HEAD"]);
        assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(res.headers()[header::ALLOW], "GET, HEAD");
        assert_eq!(
            body(405, "Method Not Allowed", METHOD_NOT_ALLOWED_DESCRIPTION).len(),
            153
        );
    }

    #[test]
    fn description_escaped_and_br() {
        assert_eq!(
            body(404, "Not Found", "a<b>\n* x"),
            "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>a&lt;b&gt;<br>* x</p>\n"
        );
    }
}
