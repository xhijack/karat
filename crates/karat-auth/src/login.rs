//! `auth.py:HTTPRequest` dan `LoginManager` (FR-AUTH-1): login, resume sesi, cookie, logout.
//!
//! Urutan per request (`HTTPRequest.__init__`): `set_request_ip`, `CookieManager()` (kosong, sudah ada di
//! `Ctx`), `LoginManager()` (login bila path persis `/api/method/login` atau `form_dict.cmd == "login"`,
//! selain itu resume), `set_lang`, `validate_csrf_token`, `init_cookies`. Login terjadi sebelum CSRF dan CSRF
//! diperiksa terhadap sesi baru, jadi request login tidak pernah gagal CSRF.

use crate::session::{self, Session};
use crate::user::{self, Password, UserInfo};
use crate::{csrf, home, lang};
use karat_core::cookies::SetCookie;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, GUEST};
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
    // make_session(resume=True)
    let s = session::resume(ctx).await?;
    let info = user::get_user_info(ctx, &s.user).await?;
    validate_ip_address(ctx, info.as_ref())?;
    if s.sid != session::GUEST_SID {
        ctx.lang = session::user_lang(ctx, info.as_ref());
    }
    lm.user = Some(s.user.clone());
    install_session(ctx, s, None);
    clear_active_sessions(ctx)?;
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
    // STUB S-AUTH-02: hook `before_login` tidak dijalankan (frappe dan karat_fixtures tidak punya).
    if ctx.system_settings.truthy("disable_user_pass_login") {
        return Err(ctx.throw(
            ExcType::AuthenticationError,
            "Login with username and password is not allowed.",
        ));
    }
    // get_cached_user_pass(): hanya untuk 2FA (`tmp_id` di Redis), M1 selalu (None, None).
    let user = authenticate(ctx).await?;
    lm.user = Some(user.clone());
    // frappe.clear_cache(user=...): cache user Redis; M1 tidak punya cache user.
    if ctx.system_settings.truthy("enable_two_factor_auth") {
        // STUB S-AUTH-04: 2FA (should_run_2fa, OTP) belum di-port; fail-closed.
        return Err(ctx.not_implemented("login dengan two factor auth"));
    }
    if user != GUEST
        && user != "Administrator"
        && ctx.system_settings.get_int("force_user_to_reset_password") != 0
    {
        // STUB S-AUTH-04: force_user_to_reset_password belum di-port; fail-closed.
        return Err(ctx.not_implemented("login dengan force_user_to_reset_password"));
    }
    ctx.form_dict.shift_remove("pwd");
    post_login(ctx, lm).await
}

/// `LoginManager.authenticate` (tanpa `user`/`pwd` argumen): dari `form_dict.usr` dan `form_dict.pwd`.
async fn authenticate(ctx: &mut Ctx) -> FrappeResult<String> {
    let usr = ctx.form_dict.get("usr").cloned().unwrap_or(Json::Null);
    let pwd = ctx.form_dict.get("pwd").cloned().unwrap_or(Json::Null);
    if !(karat_core::pystr::truthy(&usr) && karat_core::pystr::truthy(&pwd)) {
        return Err(fail(ctx, "Incomplete login details").await);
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
        return Err(fail(ctx, "Password size exceeded the maximum allowed size").await);
    }
    let Json::String(usr) = usr else {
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
    // STUB S-AUTH-03: LoginAttemptTracker (per IP dan per user) tidak dihitung dan tidak pernah mengunci.
    match user::find_by_credentials(ctx, &usr, password).await? {
        None => Err(fail(ctx, "Invalid login credentials").await),
        Some(c) if !c.is_authenticated => Err(fail(ctx, "Invalid login credentials").await),
        Some(c) if !(c.name == "Administrator" || c.enabled) => {
            Err(fail(ctx, "User disabled or missing").await)
        }
        Some(c) => Ok(c.name),
    }
}

/// `LoginManager.fail`: `response.message`, log autentikasi gagal, commit, `raise AuthenticationError`
/// (tanpa `_server_messages`).
async fn fail(ctx: &mut Ctx, message: &str) -> FrappeError {
    ctx.set_response("message", Json::String(message.to_owned()));
    // STUB S-AUTH-01: add_authentication_log(..., status="Failed") (Activity Log) belum ditulis.
    if let Err(e) = ctx.db.commit_and_chain().await {
        return e.into();
    }
    FrappeError::new(ExcType::AuthenticationError, "")
}

/// `LoginManager.post_login` (juga untuk `login_as_guest`).
async fn post_login(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
    let user = lm.user.clone().unwrap_or_default();
    // STUB S-AUTH-02: hook `on_login` (`note._get_unseen_notes`, hanya baca) tidak dijalankan.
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
    make_session(ctx, lm, &info).await?;
    // setup_boot_cache(): cache Redis jumlah baris tabel dan domain; tidak ada padanan M1.
    set_user_info(ctx, lm, false).await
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
        // STUB S-AUTH-09: run_notifications("before_change"/"on_update") untuk User.
        return Err(ctx.not_implemented("Notification untuk DocType User saat login"));
    }
    Ok(())
}

