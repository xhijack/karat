//! `auth.py:HTTPRequest` dan `LoginManager` (FR-AUTH-1): login, resume sesi, cookie, logout, `validate_ip_address`,
//! `validate_hour`, `clear_active_sessions`, hook login (docs/m2/auth.md 2.2-2.8).
//!
//! Urutan per request (`HTTPRequest.__init__`): `set_request_ip`, `CookieManager()` (kosong, sudah ada di
//! `Ctx`), `LoginManager()` (login bila path persis `/api/method/login` atau `form_dict.cmd == "login"`,
//! selain itu resume), `set_lang`, `validate_csrf_token`, `init_cookies`. Login terjadi sebelum CSRF dan CSRF
//! diperiksa terhadap sesi baru, jadi request login tidak pernah gagal CSRF.

use crate::session::{self, Session};
use crate::user::{self, Password, UserInfo};
use crate::{apps, csrf, feed, home, hooks, lang, tracker};
use karat_core::cookies::SetCookie;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, GUEST, Value};
use karat_http::registry::{Limit, RateLimit};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

/// `auth.py:MAX_PASSWORD_SIZE` (code point, `len()` Python).
pub const MAX_PASSWORD_SIZE: usize = 512;

/// `clear_cookies()`: cookie yang dihapus, urutan list upstream (upstream mengiterasi `set()`, urutannya
/// tidak stabil antar proses).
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

/// `frappe.local.login_manager`: ada di `ctx.ext` setelah konstruktor `LoginManager` selesai. Tanpa ini
/// `handle_exception` tidak menghapus cookie untuk `AuthenticationError`, dan logout gagal.
#[derive(Debug, Clone, Default)]
pub struct LoginManager {
    pub user: Option<String>,
    pub full_name: Option<String>,
    pub user_type: Option<String>,
    pub info: Option<UserInfo>,
    /// `self.resume`.
    pub resume: bool,
}

/// `HTTPRequest.__init__` setelah `make_form_dict`.
pub async fn http_request(ctx: &mut Ctx) -> FrappeResult<()> {
    set_request_ip(ctx);
    let lm = login_manager(ctx).await?;
    ctx.ext.insert(lm);
    lang::set_lang(ctx).await?;
    csrf::validate_csrf_token(ctx)?;
    init_cookies(ctx)
}

/// `HTTPRequest.set_request_ip`: `X-Forwarded-For` entri pertama, header `Remote-Addr`, alamat peer TCP,
/// lalu `"127.0.0.1"`. Seperti nginx oracle, lapisan `karat_http::nginx::front` selalu menimpa `X-Forwarded-For`
/// dengan `$remote_addr` sebelum siklus Frappe (peer, atau alamat terakhir header bila peer `127.0.0.1`), jadi
/// nilai dari klien tidak dipercaya (temuan review SEC-3).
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
        login(ctx, &mut lm).await?;
        lm.resume = false;
        return Ok(lm);
    }
    lm.resume = true;
    // make_session(resume=True): Session.resume -> get_session_record, lalu (frappe.session.user sudah user sesi)
    // validate_ip_address dan get_user_lang.
    let s = session::resume(ctx).await?;
    let sid = s.sid.clone();
    let session_user = s.user.clone();
    install_session(ctx, s, None);
    // `set_user_info(resume=True)` membaca `get_cached_value("User", ...)`: di luar transaksi (M3-D5).
    // B7 (S17, titik panggil dipasang G3): cache Redis Karat ber-TTL 3600 detik seperti `get_cached_doc`.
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
            // `except (AttributeError, DoesNotExistError)`: user sesi sudah tidak ada -> sesi Guest baru.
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

/// `get_user_info` tanpa baris -> `AttributeError` (`None.user_type`).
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

/// `LoginManager.login`.
async fn login(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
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
        // STUB S-AUTH-11: 2FA (authenticate_for_2factor, OTP email/SMS/App, confirm_otp_token) belum di-port (M7).
        return Err(ctx.not_implemented("login dengan two factor auth"));
    }
    if force_user_to_reset_password(ctx, &user).await? {
        // STUB S-AUTH-13: _reset_password(send_email=True, password_expired=True) mengirim email (M6).
        return Err(ctx.not_implemented("login dengan force_user_to_reset_password"));
    }
    ctx.form_dict.shift_remove("pwd");
    post_login(ctx, lm).await
}

