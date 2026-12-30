//! Sessions (FR-AUTH-1, FR-AUTH-2, D-14): port of `frappe/sessions.py` (`Session`, `delete_session`,
//! `clear_sessions`, `get_sessions_to_clear`, `update_user_metadata`, `get_expiry_*`, `hash_sid`).
//!
//! Storage (M2-D1, D-1 ends): `tabSessions` with exactly the upstream format of the columns and of `sessiondata`, plus
//! Karat's own Redis hash `<db_name>|session` (field `sha256_hex(raw sid)`, value the `sessiondata` JSON, no TTL), like
//! `frappe.cache.hset("session", sid_hash, data)`. The Redis values are not compatible with Frappe's pickle (SPEC, the
//! ban on sharing state); the implementations are compatible through the cache-miss path (DB). An unreachable Redis
//! equals a cache miss (`RedisWrapper` swallows `ConnectionError`), so sessions are still served from `tabSessions`.
//! The sid `"Guest"` is shared by all guests and is never stored.
//!
//! Time: `frappe.utils.now()` (a string `%Y-%m-%d %H:%M:%S.%f`, always 6 digits) is used by `Session.start`;
//! `Session.update` uses a datetime object that becomes `str(datetime)` (the fraction is dropped if it is 0) when
//! `frappe.as_json` encodes it.

use crate::user::UserInfo;
use karat_core::json::as_json_compact;
use karat_core::{Ctx, FrappeError, FrappeResult, GUEST, SingleDoc, Site, Value};
use serde_json::{Map, Value as Json};
use sha2::Digest;
use time::PrimitiveDateTime;

/// The sid shared by all guests.
pub const GUEST_SID: &str = "Guest";

/// `get_expiry_period()` when `session_expiry` of System Settings is empty.
pub const DEFAULT_EXPIRY: &str = "240:00:00";

/// Internal errors of the session module (not Frappe exceptions raised to the client).
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum SessionError {
    /// `get_expiry_in_seconds`: `parts[1]`/`parts[2]` do not exist (`IndexError` upstream).
    #[error("invalid session_expiry: {0:?}")]
    BadExpiry(String),
    /// `frappe.parse_json(sessiondata)` is not an object.
    #[error("sessiondata is not a JSON object")]
    BadSessionData,
}

impl From<SessionError> for FrappeError {
    fn from(e: SessionError) -> Self {
        FrappeError::internal(e)
    }
}

/// `frappe.local.session_obj` together with `frappe.local.session` (`session_obj.data`).
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// `session_obj.sid`: the raw sid from the client or from `start()`. `"Guest"` for a guest.
    pub sid: String,
    /// `frappe.session.sid`. Equal to `sid`, unless `clear_cookies()` emptied it; `init_cookies` reads
    /// this value.
    pub local_sid: String,
    /// `frappe.session.user`.
    pub user: String,
    /// `frappe.session.data`: the content of the `sessiondata` column (keys `user`, `session_ip`, `csrf_token`, ...).
    pub data: Map<String, Json>,
    /// `_update_in_cache`: the data was loaded from the DB (empty cache), so `update()` must write.
    pub update_in_cache: bool,
}

impl Session {
    fn empty(sid: String) -> Self {
        Self {
            sid,
            local_sid: String::new(),
            user: String::new(),
            data: Map::new(),
            update_in_cache: false,
        }
    }

    /// `session_obj.sid_hash`.
    pub fn sid_hash(&self) -> String {
        hash_sid(&self.sid)
    }

    pub fn is_guest(&self) -> bool {
        self.user == GUEST
    }

    /// `frappe.session.data.csrf_token` if truthy.
    pub fn csrf_token(&self) -> Option<&str> {
        self.data
            .get("csrf_token")
            .filter(|v| karat_core::pystr::truthy(v))
            .and_then(Json::as_str)
    }
}

