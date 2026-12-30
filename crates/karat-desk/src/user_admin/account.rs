//! Account and password endpoints of the modules `frappe/core/doctype/user/user.py` and
//! `frappe/core/doctype/session_default_settings/session_default_settings.py` (M5 S18, FR-DESK-9, FR-AUTH-6/7,
//! K-G2-8; docs/m5/users.md 2.1 F and G, docs/m5/auth.md 2.5 and 7.4): called by the My Settings dialog
//! (`user_settings_dialog.js`), the Change Password dialog (`frappe.ui.show_change_password_dialog`), the User form
//! (Generate Keys, Reset Password, Sign Out per session), and the toolbar (theme, Session Defaults).
//!
//! | Method | Upstream |
//! | --- | --- |
//! | `change_password` | `user.py:change_password` 1445-1451 (`check_permission("write")`, saves the User) |
//! | `update_password` | `user.py:update_password` 1128-1182 (`key` and `old_password` branches, `login_as`) |
//! | `verify_password` | `user.py:verify_password` 1316-1318 (`LoginManager.check_password`) |
//! | `generate_keys` | `user.py:generate_keys` 1700-1717 (`only_for("System Manager")`) |
//! | `reset_password` | `user.py:reset_password` 1415-1442 (`@rate_limit` `get_password_reset_limit`/hour; job, DEV-71) |
//! | `set_first_password` | `user.py:set_first_password` 1391-1412 (`@rate_limit` 5/minute) |
//! | `clear_session` | `user.py:clear_session` 1773-1788 (`@rate_limit` 10/hour for POST) |
//! | `switch_theme` | `user.py:switch_theme` 1720-1723 |
//! | `set_session_default_values` | `session_default_settings.py:set_session_default_values` 45-53 |
//! | `sign_up` | `user.py:sign_up` 1321-1366 (DEV-96) |

use karat_auth::user::Password;
use karat_core::messages::MsgPrint;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::{DocState, lifecycle, pyval};
use karat_http::registry::{JobSpec, Limit, RateLimit};
use karat_http::response::{WebPageOpts, respond_as_web_page};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};

/// The path prefix of the `user.py` module's methods.
const USER_PY: &str = "frappe.core.doctype.user.user";

/// `frappe.auth.MAX_PASSWORD_SIZE`.
pub const MAX_PASSWORD_SIZE: usize = 512;

/// The generic message of `reset_password`.
pub const RESET_PASSWORD_MSG: &str = "If this email is registered with us, we have sent password reset instructions \
                                      to it. Please check your inbox.";

/// `frappe.get_doc("User", user)` as `DocState`; missing -> `DoesNotExistError` 404.
async fn get_user_doc(ctx: &mut Ctx, user: &str) -> FrappeResult<DocState> {
    let Some(loaded) = karat_doc::load::get_doc(ctx, "User", user, false).await? else {
        return Err(karat_doc::load::not_found(ctx, "User", user));
    };
    Ok(DocState::from_loaded(loaded.doc, loaded.metas))
}

/// `@frappe.whitelist(methods=["POST"]) change_password(user: str, new_password: str, logout_all_sessions: int =
/// 1)`: `frappe.get_doc("User", user)`, `check_permission("write")` (a limited user passes through the write
/// DocShare on themselves from `share_with_self`), `new_password` and `logout_all_sessions` are filled, then a full
/// `save()` of the User controller (`validate` moves the password to `__new_password`, `on_update` ->
/// `send_password_notification` -> `_update_password` and `clear_sessions(keep_current=True, force=True)` if
/// `logout_all_sessions`).
fn change_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = args.str("user").unwrap_or_default().to_owned();
        let new_password = args.get("new_password").cloned().unwrap_or(Json::Null);
        let logout_all_sessions = args.int("logout_all_sessions").unwrap_or(1);
        let mut st = get_user_doc(ctx, &user).await?;
        lifecycle::check_permission(ctx, &st, "write").await?;
        st.doc.set("new_password", pyval::from_json(&new_password));
        st.doc
            .set("logout_all_sessions", Value::Int(logout_all_sessions));
        lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

/// `LoginManager.check_password(user, pwd)` (`auth.py` 322-328) on `utils/password.py:check_password(user, pwd,
/// delete_tracker_cache=True)`: match -> `delete_login_failed_cache(user)` (the name from `__Auth`); no match ->
/// `LoginManager.fail("Incorrect password", user=user)`: `response.message`, Activity Log `Failed`, commit, then
/// `AuthenticationError` 401 without `_server_messages`.
pub async fn login_manager_check_password(
    ctx: &mut Ctx,
    user: &str,
    pwd: &Json,
) -> FrappeResult<()> {
    let pwd = match pwd {
        Json::String(s) => Password::Text(s),
        other => Password::Other(karat_db::query::py::type_name(other)),
    };
    if karat_auth::user::check_password(ctx, user, pwd).await? {
        let name = auth_name(ctx, user).await?;
        karat_auth::tracker::delete_login_failed_cache(ctx, &name).await?;
        return Ok(());
    }
    let message = "Incorrect password";
    ctx.set_response("message", Json::String(message.to_owned()));
    let log_user = if user.is_empty() {
        karat_auth::feed::failed_login_user(None).to_owned()
    } else {
        user.to_owned()
    };
    karat_auth::feed::add_authentication_log(ctx, message, &log_user, "Login", "Failed").await?;
    ctx.db.commit_and_chain().await?;
    Err(FrappeError::new(ExcType::AuthenticationError, ""))
}

