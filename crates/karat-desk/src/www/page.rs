//! Web page responses: `website/utils.py:build_response` (`X-Page-Name`, `X-From-Cache`, `Link` preload,
//! `Location`) and `add_preload_for_bundled_assets` + `_fit_links_within_limit`.

use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use karat_core::{Ctx, FrappeError, FrappeResult};

/// `frappe.respond_as_web_page` (M4-D1): fills `frappe.local` and `frappe.response.type = "page"`; the response of
/// the `message` page is built by the pipeline at the end of the request (`build_response`).
pub use karat_http::response::{WebPageOpts, respond_as_web_page};

/// The arguments of `ErrorPage(path=None, http_status_code=None, exception=None, title=None, message=None)`.
#[derive(Debug, Clone, Default)]
pub struct ErrorPageArgs {
    pub http_status_code: Option<u16>,
    /// The exception that is rendered (`getattr(exception, "http_status_code"/"title"/"message"/"command")`).
    pub exception: Option<FrappeError>,
    pub title: Option<String>,
    pub message: Option<String>,
}

/// `website/page_renderers/not_found_page.py:NotFoundPage(path, http_status_code).render()` (M4-D1): the page
/// `404` (default status 404). Upstream only uses `path` for the `website_404` cache, which does not exist in Karat
/// (DEV-32).
pub async fn not_found(
    ctx: &mut Ctx,
    path: &str,
    http_status_code: Option<u16>,
) -> FrappeResult<Page> {
    let _ = path;
    super::template_page::not_found(ctx, http_status_code).await
}

/// `website/page_renderers/not_permitted_page.py:NotPermittedPage(path, http_status_code,
/// exception=message).render()` (M4-D1): the page `message` with 403 (the status is always 403 as upstream, the
/// argument `http_status_code` is ignored).
pub async fn not_permitted(
    ctx: &mut Ctx,
    path: &str,
    http_status_code: Option<u16>,
    message: &str,
) -> FrappeResult<Page> {
    let _ = http_status_code;
    super::template_page::not_permitted(ctx, path, message).await
}

/// `website/page_renderers/error_page.py:ErrorPage(...).render()` (M4-D1): the status is `http_status_code`, or
/// that of the exception, or 500; title and message from the arguments or the exception attributes
/// (`SessionBootFailed`).
pub async fn error_page(ctx: &mut Ctx, args: ErrorPageArgs) -> FrappeResult<Page> {
    let mut init = match &args.exception {
        Some(e) => super::template_page::error_init_from(ctx, e),
        None => super::template_page::ErrorInit {
            http_status_code: 500,
            ..Default::default()
        },
    };
    if let Some(code) = args.http_status_code {
        init.http_status_code = code;
    }
    if args.title.is_some() {
        init.title = args.title;
    }
    if args.message.is_some() {
        init.message = args.message;
    }
    super::template_page::error_page(ctx, init).await
}

/// `frappe.local.preload_assets`: the paths recorded by `include_style`/`include_script`/`include_icons`
/// during the render, per type in call order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreloadAssets {
    pub style: Vec<String>,
    pub script: Vec<String>,
    pub icons: Vec<String>,
}

/// `MAX_LINK_HEADER_BYTES` of `add_preload_for_bundled_assets`.
pub const MAX_LINK_HEADER_BYTES: usize = 1000;

impl PreloadAssets {
    pub fn is_empty(&self) -> bool {
        self.style.is_empty() && self.script.is_empty() && self.icons.is_empty()
    }

    /// The value of the `Link` header, or None if no link fits.
    pub fn link_header(&self, build_version: &str) -> Option<String> {
        let mut links: Vec<String> = Vec::new();
        links.extend(
            self.style
                .iter()
                .map(|css| format!("<{css}>; rel=preload; as=style")),
        );
        links.extend(
            self.script
                .iter()
                .map(|js| format!("<{js}>; rel=preload; as=script")),
        );
        links.extend(
            self.icons.iter().map(|svg| {
                format!("<{svg}?v={build_version}>; rel=preload; as=fetch; crossorigin")
            }),
        );
        let trimmed = fit_links_within_limit(&links, MAX_LINK_HEADER_BYTES);
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.join(","))
        }
    }
}

/// `_fit_links_within_limit`: adds links as long as the total bytes (commas included) <= the limit; stops at the
/// first link that does not fit.
pub fn fit_links_within_limit(links: &[String], byte_limit: usize) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut total = 0usize;
    for link in links {
        let needed = link.len() + usize::from(!out.is_empty());
        if total + needed > byte_limit {
            break;
        }
        out.push(link);
        total += needed;
    }
    out
}

/// The finished page, before `process_response` (the default Cache-Control and the cookies are added by the
/// pipeline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub status: StatusCode,
    /// The stripped page path (`BaseRenderer.path`), becomes `X-Page-Name`.
    pub page_name: String,
    /// `response.mimetype` (Werkzeug adds `; charset=utf-8` for `text/*`).
    pub mimetype: String,
    pub body: String,
    /// The value of the `Link` header (already trimmed); dropped for status 404.
    pub link: Option<String>,
    /// `Location` (`RedirectPage`).
    pub location: Option<String>,
}