/// `sessions.py:hash_sid`: `sha256_hash(sid)`; `""` and `"Guest"` as is.
pub fn hash_sid(sid: &str) -> String {
    if sid.is_empty() || sid == GUEST_SID {
        return sid.to_owned();
    }
    let digest = sha2::Sha256::digest(sid.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// `get_expiry_period()`: `session_expiry` of System Settings or `"240:00:00"`, with `":00"` added if it has only
/// two parts.
pub fn expiry_period(ss: &SingleDoc) -> String {
    let raw = ss
        .get_str("session_expiry")
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_EXPIRY);
    if raw.split(':').count() == 2 {
        format!("{raw}:00")
    } else {
        raw.to_owned()
    }
}

/// `get_expiry_in_seconds(expiry)`: `cint(h)*3600 + cint(m)*60 + cint(s)`.
pub fn expiry_in_seconds(expiry: &str) -> Result<i64, SessionError> {
    let parts: Vec<&str> = expiry.split(':').collect();
    if parts.len() < 3 {
        return Err(SessionError::BadExpiry(expiry.to_owned()));
    }
    let cint = karat_core::pystr::cint_str;
    Ok(cint(parts[0]) * 3600 + cint(parts[1]) * 60 + cint(parts[2]))
}

/// `get_expiry_in_seconds()` without arguments (the current System Settings value).
pub fn system_expiry_seconds(ss: &SingleDoc) -> Result<i64, SessionError> {
    expiry_in_seconds(&expiry_period(ss))
}

/// `frappe.utils.now()`: `now_datetime().strftime("%Y-%m-%d %H:%M:%S.%f")`.
pub fn frappe_now_str(dt: &PrimitiveDateTime) -> String {
    format!(
        "{} {:02}:{:02}:{:02}.{:06}",
        karat_core::value::py_str_date(&dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.microsecond()
    )
}

/// `get_datetime(str)` for `YYYY-MM-DD HH:MM:SS[.ffffff]` (also the `T` separator). None for any other form.
pub fn parse_datetime(s: &str) -> Option<PrimitiveDateTime> {
    let s = s.trim();
    let (date, time) = s.split_once([' ', 'T'])?;
    let mut d = date.split('-');
    let (y, mo, da) = (d.next()?, d.next()?, d.next()?);
    if d.next().is_some() {
        return None;
    }
    let month = time::Month::try_from(mo.parse::<u8>().ok()?).ok()?;
    let date = time::Date::from_calendar_date(y.parse().ok()?, month, da.parse().ok()?).ok()?;
    let (hms, frac) = match time.split_once('.') {
        Some((a, b)) => (a, b),
        None => (time, ""),
    };
    let mut t = hms.split(':');
    let (h, mi, se) = (t.next()?, t.next()?, t.next()?);
    if t.next().is_some() || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let micro = if frac.is_empty() {
        0
    } else {
        let mut digits: String = frac.chars().take(6).collect();
        while digits.len() < 6 {
            digits.push('0');
        }
        digits.parse().ok()?
    };
    date.with_hms_micro(h.parse().ok()?, mi.parse().ok()?, se.parse().ok()?, micro)
        .ok()
}

/// Seconds from the session's `last_updated` to `now` (`time_diff_in_seconds`). None if `last_updated` is empty.
fn seconds_since(data: &Map<String, Json>, now: PrimitiveDateTime) -> Option<f64> {
    let last = data
        .get("last_updated")
        .filter(|v| karat_core::pystr::truthy(v))?;
    // An unreadable value counts as empty (upstream: an exception in get_datetime).
    let last = last.as_str().and_then(parse_datetime)?;
    Some((now - last).as_seconds_f64())
}

/// Write decision of `Session.update`: `force`, empty `last_updated`, past the threshold
/// `min(expiry/2, 600) or 600`, or `_update_in_cache`.
pub fn needs_update(
    data: &Map<String, Json>,
    now: PrimitiveDateTime,
    expiry_seconds: i64,
    update_in_cache: bool,
    force: bool,
) -> bool {
    let half = expiry_seconds as f64 / 2.0;
    let threshold = if half.min(600.0) == 0.0 {
        600.0
    } else {
        half.min(600.0)
    };
    let time_diff = seconds_since(data, now);
    force || time_diff.is_none_or(|d| d > threshold) || update_in_cache
}

// ---------------------------------------------------------------------------------------------------------
// Hash Redis `session` (M2-D1).

/// Name of the session hash in Redis (`frappe.cache.hset("session", ...)`).
pub const SESSION_HASH: &str = "session";

/// `frappe.cache.hget("session", sid_hash)`: None if absent or if Redis is unreachable.
pub async fn cache_get(site: &Site, sid_hash: &str) -> FrappeResult<Option<Map<String, Json>>> {
    Ok(site.cache.hget(SESSION_HASH, sid_hash).await?)
}

/// `frappe.cache.hset("session", sid_hash, data)`.
pub async fn cache_set(site: &Site, sid_hash: &str, data: &Map<String, Json>) -> FrappeResult<()> {
    Ok(site.cache.hset(SESSION_HASH, sid_hash, data).await?)
}

/// The [`cache_set`] of `Session.update`, after which its `tabSessions` row is read again outside the request
/// transaction: if it is gone, the field is dropped again (DEV-102). [`delete_session_hash`] commits before `hdel`, so
/// if the row can still be read here, that `hdel` comes after this write. A row that cannot be read is treated the same
/// way: a session that still exists is loaded from the DB again.
async fn cache_set_live(site: &Site, sid_hash: &str, data: &Map<String, Json>) -> FrappeResult<()> {
    cache_set(site, sid_hash, data).await?;
    match session_exists(site, sid_hash).await {
        Ok(true) => Ok(()),
        Ok(false) => cache_del(site, sid_hash).await,
        Err(e) => {
            tracing::warn!(error = %e, "failed to read the session row again; its cache field is dropped");
            cache_del(site, sid_hash).await
        }
    }
}

/// The `tabSessions` row of this session as of the last commit (detached pool, autocommit).
async fn session_exists(site: &Site, sid_hash: &str) -> Result<bool, karat_db::DbError> {
    let mut conn = karat_db::detached::acquire(site).await?;
    let rows = karat_db::sql_conn(
        &mut conn,
        "select `sid` from `tabSessions` where `sid` = ?",
        &[Value::Str(sid_hash.to_owned())],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `frappe.cache.hdel("session", sid_hash)`.
pub async fn cache_del(site: &Site, sid_hash: &str) -> FrappeResult<()> {
    Ok(site.cache.hdel(SESSION_HASH, &[sid_hash]).await?)
}

/// `cache_manager.py:user_cache_keys`: hashes with one field per user (single source in `karat_core::cache`).
pub use karat_core::cache::USER_CACHE_KEYS;

/// `frappe.clear_cache(user=user)` (`cache_manager.py:clear_cache`, `user` branch -> `clear_user_cache`): deletes the
/// field `user` from the [`USER_CACHE_KEYS`] hashes in one `MULTI` (`hdel_names`), the keys `user:<user>*`, and
/// `defaults::<user>`/`defaults::__default`/`defaults::__global` (`clear_defaults_cache`), then the per-request caches
/// (`frappe.local.role_permissions`, `request_cache`). `clear_notifications(user)` (`desk/notifications.py` 139-154)
/// drops the field `user` from the `notification_count:<group>` hashes first
/// ([`karat_core::cache::NOTIFICATION_COUNT_GROUPS`], written by `get_notification_info` since M5 S14).
///
/// M5-D11 a (S7): the same Redis drops are repeated after commit and after rollback
/// ([`Invalidate::UserCache`](karat_core::after_commit::Invalidate::UserCache), runner
/// `karat_http::after_commit_cache`), so that another process that refills `roles`/`user_permissions` from a
/// transaction that is not committed yet does not store stale values (not a DEV: only fresher).
pub async fn clear_user_cache(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    clear_user_cache_now(ctx, Some(user)).await?;
    karat_perm::cache::clear(ctx);
    queue_repeat(ctx, Some(user));
    Ok(())
}

/// `clear_user_cache()` without a user (`cache_manager.py:clear_user_cache` 101-104): the whole [`USER_CACHE_KEYS`]
/// hashes, all `defaults::*` (`clear_defaults_cache()`), then `clear_global_cache()`
/// (`karat_meta::cache::clear_global_cache` through the bridge `karat_http::after_commit_cache::clear_global_cache`,
/// because `karat-auth` does not depend on `karat-meta`); repeated after commit and rollback like [`clear_user_cache`].
pub async fn clear_user_cache_all(ctx: &mut Ctx) -> FrappeResult<()> {
    clear_user_cache_now(ctx, None).await?;
    karat_perm::cache::clear(ctx);
    karat_http::after_commit_cache::clear_global_cache(ctx).await?;
    queue_repeat(ctx, None);
    Ok(())
}

/// Queues the repeat after commit and after rollback (M5-D11 a), then registers its body in the bridge of
/// `karat-http` (once per process).
fn queue_repeat(ctx: &mut Ctx, user: Option<&str>) {
    use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
    karat_http::after_commit_cache::register_user_cache(repeat_user_cache);
    let inv = Invalidate::UserCache(user.map(str::to_owned));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

/// Body of the repeat for `karat_http::after_commit_cache` (without queueing again).
fn repeat_user_cache<'a>(
    ctx: &'a mut Ctx,
    user: Option<&'a str>,
) -> karat_core::BoxFuture<'a, FrappeResult<()>> {
    Box::pin(clear_user_cache_now(ctx, user))
}

/// The Redis part of `clear_user_cache(user)` without `clear_global_cache` and without the queue: `user` = the hash
/// field, the keys `user:<user>*`, `defaults::<user>`/`__default`/`__global`; `None` = the whole hashes and
/// `defaults::*`.
async fn clear_user_cache_now(ctx: &mut Ctx, user: Option<&str>) -> FrappeResult<()> {
    let cache = ctx.site.cache.clone();
    // `clear_notifications(user)` comes before the other drops (`cache_manager.py:clear_user_cache` 93-97):
    // `hdel_names(["notification_count:<group>"], user)`, or `delete_value` of all groups without a user.
    let counts: Vec<String> = karat_core::cache::NOTIFICATION_COUNT_GROUPS
        .iter()
        .map(|g| format!("notification_count:{g}"))
        .collect();
    let counts: Vec<&str> = counts.iter().map(String::as_str).collect();
    match user {
        Some(user) => {
            cache.hdel_names(&counts, user).await?;
            cache.hdel_names(&USER_CACHE_KEYS, user).await?;
            cache.delete_keys(&format!("user:{user}")).await?;
            let defaults_user = format!("defaults::{user}");
            cache
                .delete(&[
                    defaults_user.as_str(),
                    "defaults::__default",
                    "defaults::__global",
                ])
                .await?;
        }
        None => {
            cache.delete(&counts).await?;
            cache.delete(&USER_CACHE_KEYS).await?;
            cache.delete_keys("defaults::").await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------
// Session.__init__, start, resume.

/// `Session.__init__`: `cstr(form_dict.pop("sid", None) or unquote(request.cookies.get("sid", "Guest")))`.
/// The `sid` key is always removed from `form_dict`.
pub fn pop_sid(ctx: &mut Ctx) -> String {
    let from_form = ctx.form_dict.shift_remove("sid");
    match from_form {
        Some(v) if karat_core::pystr::truthy(&v) => crate::util::cstr(&v),
        _ => karat_core::cookies::unquote(ctx.request.cookie("sid").unwrap_or(GUEST_SID)),
    }
}

/// `Session(user, resume=False, full_name, user_type)` -> `start()`: a new session. Not Guest: insert
/// `tabSessions`, cache, login metadata in `tabUser`, then commit (inside the request transaction).
pub async fn start(
    ctx: &mut Ctx,
    user: &str,
    user_type: Option<&str>,
    full_name: Option<&str>,
) -> FrappeResult<Session> {
    start_with(ctx, user, user_type, full_name, None, None).await
}

/// `Session.start(session_end, audit_user)` (`sessions.py` 295-345): same as [`start`], plus `session_end` and
/// `audit_user` in the session data after `user_agent` if they are set (`LoginManager.login_as` from `impersonate`, M5
/// S17).
pub async fn start_with(
    ctx: &mut Ctx,
    user: &str,
    user_type: Option<&str>,
    full_name: Option<&str>,
    session_end: Option<&str>,
    audit_user: Option<&str>,
) -> FrappeResult<Session> {
    let sid = if user == GUEST {
        GUEST_SID.to_owned()
    } else {
        karat_core::random::generate_hash(56).map_err(FrappeError::internal)?
    };
    let mut data = Map::new();
    data.insert("user".into(), Json::String(user.to_owned()));
    data.insert("session_ip".into(), opt_json(ctx.request_ip.as_deref()));
    data.insert(
        "user_agent".into(),
        opt_json(ctx.request.header("user-agent")),
    );
    if let Some(end) = session_end.filter(|e| !e.is_empty()) {
        data.insert("session_end".into(), Json::String(end.to_owned()));
    }
    if let Some(audit) = audit_user.filter(|a| !a.is_empty()) {
        data.insert("audit_user".into(), Json::String(audit.to_owned()));
    }
    if user != GUEST {
        // Two separate `now()` calls, in the upstream order (`last_updated` is earlier).
        let last_updated = frappe_now_str(&ctx.now()?);
        let creation = frappe_now_str(&ctx.now()?);
        data.insert("last_updated".into(), Json::String(last_updated));
        data.insert("creation".into(), Json::String(creation));
        data.insert(
            "session_expiry".into(),
            Json::String(expiry_period(&ctx.system_settings)),
        );
        data.insert("full_name".into(), opt_json(full_name));
        data.insert("user_type".into(), opt_json(user_type));
    }
    let session = Session {
        local_sid: sid.clone(),
        sid,
        user: user.to_owned(),
        data,
        update_in_cache: false,
    };
    if user != GUEST {
        insert_session_record(ctx, &session).await?;
        ctx.db.commit_and_chain().await?;
        let now = frappe_now_str(&ctx.now()?);
        let ip = ctx.request_ip.clone();
        update_user_metadata(
            ctx,
            user,
            Some(Value::Str(now.clone())),
            ip.map(Value::Str),
            Some(Value::Str(now)),
        )
        .await?;
    }
    Ok(session)
}

fn opt_json(v: Option<&str>) -> Json {
    v.map_or(Json::Null, |s| Json::String(s.to_owned()))
}

/// `Session.insert_session_record`.
async fn insert_session_record(ctx: &mut Ctx, s: &Session) -> FrappeResult<()> {
    let now = ctx.now()?;
    let data = as_json_compact(&Json::Object(s.data.clone()));
    karat_db::execute(
        &mut ctx.db,
        "insert into `tabSessions` (`sessiondata`, `user`, `lastupdate`, `sid`, `status`) values (?, ?, ?, ?, 'Active')",
        &[
            Value::Str(data),
            Value::Str(s.user.clone()),
            Value::Datetime(now),
            Value::Str(s.sid_hash()),
        ],
    )
    .await?;
    cache_set(&ctx.site, &s.sid_hash(), &s.data).await
}

/// `sessions.py:update_user_metadata` (without `run_notifications`, see `login.rs`): one `UPDATE tabUser` for the given
/// fields, then commit. MariaDB deadlocks and snapshot conflicts are only logged; other errors are passed on.
///
/// The caller commits its own writes first (DEV-92). The upstream savepoint does not protect them: on both errors
/// MariaDB cancels the whole transaction, so the `tabSessions` row is lost too although the session is already in
/// Redis.
async fn update_user_metadata(
    ctx: &mut Ctx,
    user: &str,
    last_login: Option<Value>,
    last_ip: Option<Value>,
    last_active: Option<Value>,
) -> FrappeResult<()> {
    let Some((sql, params)) = user_metadata_sql(user, last_login, last_ip, last_active) else {
        return Ok(());
    };
    match karat_db::execute(&mut ctx.db, sql, &params).await {
        Ok(_) => Ok(ctx.db.commit_and_chain().await?),
        Err(e) if is_deadlock(&e) => {
            tracing::warn!(error = %e, user, "update_user_metadata conflict, ignored");
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Static SQL per field combination (order `last_login`, `last_ip`, `last_active`, like the upstream dict).
fn user_metadata_sql(
    user: &str,
    last_login: Option<Value>,
    last_ip: Option<Value>,
    last_active: Option<Value>,
) -> Option<(&'static str, Vec<Value>)> {
    if user == GUEST {
        return None;
    }
    let user = Value::Str(user.to_owned());
    match (last_login, last_ip, last_active) {
        (Some(l), Some(ip), Some(a)) => Some((
            "update `tabUser` set `last_login` = ?, `last_ip` = ?, `last_active` = ? where `name` = ?",
            vec![l, ip, a, user],
        )),
        (Some(l), None, Some(a)) => Some((
            "update `tabUser` set `last_login` = ?, `last_active` = ? where `name` = ?",
            vec![l, a, user],
        )),
        (None, Some(ip), Some(a)) => Some((
            "update `tabUser` set `last_ip` = ?, `last_active` = ? where `name` = ?",
            vec![ip, a, user],
        )),
        (None, None, Some(a)) => Some((
            "update `tabUser` set `last_active` = ? where `name` = ?",
            vec![a, user],
        )),
        (Some(l), Some(ip), None) => Some((
            "update `tabUser` set `last_login` = ?, `last_ip` = ? where `name` = ?",
            vec![l, ip, user],
        )),
        (Some(l), None, None) => Some((
            "update `tabUser` set `last_login` = ? where `name` = ?",
            vec![l, user],
        )),
        (None, Some(ip), None) => Some((
            "update `tabUser` set `last_ip` = ? where `name` = ?",
            vec![ip, user],
        )),
        (None, None, None) => None,
    }
}

/// `frappe.QueryDeadlockError`: `database/mariadb/mysqlclient.py:is_deadlocked` treats
/// `ER_LOCK_DEADLOCK` (1213) and `ER_CHECKREAD` (1020, "Record has changed since last read" from
/// `innodb_snapshot_isolation`) as a deadlock.
fn is_deadlock(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(db)) => db
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| matches!(m.number(), 1213 | 1020)),
        _ => false,
    }
}

/// `Session(resume=True)`: `get_session_record`, then `validate_ip_address` and `get_user_lang` (by the
/// caller, because they need the User row). Returns the filled session.
pub async fn resume(ctx: &mut Ctx) -> FrappeResult<Session> {
    let sid = pop_sid(ctx);
    let mut s = Session::empty(sid);
    let data = get_session_record(ctx, &mut s).await?;
    s.user = data.get("user").map(crate::util::cstr).unwrap_or_default();
    s.local_sid = s.sid.clone();
    s.data = data;
    Ok(s)
}

/// `Session.get_session_record`: the session data, or a Guest record with `session_expired = 1` and
/// `clear_cookies()` if the session is not found or has expired.
async fn get_session_record(ctx: &mut Ctx, s: &mut Session) -> FrappeResult<Map<String, Json>> {
    let r = get_session_data(ctx, s).await?;
    match r {
        Some(r) if has_user(&r) => Ok(r),
        _ => {
            ctx.set_response("session_expired", Json::from(1));
            crate::login::clear_cookies(ctx);
            s.sid = GUEST_SID.to_owned();
            Ok(get_session_data(ctx, s).await?.unwrap_or_else(guest_data))
        }
    }
}

fn guest_data() -> Map<String, Json> {
    let mut m = Map::new();
    m.insert("user".into(), Json::String(GUEST.to_owned()));
    m
}

fn has_user(data: &Map<String, Json>) -> bool {
    data.get("user").is_some_and(karat_core::pystr::truthy)
}

/// `Session.get_session_data`: Guest, cache, then DB.
async fn get_session_data(
    ctx: &mut Ctx,
    s: &mut Session,
) -> FrappeResult<Option<Map<String, Json>>> {
    if s.sid == GUEST_SID {
        return Ok(Some(guest_data()));
    }
    let sid_hash = s.sid_hash();
    let data = get_session_data_from_cache(ctx, &sid_hash).await?;
    if data.as_ref().is_some_and(has_user) {
        return Ok(data);
    }
    s.update_in_cache = true;
    get_session_data_from_db(ctx, &sid_hash).await
}

/// `Session.get_session_data_from_cache`: the expiry uses the session's own `session_expiry`.
async fn get_session_data_from_cache(
    ctx: &mut Ctx,
    sid_hash: &str,
) -> FrappeResult<Option<Map<String, Json>>> {
    let Some(data) = cache_get(&ctx.site, sid_hash).await? else {
        return Ok(None);
    };
    let now = ctx.now()?;
    // `get_datetime(None)` = now, so an empty `last_updated` means a difference of 0.
    let time_diff = seconds_since(&data, now).unwrap_or(0.0);
    let expiry = match data
        .get("session_expiry")
        .filter(|v| karat_core::pystr::truthy(v))
    {
        Some(v) => expiry_in_seconds(&crate::util::cstr(v))?,
        None => system_expiry_seconds(&ctx.system_settings)?,
    };
    if time_diff > expiry as f64 || session_ended(&data, ctx) {
        expire_session(ctx, sid_hash).await?;
        return Ok(None);
    }
    Ok(Some(data))
}

/// `session_end` (impersonation) has passed. ISO format with an offset; other forms are ignored.
fn session_ended(data: &Map<String, Json>, ctx: &Ctx) -> bool {
    let Some(end) = data
        .get("session_end")
        .filter(|v| karat_core::pystr::truthy(v))
        .and_then(Json::as_str)
    else {
        return false;
    };
    match time::OffsetDateTime::parse(end, &time::format_description::well_known::Iso8601::DEFAULT)
    {
        Ok(end) => ctx.clock.now_utc() > end,
        Err(e) => {
            tracing::warn!(error = %e, session_end = end, "cannot read session_end");
            false
        }
    }
}

/// `Session.get_session_data_from_db`: the threshold comes from the current System Settings.
async fn get_session_data_from_db(
    ctx: &mut Ctx,
    sid_hash: &str,
) -> FrappeResult<Option<Map<String, Json>>> {
    let now = ctx.now()?;
    let expiry = system_expiry_seconds(&ctx.system_settings)?;
    let threshold = now - time::Duration::seconds(expiry);
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `user`, `sessiondata` from `tabSessions` where `sid` = ? and `lastupdate` > ?",
        &[Value::Str(sid_hash.to_owned()), Value::Datetime(threshold)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        expire_session(ctx, sid_hash).await?;
        return Ok(None);
    };
    let raw = match row.get("sessiondata") {
        Some(Value::Str(s)) if !s.is_empty() => s.clone(),
        _ => "{}".to_owned(),
    };
    let mut data = match serde_json::from_str::<Json>(&raw) {
        Ok(Json::Object(m)) => m,
        Ok(_) => return Err(SessionError::BadSessionData.into()),
        Err(e) => return Err(FrappeError::internal(e)),
    };
    let user = row.get("user").map_or(Json::Null, Value::to_json);
    data.insert("user".into(), user);
    Ok(Some(data))
}

/// `Session._delete_session()` from `resume()`: `delete_session(sid_hash, reason="Session Expired")`. At that moment
/// `frappe.local.session` is just `{"data": {}}` (`Session.__init__`), so `frappe.session.user` is None: the Activity
/// Log "Session Expired" is written without `owner`/`modified_by` (docs/m2/auth.md pitfall 30, from the source).
async fn expire_session(ctx: &mut Ctx, sid_hash: &str) -> FrappeResult<()> {
    let user = std::mem::take(&mut ctx.user);
    let res = delete_session_hash(ctx, sid_hash, None, "Session Expired").await;
    ctx.user = user;
    res
}

/// `delete_session(sid=..., user=..., reason=...)`.
pub async fn delete_session(
    ctx: &mut Ctx,
    sid: &str,
    user: Option<&str>,
    reason: &str,
) -> FrappeResult<()> {
    let sid_hash = hash_sid(sid);
    delete_session_hash(ctx, &sid_hash, user, reason).await
}

/// `delete_session(sid_hash=..., user=..., reason=...)`: looks up `user` in `tabSessions` if it is not given,
/// `logout_feed` (Activity Log), deletes the row, commits, drops the Redis hash field.
pub async fn delete_session_hash(
    ctx: &mut Ctx,
    sid_hash: &str,
    user: Option<&str>,
    reason: &str,
) -> FrappeResult<()> {
    if ctx.flags.read_only || sid_hash.is_empty() {
        return Ok(());
    }
    let user = match user.filter(|u| !u.is_empty()) {
        Some(u) => Some(u.to_owned()),
        None => karat_db::sql(
            &mut ctx.db,
            "select `user` from `tabSessions` where `sid` = ?",
            &[Value::Str(sid_hash.to_owned())],
        )
        .await?
        .into_iter()
        .next()
        .and_then(|r| match r.get("user") {
            Some(Value::Str(u)) => Some(u.clone()),
            _ => None,
        }),
    };
    crate::feed::logout_feed(ctx, user.as_deref(), reason).await?;
    karat_db::execute(
        &mut ctx.db,
        "delete from `tabSessions` where `sid` = ?",
        &[Value::Str(sid_hash.to_owned())],
    )
    .await?;
    ctx.db.commit_and_chain().await?;
    cache_del(&ctx.site, sid_hash).await
}

/// Dotted path of the `clear_expired_sessions` job (`hooks.py:scheduler_events` `daily_maintenance`).
pub const CLEAR_EXPIRED_SESSIONS: &str = "frappe.sessions.clear_expired_sessions";
/// Dotted path of the `clear_notifications` job (`hooks.py:scheduler_events` `daily_maintenance`).
pub const CLEAR_NOTIFICATIONS: &str = "frappe.desk.notifications.clear_notifications";

/// `sessions.py:clear_expired_sessions()` (scheduler job): `get_expired_sessions()` (`sid` with
/// `lastupdate < get_expired_threshold()`, threshold `now - get_expiry_in_seconds()` from System Settings), then
/// `delete_session(sid_hash=..., reason="Session Expired")` per session (Activity Log, delete the row, commit, drop
/// from the Redis hash).
pub async fn clear_expired_sessions(ctx: &mut Ctx) -> FrappeResult<()> {
    let now = ctx.now()?;
    let expiry = system_expiry_seconds(&ctx.system_settings)?;
    let threshold = now - time::Duration::seconds(expiry);
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `sid` from `tabSessions` where `lastupdate` < ?",
        &[Value::Datetime(threshold)],
    )
    .await?;
    let sids: Vec<String> = rows
        .into_iter()
        .filter_map(|r| match r.get("sid") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    for sid_hash in sids {
        delete_session_hash(ctx, &sid_hash, None, "Session Expired").await?;
    }
    Ok(())
}

/// `desk/notifications.py:clear_notifications(user=None)` (scheduler job): `delete_value` of the keys
/// `notification_count:<group>` for all groups of `get_notification_config()` (Karat: the five groups of
/// `NOTIFICATION_COUNT_GROUPS`, the same as `clear_user_cache`).
pub async fn clear_notifications(ctx: &mut Ctx) -> FrappeResult<()> {
    let counts: Vec<String> = karat_core::cache::NOTIFICATION_COUNT_GROUPS
        .iter()
        .map(|g| format!("notification_count:{g}"))
        .collect();
    let counts: Vec<&str> = counts.iter().map(String::as_str).collect();
    ctx.site.cache.delete(&counts).await?;
    Ok(())
}

fn clear_expired_sessions_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> karat_core::BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        clear_expired_sessions(ctx).await?;
        Ok(None)
    })
}

fn clear_notifications_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> karat_core::BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        clear_notifications(ctx).await?;
        Ok(None)
    })
}

