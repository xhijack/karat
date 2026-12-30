//! Login through an email link (`frappe/www/login.py`): `send_login_link`, the job `_send_login_link`, and
//! `login_via_key`.

use crate::www::login::sanitize_redirect;
use crate::www::urlparse::urlparse;
use karat_core::email::SendMail;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::urls::{get_site_url, get_url};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::pyval::cstr;
use karat_doc::user::mail::{AUTH_WRAPPER, brand_name};
use karat_http::registry::{JobSpec, Limit, RateLimit};
use karat_http::response::{
    Redirect, ResponseType, WebPageOpts, respond_as_web_page, set_response_type,
};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};
use std::time::Duration;

const SEND_JOB: &str = "frappe.www.login._send_login_link";

pub fn register(reg: &mut Registry) {
    let rate_limit = || RateLimit {
        limit: Limit::Dynamic(rate_limit_per_hour),
        seconds: 60 * 60,
        ..RateLimit::default()
    };
    let redirect_to = ParamType::Union(&[Atom::Str, Atom::None]);
    reg.method(
        MethodSpec::new("frappe.www.login.send_login_link", send_login_link)
            .methods(&["POST"])
            .allow_guest()
            .params(&[
                Param::required("email", ParamType::Str),
                Param::with_default("redirect_to", redirect_to),
            ])
            .rate_limit(rate_limit()),
    );
    reg.method(
        MethodSpec::new("frappe.www.login.login_via_key", login_via_key)
            .methods(&["GET"])
            .allow_guest()
            .params(&[Param::required("key", ParamType::Str)])
            .rate_limit(rate_limit()),
    );
    reg.job(JobSpec::new(SEND_JOB, send_login_link_job));
}

/// `get_login_with_email_link_ratelimit()`: a negative value rejects every request.
fn rate_limit_per_hour<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<u64>> {
    Box::pin(async move {
        let limit = ctx.system_settings.get_int("rate_limit_email_link_login");
        Ok(match limit {
            0 => 5,
            n => u64::try_from(n).unwrap_or(0),
        })
    })
}

/// The User is looked up in the job.
fn send_login_link<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if !ctx.system_settings.truthy("login_with_email_link") {
            return Ok(None);
        }
        let email = args.str("email").unwrap_or_default();
        let redirect_to = site_redirect(ctx, args.str("redirect_to").unwrap_or_default())?;
        // The Email Queue guard: in the job its error would only become an Error Log.
        karat_doc::user::mail::precheck(ctx).await?;
        // A User name is at most 140 characters; longer input does not need to be stored in the queue.
        if email.chars().count() > 140 {
            return Ok(None);
        }
        let mut req = EnqueueRequest::new(SEND_JOB);
        req.queue = QueueName::Short;
        req.kwargs.insert("email".into(), email.into());
        req.kwargs.insert("lang".into(), ctx.lang.clone().into());
        req.kwargs.insert("redirect_to".into(), redirect_to.into());
        ctx.enqueue(req).await?;
        Ok(None)
    })
}

/// `site_redirect(redirect_to)`: the destination path on the site's own address.
pub fn site_redirect(ctx: &Ctx, redirect_to: &str) -> FrappeResult<Option<String>> {
    if redirect_to.is_empty() {
        return Ok(None);
    }
    let host = ctx.request.netloc().unwrap_or_default();
    let mut url = sanitize_redirect(redirect_to, &host, &ctx.request.scheme)
        .and_then(|url| urlparse(&url))
        .map_err(|e| FrappeError::new(ExcType::ValueError, e.0))?;
    url.scheme.clear();
    url.netloc.clear();
    let target = get_site_url(ctx, Some(&url.geturl()));
    Ok(Some(on_site(&get_site_url(ctx, None), target)))
}

/// `target` if its scheme and host are the same as those of `site`, otherwise `site`.
fn on_site(site: &str, target: String) -> String {
    let origin = |url: &str| urlparse(url).ok().map(|u| (u.scheme, u.netloc));
    let found = origin(&target);
    if found.is_some() && found == origin(site) {
        target
    } else {
        site.to_owned()
    }
}

fn send_login_link_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let text = |k: &str| kwargs.get(k).and_then(Json::as_str).unwrap_or_default();
        ctx.lang = text("lang").to_owned();
        let Err(e) = send_link(ctx, text("email"), text("redirect_to")).await else {
            return Ok(None);
        };
        if e.uncaught {
            return Err(e);
        }
        ctx.clear_messages();
        let title = if e.exc.is_a(ExcType::OutgoingEmailError) {
            "Login link email could not be sent"
        } else {
            "Login link generation failed unexpectedly"
        };
        karat_doc::error_log::log_error(ctx, title, &e).await?;
        Ok(None)
    })
}

