//! Halaman HTML exception Werkzeug 3.1 (`werkzeug/exceptions.py:HTTPException.get_body`), dipakai saat
//! upstream menjawab lewat `e.get_response(environ)`: site tidak dikenal (`IncorrectSitePath`), route non-API
//! yang tidak ada (`NotFound`), body terlalu besar (`RequestEntityTooLarge`).

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

pub const NOT_FOUND_DESCRIPTION: &str = "The requested URL was not found on the server. If you entered the URL manually please check your spelling and try again.";
pub const TOO_LARGE_DESCRIPTION: &str = "The data value transmitted exceeds the capacity limit.";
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

/// Body `HTTPException.get_body`: deskripsi di-escape, baris baru menjadi `<br>`.
pub fn body(code: u16, name: &str, description: &str) -> String {
    let desc = escape(description).replace('\n', "<br>");
    format!(
        "<!doctype html>\n<html lang=en>\n<title>{code} {}</title>\n<h1>{}</h1>\n<p>{desc}</p>\n",
        escape(name),
        escape(name)
    )
}

/// Respons `HTTPException.get_response`: `Content-Type: text/html; charset=utf-8`.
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
    fn site_tidak_ada_120_byte() {
        let b = body(404, "Not Found", "unknown.localhost does not exist.");
        assert_eq!(
            b,
            "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>unknown.localhost does not exist.</p>\n"
        );
        assert_eq!(b.len(), 120);
    }

    #[test]
    fn deskripsi_di_escape_dan_br() {
        assert_eq!(
            body(404, "Not Found", "a<b>\n* x"),
            "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>a&lt;b&gt;<br>* x</p>\n"
        );
    }
}
