//! Minimal HTTP/1.1 client (hyper) and a cookie jar per side.
//!
//! Without TLS and without a connection pool: both sides run on localhost, and one connection
//! per request makes every step independent. The `Host` header is set explicitly because
//! Frappe and Karat choose the site from `Host` (lifecycle §2.2).

use crate::normalize::ReqWindow;
use crate::timeutil::{now_unix, parse_http_date};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Map, Value};
use std::time::{Duration, SystemTime};

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("invalid URL `{0}` (example: http://127.0.0.1:8020)")]
    Url(String),
    #[error("connection to {addr} failed: {source}")]
    Connect {
        addr: String,
        source: std::io::Error,
    },
    #[error("invalid request: {0}")]
    Request(#[from] http::Error),
    #[error("HTTP: {0}")]
    Hyper(#[from] hyper::Error),
    #[error("no response within {0:?}")]
    Timeout(Duration),
}

/// One side of the comparison.
#[derive(Debug, Clone)]
pub struct Target {
    pub label: String,
    /// `host:port` for the TCP connection.
    pub addr: String,
    /// Value of the `Host` header.
    pub host: String,
    /// `http://<host>:<port>` like the `Origin` header that a browser sends.
    pub origin: String,
    /// TCP address `host:port` of socket.io when it differs from [`Target::addr`] (OE: `node socketio.js` on its own
    /// port `209NN` without nginx, `DIFFTEST_ORACLE_SOCKETIO`; G2-fix-c, handoff-wave2 section 9 item 2). `None` =
    /// socket.io at the same HTTP address (the live oracle through nginx 8020, Karat). `Host` and `Origin` do not
    /// change: upstream socket.io compares the hostnames of both without the port
    /// (`realtime/middlewares/authenticate.js`).
    pub socketio_addr: Option<String>,
}

impl Target {
    /// The target that this side's socket.io client uses: `addr` replaced by [`Target::socketio_addr`] when set.
    pub fn socketio_target(&self) -> Target {
        let mut t = self.clone();
        if let Some(a) = &self.socketio_addr {
            t.addr = a.clone();
        }
        t
    }

    pub fn new(label: &str, url: &str, host: &str) -> Result<Self, HttpError> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| HttpError::Url(url.to_owned()))?;
        let authority = rest.split('/').next().unwrap_or_default();
        let (_, port) = authority
            .rsplit_once(':')
            .filter(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok())
            .ok_or_else(|| HttpError::Url(url.to_owned()))?;
        Ok(Self {
            label: label.to_owned(),
            addr: authority.to_owned(),
            host: host.to_owned(),
            origin: format!("http://{host}:{port}"),
            socketio_addr: None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    /// Request target (path + query), already encoded.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Wall clock time from opening the connection until the body is fully received (evidence for the time prefix of
    /// hash names made by this request, [`ReqWindow`]). `None` for an artificial response (tests).
    pub window: Option<ReqWindow>,
}

/// Send one request over a new connection.
pub async fn send(
    target: &Target,
    req: &HttpRequest,
    timeout: Duration,
) -> Result<HttpResponse, HttpError> {
    tokio::time::timeout(timeout, send_inner(target, req))
        .await
        .map_err(|_| HttpError::Timeout(timeout))?
}

async fn send_inner(target: &Target, req: &HttpRequest) -> Result<HttpResponse, HttpError> {
    let started = SystemTime::now();
    let stream = tokio::net::TcpStream::connect(&target.addr)
        .await
        .map_err(|source| HttpError::Connect {
            addr: target.addr.clone(),
            source,
        })?;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    let conn_task = tokio::spawn(conn);
    let mut builder = http::Request::builder()
        .method(http::Method::from_bytes(req.method.as_bytes()).map_err(http::Error::from)?)
        .uri(req.target.as_str())
        .header(http::header::HOST, target.host.as_str());
    for (k, v) in &req.headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let request = builder.body(Full::new(Bytes::from(req.body.clone())))?;
    let response = sender.send_request(request).await?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_owned(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let body = response.into_body().collect().await?.to_bytes().to_vec();
    let window = ReqWindow::from_times(started, SystemTime::now());
    conn_task.abort();
    Ok(HttpResponse {
        status,
        headers,
        body,
        window: Some(window),
    })
}

/// Simple cookie jar for one host (all Frappe cookies have `Path=/`).
#[derive(Debug, Clone, Default)]
pub struct CookieJar {
    cookies: Vec<(String, String)>,
}

impl CookieJar {
    /// Apply one `Set-Cookie` header. A cookie with `Max-Age<=0` or `Expires` in the
    /// past is deleted, as in a browser (a Frappe logout sends `sid=Guest`, then an expired `sid=`).
    pub fn apply(&mut self, set_cookie: &str) {
        let mut parts = set_cookie.split(';');
        let Some((name, value)) = parts.next().and_then(|p| p.split_once('=')) else {
            return;
        };
        let (name, value) = (name.trim(), value.trim());
        let mut expired = false;
        for attr in parts {
            let (k, v) = attr.split_once('=').unwrap_or((attr, ""));
            match k.trim().to_ascii_lowercase().as_str() {
                "max-age" => expired |= v.trim().parse::<i64>().is_ok_and(|n| n <= 0),
                "expires" => expired |= parse_http_date(v.trim()).is_some_and(|t| t < now_unix()),
                _ => {}
            }
        }
        let pos = self.cookies.iter().position(|(n, _)| n == name);
        match (expired, pos) {
            (true, Some(i)) => {
                self.cookies.remove(i);
            }
            (true, None) => {}
            (false, Some(i)) => self.cookies[i].1 = value.to_owned(),
            (false, None) => self.cookies.push((name.to_owned(), value.to_owned())),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.cookies
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Value of the `Cookie` header, `None` when the jar is empty.
    pub fn header(&self) -> Option<String> {
        (!self.cookies.is_empty()).then(|| {
            self.cookies
                .iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join("; ")
        })
    }

    /// Jar content as an object (path `cookies`).
    pub fn snapshot(&self) -> Value {
        Value::Object(
            self.cookies
                .iter()
                .map(|(n, v)| (n.clone(), Value::String(v.clone())))
                .collect::<Map<_, _>>(),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn target_parses_url() {
        let t = Target::new("oracle", "http://127.0.0.1:8020", "oracle.localhost").unwrap();
        assert_eq!(t.addr, "127.0.0.1:8020");
        assert_eq!(t.origin, "http://oracle.localhost:8020");
        assert!(Target::new("x", "https://a:1", "h").is_err());
        assert!(Target::new("x", "http://a", "h").is_err());
    }

    #[test]
    fn jar_follows_frappe_logout() {
        let mut jar = CookieJar::default();
        jar.apply("sid=abc; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax");
        jar.apply("system_user=yes; Path=/; SameSite=Lax");
        assert_eq!(jar.header().unwrap(), "sid=abc; system_user=yes");
        // Logout: sid=Guest, then deletion with Expires set to yesterday.
        jar.apply("sid=Guest; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax");
        assert_eq!(jar.get("sid"), Some("Guest"));
        jar.apply("sid=; Expires=Sun, 06 Dec 2020 05:02:49 GMT; Path=/");
        jar.apply("system_user=; Max-Age=0; Path=/");
        assert_eq!(jar.get("sid"), None);
        assert_eq!(jar.snapshot(), json!({}));
        assert_eq!(jar.header(), None);
    }
}