/// `_generate_temporary_login_link` and its email, for an enabled User.
async fn send_link(ctx: &mut Ctx, email: &str, redirect_to: &str) -> FrappeResult<()> {
    let sql = "SELECT `name` FROM `tabUser` WHERE `name` = ? AND `enabled` = 1";
    let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(email)]).await?;
    let Some(user) = rows.first().and_then(|r| r.get("name")).map(cstr) else {
        return Ok(());
    };
    let minutes = match ctx.system_settings.get_int("login_with_email_link_expiry") {
        0 => 10,
        n => n,
    };
    let key = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    let ttl = Duration::from_secs(u64::try_from(minutes * 60).unwrap_or(0));
    let cache = ctx.site.cache.clone();
    cache.set(&login_key(&key), &user, Some(ttl)).await?;
    if !redirect_to.is_empty() {
        cache
            .set(&redirect_key(&key), redirect_to, Some(ttl))
            .await?;
    }
    let link = format!("/api/method/frappe.www.login.login_via_key?key={key}");
    let link = get_site_url(ctx, Some(&link));
    let app_name = brand_name(ctx).await?.unwrap_or_else(|| "Frappe".into());
    let args = json!({"link": link, "minutes": minutes, "app_name": app_name});
    let mail = SendMail {
        recipients: vec![user],
        subject: format!("Login To {app_name}"),
        template: Some("login_with_email_link".into()),
        args: args.as_object().cloned().unwrap_or_default(),
        with_container: true,
        wrapper: Some(AUTH_WRAPPER.into()),
        now: true,
        ..SendMail::default()
    };
    karat_core::email::sendmail(ctx, mail).await?;
    Ok(())
}

fn login_key(key: &str) -> String {
    format!("one_time_login_key:{key}")
}

fn redirect_key(key: &str) -> String {
    format!("one_time_login_redirect:{key}")
}

/// The key is valid only once: it is deleted before the session is created.
fn login_via_key<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let key = args.str("key").unwrap_or_default();
        let (login_key, redirect_key) = (login_key(key), redirect_key(key));
        let cache = ctx.site.cache.clone();
        let user = cache.get::<String>(&login_key).await?;
        let Some(user) = user.filter(|u| !u.is_empty()) else {
            let opts = WebPageOpts {
                http_status_code: Some(403),
                indicator_color: Some("red".into()),
                ..WebPageOpts::default()
            };
            let message = "The link you trying to login is invalid or expired.";
            respond_as_web_page(ctx, "Not Permitted", message, opts);
            return Ok(None);
        };
        let redirect_to = cache.get::<String>(&redirect_key).await?;
        cache.delete(&[&login_key, &redirect_key]).await?;
        karat_auth::login::login_as(ctx, &user, None, None).await?;
        let location = match redirect_to {
            Some(url) => url,
            None => default_location(ctx).await?,
        };
        set_response_type(ctx, ResponseType::Redirect(Redirect { location }));
        Ok(None)
    })
}

/// The default destination of `redirect_post_login(desk_user)`.
async fn default_location(ctx: &mut Ctx) -> FrappeResult<String> {
    let mut path = karat_auth::apps::get_default_path(ctx).await?;
    if path.is_none() && !ctx.is_system_user() {
        path = Some(karat_auth::home::get_home_page(ctx).await?).filter(|p| !p.is_empty());
        path = path.or_else(|| Some("/me".into()));
    }
    Ok(get_url(ctx, path.as_deref()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn target_outside_site_replaced_with_site_address() {
        let site = "https://karat.test:8443";
        for kept in ["", "/", "/tujuan?x=1", "//tujuan", "/\\tujuan"] {
            let url = format!("{site}{kept}");
            assert_eq!(on_site(site, url.clone()), url);
        }
        for other in [
            "https://karat.test:8443.lain.test/",
            "https://karat.test:8443@lain.test/",
            "https://karat.test/",
            "http://karat.test:8443/",
            "https:////lain.test/",
            "//lain.test/",
            "/tujuan",
            "javascript:alert(1)",
            "https://[",
            "",
        ] {
            assert_eq!(on_site(site, other.into()), site, "{other}");
        }
    }

    /// `@rate_limit` (`get_login_with_email_link_ratelimit`, 3600 seconds). A missing `email` = `TypeError` 500 from
    /// phase 2 of the binding (after the counter), a wrong type = `FrappeTypeError` from phase 1.
    #[test]
    fn send_login_link_rate_limit_and_arguments() {
        let mut reg = Registry::new();
        register(&mut reg);
        let spec = reg.get("frappe.www.login.send_login_link").unwrap();
        let limit = spec.rate_limit.as_ref().unwrap();
        assert_eq!(limit.seconds, 3600);
        assert!(limit.ip_based && !limit.user_based && limit.key.is_none());
        let err = spec.bind(&Map::new()).err().unwrap();
        assert_eq!(err.exc, ExcType::TypeError);
        assert_eq!(
            err.message,
            "send_login_link() missing 1 required positional argument: 'email'"
        );
        for value in [Json::Null, Json::from(5)] {
            let form = Map::from_iter([("email".to_owned(), value)]);
            let err = spec.prepare_call(Vec::new(), &form).err();
            assert_eq!(err.map(|e| e.exc), Some(ExcType::FrappeTypeError));
        }
    }
}