impl Page {
    /// `RedirectPage(path, status).render()`: empty body, `Location` as it is.
    pub fn redirect(page_name: &str, location: String, status: StatusCode) -> Self {
        Self {
            status,
            page_name: page_name.to_owned(),
            mimetype: "text/html".to_owned(),
            body: String::new(),
            link: None,
            location: Some(location),
        }
    }

    /// `website/utils.py:build_response` (without Cache-Control and cookies: those belong to `process_response`).
    pub fn into_response(self) -> Response {
        let content_type = if self.mimetype.starts_with("text/") {
            format!("{}; charset=utf-8", self.mimetype)
        } else {
            self.mimetype.clone()
        };
        let mut res = Response::new(Body::from(self.body));
        *res.status_mut() = self.status;
        let h = res.headers_mut();
        insert(h, header::CONTENT_TYPE, &content_type);
        insert(
            h,
            HeaderName::from_static("x-page-name"),
            &xmlcharrefreplace(&self.page_name),
        );
        h.insert(
            HeaderName::from_static("x-from-cache"),
            HeaderValue::from_static("False"),
        );
        if self.status != StatusCode::NOT_FOUND
            && let Some(link) = &self.link
        {
            insert(h, header::LINK, link);
        }
        if let Some(loc) = &self.location {
            // Response.get_wsgi_headers: Location = iri_to_uri(location).
            let uri = super::urlparse::iri_to_uri(loc).unwrap_or_else(|e| {
                tracing::warn!(location = %loc, error = %e, "Location cannot be converted to a URI");
                loc.clone()
            });
            insert(h, header::LOCATION, &uri);
        }
        res
    }
}

fn insert(h: &mut axum::http::HeaderMap, name: HeaderName, value: &str) {
    match HeaderValue::from_str(value) {
        Ok(v) => {
            h.insert(name, v);
        }
        Err(e) => {
            tracing::warn!(header = %name, error = %e, "invalid page header value, skipped")
        }
    }
}

/// `cstr(path).encode("ascii", errors="xmlcharrefreplace")`: non-ASCII characters become `&#NNN;`.
pub fn xmlcharrefreplace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            out.push_str(&format!("&#{};", u32::from(c)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn login_link_header_like_oracle() {
        // www §3.1: 7 link, 552 byte.
        let p = PreloadAssets {
            style: s(&[
                "/assets/frappe/dist/css/website.bundle.KMSTKB73.css",
                "/assets/frappe/dist/css/login.bundle.VI46WCZ6.css",
            ]),
            script: s(&[
                "/assets/frappe/dist/js/frappe-web.bundle.Z4QAYSAD.js",
                "/website_script.js",
            ]),
            icons: s(&[
                "/assets/frappe/icons/lucide/icons.svg",
                "/assets/frappe/icons/timeless/icons.svg",
                "/assets/frappe/icons/espresso/icons.svg",
            ]),
        };
        let link = p.link_header("1796609268.0").unwrap();
        assert_eq!(link.len(), 552);
        assert!(link.starts_with(
            "</assets/frappe/dist/css/website.bundle.KMSTKB73.css>; rel=preload; as=style,"
        ));
        assert!(link.ends_with("</assets/frappe/icons/espresso/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin"));
    }

    #[test]
    fn link_header_stops_at_first_link_that_does_not_fit() {
        let links = s(&["a".repeat(600).as_str(), "b".repeat(500).as_str(), "c"]);
        assert_eq!(fit_links_within_limit(&links, 1000).len(), 1);
        let links = s(&["a".repeat(499).as_str(), "b".repeat(500).as_str()]);
        assert_eq!(fit_links_within_limit(&links, 1000).len(), 2);
        let links = s(&["a".repeat(500).as_str(), "b".repeat(500).as_str()]);
        assert_eq!(fit_links_within_limit(&links, 1000).len(), 1);
        assert!(PreloadAssets::default().link_header("1").is_none());
    }

    #[test]
    fn x_page_name_xmlcharref() {
        assert_eq!(xmlcharrefreplace("desk"), "desk");
        assert_eq!(
            xmlcharrefreplace("caf\u{e9}/\u{2713}"),
            "caf&#233;/&#10003;"
        );
    }

    #[test]
    fn redirect_without_body_and_link() {
        let res = Page::redirect(
            "desk",
            "/login?redirect-to=%2Fdesk".into(),
            StatusCode::MOVED_PERMANENTLY,
        )
        .into_response();
        assert_eq!(res.status(), StatusCode::MOVED_PERMANENTLY);
        let h = res.headers();
        assert_eq!(h["content-type"], "text/html; charset=utf-8");
        assert_eq!(h["x-page-name"], "desk");
        assert_eq!(h["x-from-cache"], "False");
        assert_eq!(h["location"], "/login?redirect-to=%2Fdesk");
        assert!(h.get("link").is_none());
    }
}
