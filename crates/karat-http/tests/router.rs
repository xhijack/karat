//! Uji router (tower oneshot) untuk siklus request tanpa DB: resolusi site, form_dict, registry, amplop,
//! error, cookie. Bentuk yang diharapkan diambil dari oracle (docs/m1/lifecycle.md §2–3).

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
async fn site_tidak_dikenal_404_werkzeug() {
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

    // X-Frappe-Site-Name tidak kosong menang atas Host; kosong jatuh ke Host.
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
    // Nama ilegal: 404 yang sama (DEV-6).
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
async fn json_rusak_dan_skalar_417() {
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
    // Error terjadi sebelum HTTPRequest: masih Guest, tanpa traceback dan tanpa cookie.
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
async fn method_tidak_dikenal() {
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
        assert!(j.get("exception").is_none(), "Guest tanpa traceback");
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
        // Cookie sesi tetap di-flush pada respons error.
        assert_eq!(res.cookies().len(), 1);
    }

    // Fungsi ada tetapi tidak whitelisted -> 403 dengan title Method Not Allowed.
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

    // Whitelisted di upstream tetapi belum di-port: cek guest dan method HTTP dari dekorator dulu, lalu D-4.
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
            let cmd = path;
            assert_eq!(
                res.server_messages()[0]["message"],
                format!("Karat M1: method {cmd}")
            );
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
async fn method_http_dan_guest() {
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
    // Guest ke method non-guest -> 403 not whitelisted; dengan session_expired -> 401.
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
    // Guest dengan tag HTML di argumen method guest non-xss_safe: `sanitize_html` sebelum handler (K7, M3 S13).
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
async fn options_api_route_dan_v2() {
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
    assert!(res.cookies().is_empty(), "OPTIONS tanpa HTTPRequest");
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

    // `/api/v2/method/ping` memanggil `frappe.ping` langsung, metode apa pun (api/v2.py:url_rules).
    let res = send(
        &r,
        req("PATCH", "/api/v2/method/ping")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, r#"{"data":"pong"}"#);

    // Rute tanpa slash akhir dengan metode salah: 405 werkzeug dengan `Allow`.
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

    // Path v2 tak dikenal: DoesNotExistError format v2.
    let res = send(&r, req("GET", "/api/v2/nope").body(Body::empty()).unwrap()).await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body, r#"{"errors":[{"type":"DoesNotExistError"}]}"#);

    // `/api/v2/mcp`: D-4 (S-HTTP-19) dalam format error v2.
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
        "NotFound setelah HTTPRequest tetap membawa cookie"
    );
}

#[tokio::test]
async fn cabang_cmd() {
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
async fn amplop_docs_dan_pesan() {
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
async fn body_error_dan_traceback() {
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

    // Guest: tanpa exception/exc.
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

    // 404 tanpa traceback walau Administrator.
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

    // Argumen wajib hilang -> 500 TypeError tanpa _server_messages; tipe salah -> 417 FrappeTypeError.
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

    // Accept text/html di /api -> `ErrorPage` dirender renderer website (`app.py:handle_exception`, sejak M4 S7).
    // Renderer website uji menjawab D-4, jadi halaman 501 minimal `Karat M1:` (`response::not_implemented_page`);
    // halaman `ErrorPage` sendiri diuji skenario `www/error_page`.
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
    assert!(res.body.contains("Karat M1: halaman web uji"));
}

#[tokio::test]
async fn registry_wajib_sesi_dan_renderer_website() {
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

/// Error D-4 dari renderer website (uji) memakai halaman HTML 501 minimal atau JSON (`respond_as_json`).
#[tokio::test]
async fn halaman_web_error_d4() {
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
async fn body_terlalu_besar_413() {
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

/// K-G3-8: nginx oracle `client_max_body_size 50m` (`frappe.conf`). `Content-Length` > 52.428.800 dijawab 413
/// halaman nginx (176 byte, `text/html`, `Connection: close`, header keamanan) di semua location kecuali
/// `/protected` (404 lebih dulu), sebelum rewrite 301 dan aset; tepat 50 MiB lolos. Body chunked > 50 MiB dengan
/// `max_file_size` site 100 MiB: 413 nginx, bukan Werkzeug. Bentuk dari oracle hidup (POST tanpa sesi).
#[tokio::test]
async fn body_melebihi_batas_nginx_50m_413() {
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
    // Tepat 50 MiB: lolos lapisan nginx (body kosong di uji ini, jadi ping dijawab biasa).
    let res = send(
        &r,
        req("GET", "/api/method/ping")
            .header("content-length", "52428800")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_ne!(res.status, 413, "{}", res.body);
    // Body tanpa header Content-Length (chunked) 51 MiB, batas Werkzeug 100 MiB: nginx menolak lebih dulu.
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
async fn now_di_zona_system_settings() {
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

/// RULE-DOC-4, M5 S8 (FR-AUTH-7): `rate_limit` di config site memasang `frappe.rate_limiter.apply` (hook
/// `before_request`, `crates/karat-http/src/rate_limiter.rs`). Tanpa Redis yang terjangkau (`redis_cache` bawaan
/// 127.0.0.1:13311 tidak ada) `frappe.cache.get` mentah gagal dan request menjadi 500 (redis-py `ConnectionError` tidak
/// ditelan), bukan dilayani tanpa batas. Jalur Redis (header `X-RateLimit-*`, 429 `TooManyRequestsError` +
/// `Retry-After`, `Too Many Requests` non-JSON) diuji unit di `rate_limiter.rs` dan
/// `pipeline::tests::before_request_conf_rate_limit` dengan cache memori: Redis nyata di uji router ini memasang bus
/// invalidasi yang membuang cache System Settings yang di-prime, lalu request menyentuh DB yang sengaja tidak ada.
#[tokio::test]
async fn rate_limit_di_config_tanpa_redis_500() {
    let (_s, r) = common::setup(
        "ratelimit",
        r#"{"db_name":"karat_nodb","db_password":"x","rate_limit":{"limit":0.000001,"window":60}}"#,
    )
    .await;
    let res = send(
        &r,
        req("GET", "/api/method/ping")
            .header("accept", "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 500, "{}", res.body);
    assert!(!res.headers.contains_key("x-ratelimit-limit"));
    // Nilai falsy (`{}`) tidak memasang rate limiter, seperti `if rate_limit:` upstream.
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