/// `twofactor.py:get_cached_user_pass`: `usr`/`pwd` dari cache `<tmp_id>_usr`/`<tmp_id>_pwd` (hanya ditulis alur
/// 2FA, jadi tanpa 2FA selalu kosong).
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
        // `tmp_id + "_usr"` untuk nilai bukan str.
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

/// `LoginManager.authenticate(user, pwd)`: argumen dari cache 2FA, atau `form_dict.usr`/`form_dict.pwd`.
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
    // FR-AUTH-7 (`docs/m5/auth.md` 2.6): password diverifikasi lebih dulu (`find_by_credentials`), lalu tracker IP
    // request (bisa melempar `SecurityException` walau password benar), tracker user sesudah user ditemukan (juga
    // untuk user nonaktif). Incomplete dan password terlalu panjang di atas tidak menyentuh tracker.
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
    // `if not should_run_2fa(user.name): user_tracker.add_success_attempt()`; tracker IP selalu direset.
    if !should_run_2fa(ctx, &c.name).await? {
        user_tracker.add_success_attempt(ctx).await?;
    }
    ip_tracker.add_success_attempt(ctx).await?;
    Ok(c.name)
}

/// `LoginManager.fail(message, user)`: `response.message`, Activity Log `Failed` (user kosong = `"Unknown User"`,
/// owner = user sesi Guest), commit, `raise AuthenticationError` (tanpa `_server_messages`). `user` bukan string
/// gagal di `ActivityLog.before_insert` (`strip_html(get_fullname(user))`): `TypeError` tanpa commit.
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
/// pengecualian `bypass_2fa_for_retricted_ip_users` untuk IP yang cocok `restrict_ip`, lalu role user yang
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

/// `LoginManager.force_user_to_reset_password()`: bukan user standar, System Settings
/// `force_user_to_reset_password` > 0 dan `date_diff(today(), last_password_reset_date or today())` melewatinya.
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

/// `LoginManager.post_login` (juga untuk `login_as_guest`).
async fn post_login(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
    post_login_with(ctx, lm, None, None).await
}

/// `LoginManager.post_login(session_end, audit_user)` (`auth.py` 175-182): `session_end`/`audit_user` diteruskan ke
/// `make_session` (`login_as` dari `impersonate`, M5 S17).
async fn post_login_with(
    ctx: &mut Ctx,
    lm: &mut LoginManager,
    session_end: Option<&str>,
    audit_user: Option<&str>,
) -> FrappeResult<()> {
    let user = lm.user.clone().unwrap_or_default();
    // on_login berjalan sebelum sesi dibuat: frappe.session.user masih user sesi lama (Guest saat login).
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
    // K-M5-70 (sapuan G4-fix-u): D-4 S-AUTH-13/S-AUTH-14 sesudah commit `Session.start` (`on_session_creation`,
    // `home_page` di `set_user_info`) diperiksa sebelum commit itu, supaya 501 tidak meninggalkan sesi yatim.
    session_creation_d4_precheck(ctx, &user).await?;
    make_session_with(ctx, lm, &info, session_end, audit_user).await?;
    // `setup_boot_cache()` (cache Redis jumlah baris tabel dan domain terbatas) tidak ditulis: tidak ada pembacanya
    // di Karat, jadi tidak teramati.
    set_user_info(ctx, lm, false).await
}

/// Prapemeriksaan D-4 yang di `post_login` jatuh sesudah commit `Session.start` (K-M5-70, aturan ADR 0003): hook
/// `on_session_creation` ([`hooks::trigger_d4_precheck`]), `get_apps`/`get_default_path`
/// ([`apps::hooks_d4_precheck`]), dan `get_home_page` ([`home::hooks_d4_precheck`]) untuk `home_page`
/// `set_user_info`. Tanpa efek samping. Pagar Activity Log `login_feed` (S-DOC-08) ada di `karat-doc` di balik
/// jembatan `AuthEvents` dan belum diperiksa di sini (K-M5-75, M6).
pub async fn session_creation_d4_precheck(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    hooks::trigger_d4_precheck(ctx, "on_session_creation", user).await?;
    apps::hooks_d4_precheck(ctx).await?;
    home::hooks_d4_precheck(ctx).await
}

