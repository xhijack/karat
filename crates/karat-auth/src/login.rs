//! `auth.py:HTTPRequest` and `LoginManager` (FR-AUTH-1): login, session resume, cookies, logout, `validate_ip_address`,
//! `validate_hour`, `clear_active_sessions`, login hooks (docs/m2/auth.md 2.2-2.8).
//!
//! Order per request (`HTTPRequest.__init__`): `set_request_ip`, `CookieManager()` (empty, already in
//! `Ctx`), `LoginManager()` (login if the path is exactly `/api/method/login` or `form_dict.cmd == "login"`,
//! otherwise resume), `set_lang`, `validate_csrf_token`, `init_cookies`. Login happens before CSRF, and CSRF is
//! checked against the new session, so a login request never fails CSRF.

use crate::session::{self, Session};
use crate::user::{self, Password, UserInfo};
use crate::{apps, csrf, feed, home, hooks, lang, tracker};
use karat_core::cookies::SetCookie;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, GUEST, Value};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::Value as Json;

/// `auth.py:MAX_PASSWORD_SIZE` (code point, `len()` Python).
pub const MAX_PASSWORD_SIZE: usize = 512;

/// `clear_cookies()`: the cookies that are deleted, in the order of the upstream list (upstream iterates a `set()`,
/// whose order is not stable between processes).
pub const SESSION_COOKIES: [&str; 6] = [
    "full_name",
    "user_id",
    "sid",
    "user_image",
    "user_lang",
    "system_user",
];

/// `frappe.STANDARD_USERS`.
pub const STANDARD_USERS: [&str; 2] = ["Guest", "Administrator"];

/// `frappe.local.login_manager`: present in `ctx.ext` once the `LoginManager` constructor is done. Without it
/// `handle_exception` does not delete cookies for `AuthenticationError`, and logout fails.
#[derive(Debug, Clone, Default)]
pub struct LoginManager {
    pub user: Option<String>,
    pub full_name: Option<String>,
    pub user_type: Option<String>,
    pub info: Option<UserInfo>,
    /// `self.resume`.
    pub resume: bool,
}

/// `HTTPRequest.__init__` after `make_form_dict`.
pub async fn http_request(ctx: &mut Ctx) -> FrappeResult<()> {
    set_request_ip(ctx);
    let lm = login_manager(ctx).await?;
    ctx.ext.insert(lm);
    lang::set_lang(ctx).await?;
    csrf::validate_csrf_token(ctx)?;
    init_cookies(ctx)
}

/// `HTTPRequest.set_request_ip`: the first `X-Forwarded-For` entry, the `Remote-Addr` header, the TCP peer address,
/// then `"127.0.0.1"`. Like the oracle's nginx, the `karat_http::nginx::front` layer always overwrites
/// `X-Forwarded-For` with `$remote_addr` before the Frappe cycle (the peer, or the last address of the header if the
/// peer is `127.0.0.1`), so the value from the client is not trusted (review finding SEC-3).
pub fn set_request_ip(ctx: &mut Ctx) {
    let ip = if let Some(xff) = ctx
        .request
        .header("x-forwarded-for")
        .filter(|v| !v.is_empty())
    {
        xff.split(',').next().unwrap_or("").trim().to_owned()
    } else if let Some(r) = ctx.request.header("remote-addr").filter(|v| !v.is_empty()) {
        r.to_owned()
    } else if let Some(addr) = ctx.request.remote_addr {
        addr.to_string()
    } else {
        "127.0.0.1".to_owned()
    };
    ctx.request_ip = Some(ip);
}

/// `LoginManager.__init__`.
async fn login_manager(ctx: &mut Ctx) -> FrappeResult<LoginManager> {
    let mut lm = LoginManager::default();
    let is_login = ctx.form_dict.get("cmd").and_then(Json::as_str) == Some("login")
        || ctx.request.path == "/api/method/login";
    if is_login {
        if !login(ctx, &mut lm).await? {
            return Ok(lm);
        }
        lm.resume = false;
        return Ok(lm);
    }
    lm.resume = true;
    // make_session(resume=True): Session.resume -> get_session_record, then (frappe.session.user is already the session
    // user) validate_ip_address and get_user_lang.
    let s = session::resume(ctx).await?;
    let sid = s.sid.clone();
    let session_user = s.user.clone();
    install_session(ctx, s, None);
    // `set_user_info(resume=True)` reads `get_cached_value("User", ...)`: outside the transaction (M3-D5).
    // B7 (S17, call site installed by G3): Karat's Redis cache with a TTL of 3600 seconds, like `get_cached_doc`.
    let info = user::get_user_info_cached(ctx, &session_user).await?;
    ctx.user_type = info.as_ref().and_then(|i| i.user_type.clone());
    validate_ip_address(ctx, info.as_ref())?;
    if sid != session::GUEST_SID {
        ctx.lang = session::user_lang(ctx, info.as_ref());
    }
    lm.user = Some(session_user);
    clear_active_sessions(ctx).await?;
    match info {
        Some(info) => {
            // get_user_info + set_user_info(resume=True)
            set_info(ctx, &mut lm, info);
            set_user_info(ctx, &mut lm, true).await?;
        }
        None => {
            // `except (AttributeError, DoesNotExistError)`: the session user no longer exists -> a new Guest session.
            lm.user = Some(GUEST.to_owned());
            let guest = get_user_info_required(ctx, GUEST).await?;
            set_info(ctx, &mut lm, guest.clone());
            make_session(ctx, &mut lm, &guest).await?;
            set_user_info(ctx, &mut lm, false).await?;
        }
    }
    Ok(lm)
}