/// `result[0].name` of `check_password` (letter case as stored in `__Auth`).
async fn auth_name(ctx: &mut Ctx, user: &str) -> FrappeResult<String> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `__Auth` where `doctype` = 'User' and `name` = ? and `fieldname` = 'password' \
         and `encrypted` = 0 limit 1",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| user.to_owned()))
}

/// `@frappe.whitelist(methods=["POST"]) verify_password(password: str)`:
/// `frappe.local.login_manager.check_password(frappe.session.user, password)`.
fn verify_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = ctx.user.clone();
        let password = args.get("password").cloned().unwrap_or(Json::Null);
        login_manager_check_password(ctx, &user, &password).await?;
        Ok(None)
    })
}

/// `@frappe.whitelist(methods=["POST"]) generate_keys(user: str)`: `only_for("System Manager")`, `api_secret =
/// frappe.generate_hash(length=15)`, a new `api_key` if it is empty, `save()`, then `{"api_key", "api_secret"}`.
fn generate_keys<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let user = args.str("user").unwrap_or_default().to_owned();
        let mut st = get_user_doc(ctx, &user).await?;
        let api_secret = karat_core::random::generate_hash(15).map_err(FrappeError::internal)?;
        if !st.doc.get("api_key").is_some_and(pyval::truthy) {
            let api_key = karat_core::random::generate_hash(15).map_err(FrappeError::internal)?;
            st.doc.set("api_key", Value::Str(api_key));
        }
        st.doc.set("api_secret", Value::Str(api_secret.clone()));
        lifecycle::save(ctx, &mut st).await?;
        let api_key = st.doc.get("api_key").map_or(Json::Null, Value::to_json);
        Ok(Some(
            json!({ "api_key": api_key, "api_secret": api_secret }),
        ))
    })
}

/// `utils/password.py:get_password_reset_limit()`: `"System Manager" in frappe.get_roles()` -> 1000, otherwise
/// `get_system_settings("password_reset_limit") or 3`.
fn get_password_reset_limit<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<u64>> {
    Box::pin(async move {
        let user = ctx.user.clone();
        let roles = karat_perm::roles::get_roles(ctx, &user).await?;
        if roles.iter().any(|r| r == "System Manager") {
            return Ok(1000);
        }
        let n = ctx.system_settings.get_int("password_reset_limit");
        Ok(if n == 0 {
            3
        } else {
            u64::try_from(n).unwrap_or(0)
        })
    })
}

/// The S-DOC-08 guards that the job [`reset_password_job`] can meet (`db_set` on User, insert of Email Queue and
/// Error Log), checked before the enqueue without looking at the target user (G4B-1, K-M5-69, K-M5-70), so that the
/// answer is the same for every input.
async fn reset_password_precheck(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_doc::user::mail::precheck(ctx).await?;
    let user_meta = karat_meta::get_meta(ctx, "User")
        .await
        .map_err(FrappeError::from)?;
    karat_doc::dispatch::precheck_db_set(ctx, &user_meta).await?;
    if !ctx.flags.read_only {
        let error_log = karat_meta::get_meta(ctx, karat_doc::error_log::DOCTYPE)
            .await
            .map_err(FrappeError::from)?;
        karat_doc::guard::precheck_save(
            ctx,
            &error_log,
            karat_doc::controller::Use::InternalInsert,
        )
        .await?;
    }
    Ok(())
}

/// `@frappe.whitelist(allow_guest=True, methods=["POST"]) @rate_limit(limit=get_password_reset_limit,
/// seconds=3600) reset_password(user: str)`: the handler answers the generic msgprint and enqueues one
/// job; the User lookup, the reset key, and the email are done by [`reset_password_job`] (DEV-71).
fn reset_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = args.str("user").unwrap_or_default();
        reset_password_precheck(ctx).await?;
        // A User name is at most 140 characters; longer input does not need to be stored in the queue.
        if user.chars().count() <= 140 {
            karat_auth::login::enqueue_password_reset(ctx, user, false).await?;
        }
        ctx.msgprint(MsgPrint::new(RESET_PASSWORD_MSG).title("Password Reset"))?;
        Ok(None)
    })
}

