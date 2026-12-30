//! Port of the parts of CPython 3.14 `urllib.parse` and `werkzeug.urls.iri_to_uri` 3.1.9 that web pages use:
//! `login.py:sanitize_redirect` (`urlparse`, `_replace`, `geturl`), `desk.py` (`urlencode`), and
//! `Response.get_wsgi_headers` (`Location = iri_to_uri(location)`).

/// `urllib.parse.scheme_chars`.
fn is_scheme_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')
}

/// `_WHATWG_C0_CONTROL_OR_SPACE`.
fn is_c0_or_space(c: char) -> bool {
    c <= ' '
}

/// `uses_params`.
const USES_PARAMS: [&str; 16] = [
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu",
    "sip", "sips", "mms", "sftp", "tel",
];

/// `uses_netloc`.
const USES_NETLOC: [&str; 27] = [
    "",
    "ftp",
    "http",
    "gopher",
    "nntp",
    "telnet",
    "imap",
    "wais",
    "file",
    "mms",
    "https",
    "shttp",
    "snews",
    "prospero",
    "rtsp",
    "rtsps",
    "rtspu",
    "rsync",
    "svn",
    "svn+ssh",
    "sftp",
    "nfs",
    "git",
    "git+ssh",
    "ws",
    "wss",
    "itms-services",
];

/// `ParseResult` (fields that are `None` in CPython 3.14 are already `""` in the public result of `urlparse`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParseResult {
    pub scheme: String,
    pub netloc: String,
    pub path: String,
    pub params: String,
    pub query: String,
    pub fragment: String,
}

/// `ValueError` errors from `urlsplit` (`Invalid IPv6 URL`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct UrlError(pub String);

/// Result of `_urlsplit`: scheme, netloc, path, query, fragment (None = its separator is absent).
type SplitParts = (
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);

/// `urllib.parse._urlsplit` (empty default scheme, `allow_fragments=True`).
fn urlsplit_raw(url: &str) -> Result<SplitParts, UrlError> {
    let mut url: String = url.trim_start_matches(is_c0_or_space).to_owned();
    url.retain(|c| !matches!(c, '\t' | '\r' | '\n'));
    let mut scheme = String::new();
    if let Some(i) = url.find(':')
        && i > 0
        && url.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && url[..i].chars().all(is_scheme_char)
    {
        scheme = url[..i].to_ascii_lowercase();
        url = url[i + 1..].to_owned();
    }
    let mut netloc = None;
    if url.starts_with("//") {
        let delim = ['/', '?', '#']
            .iter()
            .filter_map(|c| url[2..].find(*c).map(|p| p + 2))
            .min()
            .unwrap_or(url.len());
        let n = url[2..delim].to_owned();
        url = url[delim..].to_owned();
        if (n.contains('[') && !n.contains(']')) || (n.contains(']') && !n.contains('[')) {
            return Err(UrlError("Invalid IPv6 URL".into()));
        }
        if n.contains('[') && n.contains(']') {
            check_bracketed_netloc(&n)?;
        }
        netloc = Some(n);
    }
    let mut fragment = None;
    if let Some((u, f)) = url.split_once('#') {
        fragment = Some(f.to_owned());
        url = u.to_owned();
    }
    let mut query = None;
    if let Some((u, q)) = url.split_once('?') {
        query = Some(q.to_owned());
        url = u.to_owned();
    }
    Ok((scheme, netloc, url, query, fragment))
}

/// `_check_bracketed_netloc` + `_check_bracketed_host`.
fn check_bracketed_netloc(netloc: &str) -> Result<(), UrlError> {
    let host_port = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let hostname = match host_port.split_once('[') {
        Some((before, bracketed)) => {
            if !before.is_empty() {
                return Err(UrlError("Invalid IPv6 URL".into()));
            }
            let (host, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !port.is_empty() && !port.starts_with(':') {
                return Err(UrlError("Invalid IPv6 URL".into()));
            }
            host
        }
        None => host_port.split_once(':').map_or(host_port, |(h, _)| h),
    };
    if let Some(rest) = hostname.strip_prefix('v') {
        let ok = rest.split_once('.').is_some_and(|(hex, tail)| {
            !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) && !tail.is_empty()
        });
        if !ok {
            return Err(UrlError("IPvFuture address is invalid".into()));
        }
        return Ok(());
    }
    match hostname.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(_)) => Ok(()),
        Ok(std::net::IpAddr::V4(_)) => {
            Err(UrlError("An IPv4 address cannot be in brackets".into()))
        }
        Err(_) => Err(UrlError(format!(
            "'{hostname}' does not appear to be an IPv4 or IPv6 address"
        ))),
    }
}