fn set_info(ctx: &mut Ctx, lm: &mut LoginManager, info: UserInfo) {
    lm.user_type = info.user_type.clone();
    ctx.user_type = info.user_type.clone();
    lm.info = Some(info);
}

/// `get_user_info` without a row -> `AttributeError` (`None.user_type`).
async fn get_user_info_required(ctx: &mut Ctx, name: &str) -> FrappeResult<UserInfo> {
    user::get_user_info(ctx, name).await?.ok_or_else(|| {
        FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'user_type'",
        )
    })
}

/// `frappe.local.session_obj = session`, `frappe.local.session = session.data`, `frappe.session.user`.
fn install_session(ctx: &mut Ctx, s: Session, user_type: Option<String>) {
    let user = s.user.clone();
    ctx.ext.insert(s);
    ctx.user = user;
    if user_type.is_some() {
        ctx.user_type = user_type;
    }
}

/// `LoginManager.login`. `false`: the password is correct but no session is created.
async fn login(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<bool> {
    hooks::run_trigger(ctx, "before_login", "").await?;
    if ctx.system_settings.truthy("disable_user_pass_login") {
        return Err(ctx.throw(
            ExcType::AuthenticationError,
            "Login with username and password is not allowed.",
        ));
    }
    let (cached_user, cached_pwd) = get_cached_user_pass(ctx).await?;
    let user = authenticate(ctx, cached_user, cached_pwd).await?;
    lm.user = Some(user.clone());
    session::clear_user_cache(ctx, &user).await?;
    if should_run_2fa(ctx, &user).await? {
        // STUB S-AUTH-11: 2FA (authenticate_for_2factor, OTP by email/SMS/app, confirm_otp_token) is not ported yet
        // (M7).
        return Err(ctx.not_implemented("login with two factor auth"));
    }
    if force_user_to_reset_password(ctx, &user).await? {
        // The key and its email are made by a job (DEV-71). A missing outgoing account is still an error here, as
        // upstream.
        if !karat_core::email::has_outgoing(ctx).await? {
            return Err(ctx.throw(ExcType::OutgoingEmailError, karat_core::email::NO_OUTGOING));
        }
        enqueue_password_reset(ctx, &user, true).await?;
        ctx.set_response("message", "Password Reset".into());
        return Ok(false);
    }
    ctx.form_dict.shift_remove("pwd");
    post_login(ctx, lm).await?;
    Ok(true)
}

/// The job that creates the reset password key and sends its email (its body is in `karat-desk`).
pub const RESET_PASSWORD_JOB: &str = "frappe.core.doctype.user.user.User._reset_password";

/// `User._reset_password(send_email=True)` in a worker (DEV-71). The key is only created there, so it is never in the
/// queue. The email uses the request language, except for an expired password: upstream sends it before `set_lang`, so
/// its language is still the site default, as in the job.
pub async fn enqueue_password_reset(
    ctx: &mut Ctx,
    user: &str,
    password_expired: bool,
) -> FrappeResult<()> {
    let mut req = EnqueueRequest::new(RESET_PASSWORD_JOB);
    req.queue = QueueName::Short;
    req.enqueue_after_commit = true;
    req.kwargs.insert("user".into(), user.into());
    req.kwargs
        .insert("password_expired".into(), password_expired.into());
    if !password_expired {
        req.kwargs.insert("lang".into(), ctx.lang.clone().into());
    }
    ctx.enqueue(req).await?;
    Ok(())
}

/// `twofactor.py:get_cached_user_pass`: `usr`/`pwd` from the cache `<tmp_id>_usr`/`<tmp_id>_pwd` (only written by the
/// 2FA flow, so always empty without 2FA).
async fn get_cached_user_pass(ctx: &mut Ctx) -> FrappeResult<(Option<Json>, Option<Json>)> {
    let Some(tmp_id) = ctx
        .form_dict
        .get("tmp_id")
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
    else {
        return Ok((None, None));
    };
    let Json::String(tmp_id) = tmp_id else {
        // `tmp_id + "_usr"` for a value that is not a str.
        let msg = match &tmp_id {
            Json::Array(_) => "can only concatenate list (not \"str\") to list".to_owned(),
            other => format!(
                "unsupported operand type(s) for +: '{}' and 'str'",
                crate::util::py_type_name(other)
            ),
        };
        return Err(FrappeError::new(ExcType::TypeError, msg));
    };
    let usr = ctx.site.cache.get::<Json>(&format!("{tmp_id}_usr")).await?;
    let pwd = ctx.site.cache.get::<Json>(&format!("{tmp_id}_pwd")).await?;
    Ok((usr, pwd))
}

/// `LoginManager.authenticate(user, pwd)`: arguments from the 2FA cache, or `form_dict.usr`/`form_dict.pwd`.
async fn authenticate(
    ctx: &mut Ctx,
    user: Option<Json>,
    pwd: Option<Json>,
) -> FrappeResult<String> {
    let truthy = |v: &Option<Json>| v.as_ref().is_some_and(karat_core::pystr::truthy);
    let (usr, pwd) = if truthy(&user) && truthy(&pwd) {
        (user.unwrap_or(Json::Null), pwd.unwrap_or(Json::Null))
    } else {
        (
            ctx.form_dict.get("usr").cloned().unwrap_or(Json::Null),
            ctx.form_dict.get("pwd").cloned().unwrap_or(Json::Null),
        )
    };
    if !(karat_core::pystr::truthy(&usr) && karat_core::pystr::truthy(&pwd)) {
        return Err(fail(ctx, "Incomplete login details", &usr).await);
    }
    let pwd_len = match &pwd {
        Json::String(s) => s.chars().count(),
        Json::Array(a) => a.len(),
        Json::Object(o) => o.len(),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "object of type '{}' has no len()",
                    crate::util::py_type_name(other)
                ),
            ));
        }
    };
    if pwd_len > MAX_PASSWORD_SIZE {
        return Err(fail(ctx, "Password size exceeded the maximum allowed size", &usr).await);
    }
    let Json::String(usr_text) = &usr else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'strip'",
                crate::util::py_type_name(&usr)
            ),
        ));
    };
    let password = match &pwd {
        Json::String(s) => Password::Text(s),
        other => Password::Other(crate::util::py_type_name(other)),
    };
    // FR-AUTH-7 (`docs/m5/auth.md` 2.6): the password is verified first (`find_by_credentials`), then the IP tracker of
    // the request (can raise `SecurityException` even if the password is correct), then the user tracker once the user
    // is found (also for a disabled user). The incomplete and too-long-password cases above do not touch the trackers.
    let found = user::find_by_credentials(ctx, usr_text, password).await?;
    let request_ip = ctx.request_ip.clone();
    let ip_tracker = tracker::get_login_attempt_tracker(ctx, request_ip.as_deref(), true).await?;
    let Some(c) = found else {
        ip_tracker.add_failure_attempt(ctx).await?;
        return Err(fail(ctx, "Invalid login credentials", &usr).await);
    };
    let user_tracker = tracker::get_login_attempt_tracker(ctx, Some(&c.name), true).await?;
    if !c.is_authenticated {
        user_tracker.add_failure_attempt(ctx).await?;
        ip_tracker.add_failure_attempt(ctx).await?;
        return Err(fail(ctx, "Invalid login credentials", &Json::String(c.name)).await);
    }
    if !(c.name == "Administrator" || c.enabled) {
        user_tracker.add_failure_attempt(ctx).await?;
        ip_tracker.add_failure_attempt(ctx).await?;
        return Err(fail(ctx, "User disabled or missing", &Json::String(c.name)).await);
    }
    // `if not should_run_2fa(user.name): user_tracker.add_success_attempt()`; the IP tracker is always reset.
    if !should_run_2fa(ctx, &c.name).await? {
        user_tracker.add_success_attempt(ctx).await?;
    }
    ip_tracker.add_success_attempt(ctx).await?;
    Ok(c.name)
}

