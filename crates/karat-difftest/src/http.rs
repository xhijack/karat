//! Klien HTTP/1.1 minimal (hyper) dan jar cookie per sisi.
//!
//! Tanpa TLS dan tanpa connection pool: kedua sisi berjalan di localhost, dan satu koneksi
//! per request membuat setiap langkah independen. Header `Host` diatur eksplisit karena
//! site Frappe dan Karat dipilih dari `Host` (lifecycle §2.2).

use crate::normalize::ReqWindow;
use crate::timeutil::{now_unix, parse_http_date};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Map, Value};
use std::time::{Duration, SystemTime};

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("URL tidak valid `{0}` (contoh: http://127.0.0.1:8020)")]
    Url(String),
    #[error("koneksi ke {addr} gagal: {source}")]
    Connect {
        addr: String,
        source: std::io::Error,
    },
    #[error("request tidak valid: {0}")]
    Request(#[from] http::Error),
    #[error("HTTP: {0}")]
    Hyper(#[from] hyper::Error),
    #[error("tidak ada respons dalam {0:?}")]
    Timeout(Duration),
}

/// Satu sisi perbandingan.
#[derive(Debug, Clone)]
pub struct Target {
    pub label: String,
    /// `host:port` untuk koneksi TCP.
    pub addr: String,
    /// Nilai header `Host`.
    pub host: String,
    /// `http://<host>:<port>` seperti header `Origin` yang dikirim browser.
    pub origin: String,
    /// Alamat TCP `host:port` socket.io bila beda dari [`Target::addr`] (OE: `node socketio.js` di port `199NN`
    /// sendiri tanpa nginx, `DIFFTEST_ORACLE_SOCKETIO`; G2-fix-c, handoff-wave2 bagian 9 butir 2). `None` = socket.io
    /// di alamat HTTP yang sama (oracle hidup lewat nginx 8020, Karat). `Host` dan `Origin` tidak berubah: socket.io
    /// upstream membandingkan hostname keduanya tanpa port (`realtime/middlewares/authenticate.js`).
    pub socketio_addr: Option<String>,
}

impl Target {
    /// Target yang dipakai klien socket.io sisi ini: `addr` diganti [`Target::socketio_addr`] bila ada.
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
    /// Request-target (path + query), sudah ter-encode.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Waktu dinding saat koneksi dibuka sampai body selesai diterima (bukti awalan waktu nama hash yang dibuat
    /// request ini, [`ReqWindow`]). `None` untuk respons buatan (uji).
    pub window: Option<ReqWindow>,
}

/// Kirim satu request lewat koneksi baru.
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

/// Jar cookie sederhana untuk satu host (semua cookie Frappe ber-`Path=/`).
#[derive(Debug, Clone, Default)]
pub struct CookieJar {
    cookies: Vec<(String, String)>,
}

impl CookieJar {
    /// Terapkan satu header `Set-Cookie`. Cookie dengan `Max-Age<=0` atau `Expires` di masa
    /// lalu dihapus, seperti browser (logout Frappe mengirim `sid=Guest` lalu `sid=` kedaluwarsa).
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

    /// Nilai header `Cookie`, `None` bila jar kosong.
    pub fn header(&self) -> Option<String> {
        (!self.cookies.is_empty()).then(|| {
            self.cookies
                .iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join("; ")
        })
    }

    /// Isi jar sebagai objek (path `cookies`).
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
        // Logout: sid=Guest, lalu penghapusan dengan Expires kemarin.
        jar.apply("sid=Guest; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax");
        assert_eq!(jar.get("sid"), Some("Guest"));
        jar.apply("sid=; Expires=Sun, 06 Dec 2020 05:02:49 GMT; Path=/");
        jar.apply("system_user=; Max-Age=0; Path=/");
        assert_eq!(jar.get("sid"), None);
        assert_eq!(jar.snapshot(), json!({}));
        assert_eq!(jar.header(), None);
    }
}
