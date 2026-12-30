//! The gunicorn 23.0.0 error page (`gunicorn/util.py:write_error`, called by
//! `gunicorn/workers/base.py: Worker.handle_error`): the answer when an exception escapes from Frappe's WSGI app
//! (`app.py:application`), e.g. an object that cannot be serialised fails again in `utils/response.py:report_error`, or
//! the commit/rollback at the end of the request fails in the `else` block. There is no Frappe response at all: no
//! `process_response` (`Cache-Control`), cookies, or `X-Page-Name` header. The security headers and `Server` are added
//! by the nginx layer as for other responses.

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

/// `textwrap.dedent(html_error) % {"reason": reason, "mesg": html.escape(mesg)}` with an empty `mesg` for a
/// normal exception (not a request parsing error).
pub fn body(reason: &str) -> String {
    format!(
        "<html>\n  <head>\n    <title>{reason}</title>\n  </head>\n  <body>\n    <h1><p>{reason}</p></h1>\n    \n  </body>\n</html>\n"
    )
}

/// `write_error(sock, 500, "Internal Server Error", "")`: `Content-Type: text/html` (without charset); gunicorn's
/// `Connection: close` does not reach the client (nginx keeps its own connection).
pub fn internal_error() -> Response {
    let mut res = Response::new(Body::from(body("Internal Server Error")));
    *res.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html"));
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_500_matches_oracle() {
        // Recorded from the oracle: POST reportview.get_list {"run": false} (141 bytes).
        let b = body("Internal Server Error");
        assert_eq!(
            b,
            "<html>\n  <head>\n    <title>Internal Server Error</title>\n  </head>\n  <body>\n    <h1><p>Internal Server Error</p></h1>\n    \n  </body>\n</html>\n"
        );
        assert_eq!(b.len(), 141);
        let res = internal_error();
        assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "text/html");
        assert!(res.headers().get(header::CACHE_CONTROL).is_none());
    }
}