/// `LoginManager.fail(message, user)`: `response.message`, a `Failed` Activity Log (empty user = `"Unknown User"`,
/// owner = the Guest session user), commit, `raise AuthenticationError` (without `_server_messages`). A `user` that is
/// not a string fails in `ActivityLog.before_insert` (`strip_html(get_fullname(user))`): `TypeError` without a commit.
async fn fail(ctx: &mut Ctx, message: &str, user: &Json) -> FrappeError {
    ctx.set_response("message", Json::String(message.to_owned()));
    let user = if karat_core::pystr::truthy(user) {
        match user {
            Json::String(s) => s.clone(),
            other => {
                return FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "expected string or bytes-like object, got '{}'",
                        crate::util::py_type_name(other)
                    ),
                );
            }
        }
    } else {
        feed::failed_login_user(None).to_owned()
    };
    if let Err(e) = feed::add_authentication_log(ctx, message, &user, "Login", "Failed").await {
        return e;
    }
    if let Err(e) = ctx.db.commit_and_chain().await {
        return e.into();
    }
    FrappeError::new(ExcType::AuthenticationError, "")
}

/// `twofactor.py:should_run_2fa(user)` = `two_factor_is_enabled(user)`: System Settings `enable_two_factor_auth`,
/// the `bypass_2fa_for_retricted_ip_users` exception for an IP that matches `restrict_ip`, then user roles with
/// `two_factor_auth` (`two_factor_is_enabled_for_`).
async fn should_run_2fa(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let mut enabled = ctx.system_settings.truthy("enable_two_factor_auth");
    if enabled
        && ctx
            .system_settings
            .truthy("bypass_2fa_for_retricted_ip_users")
        && !user.is_empty()
    {
        let info = user::get_user_info(ctx, user).await?;
        if let (Some(list), Some(ip)) = (
            info.as_ref().and_then(UserInfo::restricted_ip_list),
            ctx.request_ip.as_deref(),
        ) && list.iter().any(|p| ip.starts_with(p.as_str()))
        {
            enabled = false;
        }
    }
    if user.is_empty() || !enabled {
        return Ok(enabled);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select count(*) as n from `tabRole` where `two_factor_auth` = 1 and (`name` = 'All' or `name` in \
         (select `role` from `tabHas Role` where `parenttype` = 'User' and `parent` = ?))",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("n"))
        .and_then(Value::as_i64)
        .is_some_and(|n| n > 0))
}

/// `LoginManager.force_user_to_reset_password()`: not a standard user, System Settings
/// `force_user_to_reset_password` > 0, and `date_diff(today(), last_password_reset_date or today())` exceeds it.
async fn force_user_to_reset_password(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    if user.is_empty() || STANDARD_USERS.contains(&user) {
        return Ok(false);
    }
    let days = ctx.system_settings.get_int("force_user_to_reset_password");
    if days == 0 {
        return Ok(false);
    }
    let today = ctx.now()?.date();
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `last_password_reset_date` from `tabUser` where `name` = ? limit 1",
        &[Value::from(user)],
    )
    .await?;
    let last = match rows
        .into_iter()
        .next()
        .and_then(|r| r.get("last_password_reset_date").cloned())
    {
        Some(Value::Date(d)) => d,
        Some(Value::Datetime(dt)) => dt.date(),
        _ => today,
    };
    Ok((today - last).whole_days() > days)
}

