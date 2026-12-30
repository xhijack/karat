//! Router tests (tower oneshot) for the request cycle without a DB: site resolution, form_dict, registry, envelope,
//! errors, cookies. The expected shapes come from the oracle (docs/m1/lifecycle.md §2–3).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::body::Body;
use common::{req, send};
use serde_json::{Value as Json, json};

const FORM: &str = "application/x-www-form-urlencoded; charset=UTF-8";

#[tokio::test]
async fn ping_get_post_query() {
    let r = common::router("ping").await;
    for method in ["GET", "POST", "QUERY", "PUT", "DELETE"] {
        let res = send(
            &r,
            req(method, "/api/method/ping").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(res.status, 200, "{method}");
        assert_eq!(res.body, r#"{"message":"pong"}"#);
        assert_eq!(res.header("content-type"), Some("application/json"));
        assert_eq!(
            res.header("cache-control"),
            Some("no-store,no-cache,must-revalidate,max-age=0")
        );
    }
    for path in [
        "/api/method/frappe.ping",
        "/api/v1/method/ping",
        "/api/method/ping/extra",
    ] {
        let res = send(&r, req("GET", path).body(Body::empty()).unwrap()).await;
        assert_eq!(res.body, r#"{"message":"pong"}"#, "{path}");
    }
}

#[tokio::test]
async fn unknown_site_404_werkzeug() {
    let r = common::router("site404").await;
    let res = send(
        &r,
        axum::http::Request::get("/api/method/ping")
            .header("host", "unknown.localhost")
            .header("accept", "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.header("content-type"), Some("text/html; charset=utf-8"));
    assert_eq!(
        res.body,
        "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>unknown.localhost does not exist.</p>\n"
    );
    assert_eq!(res.body.len(), 120);
    assert!(res.cookies().is_empty());
    assert_eq!(
        res.header("cache-control"),
        Some("no-store,no-cache,must-revalidate,max-age=0")
    );

    // A non-empty X-Frappe-Site-Name wins over Host; an empty one falls back to Host.
    let res = send(
        &r,
        axum::http::Request::get("/api/method/ping")
            .header("host", "unknown.localhost")
            .header("x-frappe-site-name", common::SITE)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    let res = send(
        &r,
        axum::http::Request::get("/api/method/ping")
            .header("host", "test.localhost:9999")
            .header("x-frappe-site-name", "")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    let res = send(
        &r,
        axum::http::Request::get("/api/method/ping")
            .header("x-frappe-site-name", "nope.localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(res.body.contains("<p>nope.localhost does not exist.</p>"));
    // Illegal name: the same 404 (DEV-6).
    let res = send(
        &r,
        axum::http::Request::get("/api/method/ping")
            .header("x-frappe-site-name", "bad/site")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);
    assert!(res.body.contains("<p>bad/site does not exist.</p>"));
}

#[tokio::test]
async fn form_dict_query_form_json() {
    let r = common::router("form").await;
    let res = send(
        &r,
        req("QUERY", "/api/method/frappe.test.echo?b=1&a=2&a=9&_=123")
            .header("content-type", FORM)
            .body(Body::from("a=3&c=4&c=5&d"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.body,
        r#"{"message":{"b":"1","a":"3","c":"4","d":"","cmd":"frappe.test.echo"}}"#
    );

    let res = send(
        &r,
        req("POST", "/api/method/frappe.test.echo?ignored=1")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"x":[1,2.5],"y":null,"_":1}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(
        res.body,
        r#"{"message":{"x":[1,2.5],"y":null,"cmd":"frappe.test.echo"}}"#
    );

    let res = send(
        &r,
        req("POST", "/api/method/frappe.test.echo")
            .header("content-type", "application/json")
            .body(Body::from("[1,2]"))
            .unwrap(),
    )
    .await;
    assert_eq!(
        res.body,
        r#"{"message":{"data":[1,2],"cmd":"frappe.test.echo"}}"#
    );
}

#[tokio::test]
async fn malformed_json_and_scalar_417() {
    let r = common::router("badjson").await;
    let res = send(
        &r,
        req("QUERY", "/api/method/frappe.client.get_count?doctype=User")
            .header("content-type", "application/json")
            .header("x-test-user", "Administrator")
            .body(Body::from("{bad"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 417);
    let j = res.json();
    // The error happens before HTTPRequest: still Guest, without a traceback and without cookies.
    assert_eq!(
        j.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["exc_type", "_server_messages"]
    );
    assert_eq!(j["exc_type"], "DataError");
    let msgs = res.server_messages();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["message"], "Invalid request body");
    assert_eq!(msgs[0]["indicator"], "red");
    assert_eq!(msgs[0]["raise_exception"], 1);
    assert_eq!(msgs[0]["__frappe_exc_id"].as_str().unwrap().len(), 56);
    assert!(res.cookies().is_empty());

    let res = send(
        &r,
        req("POST", "/api/method/ping")
            .header("content-type", "application/json")
            .body(Body::from("5"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 417);
    assert_eq!(res.json()["exc_type"], "ValidationError");
    assert_eq!(
        res.server_messages()[0]["message"],
        "Invalid request arguments"
    );
}

#[tokio::test]
async fn unknown_method() {
    let r = common::router("unknown").await;
    let cases = [
        (
            "frappe.nope.x",
            vec![
                "Failed to get method for command frappe.nope.x with No module named 'frappe.nope'",
            ],
        ),
        (
            "frappe.client.nope",
            vec![
                "Failed to get method for command frappe.client.nope with module 'frappe.client' has no attribute 'nope'",
            ],
        ),
        (
            "foo.bar.baz",
            vec![
                "App foo is not installed",
                "Failed to get method for command foo.bar.baz with App foo is not installed",
            ],
        ),
        (
            "foo",
            vec!["Failed to get method for command foo with 'foo'"],
        ),
    ];
    for (path, messages) in cases {
        let res = send(
            &r,
            req("GET", &format!("/api/method/{path}"))
                .header("accept", "application/json")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(res.status, 417, "{path}");
        let j = res.json();
        assert_eq!(j["exc_type"], "ValidationError");
        assert!(j.get("exception").is_none(), "Guest gets no traceback");
        let got: Vec<Json> = res
            .server_messages()
            .iter()
            .map(|m| m["message"].clone())
            .collect();
        assert_eq!(
            got,
            messages.iter().map(|m| json!(m)).collect::<Vec<_>>(),
            "{path}"
        );
        let first = &res.server_messages()[0];
        assert_eq!(
            first.as_object().unwrap().keys().collect::<Vec<_>>(),
            [
                "message",
                "as_table",
                "title",
                "indicator",
                "raise_exception",
                "__frappe_exc_id"
            ]
        );
        // Session cookies are still flushed on error responses.
        assert_eq!(res.cookies().len(), 1);
    }

    // The function exists but is not whitelisted -> 403 with the title Method Not Allowed.
    let res = send(
        &r,
        req("GET", "/api/method/frappe.client.helper")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 403);
    assert_eq!(res.json()["exc_type"], "PermissionError");
    let m = &res.server_messages()[0];
    assert_eq!(m["title"], "Method Not Allowed");
    assert_eq!(
        m["message"],
        "<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>frappe.client.helper</strong> is not whitelisted.</div>"
    );
    assert_eq!(
        res.header("www-authenticate"),
        Some(
            "Bearer resource_metadata=\"http://test.localhost:8021/.well-known/oauth-protected-resource\""
        )
    );

    // Whitelisted upstream but not ported yet: check guest and the HTTP method of the decorator first, then D-4.
    for (path, user, method, status) in [
        ("frappe.client.get_list", None, "GET", 403),
        ("frappe.client.get_list", Some("Administrator"), "GET", 501),
        ("upload_file", None, "GET", 501),
        ("logout", None, "GET", 403),
        ("frappe.handler.logout", None, "GET", 403),
        ("frappe.handler.logout", None, "POST", 501),
    ] {
        let mut b = req(method, &format!("/api/method/{path}"));
        if let Some(u) = user {
            b = b.header("x-test-user", u);
        }
        let res = send(&r, b.body(Body::empty()).unwrap()).await;
        assert_eq!(res.status, status, "{path} {user:?} {method}");
        if status == 501 {
            assert_eq!(res.json()["exc_type"], "NotImplementedError");
            // The dialog is for the user; `exception` stays the text that the harness and the log read.
            let detail = format!("Karat M1: method {path}");
            let dialog = &res.server_messages()[0];
            assert_eq!(dialog["title"], "Not supported by Karat yet");
            assert_eq!(
                dialog["message"],
                format!(
                    "This action is not available in Karat yet.<br><small class=\"text-muted\">{detail}</small>"
                )
            );
            if user.is_some() {
                assert_eq!(
                    res.json()["exception"],
                    format!("NotImplementedError: {detail}")
                );
            }
        }
    }
    let res = send(
        &r,
        req("GET", "/api/method/frappe.handler.logout")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.server_messages()[0]["message"], "Not permitted");
}

#[tokio::test]
async fn http_method_and_guest() {
    let r = common::router("httpmethod").await;
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.post_only")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 403);
    assert_eq!(res.server_messages()[0]["message"], "Not permitted");
    for m in ["HEAD", "FOO", "PATCH"] {
        let res = send(&r, req(m, "/api/method/ping").body(Body::empty()).unwrap()).await;
        assert_eq!(res.status, 403, "{m}");
    }
    // Guest on a non-guest method -> 403 not whitelisted; with session_expired -> 401.
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.private")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 403);
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.private")
            .header("x-test-expired", "1")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 401);
    assert_eq!(
        res.body,
        r#"{"session_expired":1,"exc_type":"SessionExpired"}"#
    );
    // Guest with HTML tags in an argument of a non-xss_safe guest method: `sanitize_html` before the handler (K7, M3
    // S13).
    let res = send(
        &r,
        req(
            "GET",
            "/api/method/frappe.test.echo?x=%3Cb%20onclick%3D%22y%22%3Ehi%3C/b%3E&y=1%20%3C%202&j=%5B%22%3Cb%3E%22%5D",
        )
        .body(Body::empty())
        .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.json()["message"],
        json!({"x": "<b>hi</b>", "y": "1 < 2", "j": "[\"<b>\"]", "cmd": "frappe.test.echo"})
    );
}

#[tokio::test]
async fn options_api_route_and_v2() {
    let r = common::router("options").await;
    let res = send(
        &r,
        req("OPTIONS", "/api/method/ping")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, "");
    assert_eq!(
        res.header("content-type"),
        Some("text/plain; charset=utf-8")
    );
    assert!(res.cookies().is_empty(), "OPTIONS without HTTPRequest");
    assert_eq!(
        res.header("cache-control"),
        Some("no-store,no-cache,must-revalidate,max-age=0")
    );

    let res = send(
        &r,
        req("GET", "/api/nonexistent").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body, r#"{"exc_type":"DoesNotExistError"}"#);

    // `/api/v2/method/ping` calls `frappe.ping` directly, with any HTTP method (api/v2.py:url_rules).
    let res = send(
        &r,
        req("PATCH", "/api/v2/method/ping")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, r#"{"data":"pong"}"#);

    // A route without a trailing slash and with the wrong method: werkzeug 405 with `Allow`.
    let res = send(
        &r,
        req("PUT", "/api/resource/KT%20Simple")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 405);
    assert_eq!(res.header("allow"), Some("GET, QUERY, HEAD, POST"));
    assert_eq!(res.header("content-type"), Some("text/html; charset=utf-8"));

    // Unknown v2 path: DoesNotExistError in the v2 format.
    let res = send(&r, req("GET", "/api/v2/nope").body(Body::empty()).unwrap()).await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body, r#"{"errors":[{"type":"DoesNotExistError"}]}"#);

    // `/api/v2/mcp`: D-4 (S-HTTP-19) in the v2 error format.
    let res = send(&r, req("POST", "/api/v2/mcp").body(Body::empty()).unwrap()).await;
    assert_eq!(res.status, 501);
    assert_eq!(res.json()["errors"][0]["type"], "NotImplementedError");
    assert!(res.json().get("messages").is_none());

    let res = send(&r, req("PUT", "/desk").body(Body::empty()).unwrap()).await;
    assert_eq!(res.status, 404);
    assert!(
        res.body
            .contains("The requested URL was not found on the server.")
    );
    assert_eq!(
        res.cookies().len(),
        1,
        "NotFound after HTTPRequest still carries the cookie"
    );
}

#[tokio::test]
async fn cmd_branch() {
    let r = common::router("cmd").await;
    let res = send(
        &r,
        req("POST", "/api/method/frappe.client.get_count")
            .header("content-type", FORM)
            .body(Body::from("cmd=ping"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"pong"}"#);
    let res = send(
        &r,
        req("GET", "/desk?cmd=ping").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, r#"{"message":"pong"}"#);
}

#[tokio::test]
async fn docs_and_messages_envelope() {
    let r = common::router("envelope").await;
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.docs")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        res.body,
        r#"{"docs":[{"name":"x"}],"docinfo":{"a":1},"_link_titles":{}}"#
    );
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.nothing")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, "{}");
    let res = send(
        &r,
        req("POST", "/api/method/frappe.test.saved")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        res.body,
        r#"{"_server_messages":"[\"{\\\"message\\\":\\\"Saved\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"green\\\",\\\"alert\\\":1}\"]"}"#
    );
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.http_cache")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        res.header("cache-control"),
        Some("private,max-age=600,stale-while-revalidate=10800")
    );
    assert_eq!(res.cookies().len(), 1);
}

#[tokio::test]
async fn error_body_and_traceback() {
    let r = common::router("errors").await;
    // Administrator (System User): exception, exc_type, exc, _server_messages.
    let res = send(
        &r,
        req("POST", "/api/method/frappe.test.throw")
            .header("x-test-user", "Administrator")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 417);
    let j = res.json();
    assert_eq!(
        j.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["exception", "exc_type", "exc", "_server_messages"]
    );
    assert_eq!(
        j["exception"],
        "frappe.exceptions.MandatoryError: Value missing"
    );
    assert_eq!(j["exc_type"], "MandatoryError");
    let exc: Vec<String> = serde_json::from_str(j["exc"].as_str().unwrap()).unwrap();
    assert_eq!(exc.len(), 1);

    // Guest: without exception/exc.
    let res = send(
        &r,
        req("POST", "/api/method/frappe.test.throw")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        res.json().as_object().unwrap().keys().collect::<Vec<_>>(),
        ["exc_type", "_server_messages"]
    );

    // 404 without a traceback even for Administrator.
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.not_found")
            .header("x-test-user", "Administrator")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);
    assert_eq!(
        res.json().as_object().unwrap().keys().collect::<Vec<_>>(),
        ["exc_type", "_server_messages"]
    );

    // A missing required argument -> 500 TypeError without _server_messages; a wrong type -> 417 FrappeTypeError.
    let res = send(
        &r,
        req("GET", "/api/method/frappe.client.get_count")
            .header("x-test-user", "Administrator")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 500);
    assert_eq!(
        res.json()["exception"],
        "TypeError: get_count() missing 1 required positional argument: 'doctype'"
    );
    assert!(res.json().get("_server_messages").is_none());
    let res = send(
        &r,
        req("QUERY", "/api/method/frappe.client.get_count")
            .header("x-test-user", "Administrator")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"doctype":["a"]}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 417);
    assert_eq!(
        res.json()["exception"],
        "frappe.exceptions.FrappeTypeError: Argument 'doctype' in 'frappe.client.get_count' should be of type 'str' but got 'list' instead."
    );

    // Accept text/html on /api -> `ErrorPage` is rendered by the website renderer (`app.py:handle_exception`, since M4
    // S7). The test website renderer answers D-4, so this gives the minimal 501 page `Karat M1:`
    // (`response::not_implemented_page`); the `ErrorPage` page itself is tested by the scenario `www/error_page`.
    let res = send(
        &r,
        req("GET", "/api/method/frappe.nope.x")
            .header("accept", "text/html")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 501);
    assert_eq!(res.header("content-type"), Some("text/html; charset=utf-8"));
    assert!(res.body.contains("Karat M1: test web page"));
}

#[tokio::test]
async fn registry_requires_session_and_website_renderer() {
    use karat_http::{AppConfig, AppState, Registry, RegistryError};
    let errors = AppState::new(AppConfig::default(), Registry::new())
        .err()
        .unwrap();
    assert_eq!(
        errors,
        vec![
            RegistryError::MissingWebRenderer,
            RegistryError::MissingSessionLayer
        ]
    );
}

/// A D-4 error from the (test) website renderer uses the minimal 501 HTML page or JSON (`respond_as_json`).
#[tokio::test]
async fn web_error_page_d4() {
    let r = common::router("web").await;
    let res = send(&r, req("GET", "/login").body(Body::empty()).unwrap()).await;
    assert_eq!(res.status, 501);
    assert_eq!(res.header("content-type"), Some("text/html; charset=utf-8"));
    let res = send(
        &r,
        req("GET", "/login")
            .header("accept", "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 501);
    assert_eq!(res.json()["exc_type"], "NotImplementedError");
}

#[tokio::test]
async fn too_large_body_413() {
    let (_, r) = common::setup(
        "toolarge",
        r#"{"db_name":"karat_nodb","db_password":"x","max_file_size":10}"#,
    )
    .await;
    let res = send(
        &r,
        req("POST", "/api/method/ping")
            .header("content-type", FORM)
            .body(Body::from("a=0123456789012345"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 413);
    assert!(
        res.body
            .contains("<title>413 Request Entity Too Large</title>")
    );
    assert!(res.cookies().is_empty());
}

/// K-G3-8: the oracle's nginx `client_max_body_size 50m` (`frappe.conf`). `Content-Length` > 52,428,800 is answered
/// with the nginx 413 page (176 bytes, `text/html`, `Connection: close`, security headers) in all locations except
/// `/protected` (404 first), before the 301 rewrites and assets; exactly 50 MiB passes. A chunked body > 50 MiB with a
/// site `max_file_size` of 100 MiB: nginx 413, not Werkzeug. The shapes come from the live oracle (POST without a
/// session).
#[tokio::test]
async fn body_over_nginx_limit_50m_413() {
    let (_, r) = common::setup(
        "nginx413",
        r#"{"db_name":"karat_nodb","db_password":"x","max_file_size":104857600}"#,
    )
    .await;
    let nginx_413 = "<html>\r\n<head><title>413 Request Entity Too Large</title></head>\r\n<body>\r\n<center><h1>413 \
                     Request Entity Too Large</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n";
    for (method, path) in [
        ("POST", "/api/method/ping"),
        ("GET", "/api/method/ping"),
        ("POST", "/api/method/upload_file"),
        ("POST", "/assets/frappe/x.js"),
        ("POST", "/login/"),
        ("POST", "/socket.io/"),
        ("PUT", "/private/files/x.txt"),
    ] {
        let res = send(
            &r,
            req(method, path)
                .header("content-length", "52428801")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(res.status, 413, "{method} {path}");
        assert_eq!(res.body, nginx_413, "{method} {path}");
        assert_eq!(res.header("content-type"), Some("text/html"));
        assert_eq!(res.header("connection"), Some("close"));
        assert_eq!(res.header("x-frame-options"), Some("SAMEORIGIN"));
        assert!(res.cookies().is_empty());
    }
    let res = send(
        &r,
        req("POST", "/protected/x")
            .header("content-length", "52428801")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);
    // Exactly 50 MiB: passes the nginx layer (the body is empty in this test, so ping is answered as usual).
    let res = send(
        &r,
        req("GET", "/api/method/ping")
            .header("content-length", "52428800")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_ne!(res.status, 413, "{}", res.body);
    // A body without a Content-Length header (chunked) of 51 MiB, Werkzeug limit 100 MiB: nginx rejects it first.
    let res = send(
        &r,
        req("POST", "/api/method/ping")
            .header("content-type", FORM)
            .body(Body::from(vec![b'a'; 51 * 1024 * 1024]))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 413);
    assert_eq!(res.body, nginx_413);
    assert_eq!(res.header("connection"), Some("close"));
}

#[tokio::test]
async fn now_in_system_settings_time_zone() {
    let r = common::router("now").await;
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.now")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"2026-12-07 12:01:37.123456"}"#);
}

/// RULE-DOC-4, M5 S8 (FR-AUTH-7): `rate_limit` in the site config installs `frappe.rate_limiter.apply` (hook
/// `before_request`, `crates/karat-http/src/rate_limiter.rs`). Without a reachable Redis the raw `frappe.cache.get`
/// fails and the request becomes a 500 (redis-py `ConnectionError` is not swallowed), instead of being served without a
/// limit. The second site uses the test `redis_cache` that is not a URL, so that its 500 certainly does not come from
/// an L1 dropped by the bus and then a DB that does not exist. The Redis path (headers `X-RateLimit-*`, 429
/// `TooManyRequestsError` + `Retry-After`, non-JSON `Too Many Requests`) is unit tested in `rate_limiter.rs` and
/// `pipeline::tests::before_request_conf_rate_limit` with a memory cache: a real Redis in this router test would
/// install the invalidation bus, which drops the primed System Settings cache, and then the request would touch the DB
/// that deliberately does not exist.
#[tokio::test]
async fn rate_limit_in_config_without_redis_500() {
    for (name, redis) in [
        ("ratelimit", r#""redis_cache":"redis://127.0.0.1:1","#),
        ("ratelimit-tanpa-bus", ""),
    ] {
        let config = r#""db_name":"karat_nodb","db_password":"x","rate_limit":{"limit":0.000001,"window":60}"#;
        let (_s, r) = common::setup(name, &format!("{{{redis}{config}}}")).await;
        let res = send(
            &r,
            req("GET", "/api/method/ping")
                .header("accept", "application/json")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(res.status, 500, "{name}: {}", res.body);
        assert!(!res.headers.contains_key("x-ratelimit-limit"), "{name}");
    }
    // A falsy value (`{}`) does not install the rate limiter, like upstream's `if rate_limit:`.
    let (_s, r) = common::setup(
        "ratelimit-empty",
        r#"{"db_name":"karat_nodb","db_password":"x","rate_limit":{}}"#,
    )
    .await;
    let res = send(
        &r,
        req("GET", "/api/method/ping").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
}