/// The body of upstream's `reset_password` and of `_reset_password(send_email=True, password_expired=True)` at
/// login: an active User other than Administrator gets a reset key and its email. Its errors are written to the
/// Error Log as upstream; a User that does not exist leaves nothing behind.
fn reset_password_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let user = kwargs
            .get("user")
            .and_then(Json::as_str)
            .unwrap_or_default();
        let expired = kwargs.get("password_expired").and_then(Json::as_bool);
        if let Some(lang) = kwargs.get("lang").and_then(Json::as_str) {
            ctx.lang = lang.to_owned();
        }
        let Err(e) = send_password_reset(ctx, user, expired.unwrap_or(false)).await else {
            return Ok(None);
        };
        // The render process is busy or was stopped: the whole job is repeated (K-M6-101).
        if e.uncaught || e.exc == ExcType::ServiceUnavailableError {
            return Err(e);
        }
        ctx.clear_messages();
        if !e.exc.is_a(ExcType::DoesNotExistError) {
            let title = if e.exc.is_a(ExcType::OutgoingEmailError) {
                "Password reset email could not be sent"
            } else {
                "Password reset failed unexpectedly"
            };
            karat_doc::error_log::log_error(ctx, title, &e).await?;
        }
        Ok(None)
    })
}

async fn send_password_reset(ctx: &mut Ctx, user: &str, expired: bool) -> FrappeResult<()> {
    let mut st = get_user_doc(ctx, user).await?;
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    if name == "Administrator" || !st.doc.get("enabled").is_some_and(pyval::truthy) {
        return Ok(());
    }
    karat_doc::user::mail::send_password_reset(ctx, &mut st, expired).await
}

/// `user.py:needs_password_setup(user)` (1374-1388): a standard user or one that already has a password
/// (`has_password`) -> False; `disable_user_pass_login` -> False; LDAP enabled -> False; otherwise True if there is
/// no User Social Login other than `frappe` with a filled `userid`.
async fn needs_password_setup(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    if karat_auth::login::STANDARD_USERS.contains(&user) {
        return Ok(false);
    }
    let has_password = !karat_db::sql(
        &mut ctx.db,
        "select `name` from `__Auth` where `doctype` = 'User' and `name` = ? and `fieldname` = 'password' \
         and `encrypted` = 0 limit 1",
        &[Value::from(user)],
    )
    .await?
    .is_empty();
    if has_password || ctx.system_settings.truthy("disable_user_pass_login") {
        return Ok(false);
    }
    // `frappe.db.get_single_value("LDAP Settings", "enabled")` (the Check value is cast, G2E-1).
    let ldap = karat_db::sql(
        &mut ctx.db,
        "select `value` from `tabSingles` where `doctype` = 'LDAP Settings' and `field` = 'enabled'",
        &[],
    )
    .await?;
    let ldap_enabled = ldap
        .first()
        .and_then(|r| r.get("value"))
        .is_some_and(|v| karat_doc::num::cint(v) != 0);
    if ldap_enabled {
        return Ok(false);
    }
    let social = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabUser Social Login` where `parenttype` = 'User' and `parent` = ? \
         and `provider` != 'frappe' and (`userid` is not null and `userid` != '') limit 1",
        &[Value::from(user)],
    )
    .await?;
    Ok(social.is_empty())
}

/// `@frappe.whitelist(methods=["POST"]) @rate_limit(limit=5, seconds=60) set_first_password(new_password: str)`
/// (1391-1412): `Authorization` header -> PermissionError; empty/whitespace -> "Enter a password."; more than
/// `MAX_PASSWORD_SIZE` -> size error; already has a password -> PermissionError; the zxcvbn policy with User data;
/// `_update_password`, then `frappe.db.set_value("User", ..., {"last_password_reset_date": today(),
/// "reset_password_key": ""})`.
fn set_first_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let new_password = args.str("new_password").unwrap_or_default().to_owned();
        if ctx.request.header("authorization").is_some() {
            return Err(ctx.throw(
                ExcType::PermissionError,
                "Set your first password from a signed-in browser.",
            ));
        }
        if karat_core::pystr::py_strip(&new_password).is_empty() {
            return Err(ctx.throw_with(
                MsgPrint::new("Enter a password.")
                    .title("Invalid Password")
                    .raise(ExcType::ValidationError),
            ));
        }
        if new_password.chars().count() > MAX_PASSWORD_SIZE {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "New Password size exceeded the maximum allowed size.",
            ));
        }
        let user = ctx.user.clone();
        if !needs_password_setup(ctx, &user).await? {
            return Err(ctx.throw(
                ExcType::PermissionError,
                "You already have a password. Change it from your settings.",
            ));
        }
        let st = get_user_doc(ctx, &user).await?;
        let user_data: Vec<Json> = [
            "first_name",
            "middle_name",
            "last_name",
            "email",
            "birth_date",
        ]
        .iter()
        .map(|f| st.doc.get(f).map_or(Json::Null, Value::to_json))
        .collect();
        let feedback = karat_auth::password_policy::test_password_strength(
            ctx,
            &new_password,
            Some(&user_data),
        )
        .await?;
        // `if feedback and not feedback.get("feedback", {}).get("password_policy_validation_passed", False)`.
        if karat_db::query::py::truthy(&feedback)
            && !feedback
                .get("feedback")
                .and_then(|f| f.get("password_policy_validation_passed"))
                .is_some_and(karat_db::query::py::truthy)
        {
            return Err(karat_auth::password_policy::handle_password_test_fail(
                ctx, &feedback,
            ));
        }
        let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
        karat_auth::password::update_password(ctx, &name, &new_password, false).await?;
        let today = karat_core::value::py_str_date(&ctx.now()?.date());
        set_user_values(
            ctx,
            &name,
            &[
                ("last_password_reset_date".to_owned(), Value::Str(today)),
                ("reset_password_key".to_owned(), Value::from("")),
            ],
        )
        .await?;
        Ok(None)
    })
}