/// `LoginManager.post_login` (also for `login_as_guest`).
async fn post_login(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
    post_login_with(ctx, lm, None, None).await
}

/// `LoginManager.post_login(session_end, audit_user)` (`auth.py` 175-182): `session_end`/`audit_user` are passed on to
/// `make_session` (`login_as` from `impersonate`, M5 S17).
async fn post_login_with(
    ctx: &mut Ctx,
    lm: &mut LoginManager,
    session_end: Option<&str>,
    audit_user: Option<&str>,
) -> FrappeResult<()> {
    let user = lm.user.clone().unwrap_or_default();
    // on_login runs before the session is created: frappe.session.user is still the old session's user (Guest at
    // login).
    hooks::run_trigger(ctx, "on_login", &user).await?;
    let info = user::get_user_info(ctx, &user).await?;
    validate_ip_address(ctx, info.as_ref())?;
    validate_hour(ctx, info.as_ref())?;
    let Some(info) = info else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'user_type'",
        ));
    };
    set_info(ctx, lm, info.clone());
    if user != GUEST {
        guard_user_notifications(ctx).await?;
    }
    // K-M5-70 (G4-fix-u sweep): the D-4s of S-AUTH-14 after the `Session.start` commit (`on_session_creation`,
    // `home_page` in `set_user_info`) are checked before that commit, so that a 501 does not leave an orphan session.
    session_creation_d4_precheck(ctx, &user, false).await?;
    make_session_with(ctx, lm, &info, session_end, audit_user).await?;
    // `setup_boot_cache()` (Redis cache of table row counts and restricted domains) is not written: nothing in Karat
    // reads it, so it is not observable.
    set_user_info(ctx, lm, false).await
}

/// Precheck of the D-4s that fall after the `Session.start` commit in `post_login` (K-M5-70, ADR 0003 rule): the
/// `on_session_creation` hooks ([`hooks::trigger_d4_precheck`]), `get_apps`/`get_default_path`
/// ([`apps::hooks_d4_precheck`]), and `get_home_page` ([`home::hooks_d4_precheck`]) for the `home_page` of
/// `set_user_info`. No side effects. The Activity Log guard of `login_feed` (S-DOC-08) is checked in hook order through
/// the `AuthEvents` bridge ([`feed::login_feed_d4_precheck`], K-M5-75). `get_apps`: the caller also calls
/// `get_default_path` after login, for any user.
async fn session_creation_d4_precheck(
    ctx: &mut Ctx,
    user: &str,
    get_apps: bool,
) -> FrappeResult<()> {
    hooks::trigger_d4_precheck(ctx, "on_session_creation", user).await?;
    apps::hooks_d4_precheck(ctx, user, get_apps).await?;
    home::hooks_d4_precheck(ctx).await
}

/// D-4 precheck of [`login_as`] without side effects, for callers that run `login_as` after a mid-request
/// commit (K-M5-63 b, K-M5-70; `user.py:update_password` after `_update_password` -> `clear_sessions`): the
/// `on_login` hooks, Notifications on User at login (S-AUTH-09), then [`session_creation_d4_precheck`] (including the
/// Activity Log guard of `login_feed`, K-M5-75).
pub async fn login_as_d4_precheck(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    hooks::trigger_d4_precheck(ctx, "on_login", user).await?;
    if user != GUEST {
        guard_user_notifications(ctx).await?;
    }
    // `update_password` calls `get_default_path()` for every user (`user.py` 1180-1182).
    session_creation_d4_precheck(ctx, user, true).await
}

/// `Session.start` -> `update_user_metadata(run_notifications=True)` runs Notifications for the User
/// DocType. Not ported yet: reject explicitly if there is an active Notification for User (fixture: none).
async fn guard_user_notifications(ctx: &mut Ctx) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select count(*) as n from `tabNotification` where `document_type` = 'User' and `enabled` = 1",
        &[],
    )
    .await?;
    let n = rows
        .first()
        .and_then(|r| r.get("n"))
        .and_then(karat_core::Value::as_i64)
        .unwrap_or(0);
    if n > 0 {
        // STUB S-AUTH-09: run_notifications("before_change"/"on_update") for User; Notification needs safe_eval
        // (Q1) and Email Queue, removed in M6 (K8).
        return Err(ctx.not_implemented("Notification for DocType User at login"));
    }
    Ok(())
}

/// The pure part of `validate_ip_address`: `request_ip` starts with one of the entries (a text prefix, not CIDR; an
/// empty entry lets everything through).
pub fn ip_allowed(request_ip: &str, ip_list: &[String]) -> bool {
    ip_list.iter().any(|ip| request_ip.starts_with(ip.as_str()))
}

