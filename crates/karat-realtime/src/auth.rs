//! Validasi CONNECT namespace site, port `realtime/middlewares/authenticate.js:authenticate_with_frappe` (server
//! Node yang dijalankan oracle) dengan urutan dan teks penolakan yang sama. Pemeriksaan `Origin` mengikuti
//! `frappe/realtime/auth.py:_validate_origin` (server Python upstream): hanya bila header ada, karena tanpa nginx
//! handshake polling same-origin dari browser tidak membawa `Origin` (docs/m1/misc-realtime.md §6.10, DEV-13).
//!
//! Semua fungsi di sini murni atas header handshake (`socket.request.headers`), tanpa DB.

use http::HeaderMap;
use http::header::{AUTHORIZATION, COOKIE, HOST, ORIGIN};

/// Alasan penolakan CONNECT. Teks `Display` dikirim ke client sebagai `44/<ns>,{"message":"<teks>"}` dan
/// harus persis sama dengan `authenticate.js`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectReject {
    /// Namespace bukan `/<site>` hasil resolusi site request handshake.
    #[error("Invalid namespace")]
    InvalidNamespace,
    /// Hostname `Origin` berbeda dengan hostname `Host`, atau `Host` tidak ada.
    #[error("Invalid origin")]
    InvalidOrigin,
    /// Tanpa `Cookie` dan tanpa `Authorization`.
    #[error("Missing cookie and authorization header. Either one needed for authentication.")]
    MissingCredentials,
    /// Cookie ada tetapi tanpa `sid`, dan tanpa `Authorization`.
    #[error("No authentication method used. Use cookie or authorization header.")]
    NoAuthMethod,
    /// Lookup identitas gagal (`frappe_request(get_user_info)` melempar di Node).
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
}

/// Kredensial yang diteruskan ke lookup identitas (`socket.frappe_request`): `Authorization` menang atas cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credential {
    /// Nilai cookie `sid` (sudah di-decode seperti paket `cookie` npm).
    Sid(String),
    /// Header `Authorization` apa adanya.
    Authorization(String),
}

/// `realtime/utils.js:get_hostname`: buang `skema://` (ambil segmen ke-3 dari split `/`), lalu potong di `:`
/// pertama. Host IPv6 (`[::1]:8021` menjadi `[`) tidak ditiru khusus, sama dengan Node.
pub fn get_hostname(url: &str) -> &str {
    let host = if url.contains("://") {
        url.split('/').nth(2).unwrap_or("")
    } else {
        url
    };
    match host.find(':') {
        Some(i) => &host[..i],
        None => host,
    }
}

/// Langkah 1 `authenticate_with_frappe`: `namespace.slice(1) != get_site_name(socket)`. `site` None berarti
/// site request handshake tidak dikenal Karat.
pub fn validate_namespace(namespace: &str, site: Option<&str>) -> Result<(), ConnectReject> {
    let ns = namespace.strip_prefix('/').unwrap_or(namespace);
    match site {
        Some(site) if !site.is_empty() && ns == site => Ok(()),
        _ => Err(ConnectReject::InvalidNamespace),
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &http::HeaderName) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
}

/// Langkah 2: `frappe/realtime/auth.py:_validate_origin`. `Host` wajib; `Origin` hanya dibandingkan bila ada.
pub fn validate_origin(headers: &HeaderMap) -> Result<(), ConnectReject> {
    let Some(host) = header(headers, &HOST) else {
        return Err(ConnectReject::InvalidOrigin);
    };
    match header(headers, &ORIGIN) {
        Some(origin) if get_hostname(host) != get_hostname(origin) => {
            Err(ConnectReject::InvalidOrigin)
        }
        _ => Ok(()),
    }
}

/// Langkah 3 dan 4: cookie atau `Authorization`, lalu `cookies.sid`.
pub fn read_credentials(headers: &HeaderMap) -> Result<Credential, ConnectReject> {
    let cookie_header = headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join("; ");
    let authorization = header(headers, &AUTHORIZATION);
    if cookie_header.is_empty() && authorization.is_none() {
        return Err(ConnectReject::MissingCredentials);
    }
    if let Some(auth) = authorization {
        return Ok(Credential::Authorization(auth.to_owned()));
    }
    match cookie_value(&cookie_header, "sid") {
        Some(sid) if !sid.is_empty() => Ok(Credential::Sid(sid)),
        _ => Err(ConnectReject::NoAuthMethod),
    }
}

/// `cookie.parse(header)[name]` (paket `cookie` npm): pasangan dipisah `;`, kemunculan pertama menang, nilai
/// di-trim, tanda kutip pembungkus dibuang, lalu `decodeURIComponent` bila ada `%` (gagal: nilai mentah).
pub fn cookie_value(header: &str, name: &str) -> Option<String> {
    for pair in header.split(';') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key.trim() != name {
            continue;
        }
        let mut value = value.trim();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = &value[1..value.len() - 1];
        }
        return Some(decode_uri_component(value).unwrap_or_else(|| value.to_owned()));
    }
    None
}