/// `@frappe.whitelist(allow_guest=True, methods=["POST"]) update_password(new_password: str, logout_all_sessions:
/// int = 0, key: str | None = None, old_password: str | None = None)` (1128-1182): the `MAX_PASSWORD_SIZE` limit,
/// the zxcvbn policy on the session User's data (`test_password_strength(new_password)`), the user from
/// [`get_user_for_update_password`] (a message -> 410 with the message as `message`), `_update_password`
/// (`logout_all_sessions` or System Settings `logout_on_password_reset`), `reset_user_data` (saves the User with
/// `ignore_permissions`, with `reset_password_key` and `redirect_url` emptied), two `frappe.db.set_value`
/// (`last_password_reset_date`, `reset_password_key`), `redirect_after_login`, `login_manager.login_as(user)`, then
/// the Desk path (System User) or `redirect_url`/`get_default_path()`/`get_home_page()`.
fn update_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let new_password = args.str("new_password").unwrap_or_default().to_owned();
        let logout_all_sessions = args.int("logout_all_sessions").unwrap_or(0);
        let key = args.str("key").unwrap_or_default().to_owned();
        let old_password = args.get("old_password").cloned().unwrap_or(Json::Null);
        if new_password.chars().count() > MAX_PASSWORD_SIZE {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Password size exceeded the maximum allowed size.",
            ));
        }
        let result =
            karat_auth::password_policy::test_password_strength(ctx, &new_password, None).await?;
        // `result.get("feedback", None)`: an empty password with the policy enabled -> `None.get` (AttributeError).
        let Json::Object(result) = result else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'NoneType' object has no attribute 'get'",
            ));
        };
        if let Some(feedback) = result
            .get("feedback")
            .filter(|f| karat_db::query::py::truthy(f))
            && !feedback
                .get("password_policy_validation_passed")
                .is_some_and(karat_db::query::py::truthy)
        {
            return Err(karat_auth::password_policy::handle_password_test_fail(
                ctx, feedback,
            ));
        }
        let user = match get_user_for_update_password(ctx, &key, &old_password).await? {
            UpdatePasswordUser::Message(message) => {
                ctx.http_status_code = Some(410);
                return Ok(Some(Json::String(message.to_owned())));
            }
            UpdatePasswordUser::User(user) => user,
            // `res["user"]` on a `frappe._dict` without the key `user`.
            UpdatePasswordUser::Missing => {
                return Err(FrappeError::new(ExcType::KeyError, "'user'"));
            }
        };
        let logout = if logout_all_sessions != 0 {
            logout_all_sessions
        } else {
            ctx.system_settings.get_int("logout_on_password_reset")
        };
        // `if key and should_run_2fa(user)` is computed first (read only; the writes in between do not change
        // System Settings or the user's roles), so that the `login_as` precheck only applies if `login_as` runs.
        let run_2fa = !key.is_empty() && should_run_2fa(ctx, &user).await?;
        update_password_d4_precheck(ctx, &user, !run_2fa).await?;
        karat_auth::password::update_password(ctx, &user, &new_password, logout != 0).await?;
        let (user_type, redirect_url) = reset_user_data(ctx, &user).await?;
        // `user_doc.validate_reset_password()`: `pass` in the User class.
        let today = karat_core::value::py_str_date(&ctx.now()?.date());
        set_user_values(
            ctx,
            &user,
            &[("last_password_reset_date".to_owned(), Value::Str(today))],
        )
        .await?;
        set_user_values(
            ctx,
            &user,
            &[("reset_password_key".to_owned(), Value::from(""))],
        )
        .await?;
        // `if key and should_run_2fa(user): return "/login"` (without `login_as`; the next login goes through the 2FA
        // flow of `login.rs`, which is D-4 S-AUTH-11).
        if run_2fa {
            return Ok(Some(Json::String("/login".into())));
        }
        let mut redirect_url = redirect_url;
        let cache = ctx.site.cache.clone();
        if let Some(redirect_to) = cache
            .hget::<Json>("redirect_after_login", &user)
            .await?
            .filter(karat_db::query::py::truthy)
        {
            redirect_url = redirect_to;
            cache.hdel("redirect_after_login", &[&user]).await?;
        }
        karat_auth::login::login_as(ctx, &user, None, None).await?;
        let default_path = karat_auth::apps::get_default_path(ctx)
            .await?
            .filter(|p| !p.is_empty())
            .map(Json::String);
        if user_type.as_deref() == Some("System User") {
            return Ok(Some(
                default_path.unwrap_or_else(|| Json::String("/desk".into())),
            ));
        }
        if karat_db::query::py::truthy(&redirect_url) {
            return Ok(Some(redirect_url));
        }
        if let Some(p) = default_path {
            return Ok(Some(p));
        }
        let home = karat_auth::home::get_home_page(ctx).await?;
        Ok(Some(Json::String(home)))
    })
}