/// `auth.py:validate_ip_address(user)`: skips `/api/method/frappe.realtime.*` and users without `restrict_ip`;
/// bypassed if System Settings `bypass_restrict_ip_check_if_2fa_enabled` is set (even with 2FA off), or if 2FA is on
/// and the same field of User is set. Otherwise 401 `AuthenticationError` with `_server_messages`.
pub fn validate_ip_address(ctx: &mut Ctx, info: Option<&UserInfo>) -> FrappeResult<()> {
    if ctx.request.path.starts_with("/api/method/frappe.realtime.") {
        return Ok(());
    }
    let Some(info) = info else {
        return Ok(());
    };
    let Some(ip_list) = info.restricted_ip_list() else {
        return Ok(());
    };
    // check_request_ip()
    let request_ip = ctx
        .request_ip
        .get_or_insert_with(|| "127.0.0.1".to_owned())
        .clone();
    if ip_allowed(&request_ip, &ip_list) {
        return Ok(());
    }
    let mut bypass = ctx
        .system_settings
        .truthy("bypass_restrict_ip_check_if_2fa_enabled");
    if ctx.system_settings.truthy("enable_two_factor_auth") && !bypass {
        bypass = info.bypass_restrict_ip_check_if_2fa_enabled;
    }
    if bypass {
        return Ok(());
    }
    Err(ctx.throw(
        ExcType::AuthenticationError,
        format!("Access not allowed from this IP Address: {request_ip}"),
    ))
}

/// `LoginManager.validate_hour`: `login_before`/`login_after` compared with the hour of `now_datetime()` in the system
/// time zone.
fn validate_hour(ctx: &mut Ctx, info: Option<&UserInfo>) -> FrappeResult<()> {
    let (before, after) = info.map_or((0, 0), |i| (i.login_before, i.login_after));
    if before == 0 && after == 0 {
        return Ok(());
    }
    let hour = i64::from(ctx.now()?.hour());
    if (before != 0 && hour >= before) || (after != 0 && hour < after) {
        return Err(ctx.throw(
            ExcType::AuthenticationError,
            "Login not allowed at this time",
        ));
    }
    Ok(())
}

/// `LoginManager.make_session(resume=False)`: `Session(user, full_name, user_type)` -> `validate_user`,
/// `start()`; then `clear_active_sessions` and the `on_session_creation` hooks.
async fn make_session(ctx: &mut Ctx, lm: &mut LoginManager, info: &UserInfo) -> FrappeResult<()> {
    make_session_with(ctx, lm, info, None, None).await
}

/// `LoginManager.make_session(resume=False, session_end, audit_user)`.
async fn make_session_with(
    ctx: &mut Ctx,
    lm: &mut LoginManager,
    info: &UserInfo,
    session_end: Option<&str>,
    audit_user: Option<&str>,
) -> FrappeResult<()> {
    // Session.__init__ always removes `sid` from form_dict.
    let _ = session::pop_sid(ctx);
    let user = lm.user.clone().unwrap_or_default();
    // Session.validate_user: `get_cached_value("User", user, "enabled")`.
    if !info.enabled {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("User {user} is disabled. Please contact your System Manager."),
        ));
    }
    let s = session::start_with(
        ctx,
        &user,
        lm.user_type.as_deref(),
        lm.full_name.as_deref(),
        session_end,
        audit_user,
    )
    .await?;
    lm.user = Some(s.user.clone());
    install_session(ctx, s, lm.user_type.clone());
    clear_active_sessions(ctx).await?;
    let lm_user = lm.user.clone().unwrap_or_default();
    hooks::run_trigger(ctx, "on_session_creation", &lm_user).await
}

/// `LoginManager.clear_active_sessions`: only with `deny_multiple_sessions` (site config or System Settings),
/// `clear_sessions(frappe.session.user, keep_current=True)`.
async fn clear_active_sessions(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.is_guest() {
        return Ok(());
    }
    if ctx.site.config.int("deny_multiple_sessions").unwrap_or(0) == 0
        && ctx.system_settings.get_int("deny_multiple_sessions") == 0
    {
        return Ok(());
    }
    let user = ctx.user.clone();
    session::clear_sessions(ctx, &user, true, false).await
}

/// `LoginManager.set_user_info(resume)`: the session cookies and, if not a resume, the body `message`, `home_page`,
/// `full_name` (and `redirect_to` from the `redirect_after_login` hash).
async fn set_user_info(ctx: &mut Ctx, lm: &mut LoginManager, resume: bool) -> FrappeResult<()> {
    init_cookies(ctx)?;
    let Some(info) = lm.info.clone() else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'first_name'",
        ));
    };
    let full_name = info.full_name();
    lm.full_name = Some(full_name.clone());
    if info.user_type.as_deref() == Some("Website User") {
        set_cookie_dedup(ctx, "system_user", "no");
        if !resume {
            ctx.set_response("message", Json::String("No App".into()));
            let home_page = home::website_user_home_page(ctx, &info).await?;
            ctx.set_response("home_page", Json::String(home_page));
        }
    } else {
        set_cookie_dedup(ctx, "system_user", "yes");
        if !resume {
            ctx.set_response("message", Json::String("Logged In".into()));
            let home_page = home::system_user_home_page(ctx, &info).await?;
            ctx.set_response("home_page", Json::String(home_page));
        }
    }
    if !resume {
        ctx.set_response("full_name", Json::String(full_name.clone()));
    }
    let user = lm.user.clone().unwrap_or_default();
    if !resume {
        // The `redirect_after_login` hash is only filled by the OAuth flow (M7); a real hget + hdel.
        let cache = ctx.site.cache.clone();
        if let Some(redirect_to) = cache
            .hget::<Json>("redirect_after_login", &user)
            .await?
            .filter(karat_core::pystr::truthy)
        {
            ctx.set_response("redirect_to", redirect_to);
            cache.hdel("redirect_after_login", &[&user]).await?;
        }
    }
    set_cookie_dedup(ctx, "full_name", &full_name);
    set_cookie_dedup(ctx, "user_id", &user);
    set_cookie_dedup(ctx, "user_image", info.user_image.as_deref().unwrap_or(""));
    let lang = ctx.lang.clone();
    set_cookie_dedup(ctx, "user_lang", &lang);
    Ok(())
}