/// `decodeURIComponent`: None bila escape tidak valid atau hasilnya bukan UTF-8 (Node melempar `URIError`).
fn decode_uri_component(s: &str) -> Option<String> {
    if !s.contains('%') {
        return Some(s.to_owned());
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(
                http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                http::HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn hostname_seperti_utils_js() {
        assert_eq!(get_hostname("karat.localhost:8021"), "karat.localhost");
        assert_eq!(
            get_hostname("http://karat.localhost:8021"),
            "karat.localhost"
        );
        assert_eq!(get_hostname("http://oracle.localhost"), "oracle.localhost");
        assert_eq!(get_hostname("https://a.b/path"), "a.b");
        assert_eq!(get_hostname("karat.localhost"), "karat.localhost");
        assert_eq!(get_hostname("[::1]:8021"), "[");
    }

    #[test]
    fn namespace_harus_site() {
        assert_eq!(
            validate_namespace("/karat.localhost", Some("karat.localhost")),
            Ok(())
        );
        assert_eq!(
            validate_namespace("/other.site", Some("karat.localhost")),
            Err(ConnectReject::InvalidNamespace)
        );
        assert_eq!(
            validate_namespace("/karat.localhost", None),
            Err(ConnectReject::InvalidNamespace)
        );
        assert_eq!(
            validate_namespace("/", Some("")),
            Err(ConnectReject::InvalidNamespace)
        );
    }

    #[test]
    fn origin_hanya_dicek_bila_ada() {
        // Handshake polling same-origin dari browser: tanpa Origin.
        assert_eq!(
            validate_origin(&headers(&[("host", "karat.localhost:8021")])),
            Ok(())
        );
        // Upgrade websocket: Origin berport, hostname sama.
        assert_eq!(
            validate_origin(&headers(&[
                ("host", "karat.localhost:8021"),
                ("origin", "http://karat.localhost:8021")
            ])),
            Ok(())
        );
        assert_eq!(
            validate_origin(&headers(&[
                ("host", "karat.localhost:8021"),
                ("origin", "http://evil.example")
            ])),
            Err(ConnectReject::InvalidOrigin)
        );
        assert_eq!(
            validate_origin(&headers(&[("origin", "http://karat.localhost")])),
            Err(ConnectReject::InvalidOrigin)
        );
    }

    #[test]
    fn kredensial_dengan_pesan_oracle() {
        assert_eq!(
            read_credentials(&headers(&[])),
            Err(ConnectReject::MissingCredentials)
        );
        assert_eq!(
            read_credentials(&headers(&[("cookie", "user_lang=en")])),
            Err(ConnectReject::NoAuthMethod)
        );
        assert_eq!(
            read_credentials(&headers(&[("cookie", "sid=; user_lang=en")])),
            Err(ConnectReject::NoAuthMethod)
        );
        assert_eq!(
            read_credentials(&headers(&[(
                "cookie",
                "user_lang=en; sid=abc123; system_user=yes"
            )])),
            Ok(Credential::Sid("abc123".into()))
        );
        assert_eq!(
            read_credentials(&headers(&[("cookie", "sid=Guest")])),
            Ok(Credential::Sid("Guest".into()))
        );
        assert_eq!(
            read_credentials(&headers(&[
                ("cookie", "sid=abc"),
                ("authorization", "token a:b")
            ])),
            Ok(Credential::Authorization("token a:b".into()))
        );
        assert_eq!(
            read_credentials(&headers(&[("authorization", "token a:b")])),
            Ok(Credential::Authorization("token a:b".into()))
        );
    }

    #[test]
    fn parse_cookie_seperti_npm() {
        assert_eq!(cookie_value("sid=a; sid=b", "sid").as_deref(), Some("a"));
        assert_eq!(cookie_value(" sid = \"x\" ", "sid").as_deref(), Some("x"));
        assert_eq!(cookie_value("sid=a%20b", "sid").as_deref(), Some("a b"));
        assert_eq!(cookie_value("sid=a%zz", "sid").as_deref(), Some("a%zz"));
        assert_eq!(cookie_value("novalue; x=1", "sid"), None);
        assert_eq!(
            cookie_value("full_name=Administrator; sid=1f2e", "sid").as_deref(),
            Some("1f2e")
        );
    }

    #[test]
    fn teks_penolakan_persis_authenticate_js() {
        assert_eq!(
            ConnectReject::MissingCredentials.to_string(),
            "Missing cookie and authorization header. Either one needed for authentication."
        );
        assert_eq!(
            ConnectReject::NoAuthMethod.to_string(),
            "No authentication method used. Use cookie or authorization header."
        );
        assert_eq!(
            ConnectReject::Unauthorized("x".into()).to_string(),
            "Unauthorized: x"
        );
    }
}