/// G4B-2 (a) (K-M5-69), K-M5-63 b, K-M5-70: a D-4 in the `update_password` endpoint that falls after a commit in
/// the middle (`_update_password` -> `clear_sessions(force=True)` commits per session, then `login_as` ->
/// `Session.start` commits the new session) is checked before the `__Auth` write and the first commit, so that a
/// 501 does not follow a password that has already changed, deleted sessions, a reset key left behind (and usable
/// again), or an orphan session. Order: a non-standard User Type in `set_system_user` (G3-fix-u), the guard of the
/// `reset_user_data` User save (`guard::precheck_save`, all `GUARD_SQL` sources and Server Script), the side writes
/// of that save (Notification Settings, DocShare, Comment "Shared", Version;
/// `karat_doc::user::side_writes::precheck`, K-M5-84 VP-1), the insert guard of Activity Log (`logout_feed` in
/// `clear_sessions`, `login_feed` in `on_session_creation`), then the D-4 of `login_as` (the hooks
/// `on_login`/`on_session_creation`, Notification on User at login S-AUTH-09, `get_apps`/`get_home_page` S-AUTH-14;
/// `karat_auth::login::login_as_d4_precheck`) if `login_as` will run.
async fn update_password_d4_precheck(
    ctx: &mut Ctx,
    user: &str,
    login_as: bool,
) -> FrappeResult<()> {
    use karat_doc::controller::Use;
    karat_doc::user::validate::user_type_d4_precheck(ctx, user).await?;
    let user_meta = karat_meta::get_meta(ctx, "User")
        .await
        .map_err(FrappeError::from)?;
    karat_doc::guard::precheck_save(ctx, &user_meta, Use::Save).await?;
    // K-M5-84 (VP-1): the side writes of the `reset_user_data` User save (Notification Settings `toggle_notifications`
    // if its `enabled` differs from the stored `cint(User.enabled)`, DocShare `share_with_self` with its Comment
    // "Shared" if the self-share does not exist yet, Version if User has `track_changes`). `reset_user_data` only
    // empties `reset_password_key` and `redirect_url`, so there is no File (`attach_files_to_document`).
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `enabled` FROM `tabUser` WHERE `name` = ? LIMIT 1",
        &[Value::from(user)],
    )
    .await?;
    let enabled = rows
        .first()
        .and_then(|r| r.get("enabled"))
        .map_or(0, karat_doc::num::cint);
    karat_doc::user::side_writes::precheck(
        ctx,
        karat_doc::user::side_writes::SideWrites {
            user,
            enabled,
            update: true,
            attach_files: false,
            extract_images: false,
        },
    )
    .await?;
    let activity_log = karat_meta::get_meta(ctx, "Activity Log")
        .await
        .map_err(FrappeError::from)?;
    karat_doc::guard::precheck_save(ctx, &activity_log, Use::InternalInsert).await?;
    if login_as {
        karat_auth::login::login_as_d4_precheck(ctx, user).await?;
    }
    Ok(())
}

/// The result of `_get_user_for_update_password` (a `frappe._dict` with `user` and/or `message`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum UpdatePasswordUser {
    User(String),
    Message(&'static str),
    /// Without `key` and without `old_password`: an empty `_dict`.
    Missing,
}