fn set_cookie_dedup(ctx: &mut Ctx, key: &str, value: &str) {
    ctx.cookies.set_cookie(
        &ctx.request,
        key,
        value,
        SetCookie {
            deduplicate: true,
            ..SetCookie::default()
        },
    );
}

/// `CookieManager.init_cookies`: the `sid` cookie (HttpOnly) with `Max-Age` from System Settings, on every
/// response that goes through `HTTPRequest` (sliding).
pub fn init_cookies(ctx: &mut Ctx) -> FrappeResult<()> {
    let Some(sid) = ctx
        .ext
        .get::<Session>()
        .map(|s| s.local_sid.clone())
        .filter(|s| !s.is_empty())
    else {
        return Ok(());
    };
    let max_age = session::system_expiry_seconds(&ctx.system_settings)?;
    ctx.cookies.set_cookie(
        &ctx.request,
        "sid",
        &sid,
        SetCookie {
            max_age: Some(max_age),
            httponly: true,
            ..SetCookie::default()
        },
    );
    Ok(())
}

/// `auth.py:clear_cookies`: `frappe.session.sid = ""` and then queue the deletion of the six session cookies.
pub fn clear_cookies(ctx: &mut Ctx) {
    if let Some(s) = ctx.ext.get_mut::<Session>() {
        s.local_sid.clear();
    }
    for key in SESSION_COOKIES {
        ctx.cookies.delete_cookie(key);
    }
}

/// `app.py:handle_exception`: `AuthenticationError` (exactly that class) deletes the cookies if
/// `frappe.local.login_manager` already exists.
pub fn on_error(ctx: &mut Ctx, err: &FrappeError) {
    if err.exc == ExcType::AuthenticationError && ctx.ext.get::<LoginManager>().is_some() {
        clear_cookies(ctx);
    }
}

/// `LoginManager.logout()` for the current session user: the `on_logout` hooks, `delete_session`, `clear_cookies`,
/// then `login_as_guest()`.
pub async fn logout(ctx: &mut Ctx) -> FrappeResult<()> {
    let Some(mut lm) = ctx.ext.remove::<LoginManager>() else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'_thread._local' object has no attribute 'login_manager'",
        ));
    };
    let res = logout_inner(ctx, &mut lm).await;
    ctx.ext.insert(lm);
    res
}

/// `LoginManager.login_as(user, session_end, audit_user)` (`auth.py` 364-366): `self.user = user` and then `post_login`
/// (a new session for `user`, cookies, body `message`/`home_page`/`full_name`). Without a login manager in `ctx.ext`:
/// `AttributeError`, like a missing `frappe.local.login_manager`.
pub async fn login_as(
    ctx: &mut Ctx,
    user: &str,
    session_end: Option<&str>,
    audit_user: Option<&str>,
) -> FrappeResult<()> {
    let Some(mut lm) = ctx.ext.get::<LoginManager>().cloned() else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'LocalProxy' object has no attribute 'login_manager'",
        ));
    };
    lm.user = Some(user.to_owned());
    let res = post_login_with(ctx, &mut lm, session_end, audit_user).await;
    ctx.ext.insert(lm);
    res
}

/// `LoginManager.impersonate(user)` (`auth.py` 368-373): `login_as(user, session_end, audit_user)` from the current
/// session data, then `session_obj.set_impersonated(<old session user>)`.
pub async fn impersonate(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    let current_user = ctx.user.clone();
    let (session_end, audit_user) = ctx
        .ext
        .get::<Session>()
        .map(|s| {
            let text = |k: &str| s.data.get(k).and_then(Json::as_str).map(str::to_owned);
            (text("session_end"), text("audit_user"))
        })
        .unwrap_or_default();
    login_as(ctx, user, session_end.as_deref(), audit_user.as_deref()).await?;
    session::set_impersonated(ctx, &current_user).await
}

/// `LoginManager.logout(user=<user>)` (`frappe/auth.py:375-386`), called by `User.check_enable_disable` through
/// `getattr(frappe.local, "login_manager", None)`: without a login manager (job, CLI) nothing happens and the result is
/// `false`. The `on_logout` hooks always run; `user` equal to the session user -> the [`logout`] flow; otherwise
/// `clear_sessions(user)` (`keep_current=False`, `force=False`; the `simultaneous_sessions` offset only applies to the
/// session user itself, so all sessions of another user are deleted; `delete_session` commits in the middle of the
/// request as upstream, M5 S17 J1).
pub async fn logout_user(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let Some(mut lm) = ctx.ext.remove::<LoginManager>() else {
        return Ok(false);
    };
    let res = if user == ctx.user {
        logout_inner(ctx, &mut lm).await
    } else {
        let lm_user = lm.user.clone().unwrap_or_default();
        match hooks::run_trigger(ctx, "on_logout", &lm_user).await {
            Ok(()) => session::clear_sessions(ctx, user, false, false).await,
            Err(e) => Err(e),
        }
    };
    ctx.ext.insert(lm);
    res.map(|()| true)
}