/// Prapemeriksaan D-4 [`login_as`] tanpa efek samping untuk pemanggil yang menjalankan `login_as` sesudah commit
/// tengah (K-M5-63 b, K-M5-70; `user.py:update_password` sesudah `_update_password` -> `clear_sessions`): hook
/// `on_login`, Notification atas User saat login (S-AUTH-09), lalu [`session_creation_d4_precheck`]. Pagar
/// Activity Log `login_feed` diperiksa pemanggil di `karat-desk` (`karat_doc::guard::precheck_save`).
pub async fn login_as_d4_precheck(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    hooks::trigger_d4_precheck(ctx, "on_login", user).await?;
    if user != GUEST {
        guard_user_notifications(ctx).await?;
    }
    session_creation_d4_precheck(ctx, user).await
}

/// `Session.start` -> `update_user_metadata(run_notifications=True)` menjalankan Notification untuk DocType
/// User. Belum di-port: tolak eksplisit bila ada Notification aktif untuk User (fixture: tidak ada).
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
        // STUB S-AUTH-09: run_notifications("before_change"/"on_update") untuk User; Notification butuh safe_eval
        // (Q1) dan Email Queue, dihapus di M6 (K8).
        return Err(ctx.not_implemented("Notification untuk DocType User saat login"));
    }
    Ok(())
}

/// Bagian murni `validate_ip_address`: `request_ip` diawali salah satu entri (prefiks teks, bukan CIDR; entri
/// kosong meloloskan semua).
pub fn ip_allowed(request_ip: &str, ip_list: &[String]) -> bool {
    ip_list.iter().any(|ip| request_ip.starts_with(ip.as_str()))
}

/// `auth.py:validate_ip_address(user)`: lewati `/api/method/frappe.realtime.*` dan user tanpa `restrict_ip`;
/// bypass bila System Settings `bypass_restrict_ip_check_if_2fa_enabled` (walau 2FA mati), atau bila 2FA aktif
/// dan field User yang sama diisi. Selain itu 401 `AuthenticationError` dengan `_server_messages`.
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

/// `LoginManager.validate_hour`: `login_before`/`login_after` dibanding jam `now_datetime()` zona sistem.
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
/// `start()`; lalu `clear_active_sessions` dan hook `on_session_creation`.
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
    // Session.__init__ selalu membuang `sid` dari form_dict.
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

/// `LoginManager.clear_active_sessions`: hanya bila `deny_multiple_sessions` (config site atau System Settings),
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

/// `LoginManager.set_user_info(resume)`: cookie sesi dan, bila bukan resume, body `message`, `home_page`,
/// `full_name` (dan `redirect_to` dari hash `redirect_after_login`).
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
        // Hash `redirect_after_login` hanya diisi alur OAuth (M7); hget + hdel nyata.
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

/// `CookieManager.init_cookies`: cookie `sid` (HttpOnly) dengan `Max-Age` dari System Settings, di setiap
/// respons yang melewati `HTTPRequest` (sliding).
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

/// `auth.py:clear_cookies`: `frappe.session.sid = ""` lalu antrekan penghapusan enam cookie sesi.
pub fn clear_cookies(ctx: &mut Ctx) {
    if let Some(s) = ctx.ext.get_mut::<Session>() {
        s.local_sid.clear();
    }
    for key in SESSION_COOKIES {
        ctx.cookies.delete_cookie(key);
    }
}

/// `app.py:handle_exception`: `AuthenticationError` (kelas persis) menghapus cookie bila
/// `frappe.local.login_manager` sudah ada.
pub fn on_error(ctx: &mut Ctx, err: &FrappeError) {
    if err.exc == ExcType::AuthenticationError && ctx.ext.get::<LoginManager>().is_some() {
        clear_cookies(ctx);
    }
}

/// `LoginManager.logout()` untuk user sesi saat ini: hook `on_logout`, `delete_session`, `clear_cookies`,
/// lalu `login_as_guest()`.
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

/// `LoginManager.login_as(user, session_end, audit_user)` (`auth.py` 364-366): `self.user = user` lalu `post_login`
/// (sesi baru untuk `user`, cookie, body `message`/`home_page`/`full_name`). Tanpa login manager di `ctx.ext`:
/// `AttributeError` seperti `frappe.local.login_manager` yang tidak ada.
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