/// `user.py:_get_user_for_update_password(key, old_password)` (1254-1280): `key` -> the User whose
/// `reset_password_key` = `sha256_hash(key)` (missing -> "used before or is invalid"; found but more than System
/// Settings `reset_password_link_expiry_duration` seconds after `last_reset_password_key_generated_on` ->
/// "expired"); `elif old_password` -> `LoginManager.check_password(frappe.session.user, old_password)` (wrong ->
/// 401, Activity Log `Failed` is committed), then the session user.
async fn get_user_for_update_password(
    ctx: &mut Ctx,
    key: &str,
    old_password: &Json,
) -> FrappeResult<UpdatePasswordUser> {
    if !key.is_empty() {
        let hashed = sha256_hex(key);
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `name`, `last_reset_password_key_generated_on` from `tabUser` where `reset_password_key` = ? \
             limit 1",
            &[Value::Str(hashed)],
        )
        .await?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(UpdatePasswordUser::Message(
                "The reset password link has either been used before or is invalid",
            ));
        };
        let user = row.get("name").map(pyval::cstr).unwrap_or_default();
        let expiry = ctx
            .system_settings
            .get_int("reset_password_link_expiry_duration");
        if expiry != 0 {
            let generated = match row.get("last_reset_password_key_generated_on") {
                Some(Value::Datetime(dt)) => *dt,
                _ => {
                    return Err(FrappeError::new(
                        ExcType::TypeError,
                        "unsupported operand type(s) for +: 'NoneType' and 'datetime.timedelta'",
                    ));
                }
            };
            if ctx.now()? > generated + time::Duration::seconds(expiry) {
                return Ok(UpdatePasswordUser::Message(
                    "The reset password link has been expired",
                ));
            }
        }
        return Ok(UpdatePasswordUser::User(user));
    }
    if karat_db::query::py::truthy(old_password) {
        let user = ctx.user.clone();
        login_manager_check_password(ctx, &user, old_password).await?;
        return Ok(UpdatePasswordUser::User(user));
    }
    Ok(UpdatePasswordUser::Missing)
}

/// `frappe/twofactor.py:should_run_2fa(user)` = `two_factor_is_enabled(user)` (45-68): System Settings
/// `enable_two_factor_auth`; `bypass_2fa_for_retricted_ip_users` with a `request_ip` that starts with one of the
/// user's `restrict_ip` turns it off; then `two_factor_is_enabled_for_` (110-125): there is a Role with
/// `two_factor_auth` among the user's roles plus `All`. A copy of the private predicate
/// `karat_auth::login::should_run_2fa` (login.rs is not an S18 path; handoff-s18 asks to make that function public
/// and then delete this copy).
async fn should_run_2fa(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let mut enabled = ctx.system_settings.truthy("enable_two_factor_auth");
    if enabled
        && ctx
            .system_settings
            .truthy("bypass_2fa_for_retricted_ip_users")
        && !user.is_empty()
    {
        let info = karat_auth::user::get_user_info(ctx, user).await?;
        if let (Some(list), Some(ip)) = (
            info.as_ref()
                .and_then(karat_auth::user::UserInfo::restricted_ip_list),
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

/// `frappe.utils.sha256_hash`: hex sha256 UTF-8.
fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// `user.py:reset_user_data(user)` (1306-1313): `frappe.get_doc("User", user)`, keep the old `redirect_url`,
/// empty `reset_password_key` and `redirect_url`, `save(ignore_permissions=True)`. Returns `user_type`
/// and the old `redirect_url`.
async fn reset_user_data(ctx: &mut Ctx, user: &str) -> FrappeResult<(Option<String>, Json)> {
    let mut st = get_user_doc(ctx, user).await?;
    let redirect_url = st
        .doc
        .get("redirect_url")
        .map_or(Json::Null, Value::to_json);
    st.doc.set("reset_password_key", Value::from(""));
    st.doc.set("redirect_url", Value::from(""));
    st.flags.ignore_permissions = true;
    lifecycle::save(ctx, &mut st).await?;
    let user_type = st.doc.get("user_type").map(pyval::cstr);
    Ok((user_type, redirect_url))
}

/// `frappe.db.set_value("User", user, values)` (`update_modified=True`), then `clear_document_cache("User", user)`
/// (the User info cache B7).
async fn set_user_values(
    ctx: &mut Ctx,
    user: &str,
    values: &[(String, Value)],
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let dn = Json::String(user.to_owned());
    let opts = karat_db::query::dbutil::SetOpts::default();
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        karat_db::query::dbutil::set_value(
            &mut env,
            &site,
            "User",
            Some(&dn),
            values,
            &opts,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    res.map_err(FrappeError::from)?;
    karat_auth::user::clear_user_info_cache(&ctx.site.cache, Some(user)).await;
    Ok(())
}

/// `@frappe.whitelist() @rate_limit(limit=10, seconds=3600, methods="POST") clear_session(sid_hash: str)`: a
/// session `sid_hash` of the session user -> `delete_session(sid_hash=..., reason="Force Logged out by the user",
/// user=frappe.session.user)` (Activity Log, delete, commit), then `frappe.toast(_("Successfully signed
/// out"))`; a session of someone else or a missing one -> no effect (`{}`).
fn clear_session<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let sid_hash = args.str("sid_hash").unwrap_or_default().to_owned();
        let user = ctx.user.clone();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `sid` FROM `tabSessions` WHERE `user` = ? AND `sid` = ?",
            &[Value::from(user.as_str()), Value::from(sid_hash.as_str())],
        )
        .await?;
        let owned = rows.first().and_then(|r| match r.get("sid") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        });
        if let Some(sid) = owned {
            karat_auth::session::delete_session_hash(
                ctx,
                &sid,
                Some(&user),
                "Force Logged out by the user",
            )
            .await?;
            ctx.msgprint(MsgPrint::new("Successfully signed out").alert())?;
        }
        Ok(None)
    })
}