/// `frappe/handler.py:web_logout` (`@whitelist(allow_guest=True, methods=["POST"])`): `LoginManager.logout()`,
/// `frappe.db.commit()`, then `frappe.respond_as_web_page(_("Logged Out"), _("You have been successfully logged
/// out"), indicator_color="green")`; the pipeline builds the `message` page response (`build_response`).
pub async fn web_logout(ctx: &mut Ctx) -> FrappeResult<()> {
    logout(ctx).await?;
    ctx.db.commit_and_chain().await?;
    karat_http::response::respond_as_web_page(
        ctx,
        "Logged Out",
        "You have been successfully logged out",
        karat_http::response::WebPageOpts {
            indicator_color: Some("green".into()),
            ..karat_http::response::WebPageOpts::default()
        },
    );
    Ok(())
}

/// `frappe/sessions.py:clear` (`@whitelist()`): `session_obj.update(force=True)` (writes `tabSessions` and
/// commits), `clear_user_cache(user)`, then `frappe.response["message"] = _("Cache Cleared")` (the function returns
/// None).
pub async fn sessions_clear(ctx: &mut Ctx) -> FrappeResult<()> {
    crate::update_session(ctx, true).await?;
    let user = ctx.user.clone();
    session::clear_user_cache(ctx, &user).await?;
    ctx.response.insert(
        "message".into(),
        serde_json::Value::String("Cache Cleared".into()),
    );
    Ok(())
}

/// `frappe/handler.py:web_logout`: `@whitelist(allow_guest=True, methods=["POST"])`.
fn web_logout_method<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        web_logout(ctx).await?;
        Ok(None)
    })
}

/// `frappe/sessions.py:clear`: `@whitelist()`.
fn sessions_clear_method<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        sessions_clear(ctx).await?;
        Ok(None)
    })
}

/// Registers `frappe.handler.web_logout` (alias `web_logout`) and `frappe.sessions.clear` (FR-API-8, M4-D7). The method
/// restriction and `allow_guest` follow the upstream `@whitelist` decorator.
pub fn register_web_methods(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.handler.web_logout", web_logout_method)
            .methods(&["POST"])
            .allow_guest(),
    );
    // `handler.py:web_logout` is in the handler's globals(), so `/api/method/web_logout` reaches it too.
    reg.alias("web_logout", "frappe.handler.web_logout");
    reg.method(MethodSpec::new(
        "frappe.sessions.clear",
        sessions_clear_method,
    ));
}