/// `urllib.parse.urlparse(url)`.
pub fn urlparse(url: &str) -> Result<ParseResult, UrlError> {
    let (scheme, netloc, mut path, query, fragment) = urlsplit_raw(url)?;
    let mut params = String::new();
    if USES_PARAMS.contains(&scheme.as_str()) && path.contains(';') {
        let i = if path.contains('/') {
            let last = path.rfind('/').unwrap_or(0);
            path[last..].find(';').map(|p| p + last)
        } else {
            path.find(';')
        };
        if let Some(i) = i {
            params = path[i + 1..].to_owned();
            path = path[..i].to_owned();
        }
    }
    Ok(ParseResult {
        scheme,
        netloc: netloc.unwrap_or_default(),
        path,
        params,
        query: query.unwrap_or_default(),
        fragment: fragment.unwrap_or_default(),
    })
}

/// `urllib.parse._urlunsplit` with the rules of `urlunparse`/`urlunsplit` (empty field = absent).
fn urlunsplit_parts(scheme: &str, netloc: &str, url: &str, query: &str, fragment: &str) -> String {
    let netloc: Option<&str> = if netloc.is_empty() {
        if !scheme.is_empty()
            && USES_NETLOC.contains(&scheme)
            && (url.is_empty() || url.starts_with('/'))
        {
            Some("")
        } else {
            None
        }
    } else {
        Some(netloc)
    };
    let mut url = url.to_owned();
    if let Some(n) = netloc {
        if !url.is_empty() && !url.starts_with('/') {
            url = format!("/{url}");
        }
        url = format!("//{n}{url}");
    } else if url.starts_with("//") {
        url = format!("//{url}");
    }
    if !scheme.is_empty() {
        url = format!("{scheme}:{url}");
    }
    if !query.is_empty() {
        url = format!("{url}?{query}");
    }
    if !fragment.is_empty() {
        url = format!("{url}#{fragment}");
    }
    url
}

impl ParseResult {
    /// `ParseResult.geturl()` = `urlunparse(self)`.
    pub fn geturl(&self) -> String {
        let path = if self.params.is_empty() {
            self.path.clone()
        } else {
            format!("{};{}", self.path, self.params)
        };
        urlunsplit_parts(
            &self.scheme,
            &self.netloc,
            &path,
            &self.query,
            &self.fragment,
        )
    }
}