/// `@frappe.whitelist() switch_theme(theme: str)`: theme `Dark`/`Light`/`Automatic` ->
/// `frappe.db.set_value("User", frappe.session.user, "desk_theme", theme)`; otherwise no effect.
fn switch_theme<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let theme = args.str("theme").unwrap_or_default().to_owned();
        if ["Dark", "Light", "Automatic"].contains(&theme.as_str()) {
            let user = ctx.user.clone();
            set_user_values(ctx, &user, &[("desk_theme".to_owned(), Value::Str(theme))]).await?;
        }
        Ok(None)
    })
}

/// `@frappe.whitelist() set_session_default_values(default_values: str | dict[str, Any])`:
/// `frappe.parse_json(default_values)`, then per key `frappe.defaults.set_user_default(entry,
/// default_values.get(entry))` (= `set_default(key, value, frappe.session.user)`); any error -> `return` None
/// (earlier writes stay); done -> `"success"`. Karat's D-4 is not swallowed.
fn set_session_default_values<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let raw = args.get("default_values").cloned().unwrap_or(Json::Null);
        let values = match &raw {
            Json::String(s) => karat_core::json::parse_json(&Json::String(s.clone()))?,
            other => other.clone(),
        };
        let user = ctx.user.clone();
        // `for entry in default_values` over a dict: keys; over a list/str: elements, then `.get` fails
        // (AttributeError, caught) -> None.
        let Json::Object(map) = values else {
            return Ok(match values {
                Json::Array(items) if items.is_empty() => Some(json!("success")),
                Json::String(s) if s.is_empty() => Some(json!("success")),
                _ => None,
            });
        };
        for (key, value) in &map {
            let v = pyval::from_json(value);
            match karat_doc::defaults::set_default(ctx, key, &v, &user, None).await {
                Ok(()) => {}
                Err(e) if e.exc == ExcType::NotImplementedError || e.uncaught => return Err(e),
                Err(_) => return Ok(None),
            }
        }
        Ok(Some(json!("success")))
    })
}

/// `@frappe.whitelist(allow_guest=True) sign_up(email: str, full_name: str, redirect_to: str)` (`user.py`
/// 1321-1366). The `max_signups_allowed_per_hour` limit: DEV-96.
fn sign_up<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let ws = crate::www::settings::website_settings(ctx).await?;
        if crate::www::settings::truthy(&crate::www::settings::website_setting(
            &ws,
            "disable_signup",
        )) {
            return Err(ctx.throw_with(
                MsgPrint::new("Sign Up is disabled")
                    .raise(ExcType::ValidationError)
                    .indicator("red")
                    .title("Not Allowed"),
            ));
        }
        let email = args.str("email").unwrap_or_default();
        let sql =
            "SELECT `enabled` FROM `tabUser` WHERE `email` = ? ORDER BY `creation` DESC LIMIT 1";
        let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(email)]).await?;
        if let Some(user) = rows.first() {
            let message = if user.get("enabled").is_some_and(pyval::truthy) {
                "Already Registered"
            } else {
                "Registered but disabled"
            };
            return Ok(Some(json!([0, message])));
        }
        let limit = match ctx.system_settings.get_int("max_signups_allowed_per_hour") {
            0 => 300,
            n => n,
        };
        if karat_doc::user::validate::created_past_hour(ctx).await? >= limit {
            let message = "Too many users signed up recently, so the registration is disabled. Please try back in \
                           an hour";
            let opts = WebPageOpts {
                http_status_code: Some(429),
                ..WebPageOpts::default()
            };
            respond_as_web_page(ctx, "Temporarily Disabled", message, opts);
            return Ok(None);
        }
        let redirect_to = args.str("redirect_to").unwrap_or_default();
        let redirect_to = super::login_link::site_redirect(ctx, redirect_to)?;
        let mut st =
            insert_website_user(ctx, email, args.str("full_name").unwrap_or_default()).await?;
        let email_sent = st
            .doc
            .get(karat_doc::user::EMAIL_SENT_KEY)
            .is_some_and(pyval::truthy);
        let portal = karat_db::singles::get(&ctx.site, &mut ctx.db, "Portal Settings").await?;
        if let Some(role) = portal.get_str("default_role").filter(|r| !r.is_empty()) {
            karat_doc::user::roles::add_roles(ctx, &mut st, &[role.to_owned()]).await?;
        }
        if let Some(url) = redirect_to {
            let name = st.doc.name().unwrap_or_default();
            ctx.site
                .cache
                .hset("redirect_after_login", name, &url)
                .await?;
        }
        Ok(Some(if email_sent {
            json!([1, "Please check your email for verification"])
        } else {
            json!([2, "Please ask your administrator to verify your sign-up"])
        }))
    })
}