/// Registers the scheduled session and notification jobs (M5 S20).
pub fn register_jobs(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        CLEAR_EXPIRED_SESSIONS,
        clear_expired_sessions_job,
    ));
    reg.job(karat_http::registry::JobSpec::new(
        CLEAR_NOTIFICATIONS,
        clear_notifications_job,
    ));
}

/// `sessions.py:clear_sessions(user, keep_current, force)`.
pub async fn clear_sessions(
    ctx: &mut Ctx,
    user: &str,
    keep_current: bool,
    force: bool,
) -> FrappeResult<()> {
    let reason = if force {
        "Force Logged out by the user"
    } else {
        "Logged In From Another Session"
    };
    for sid_hash in get_sessions_to_clear(ctx, user, keep_current, force).await? {
        delete_session_hash(ctx, &sid_hash, None, reason).await?;
    }
    Ok(())
}

/// `OFFSET` of `get_sessions_to_clear`: `simultaneous_sessions or 1` for the session user itself (not `force`), minus
/// one if the current session is excluded.
pub fn sessions_to_clear_offset(
    simultaneous_sessions: i64,
    same_user: bool,
    keep_current: bool,
    force: bool,
) -> i64 {
    let mut offset = 0;
    if !force && same_user {
        offset = if simultaneous_sessions == 0 {
            1
        } else {
            simultaneous_sessions
        };
    }
    if keep_current && !force {
        offset = (offset - 1).max(0);
    }
    offset
}