/// `LoginManager.impersonate(user)` (`auth.py` 368-373): `login_as(user, session_end, audit_user)` dari data sesi
/// sekarang, lalu `session_obj.set_impersonated(<user sesi lama>)`.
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

/// `LoginManager.logout(user=<user>)` (`frappe/auth.py:375-386`), dipanggil `User.check_enable_disable` lewat
/// `getattr(frappe.local, "login_manager", None)`: tanpa login manager (job, CLI) tidak ada apa-apa dan hasilnya
/// `false`. Hook `on_logout` selalu jalan; `user` sama dengan user sesi -> alur [`logout`]; selain itu
/// `clear_sessions(user)` (`keep_current=False`, `force=False`; offset `simultaneous_sessions` hanya berlaku untuk
/// user sesi sendiri, jadi semua sesi user lain dihapus; `delete_session` meng-commit di tengah request seperti
/// upstream, M5 S17 J1).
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
/// `frappe.db.commit()`, lalu `frappe.respond_as_web_page(_("Logged Out"), _("You have been successfully logged
/// out"), indicator_color="green")`; respons halaman `message` dibangun pipeline (`build_response`).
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

/// `frappe/www/login.py:send_login_link(email: str, redirect_to: str | None = None)`
/// (`@whitelist(allow_guest=True, methods=["POST"])`, `@rate_limit(limit=get_login_with_email_link_ratelimit,
/// seconds=60 * 60)`). Validasi tipe, counter `@rate_limit`, dan `TypeError` argumen `email` yang hilang (500, 429
/// sesudah kuota) dikerjakan registry sebelum badan ini (`karat_http::rate_limit::bind_checked`, M5 S8). System Settings
/// `login_with_email_link` mati: `return` (200 tanpa `message`).
pub fn send_login_link(ctx: &mut Ctx) -> FrappeResult<()> {
    if !ctx.system_settings.truthy("login_with_email_link") {
        return Ok(());
    }
    // STUB S-AUTH-15: cabang aktif `frappe.enqueue(_send_login_link, queue="short", ...)` (kunci `login_token:*` dan
    // `frappe.sendmail` tautan login, M6) dijawab D-4 di request, sesudah counter `@rate_limit` naik seperti upstream.
    Err(ctx
        .not_implemented("frappe.www.login.send_login_link (email tautan login _send_login_link)"))
}

/// `frappe/www/login.py:get_login_with_email_link_ratelimit`: `get_system_settings("rate_limit_email_link_login") or
/// 5` (nilai negatif: setiap request melewati kuota, seperti `value > limit` negatif di upstream).
fn get_login_with_email_link_ratelimit<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<u64>> {
    Box::pin(async move {
        let n = ctx.system_settings.get_int("rate_limit_email_link_login");
        Ok(if n == 0 {
            5
        } else {
            u64::try_from(n).unwrap_or(0)
        })
    })
}

/// `frappe/sessions.py:clear` (`@whitelist()`): `session_obj.update(force=True)` (menulis `tabSessions` dan
/// commit), `clear_user_cache(user)`, lalu `frappe.response["message"] = _("Cache Cleared")` (fungsi mengembalikan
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

/// `frappe/www/login.py:send_login_link`: `@whitelist(allow_guest=True, methods=["POST"])`.
fn send_login_link_method<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        send_login_link(ctx)?;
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

/// Daftarkan `frappe.handler.web_logout` (alias `web_logout`), `frappe.www.login.send_login_link`, dan
/// `frappe.sessions.clear` (FR-API-8, M4-D7). Batas method dan `allow_guest` mengikuti dekorator `@whitelist`
/// upstream; `send_login_link` memakai `@rate_limit(limit=get_login_with_email_link_ratelimit, seconds=3600)`: tipe
/// argumen yang dikirim (`email: str`, `redirect_to: str | None`) divalidasi sebelum counter, `email` yang hilang
/// menjadi `TypeError` 500 sesudah counter naik (429 sesudah kuota), seperti upstream (M5 S8).
pub fn register_web_methods(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.handler.web_logout", web_logout_method)
            .methods(&["POST"])
            .allow_guest(),
    );
    // `handler.py:web_logout` ada di globals() handler, jadi `/api/method/web_logout` juga sampai.
    reg.alias("web_logout", "frappe.handler.web_logout");
    reg.method(
        MethodSpec::new("frappe.www.login.send_login_link", send_login_link_method)
            .methods(&["POST"])
            .allow_guest()
            .params(&[
                Param::required("email", ParamType::Str),
                Param::with_default("redirect_to", ParamType::Union(&[Atom::Str, Atom::None])),
            ])
            .rate_limit(RateLimit {
                limit: Limit::Dynamic(get_login_with_email_link_ratelimit),
                seconds: 60 * 60,
                ..RateLimit::default()
            }),
    );
    reg.method(MethodSpec::new(
        "frappe.sessions.clear",
        sessions_clear_method,
    ));
}