/// `validate_ip_address(user)`: hanya bila User punya `restrict_ip`.
fn validate_ip_address(ctx: &mut Ctx, info: Option<&UserInfo>) -> FrappeResult<()> {
    if ctx.request.path.starts_with("/api/method/frappe.realtime.") {
        return Ok(());
    }
    if info.and_then(UserInfo::restricted_ip_list).is_some() {
        // STUB S-AUTH-04: restrict_ip (dan bypass 2FA-nya) belum di-port; fail-closed.
        return Err(ctx.not_implemented("restrict_ip"));
    }
    Ok(())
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
/// `start()`; lalu `clear_active_sessions`.
async fn make_session(ctx: &mut Ctx, lm: &mut LoginManager, info: &UserInfo) -> FrappeResult<()> {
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
    let s = session::start(ctx, &user, lm.user_type.as_deref(), lm.full_name.as_deref()).await?;
    lm.user = Some(s.user.clone());
    install_session(ctx, s, lm.user_type.clone());
    clear_active_sessions(ctx)?;
    // STUB S-AUTH-02: hook `on_session_creation` (login_feed Activity Log, notify admin, prefilled setup)
    // tidak dijalankan.
    Ok(())
}

/// `LoginManager.clear_active_sessions`: hanya bila `deny_multiple_sessions` (config site atau System
/// Settings).
fn clear_active_sessions(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.is_guest() {
        return Ok(());
    }
    if ctx.site.config.int("deny_multiple_sessions").unwrap_or(0) != 0
        || ctx.system_settings.get_int("deny_multiple_sessions") != 0
    {
        // STUB S-AUTH-04: clear_sessions(keep_current=True) belum di-port; fail-closed.
        return Err(ctx.not_implemented("deny_multiple_sessions"));
    }
    Ok(())
}

/// `LoginManager.set_user_info(resume)`: cookie sesi dan, bila bukan resume, body `message`, `home_page`,
/// `full_name`.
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
    // STUB S-AUTH-06: `redirect_to` dari cache `redirect_after_login` (hanya alur OAuth) tidak pernah dikirim.
    let user = lm.user.clone().unwrap_or_default();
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

async fn logout_inner(ctx: &mut Ctx, lm: &mut LoginManager) -> FrappeResult<()> {
    clear_session_defaults(ctx).await?;
    let sid = ctx
        .ext
        .get::<Session>()
        .map(|s| s.local_sid.clone())
        .unwrap_or_default();
    session::delete_session(ctx, &sid, "User Manually Logged Out").await?;
    clear_cookies(ctx);
    // login_as_guest() -> login_as("Guest") -> post_login().
    lm.user = Some(GUEST.to_owned());
    post_login(ctx, lm).await
}

/// Hook `on_logout`: `session_default_settings.clear_session_defaults`. Fixture tidak punya baris Session
/// Default; bila ada, D-4.
async fn clear_session_defaults(ctx: &mut Ctx) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select count(*) as n from `tabSession Default` where `parent` = 'Session Default Settings'",
        &[],
    )
    .await?;
    let n = rows
        .first()
        .and_then(|r| r.get("n"))
        .and_then(karat_core::Value::as_i64)
        .unwrap_or(0);
    if n > 0 {
        // STUB S-AUTH-02: clear_user_default per Session Default belum di-port.
        return Err(ctx.not_implemented("clear_session_defaults saat logout"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::RequestHead;

    fn ctx_for(head: RequestHead) -> Option<Ctx> {
        // Ctx butuh Site dengan pool; pool lazy tidak pernah tersambung dalam uji ini.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = std::sync::Arc::new(karat_core::Site {
            name: "test.localhost".into(),
            config: karat_core::SiteConfig::default(),
            pool,
            ext: karat_core::Extensions::default(),
        });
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
}