/// `sessions.py:get_sessions_to_clear(user, keep_current, force)`: the sids (hashes) of the user's other sessions,
/// newest first.
pub async fn get_sessions_to_clear(
    ctx: &mut Ctx,
    user: &str,
    keep_current: bool,
    force: bool,
) -> FrappeResult<Vec<String>> {
    let same_user = user == ctx.user;
    let simultaneous = if !force && same_user {
        karat_db::sql(
            &mut ctx.db,
            "select `simultaneous_sessions` from `tabUser` where `name` = ? limit 1",
            &[Value::from(user)],
        )
        .await?
        .into_iter()
        .next()
        .and_then(|r| r.get("simultaneous_sessions").and_then(Value::as_i64))
        .unwrap_or(0)
    } else {
        0
    };
    let offset = sessions_to_clear_offset(simultaneous, same_user, keep_current, force);
    let current = ctx
        .ext
        .get::<Session>()
        .map(|s| hash_sid(&s.local_sid))
        .unwrap_or_default();
    let rows = if keep_current {
        karat_db::sql(
            &mut ctx.db,
            "select `sid` from `tabSessions` where `user` = ? and `sid` <> ? \
             order by `lastupdate` desc limit 100 offset ?",
            &[Value::from(user), Value::Str(current), Value::Int(offset)],
        )
        .await?
    } else {
        karat_db::sql(
            &mut ctx.db,
            "select `sid` from `tabSessions` where `user` = ? order by `lastupdate` desc limit 100 offset ?",
            &[Value::from(user), Value::Int(offset)],
        )
        .await?
    };
    Ok(rows
        .into_iter()
        .filter_map(|r| match r.get("sid") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------------------
// Session.update.

/// Content of `sessiondata` after `update()` has changed `last_updated`, `lang`, and `session_ip`.
fn touched(
    data: &Map<String, Json>,
    now: PrimitiveDateTime,
    lang: &str,
    ip: Option<&str>,
) -> Map<String, Json> {
    let mut d = data.clone();
    d.insert(
        "last_updated".into(),
        Json::String(karat_core::value::py_str_datetime(&now)),
    );
    d.insert("lang".into(), Json::String(lang.to_owned()));
    d.insert("session_ip".into(), opt_json(ip));
    d
}

const UPDATE_SESSION_SQL: &str =
    "update `tabSessions` set `sessiondata` = ?, `lastupdate` = ? where `sid` = ?";

/// `Session.set_impersonated(original_user)` (`sessions.py` 491-494): `data.impersonated_by = original_user` and then
/// `update(force=True)` (the session is written to the DB and the cache). Without a session in `ctx.ext`: does nothing.
pub async fn set_impersonated(ctx: &mut Ctx, original_user: &str) -> FrappeResult<()> {
    let Some(s) = ctx.ext.get_mut::<Session>() else {
        return Ok(());
    };
    s.data.insert(
        "impersonated_by".into(),
        Json::String(original_user.to_owned()),
    );
    update(ctx, true).await.map(|_| ())
}

/// `Session.update(force)` inside a request (e.g. `generate_csrf_token`): write the DB, commit (`commit(chain=True)`),
/// `update_user_metadata` in its own transaction (DEV-92), then the cache. Returns `True` if the DB was written.
pub async fn update(ctx: &mut Ctx, force: bool) -> FrappeResult<bool> {
    let Some(s) = ctx.ext.get::<Session>() else {
        return Ok(false);
    };
    if s.is_guest() {
        return Ok(false);
    }
    let now = ctx.now()?;
    let expiry = system_expiry_seconds(&ctx.system_settings)?;
    if !needs_update(&s.data, now, expiry, s.update_in_cache, force) || ctx.flags.read_only {
        return Ok(false);
    }
    let data = touched(&s.data, now, &ctx.lang, ctx.request_ip.as_deref());
    let sid_hash = s.sid_hash();
    let user = s.user.clone();
    karat_db::execute(
        &mut ctx.db,
        UPDATE_SESSION_SQL,
        &[
            Value::Str(as_json_compact(&Json::Object(data.clone()))),
            Value::Datetime(now),
            Value::Str(sid_hash.clone()),
        ],
    )
    .await?;
    ctx.db.commit_and_chain().await?;
    let ip = ctx.request_ip.clone();
    update_user_metadata(
        ctx,
        &user,
        None,
        ip.map(Value::Str),
        Some(Value::Datetime(now)),
    )
    .await?;
    cache_set_live(&ctx.site, &sid_hash, &data).await?;
    if let Some(s) = ctx.ext.get_mut::<Session>() {
        s.data = data;
    }
    Ok(true)
}

/// The work of `Session.update()` after the response (`app.py:sync_database` ->
/// `request.after_response.add(session.update)`). The decision is made now; the write is done by a future
/// with its own pool connection. None if there is nothing to write.
pub fn after_response_update(ctx: &Ctx) -> Option<karat_core::BoxFuture<'static, ()>> {
    let s = ctx.ext.get::<Session>()?;
    if s.is_guest() || ctx.flags.read_only {
        return None;
    }
    let plan = (|| -> FrappeResult<Option<(PrimitiveDateTime, Map<String, Json>)>> {
        let now = ctx.now()?;
        let expiry = system_expiry_seconds(&ctx.system_settings)?;
        if !needs_update(&s.data, now, expiry, s.update_in_cache, false) {
            return Ok(None);
        }
        Ok(Some((
            now,
            touched(&s.data, now, &ctx.lang, ctx.request_ip.as_deref()),
        )))
    })();
    let (now, data) = match plan {
        Ok(Some(p)) => p,
        Ok(None) => return None,
        Err(e) => {
            tracing::error!(error = %e, "Session.update after the response failed");
            return None;
        }
    };
    let site = ctx.site.clone();
    let sid_hash = s.sid_hash();
    let user = s.user.clone();
    let ip = ctx.request_ip.clone();
    Some(Box::pin(async move {
        if let Err(e) = write_detached(&site, &sid_hash, &user, ip, now, data).await {
            // Upstream: an exception in an after_response callback is only logged.
            tracing::error!(error = %e, "Session.update after the response failed");
        }
    }))
}

async fn write_detached(
    site: &Site,
    sid_hash: &str,
    user: &str,
    ip: Option<String>,
    now: PrimitiveDateTime,
    mut data: Map<String, Json>,
) -> FrappeResult<()> {
    // DEV-8: another request (e.g. /desk) may have created a CSRF token since this data was read. Upstream
    // overwrites it (the same Redis race); Karat keeps the token that is already stored so that the next POST
    // is not rejected.
    if !data.contains_key("csrf_token")
        && sid_hash != GUEST_SID
        && let Some(cached) = cache_get(site, sid_hash).await?
        && let Some(token) = cached.get("csrf_token")
    {
        data.insert("csrf_token".into(), token.clone());
    }
    write_rows(site, sid_hash, user, ip, now, &data).await?;
    // Upstream writes the Redis field "Guest" for a token session; that field is never read (`get_session_data` answers
    // Guest without the cache).
    if sid_hash != GUEST_SID {
        cache_set_live(site, sid_hash, &data).await?;
    }
    Ok(())
}

/// `tabSessions` and `tabUser` in one transaction, as upstream (`Session.update`): two consecutive requests wait for
/// each other on their session row, so `lastupdate` and `last_active` always come from the same request. A conflict on
/// `tabUser` cancels the transaction; the session row is then written on its own (DEV-92).
async fn write_rows(
    site: &Site,
    sid_hash: &str,
    user: &str,
    ip: Option<String>,
    now: PrimitiveDateTime,
    data: &Map<String, Json>,
) -> FrappeResult<()> {
    let session = [
        Value::Str(as_json_compact(&Json::Object(data.clone()))),
        Value::Datetime(now),
        Value::Str(sid_hash.to_owned()),
    ];
    // A token session (`set_user`) has the sid "Guest" and no row; its UPDATE would only lock an index gap.
    let has_row = sid_hash != GUEST_SID;
    let mut tx = karat_core::Tx::new(site.pool.clone());
    if has_row {
        karat_db::execute(&mut tx, UPDATE_SESSION_SQL, &session).await?;
    }
    if let Some((sql, params)) =
        user_metadata_sql(user, None, ip.map(Value::Str), Some(Value::Datetime(now)))
        && let Err(e) = karat_db::execute(&mut tx, sql, &params).await
    {
        tx.rollback_and_chain().await?;
        if has_row {
            karat_db::execute(&mut tx, UPDATE_SESSION_SQL, &session).await?;
            tx.commit_and_chain().await?;
        }
        if !is_deadlock(&e) {
            return Err(e.into());
        }
        tracing::warn!(error = %e, user, "update_user_metadata conflict, ignored");
        return Ok(());
    }
    Ok(tx.commit_and_chain().await?)
}

/// Language of a logged-in session (`translate.py:get_user_lang`): `User.language`, `language` of System
/// Settings, `frappe.local.lang`, `"en"`.
pub fn user_lang(ctx: &Ctx, info: Option<&UserInfo>) -> String {
    info.and_then(|i| i.language.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            ctx.system_settings
                .get_str("language")
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| Some(ctx.lang.clone()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "en".to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;
    use time::macros::datetime;

    #[test]
    fn hash_sid_like_sha256_hash() {
        // hashlib.sha256(b"abc").hexdigest()
        assert_eq!(
            hash_sid("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash_sid("Guest"), "Guest");
        assert_eq!(hash_sid(""), "");
    }

    #[test]
    fn expiry_from_system_settings() {
        let mut ss = SingleDoc::new("System Settings");
        assert_eq!(expiry_period(&ss), "240:00:00");
        ss.values
            .insert("session_expiry".into(), Some("170:00".into()));
        assert_eq!(expiry_period(&ss), "170:00:00");
        assert_eq!(system_expiry_seconds(&ss), Ok(612000));
        assert_eq!(expiry_in_seconds("01:30:05"), Ok(5405));
        assert_eq!(expiry_in_seconds("x:1:2"), Ok(62));
        assert!(matches!(
            expiry_in_seconds("170"),
            Err(SessionError::BadExpiry(_))
        ));
        ss.values
            .insert("session_expiry".into(), Some(String::new()));
        assert_eq!(expiry_period(&ss), "240:00:00");
    }

    #[test]
    fn format_and_parse_datetime() {
        let dt = datetime!(2026-12-07 10:52:20.000000);
        assert_eq!(frappe_now_str(&dt), "2026-12-07 10:52:20.000000");
        assert_eq!(
            parse_datetime("2026-12-07 10:52:20.345375"),
            Some(datetime!(2026-12-07 10:52:20.345375))
        );
        assert_eq!(
            parse_datetime("2026-12-07 10:52:20"),
            Some(datetime!(2026-12-07 10:52:20))
        );
        assert_eq!(
            parse_datetime("2026-12-07T10:52:20.5"),
            Some(datetime!(2026-12-07 10:52:20.5))
        );
        assert_eq!(parse_datetime("kemarin"), None);
        assert_eq!(parse_datetime("2026-12-07 10:52"), None);
    }

    #[test]
    fn update_threshold() {
        let now = datetime!(2026-12-07 11:00:00);
        let data = |s: &str| {
            json!({"last_updated": s})
                .as_object()
                .cloned()
                .unwrap_or_default()
        };
        let fresh = data("2026-12-07 10:55:00.000000");
        let stale = data("2026-12-07 10:49:59.999999");
        assert!(!needs_update(&fresh, now, 612000, false, false));
        assert!(needs_update(&fresh, now, 612000, false, true));
        assert!(needs_update(&fresh, now, 612000, true, false));
        assert!(needs_update(&stale, now, 612000, false, false));
        assert!(needs_update(&Map::new(), now, 612000, false, false));
        // Threshold min(expiry/2, 600): expiry 200 seconds -> 100 seconds.
        assert!(needs_update(&fresh, now, 200, false, false));
        // expiry 0 -> `min(0, 600) or 600`.
        assert!(!needs_update(&fresh, now, 0, false, false));
    }

    #[test]
    fn touched_uses_str_datetime() {
        let d = touched(
            &Map::new(),
            datetime!(2026-12-07 11:00:00),
            "en",
            Some("1.2.3.4"),
        );
        assert_eq!(
            as_json_compact(&Json::Object(d)),
            r#"{"lang":"en","last_updated":"2026-12-07 11:00:00","session_ip":"1.2.3.4"}"#
        );
    }

    #[test]
    fn metadata_sql_matches_fields() {
        assert!(user_metadata_sql("Guest", None, None, Some(Value::Null)).is_none());
        let (sql, params) = user_metadata_sql(
            "Administrator",
            Some(Value::from("a")),
            Some(Value::from("ip")),
            Some(Value::from("b")),
        )
        .unwrap();
        assert!(sql.contains("`last_login` = ?, `last_ip` = ?, `last_active` = ?"));
        assert_eq!(params.len(), 4);
        let (sql, _) = user_metadata_sql(
            "Administrator",
            None,
            Some(Value::from("ip")),
            Some(Value::from("b")),
        )
        .unwrap();
        assert_eq!(
            sql,
            "update `tabUser` set `last_ip` = ?, `last_active` = ? where `name` = ?"
        );
    }

    #[test]
    fn offset_of_deleted_sessions() {
        // simultaneous_sessions 2, own sessions, keep_current: leave the one newest other session.
        assert_eq!(sessions_to_clear_offset(2, true, true, false), 1);
        // 0 means `or 1`.
        assert_eq!(sessions_to_clear_offset(0, true, true, false), 0);
        assert_eq!(sessions_to_clear_offset(0, true, false, false), 1);
        // Another user (Administrator clears a user's sessions) or force: all.
        assert_eq!(sessions_to_clear_offset(5, false, true, false), 0);
        assert_eq!(sessions_to_clear_offset(5, true, true, true), 0);
        assert_eq!(sessions_to_clear_offset(3, true, false, false), 3);
    }

    /// An Administrator Ctx on a private DB (`KARAT_TEST_SITES`) with a random Redis prefix (rule A9); None = skipped.
    async fn isolated_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let prefix = format!(
            "{}_tuc{}",
            site.cache.db_name(),
            karat_core::random::generate_hash(8).ok()?
        );
        let isolated = karat_core::Site::new(
            site.name.clone(),
            site.config.clone(),
            site.pool.clone(),
            karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix),
            std::sync::Arc::new(karat_core::cache::CacheEpochs::default()),
        );
        let mut ctx = Ctx::new(
            std::sync::Arc::new(isolated),
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    /// M5-D11 a/b (S7): `clear_user_cache(user)` repeats the drops after commit (another process that refills `roles`
    /// in between does not store stale values); `clear_user_cache_all` drops the whole hashes, `defaults::*`, and the
    /// global cache (`clear_global_cache` through the `karat-meta` bridge).
    #[tokio::test]
    async fn clear_user_cache_repeated_and_all_users() {
        let Some(mut ctx) = isolated_ctx().await else {
            return;
        };
        let cache = ctx.site.cache.clone();
        let u = "s7-uc@example.com";
        cache.hset("roles", u, &json!(["KT User"])).await.unwrap();
        clear_user_cache(&mut ctx, u).await.unwrap();
        assert!(cache.hget::<Json>("roles", u).await.unwrap().is_none());
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 2);
        cache.hset("roles", u, &json!(["KT User"])).await.unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
        karat_http::after_commit::run_ready(&mut ctx, &make).await;
        assert!(cache.hget::<Json>("roles", u).await.unwrap().is_none());
        // All users: the clear_global_cache bridge is installed as soon as the site's meta is used
        // (`karat_meta::cache::of`).
        ctx.set_user("user_limited@example.com", None);
        let _ = karat_perm::check_doctype_permission(&mut ctx, "ToDo", "read").await;
        ctx.set_user("Administrator", Some("System User".into()));
        cache
            .hset("roles", "lain@example.com", &json!(1))
            .await
            .unwrap();
        for k in ["defaults::__global", "installed_apps", "lain_tetap"] {
            cache.set(k, &json!(1), None).await.unwrap();
        }
        clear_user_cache_all(&mut ctx).await.unwrap();
        for k in ["roles", "defaults::__global", "installed_apps"] {
            assert!(!cache.exists(k).await.unwrap(), "{k}");
        }
        assert!(cache.exists("lain_tetap").await.unwrap());
        ctx.db.rollback_and_chain().await.unwrap();
        karat_http::after_commit::run_ready(&mut ctx, &make).await;
        cache.clear_site(&[]).await.unwrap();
    }

    /// `clear_user_cache(user)` -> `desk/notifications.py:clear_notifications(user)` (G2, after S14 writes
    /// `notification_count:<group>`): the user's field is dropped from every group, the fields of other users stay;
    /// without a user all group keys are dropped. In-memory cache (without Redis and DB).
    #[tokio::test]
    async fn clear_notifications_drops_user_counts() {
        let opts = sqlx::mysql::MySqlConnectOptions::new().host("127.0.0.1");
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = std::sync::Arc::new(karat_core::Site::with_memory_cache(
            "uji.localhost",
            karat_core::config::SiteConfig::default(),
            pool,
        ));
        let cache = site.cache.clone();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            std::sync::Arc::new(karat_core::SingleDoc::default()),
        );
        for g in karat_core::cache::NOTIFICATION_COUNT_GROUPS {
            let key = format!("notification_count:{g}");
            cache.hset(&key, "a@example.com", &3).await.unwrap();
            cache.hset(&key, "b@example.com", &4).await.unwrap();
        }
        clear_user_cache_now(&mut ctx, Some("a@example.com"))
            .await
            .unwrap();
        for g in karat_core::cache::NOTIFICATION_COUNT_GROUPS {
            let key = format!("notification_count:{g}");
            assert_eq!(
                cache.hkeys(&key).await.unwrap(),
                vec!["b@example.com"],
                "{key}"
            );
        }
        clear_user_cache_now(&mut ctx, None).await.unwrap();
        for g in karat_core::cache::NOTIFICATION_COUNT_GROUPS {
            let key = format!("notification_count:{g}");
            assert!(!cache.exists(&key).await.unwrap(), "{key}");
        }
    }
}
