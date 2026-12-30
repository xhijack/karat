//! Signed URLs: port of `frappe/utils/verified_command.py` (`get_signed_params`, `verify_request`).
//!
//! What is signed is the raw query string, all of it, up to `&_signature=`; nothing may follow the
//! signature. So once [`verify_request`] answers `true`, every argument from the query is signed and
//! there are no other arguments (a body is rejected).

use hmac::{KeyInit, Mac};
use karat_core::urls::quote;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::response::{WebPageOpts, respond_as_web_page};

const SIGNATURE: &str = "&_signature=";

type HmacSha512 = hmac::Hmac<sha2::Sha512>;

/// `urllib.parse.urlencode(params)`.
pub fn urlencode(params: &[(&str, &str)]) -> String {
    let plus = |s: &str| quote(s, " ").replace(' ', "+");
    params
        .iter()
        .map(|(k, v)| format!("{}={}", plus(k), plus(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `get_signed_params(params)`: `urlencode(params) + "&_signature=" + <hex>`.
pub async fn get_signed_params(ctx: &mut Ctx, params: &[(&str, &str)]) -> FrappeResult<String> {
    let secret = get_secret(ctx).await?;
    let params = urlencode(params);
    let signature: String = mac(&secret, &params)?
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(params + SIGNATURE + &signature)
}

/// `verify_request()`: `false` means the "Invalid Link" page is already set on the response. Only GET without a body.
pub async fn verify_request(ctx: &mut Ctx) -> FrappeResult<bool> {
    let query = ctx.request.query.clone();
    if let Some((params, given)) = query.split_once(SIGNATURE) {
        if given.contains(SIGNATURE) {
            // `params, given_signature = query_string.split(signature_string)`.
            return Err(FrappeError::new(
                ExcType::ValueError,
                "too many values to unpack (expected 2)",
            ));
        }
        let secret = get_secret(ctx).await?;
        if signature_is_valid(&secret, params, given)?
            && ctx.request.method == "GET"
            && karat_http::request_body(ctx).is_empty()
        {
            return Ok(true);
        }
    }
    respond_as_web_page(
        ctx,
        "Invalid Link",
        "This link is invalid or expired. Please make sure you have pasted correctly.",
        WebPageOpts::default(),
    );
    Ok(false)
}

/// `get_secret()`: `conf.secret`, otherwise the site's encryption key.
async fn get_secret(ctx: &mut Ctx) -> FrappeResult<String> {
    match ctx.site.config.str("secret").filter(|s| !s.is_empty()) {
        Some(secret) => Ok(secret.to_owned()),
        None => crate::crypto::get_encryption_key(ctx).await,
    }
}

fn mac(secret: &str, message: &str) -> FrappeResult<HmacSha512> {
    let mut mac = <HmacSha512 as KeyInit>::new_from_slice(secret.as_bytes())
        .map_err(FrappeError::internal)?;
    mac.update(message.as_bytes());
    Ok(mac)
}

/// `hmac.compare_digest(given, hexdigest)`: `given` must be exactly 128 lowercase hexadecimal digits, compared
/// in constant time.
fn signature_is_valid(secret: &str, params: &str, given: &str) -> FrappeResult<bool> {
    let digits: Option<Vec<u8>> = given
        .bytes()
        .map(|b| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        })
        .collect();
    let Some(digits) = digits.filter(|d| d.len() == 128) else {
        return Ok(false);
    };
    let bytes: Vec<u8> = digits.chunks(2).map(|p| (p[0] << 4) | p[1]).collect();
    Ok(mac(secret, params)?.verify_slice(&bytes).is_ok())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::{RequestHead, SingleDoc, Site, SiteConfig, SystemClock};
    use std::sync::Arc;

    const PARAMS: &str = "email=a%2Bb%40example.com&doctype=To+Do&name=x%2Fy";
    /// `hmac.new(b"kunci-uji", PARAMS.encode(), hashlib.sha512).hexdigest()` (CPython).
    const HEX: &str = "5cb477782d932767b780eb8a96a6b8a2321527188ba35abe4e48054bcfac40e8\
                       371f9a7f67062d10d557bf9875064b67f07d5538fe9e6713c71c3afeb70076d2";

    fn ctx(method: &str, query: &str) -> Ctx {
        // The lazy pool never connects in this test.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let mut config = SiteConfig::default();
        config.0.insert("secret".into(), "kunci-uji".into());
        let site = Site::with_memory_cache("test.localhost", config, pool);
        Ctx::new(
            Arc::new(site),
            RequestHead::for_test(method, &format!("/x?{query}"), &[]),
            Arc::new(SystemClock),
            Arc::new(SingleDoc::new("System Settings")),
        )
    }

    /// Result of [`verify_request`]; `false` always comes with a page, `true` never does.
    async fn check(method: &str, query: &str, body: &'static str) -> bool {
        let mut c = ctx(method, query);
        c.ext.insert(karat_http::RequestBody(body.into()));
        let ok = verify_request(&mut c).await.unwrap();
        assert_eq!(
            karat_http::response::take_response_type(&mut c).is_none(),
            ok
        );
        ok
    }

    #[tokio::test]
    async fn signature_like_python() {
        let params = [
            ("email", "a+b@example.com"),
            ("doctype", "To Do"),
            ("name", "x/y"),
        ];
        let got = get_signed_params(&mut ctx("GET", ""), &params).await;
        assert_eq!(got.unwrap(), format!("{PARAMS}{SIGNATURE}{HEX}"));
    }

    #[tokio::test]
    async fn only_signed_parameters() {
        let good = format!("{PARAMS}{SIGNATURE}{HEX}");
        assert!(check("GET", &good, "").await);
        for bad in [
            good.replace("a%2Bb", "c"),
            good.replace("&name=x%2Fy", ""),
            format!("name=z&{good}"),
            format!("{good}&name=z"),
            good[..good.len() - 1].to_owned(),
            good[..good.len() - 2].to_owned(),
            format!("{PARAMS}{SIGNATURE}{}", HEX.to_uppercase()),
            format!("{PARAMS}{SIGNATURE}"),
            PARAMS.to_owned(),
            String::new(),
        ] {
            assert!(!check("GET", &bad, "").await, "{bad}");
        }
        assert!(!check("POST", &good, "").await);
        assert!(!check("HEAD", &good, "").await);
        assert!(!check("GET", &good, "name=z").await);
    }

    #[tokio::test]
    async fn two_signatures_value_error() {
        let query = format!("{PARAMS}{SIGNATURE}{HEX}{SIGNATURE}{HEX}");
        let err = verify_request(&mut ctx("GET", &query)).await.unwrap_err();
        assert_eq!(err.exc, ExcType::ValueError);
    }
}