async fn logout_inner(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
    let user = ctx.user.clone();
    let lm_user = lm.user.clone().unwrap_or_default();
    hooks::run_trigger(ctx, "on_logout", &lm_user).await?;
    // K-M5-70 (sapuan G4-fix-u): D-4 `post_login` Guest sesudah commit `delete_session` diperiksa lebih dulu.
    session_creation_d4_precheck(ctx, GUEST).await?;
    // `frappe.session.sid`: sid mentah, atau nama user setelah `set_user` (token API).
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
    fn spesifikasi_method_web_fr_api_8() {
        let mut reg = Registry::new();
        register_web_methods(&mut reg);
        for path in [
            "frappe.handler.web_logout",
            "frappe.www.login.send_login_link",
        ] {
            let spec = reg.get(path).unwrap();
            assert!(spec.allow_guest, "{path}");
            assert!(spec.methods.allows("POST"), "{path}");
            for m in ["GET", "PUT", "DELETE", "PATCH", "HEAD", "QUERY"] {
                assert!(!spec.methods.allows(m), "{path} {m}");
            }
        }
        let link = reg.get("frappe.www.login.send_login_link").unwrap();
        assert!(link.param("email").is_some() && link.param("redirect_to").is_some());
        // `@whitelist()` tanpa batas method dan tanpa allow_guest.
        let clear = reg.get("frappe.sessions.clear").unwrap();
        assert!(!clear.allow_guest);
        for m in ["GET", "POST", "PUT", "DELETE"] {
            assert!(clear.methods.allows(m), "{m}");
        }
        // Alias nama pendek `globals()` handler menunjuk spec yang sama.
        assert_eq!(
            reg.get("web_logout").unwrap().path,
            "frappe.handler.web_logout"
        );
    }

    /// M5 S8 (FR-AUTH-7): `@rate_limit` (`get_login_with_email_link_ratelimit`, 3600 detik) terpasang; `email` yang
    /// hilang = `TypeError` 500 dari fase 2 binding (sesudah counter, `karat_http::rate_limit::bind_checked`), tipe
    /// salah = `FrappeTypeError` dari fase 1. Badan: `login_with_email_link` mati -> 200 tanpa `message`, hidup -> D-4
    /// (S-AUTH-15, `_send_login_link` M6).
    #[tokio::test]
    async fn send_login_link_rate_limit_dan_badan() {
        let mut reg = Registry::new();
        register_web_methods(&mut reg);
        let spec = reg.get("frappe.www.login.send_login_link").unwrap().clone();
        let rl = spec.rate_limit.unwrap();
        assert_eq!(rl.seconds, 3600);
        assert!(rl.ip_based && !rl.user_based && rl.key.is_none() && rl.methods.is_none());
        let err = spec.bind(&serde_json::Map::new()).err().unwrap();
        assert_eq!(err.exc, ExcType::TypeError);
        assert_eq!(
            err.message,
            "send_login_link() missing 1 required positional argument: 'email'"
        );
        for v in [Json::Null, Json::from(5)] {
            let mut m = serde_json::Map::new();
            m.insert("email".into(), v);
            assert_eq!(
                spec.prepare_call(Vec::new(), &m).err().map(|e| e.exc),
                Some(ExcType::FrappeTypeError)
            );
        }
        let mut ok = serde_json::Map::new();
        ok.insert("email".into(), Json::from("a@example.com"));
        let path = "/api/method/frappe.www.login.send_login_link";
        let Some(mut ctx) = ctx_for(RequestHead::for_test("POST", path, &[])) else {
            return;
        };
        // Limit: bawaan 5 bila System Settings 0.
        let karat_http::registry::Limit::Dynamic(f) = rl.limit else {
            panic!("limit callable")
        };
        assert_eq!(f(&mut ctx).await.unwrap(), 5);
        let res = (spec.handler)(&mut ctx, spec.bind(&ok).unwrap()).await;
        assert_eq!(res.ok(), Some(None), "login_with_email_link mati");
        let mut ss = karat_core::SingleDoc::new("System Settings");
        ss.values
            .insert("login_with_email_link".into(), Some("1".into()));
        ss.values
            .insert("rate_limit_email_link_login".into(), Some("7".into()));
        ctx.system_settings = std::sync::Arc::new(ss);
        assert_eq!(f(&mut ctx).await.unwrap(), 7);
        let err = (spec.handler)(&mut ctx, spec.bind(&ok).unwrap())
            .await
            .err()
            .unwrap();
        assert_eq!(err.exc, ExcType::NotImplementedError);
    }

    fn ctx_for(head: RequestHead) -> Option<Ctx> {
        // Ctx butuh Site dengan pool; pool lazy tidak pernah tersambung dalam uji ini.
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
    async fn request_ip_berurutan() {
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
    async fn clear_cookies_mengosongkan_sid_sesi() {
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
        // init_cookies tidak menulis sid kosong.
        assert!(init_cookies(&mut ctx).is_ok());
        let headers = ctx
            .cookies
            .header_values(time::macros::datetime!(2026-12-07 00:00 UTC));
        assert_eq!(headers.len(), 6);
        assert!(headers.iter().all(|h| h.contains("=; Expires=")));
    }

    #[tokio::test]
    async fn on_error_hanya_authentication_error_dengan_login_manager() {
        let head = RequestHead::for_test("GET", "/", &[]);
        let Some(mut ctx) = ctx_for(head) else { return };
        let auth = FrappeError::new(ExcType::AuthenticationError, "");
        on_error(&mut ctx, &auth);
        assert!(ctx.cookies.is_empty(), "tanpa login_manager: tidak dihapus");
        ctx.ext.insert(LoginManager::default());
        on_error(&mut ctx, &FrappeError::new(ExcType::SessionExpired, ""));
        assert!(ctx.cookies.is_empty(), "kelas lain: tidak dihapus");
        on_error(&mut ctx, &auth);
        assert!(!ctx.cookies.is_empty());
    }

    #[test]
    fn ip_prefiks_teks() {
        let list = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        // `request_ip.startswith(ip)`: prefiks teks, bukan CIDR.
        assert!(ip_allowed("10.0.2.15", &list(&["10.0.2.1"])));
        assert!(ip_allowed("192.168.1.5", &list(&["10.9.9.9", "192.168."])));
        assert!(!ip_allowed("127.0.0.1", &list(&["10.9.9.9", "192.168."])));
        // Entri kosong (mis. koma di akhir) meloloskan semua.
        assert!(ip_allowed("127.0.0.1", &list(&["10.9.9.9", ""])));
    }

    #[tokio::test]
    async fn validate_ip_address_tiga_cabang() {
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
        // Tanpa restrict_ip atau tanpa User: lolos.
        let Some(mut ctx) = ctx_for(RequestHead::for_test("GET", "/api/method/ping", &[])) else {
            return;
        };
        assert!(validate_ip_address(&mut ctx, None).is_ok());
        assert!(validate_ip_address(&mut ctx, Some(&blank)).is_ok());
        // request_ip kosong menjadi 127.0.0.1 (check_request_ip), lalu ditolak dengan pesan berisi IP.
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
        // Jalur realtime dilewati.
        let Some(mut rt) = ctx_for(RequestHead::for_test(
            "GET",
            "/api/method/frappe.realtime.get_user_info",
            &[],
        )) else {
            return;
        };
        assert!(validate_ip_address(&mut rt, Some(&info)).is_ok());
        // Bypass User hanya berlaku bila 2FA aktif dan bypass sistem mati.
        info.bypass_restrict_ip_check_if_2fa_enabled = true;
        let Some(mut c2) = ctx_for(RequestHead::for_test("GET", "/", &[])) else {
            return;
        };
        assert!(validate_ip_address(&mut c2, Some(&info)).is_err());
    }

    /// `frappe.clear_cache(user=u)`: field `u` di hash `user_cache_keys`, kunci `user:u*`, dan defaults; field user
    /// lain tetap.
    #[tokio::test]
    async fn clear_user_cache_hanya_kunci_user() {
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