/// `urllib.parse.quote(s, safe)`: UTF-8 bytes other than letters, digits, `_.-~`, and `safe` become `%XX`.
pub fn quote(s: &str, safe: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let c = char::from(b);
        if b.is_ascii_alphanumeric()
            || matches!(c, '_' | '.' | '-' | '~')
            || (b.is_ascii() && safe.contains(c))
        {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `urllib.parse.quote_plus(s, safe="")`.
pub fn quote_plus(s: &str) -> String {
    quote(s, " ").replace(' ', "+")
}

/// `urllib.parse.urlencode(pairs)` (default `quote_via=quote_plus`, `safe=""`).
pub fn urlencode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", quote_plus(k), quote_plus(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `werkzeug.urls.iri_to_uri` 3.1.9 (called by `Response.get_wsgi_headers` for `Location`).
pub fn iri_to_uri(iri: &str) -> Result<String, UrlError> {
    let (scheme, netloc, path, query, fragment) = urlsplit_raw(iri)?;
    let path = quote(&path, "%!$&'()*+,/:;=@");
    let query = quote(query.as_deref().unwrap_or(""), "%!$&'()*+,/:;=?@");
    let fragment = quote(fragment.as_deref().unwrap_or(""), "%!#$&'()*+,/:;=?@");
    let raw_netloc = netloc.unwrap_or_default();
    let (userinfo, hostport) = match raw_netloc.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, raw_netloc.as_str()),
    };
    // SplitResult.hostname / port (`_hostinfo`).
    let (host, port) = if let Some(rest) = hostport.strip_prefix('[') {
        let (h, after) = rest.split_once(']').unwrap_or((rest, ""));
        (
            h.to_owned(),
            after.strip_prefix(':').unwrap_or("").to_owned(),
        )
    } else {
        match hostport.split_once(':') {
            Some((h, p)) => (h.to_owned(), p.to_owned()),
            None => (hostport.to_owned(), String::new()),
        }
    };
    let mut out_netloc = host.to_lowercase();
    if out_netloc.contains(':') {
        out_netloc = format!("[{out_netloc}]");
    }
    if !port.is_empty() {
        let n: u32 = port.parse().ok().filter(|n| *n <= 65535).ok_or_else(|| {
            UrlError(format!(
                "Port could not be cast to integer value as {port:?}"
            ))
        })?;
        out_netloc = format!("{out_netloc}:{n}");
    }
    if let Some(u) = userinfo {
        let (user, pass) = match u.split_once(':') {
            Some((a, b)) => (a, Some(b)),
            None => (u, None),
        };
        let mut auth = quote(user, "%!$&'()*+,;=");
        if let Some(p) = pass {
            auth = format!("{auth}:{}", quote(p, "%!$&'()*+,;="));
        }
        out_netloc = format!("{auth}@{out_netloc}");
    }
    Ok(urlunsplit_parts(
        &scheme,
        &out_netloc,
        &path,
        &query,
        &fragment,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlparse_and_geturl() {
        let p = urlparse("/desk/kt-simple").unwrap();
        assert_eq!(p.path, "/desk/kt-simple");
        assert_eq!(p.netloc, "");
        let mut q = p.clone();
        q.netloc = "oracle.localhost".into();
        q.scheme = "http".into();
        assert_eq!(q.geturl(), "http://oracle.localhost/desk/kt-simple");
        // a relative path gets "/" when netloc is set.
        let mut r = urlparse("login").unwrap();
        r.netloc = "h:8021".into();
        r.scheme = "http".into();
        assert_eq!(r.geturl(), "http://h:8021/login");
        let p = urlparse("https://evil.com/x;y?a=1#f").unwrap();
        assert_eq!(
            (
                p.scheme.as_str(),
                p.netloc.as_str(),
                p.path.as_str(),
                p.params.as_str(),
                p.query.as_str(),
                p.fragment.as_str()
            ),
            ("https", "evil.com", "/x", "y", "a=1", "f")
        );
        assert_eq!(p.geturl(), "https://evil.com/x;y?a=1#f");
        assert_eq!(urlparse("http://[::1").unwrap_err().0, "Invalid IPv6 URL");
        assert!(urlparse("http://[::1]:80/x").is_ok());
        assert!(urlparse("http://[1.2.3.4]/").is_err());
        // Leading spaces/control characters are dropped, tab/CR/LF are dropped anywhere.
        assert_eq!(urlparse(" \t/a\nb").unwrap().path, "/ab");
    }

    #[test]
    fn quote_plus_like_python() {
        assert_eq!(quote_plus("/desk"), "%2Fdesk");
        assert_eq!(
            quote_plus("/desk/karat-fixtures/kt-simple/abc d"),
            "%2Fdesk%2Fkarat-fixtures%2Fkt-simple%2Fabc+d"
        );
        assert_eq!(quote_plus("a~b*c"), "a~b%2Ac");
        assert_eq!(quote_plus("\u{e9}"), "%C3%A9");
        assert_eq!(
            urlencode(&[("redirect-to", "/desk")]),
            "redirect-to=%2Fdesk"
        );
    }

    #[test]
    fn iri_to_uri_like_werkzeug() {
        assert_eq!(
            iri_to_uri("/login?redirect-to=%2Fdesk").unwrap(),
            "/login?redirect-to=%2Fdesk"
        );
        assert_eq!(iri_to_uri("/desk").unwrap(), "/desk");
        assert_eq!(
            iri_to_uri("http://Oracle.Localhost:8020/desk/\u{fc} x?a=b c").unwrap(),
            "http://oracle.localhost:8020/desk/%C3%BC%20x?a=b%20c"
        );
        assert!(iri_to_uri("http://h:abc/").is_err());
    }
}