async fn logout_inner(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
    let user = ctx.user.clone();
    let lm_user = lm.user.clone().unwrap_or_default();
    hooks::run_trigger(ctx, "on_logout", &lm_user).await?;
    // K-M5-70 (G4-fix-u sweep): the D-4 of the Guest `post_login` after the `delete_session` commit is checked first.
    session_creation_d4_precheck(ctx, GUEST, false).await?;
    // `frappe.session.sid`: the raw sid, or the user name after `set_user` (API token).
    let sid = ctx
        .ext
        .get::<Session>()
        .map(|s| s.local_sid.clone())
        .unwrap_or_default();
    session::delete_session(ctx, &sid, Some(&user), "User Manually Logged Out").await?;
    clear_cookies(ctx);
    // login_as_guest() -> login_as("Guest") -> post_login().
    lm.user = Some(GUEST.to_owned());
    post_login(ctx, lm).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::RequestHead;

    #[test]
    fn web_method_spec_fr_api_8() {
        let mut reg = Registry::new();
        register_web_methods(&mut reg);
        let logout = reg.get("frappe.handler.web_logout").unwrap();
        assert!(logout.allow_guest && logout.methods.allows("POST"));
        for m in ["GET", "PUT", "DELETE", "PATCH", "HEAD", "QUERY"] {
            assert!(!logout.methods.allows(m), "{m}");
        }
        // `@whitelist()` without a method restriction and without allow_guest.
        let clear = reg.get("frappe.sessions.clear").unwrap();
        assert!(!clear.allow_guest);
        for m in ["GET", "POST", "PUT", "DELETE"] {
            assert!(clear.methods.allows(m), "{m}");
        }
        // The short-name alias of the handler's `globals()` points to the same spec.
        assert_eq!(
            reg.get("web_logout").unwrap().path,
            "frappe.handler.web_logout"
        );
    }

    fn ctx_for(head: RequestHead) -> Option<Ctx> {
        // Ctx needs a Site with a pool; the lazy pool never connects in this test.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = std::sync::Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        let clock = std::sync::Arc::new(karat_core::SystemClock);
        let ss = std::sync::Arc::new(karat_core::SingleDoc::new("System Settings"));
        Some(Ctx::new(site, head, clock, ss))
    }

    #[tokio::test]
    async fn request_ip_in_order() {
        let cases = [
            (vec![("x-forwarded-for", " 10.0.2.1 , 1.1.1.1")], "10.0.2.1"),
            (vec![("remote-addr", "9.9.9.9")], "9.9.9.9"),
            (vec![("x-forwarded-for", "")], "127.0.0.1"),
        ];
        for (headers, want) in cases {
            let head = RequestHead::for_test("GET", "/", &headers);
            let Some(mut ctx) = ctx_for(head) else { return };
            set_request_ip(&mut ctx);
            assert_eq!(ctx.request_ip.as_deref(), Some(want));
        }
    }

    #[tokio::test]
    async fn clear_cookies_empties_session_sid() {
        let head = RequestHead::for_test("GET", "/", &[]);
        let Some(mut ctx) = ctx_for(head) else { return };
        ctx.ext.insert(Session {
            sid: "abc".into(),
            local_sid: "abc".into(),
            user: "Administrator".into(),
            data: serde_json::Map::new(),
            update_in_cache: false,
        });
        clear_cookies(&mut ctx);
        assert_eq!(
            ctx.ext.get::<Session>().map(|s| s.local_sid.as_str()),
            Some("")
        );
        // init_cookies does not write an empty sid.
        assert!(init_cookies(&mut ctx).is_ok());
        let headers = ctx
            .cookies
            .header_values(time::macros::datetime!(2026-12-07 00:00 UTC));
        assert_eq!(headers.len(), 6);
        assert!(headers.iter().all(|h| h.contains("=; Expires=")));
    }

    #[tokio::test]
    async fn on_error_only_authentication_error_with_login_manager() {
        let head = RequestHead::for_test("GET", "/", &[]);
        let Some(mut ctx) = ctx_for(head) else { return };
        let auth = FrappeError::new(ExcType::AuthenticationError, "");
        on_error(&mut ctx, &auth);
        assert!(ctx.cookies.is_empty(), "without login_manager: not deleted");
        ctx.ext.insert(LoginManager::default());
        on_error(&mut ctx, &FrappeError::new(ExcType::SessionExpired, ""));
        assert!(ctx.cookies.is_empty(), "another class: not deleted");
        on_error(&mut ctx, &auth);
        assert!(!ctx.cookies.is_empty());
    }

    #[test]
    fn ip_text_prefix() {
        let list = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        // `request_ip.startswith(ip)`: a text prefix, not CIDR.
        assert!(ip_allowed("10.0.2.15", &list(&["10.0.2.1"])));
        assert!(ip_allowed("192.168.1.5", &list(&["10.9.9.9", "192.168."])));
        assert!(!ip_allowed("127.0.0.1", &list(&["10.9.9.9", "192.168."])));
        // An empty entry (e.g. a trailing comma) lets everything through.
        assert!(ip_allowed("127.0.0.1", &list(&["10.9.9.9", ""])));
    }

    #[tokio::test]
    async fn validate_ip_address_three_branches() {
        let blank = UserInfo {
            name: "u@example.com".into(),
            enabled: true,
            user_type: Some("System User".into()),
            first_name: None,
            last_name: None,
            user_image: None,
            language: None,
            restrict_ip: None,
            bypass_restrict_ip_check_if_2fa_enabled: false,
            login_before: 0,
            login_after: 0,
            default_app: None,
            default_workspace: None,
        };
        let mut info = UserInfo {
            restrict_ip: Some(" 10.9.9.9 ".into()),
            ..blank.clone()
        };
        // Without restrict_ip or without a User: passes.
        let Some(mut ctx) = ctx_for(RequestHead::for_test("GET", "/api/method/ping", &[])) else {
            return;
        };
        assert!(validate_ip_address(&mut ctx, None).is_ok());
        assert!(validate_ip_address(&mut ctx, Some(&blank)).is_ok());
        // An empty request_ip becomes 127.0.0.1 (check_request_ip) and is then rejected with a message that has the IP.
        let err = validate_ip_address(&mut ctx, Some(&info)).err();
        assert_eq!(
            err.as_ref().map(|e| e.exc),
            Some(ExcType::AuthenticationError)
        );
        assert_eq!(ctx.request_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(
            ctx.message_log.last().map(|m| m.message.clone()),
            Some(Json::String(
                "Access not allowed from this IP Address: 127.0.0.1".to_owned()
            ))
        );
        // The realtime path is skipped.
        let Some(mut rt) = ctx_for(RequestHead::for_test(
            "GET",
            "/api/method/frappe.realtime.get_user_info",
            &[],
        )) else {
            return;
        };
        assert!(validate_ip_address(&mut rt, Some(&info)).is_ok());
        // The User bypass only applies when 2FA is on and the system bypass is off.
        info.bypass_restrict_ip_check_if_2fa_enabled = true;
        let Some(mut c2) = ctx_for(RequestHead::for_test("GET", "/", &[])) else {
            return;
        };
        assert!(validate_ip_address(&mut c2, Some(&info)).is_err());
    }

    /// `frappe.clear_cache(user=u)`: field `u` in the `user_cache_keys` hashes, the `user:u*` keys, and the defaults;
    /// the fields of other users stay.
    #[tokio::test]
    async fn clear_user_cache_only_user_keys() {
        let Some(mut ctx) = ctx_for(RequestHead::for_test("GET", "/", &[])) else {
            return;
        };
        let cache = ctx.site.cache.clone();
        let u = "u@example.com";
        for hash in ["bootinfo", "home_page", "has_role:Page"] {
            cache.hset(hash, u, &Json::from(1)).await.ok();
            cache
                .hset(hash, "lain@example.com", &Json::from(2))
                .await
                .ok();
        }
        for key in [
            "user:u@example.com:recent",
            "defaults::u@example.com",
            "defaults::__global",
        ] {
            cache.set(key, &Json::from(1), None).await.ok();
        }
        let res = session::clear_user_cache(&mut ctx, u).await;
        assert!(res.is_ok(), "{res:?}");
        for hash in ["bootinfo", "home_page", "has_role:Page"] {
            assert_eq!(
                cache.hget::<Json>(hash, u).await.ok().flatten(),
                None,
                "{hash}"
            );
            assert_eq!(
                cache
                    .hget::<Json>(hash, "lain@example.com")
                    .await
                    .ok()
                    .flatten(),
                Some(Json::from(2)),
                "{hash}"
            );
        }
        for key in [
            "user:u@example.com:recent",
            "defaults::u@example.com",
            "defaults::__global",
        ] {
            assert_eq!(cache.get::<Json>(key).await.ok().flatten(), None, "{key}");
        }
    }
}
