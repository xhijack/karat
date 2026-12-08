//! Halaman error gunicorn 23.0.0 (`gunicorn/util.py:write_error`, dipanggil `gunicorn/workers/base.py:
//! Worker.handle_error`): jawaban bila exception lolos dari WSGI app Frappe (`app.py:application`), mis. objek yang
//! tidak bisa diserialisasi gagal lagi di `utils/response.py:report_error`, atau commit/rollback akhir request yang
//! gagal di blok `else`. Tidak ada respons Frappe sama sekali: tanpa `process_response` (`Cache-Control`), cookie,
//! atau header `X-Page-Name`. Header keamanan dan `Server` ditambahkan lapisan nginx seperti respons lain.

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

/// `textwrap.dedent(html_error) % {"reason": reason, "mesg": html.escape(mesg)}` dengan `mesg` kosong untuk
/// exception biasa (bukan error parsing request).
pub fn body(reason: &str) -> String {
    format!(
        "<html>\n  <head>\n    <title>{reason}</title>\n  </head>\n  <body>\n    <h1><p>{reason}</p></h1>\n    \n  </body>\n</html>\n"
    )
}

/// `write_error(sock, 500, "Internal Server Error", "")`: `Content-Type: text/html` (tanpa charset); `Connection:
/// close` gunicorn tidak sampai ke klien (nginx menjaga koneksinya sendiri).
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
    fn halaman_500_sama_dengan_oracle() {
        // Direkam dari oracle: POST reportview.get_list {"run": false} (141 byte).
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