async fn insert_website_user(
    ctx: &mut Ctx,
    email: &str,
    full_name: &str,
) -> FrappeResult<DocState> {
    let mut doc = Map::new();
    for (field, value) in [
        ("doctype", "User".into()),
        ("email", email.into()),
        (
            "first_name",
            karat_doc::validators::escape_html(full_name).into(),
        ),
        ("enabled", 1.into()),
        ("new_password", karat_doc::naming::random_string(10)?.into()),
        ("user_type", "Website User".into()),
    ] {
        doc.insert(field.into(), value);
    }
    let mut st = DocState::from_dict(ctx, doc).await?;
    st.flags.ignore_permissions = true;
    let flags = karat_doc::user::UserSaveFlags {
        ignore_password_policy: true,
        ..karat_doc::user::UserSaveFlags::default()
    };
    karat_doc::user::with_save_flags(ctx, &mut st, flags).await?;
    Ok(st)
}

pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(
        karat_auth::login::RESET_PASSWORD_JOB,
        reset_password_job,
    ));
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.change_password"), change_password)
            .methods(&["POST"])
            .params(&[
                Param::required("user", ParamType::Str),
                Param::required("new_password", ParamType::Str),
                Param::with_default("logout_all_sessions", ParamType::Int),
            ]),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.update_password"), update_password)
            .methods(&["POST"])
            .allow_guest()
            .params(&[
                Param::required("new_password", ParamType::Str),
                Param::with_default("logout_all_sessions", ParamType::Int),
                Param::with_default("key", ParamType::Union(&[Atom::Str, Atom::None])),
                Param::with_default("old_password", ParamType::Union(&[Atom::Str, Atom::None])),
            ]),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.verify_password"), verify_password)
            .methods(&["POST"])
            .params(&[Param::required("password", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.generate_keys"), generate_keys)
            .methods(&["POST"])
            .params(&[Param::required("user", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.reset_password"), reset_password)
            .allow_guest()
            .methods(&["POST"])
            .params(&[Param::required("user", ParamType::Str)])
            .rate_limit(RateLimit {
                limit: Limit::Dynamic(get_password_reset_limit),
                seconds: 60 * 60,
                ..RateLimit::default()
            }),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.sign_up"), sign_up)
            .allow_guest()
            .params(&[
                Param::required("email", ParamType::Str),
                Param::required("full_name", ParamType::Str),
                Param::required("redirect_to", ParamType::Str),
            ]),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.set_first_password"), set_first_password)
            .methods(&["POST"])
            .params(&[Param::required("new_password", ParamType::Str)])
            .rate_limit(RateLimit {
                limit: Limit::Fixed(5),
                seconds: 60,
                ..RateLimit::default()
            }),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.clear_session"), clear_session)
            .params(&[Param::required("sid_hash", ParamType::Str)])
            .rate_limit(RateLimit {
                limit: Limit::Fixed(10),
                seconds: 60 * 60,
                methods: Some(&["POST"]),
                ..RateLimit::default()
            }),
    );
    reg.method(
        MethodSpec::new(&format!("{USER_PY}.switch_theme"), switch_theme)
            .params(&[Param::required("theme", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.core.doctype.session_default_settings.session_default_settings.set_session_default_values",
            set_session_default_values,
        )
        .params(&[Param::required(
            "default_values",
            ParamType::Union(&[Atom::Str, Atom::DictStrAny]),
        )]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_methods_registered() {
        let mut reg = Registry::default();
        register(&mut reg);
        for m in [
            "change_password",
            "update_password",
            "verify_password",
            "generate_keys",
            "reset_password",
            "set_first_password",
            "clear_session",
            "switch_theme",
            "sign_up",
        ] {
            assert!(
                reg.get(&format!("{USER_PY}.{m}")).is_some(),
                "{m} is registered"
            );
        }
        assert!(
            reg.get(
                "frappe.core.doctype.session_default_settings.session_default_settings.set_session_default_values"
            )
            .is_some()
        );
    }

    #[test]
    fn sha256_hex_like_sha256_hash() {
        // hashlib.sha256(b"abc").hexdigest()
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
