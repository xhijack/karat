//! Sesi (FR-AUTH-1, FR-AUTH-2, D-14): port `frappe/sessions.py` (`Session`, `delete_session`,
//! `clear_sessions`, `get_sessions_to_clear`, `update_user_metadata`, `get_expiry_*`, `hash_sid`).
//!
//! Penyimpanan (M2-D1, D-1 berakhir): `tabSessions` dengan format kolom dan `sessiondata` persis upstream, ditambah
//! hash Redis milik Karat `<db_name>|session` (field `sha256_hex(sid mentah)`, nilai JSON `sessiondata`, tanpa
//! TTL) seperti `frappe.cache.hset("session", sid_hash, data)`. Nilai Redis tidak kompatibel dengan pickle Frappe
//! (SPEC "Larangan berbagi state"); kompatibilitas lintas implementasi lewat jalur cache-miss (DB). Redis yang tidak
//! terjangkau sama dengan cache miss (`RedisWrapper` menelan `ConnectionError`), sehingga sesi tetap dilayani dari
//! `tabSessions`. sid `"Guest"` dibagi semua tamu dan tidak pernah disimpan.
//!
//! Waktu: `frappe.utils.now()` (string `%Y-%m-%d %H:%M:%S.%f`, selalu 6 digit) dipakai `Session.start`;
//! `Session.update` memakai objek datetime yang menjadi `str(datetime)` (pecahan dibuang bila 0) saat
//! di-encode `frappe.as_json`.

use crate::user::UserInfo;
use karat_core::json::as_json_compact;
use karat_core::{Ctx, FrappeError, FrappeResult, GUEST, SingleDoc, Site, Value};
use serde_json::{Map, Value as Json};
use sha2::Digest;
use time::PrimitiveDateTime;

/// sid bersama untuk semua tamu.
pub const GUEST_SID: &str = "Guest";

/// `get_expiry_period()` bila System Settings `session_expiry` kosong.
pub const DEFAULT_EXPIRY: &str = "240:00:00";

/// Error internal modul sesi (bukan exception Frappe yang dilempar ke klien).
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum SessionError {
    /// `get_expiry_in_seconds`: `parts[1]`/`parts[2]` tidak ada (`IndexError` di upstream).
    #[error("session_expiry tidak valid: {0:?}")]
    BadExpiry(String),
    /// `frappe.parse_json(sessiondata)` bukan objek.
    #[error("sessiondata bukan objek JSON")]
    BadSessionData,
}

impl From<SessionError> for FrappeError {
    fn from(e: SessionError) -> Self {
        FrappeError::internal(e)
    }
}

/// `frappe.local.session_obj` beserta `frappe.local.session` (`session_obj.data`).
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// `session_obj.sid`: sid mentah dari klien atau hasil `start()`. `"Guest"` untuk tamu.
    pub sid: String,
    /// `frappe.session.sid`. Sama dengan `sid`, kecuali dikosongkan `clear_cookies()`; `init_cookies` membaca
    /// nilai ini.
    pub local_sid: String,
    /// `frappe.session.user`.
    pub user: String,
    /// `frappe.session.data`: isi kolom `sessiondata` (key `user`, `session_ip`, `csrf_token`, ...).
    pub data: Map<String, Json>,
    /// `_update_in_cache`: data dimuat dari DB (cache kosong), jadi `update()` wajib menulis.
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

    /// `frappe.session.data.csrf_token` bila truthy.
    pub fn csrf_token(&self) -> Option<&str> {
        self.data
            .get("csrf_token")
            .filter(|v| karat_core::pystr::truthy(v))
            .and_then(Json::as_str)
    }
}

/// `sessions.py:hash_sid`: `sha256_hash(sid)`; `""` dan `"Guest"` apa adanya.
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

/// `get_expiry_period()`: System Settings `session_expiry` atau `"240:00:00"`, ditambah `":00"` bila hanya
/// dua bagian.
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

/// `get_expiry_in_seconds()` tanpa argumen (nilai System Settings saat ini).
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

/// `get_datetime(str)` untuk `YYYY-MM-DD HH:MM:SS[.ffffff]` (juga pemisah `T`). None bila bentuknya lain.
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

/// Detik dari `last_updated` sesi sampai `now` (`time_diff_in_seconds`). None bila `last_updated` kosong.
fn seconds_since(data: &Map<String, Json>, now: PrimitiveDateTime) -> Option<f64> {
    let last = data
        .get("last_updated")
        .filter(|v| karat_core::pystr::truthy(v))?;
    // Nilai yang tidak bisa dibaca dianggap kosong (upstream: exception di get_datetime).
    let last = last.as_str().and_then(parse_datetime)?;
    Some((now - last).as_seconds_f64())
}

/// Keputusan tulis `Session.update`: `force`, `last_updated` kosong, lewat ambang
/// `min(expiry/2, 600) or 600`, atau `_update_in_cache`.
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

/// Nama hash sesi di Redis (`frappe.cache.hset("session", ...)`).
pub const SESSION_HASH: &str = "session";

/// `frappe.cache.hget("session", sid_hash)`: None bila tidak ada atau Redis tidak terjangkau.
pub async fn cache_get(site: &Site, sid_hash: &str) -> FrappeResult<Option<Map<String, Json>>> {
    Ok(site.cache.hget(SESSION_HASH, sid_hash).await?)
}

/// `frappe.cache.hset("session", sid_hash, data)`.
pub async fn cache_set(site: &Site, sid_hash: &str, data: &Map<String, Json>) -> FrappeResult<()> {
    Ok(site.cache.hset(SESSION_HASH, sid_hash, data).await?)
}

/// `frappe.cache.hdel("session", sid_hash)`.
pub async fn cache_del(site: &Site, sid_hash: &str) -> FrappeResult<()> {
    Ok(site.cache.hdel(SESSION_HASH, &[sid_hash]).await?)
}

/// `cache_manager.py:user_cache_keys`: hash yang field-nya per user (satu sumber di `karat_core::cache`).
pub use karat_core::cache::USER_CACHE_KEYS;

/// `frappe.clear_cache(user=user)` (`cache_manager.py:clear_cache` cabang `user` -> `clear_user_cache`): hapus field
/// `user` dari hash [`USER_CACHE_KEYS`] dalam satu `MULTI` (`hdel_names`), kunci `user:<user>*`, dan
/// `defaults::<user>`/`defaults::__default`/`defaults::__global` (`clear_defaults_cache`), lalu cache per request
/// (`frappe.local.role_permissions`, `request_cache`). `clear_notifications(user)` (`desk/notifications.py` 139-154)
/// membuang field `user` dari hash `notification_count:<grup>` lebih dulu
/// ([`karat_core::cache::NOTIFICATION_COUNT_GROUPS`], ditulis `get_notification_info` sejak M5 S14).
///
/// M5-D11 a (S7): pembuangan Redis yang sama diulang sesudah commit dan sesudah rollback
/// ([`Invalidate::UserCache`](karat_core::after_commit::Invalidate::UserCache), runner
/// `karat_http::after_commit_cache`), supaya proses lain yang mengisi ulang `roles`/`user_permissions` dari transaksi
/// yang belum di-commit tidak menyimpan nilai basi (bukan DEV: hanya lebih segar).
pub async fn clear_user_cache(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    clear_user_cache_now(ctx, Some(user)).await?;
    karat_perm::cache::clear(ctx);
    queue_repeat(ctx, Some(user));
    Ok(())
}

/// `clear_user_cache()` tanpa user (`cache_manager.py:clear_user_cache` 101-104): hash [`USER_CACHE_KEYS`] utuh,
/// semua `defaults::*` (`clear_defaults_cache()`), lalu `clear_global_cache()` (`karat_meta::cache::clear_global_cache`
/// lewat jembatan `karat_http::after_commit_cache::clear_global_cache`, karena `karat-auth` tidak bergantung pada
/// `karat-meta`); diulang sesudah commit dan rollback seperti [`clear_user_cache`].
pub async fn clear_user_cache_all(ctx: &mut Ctx) -> FrappeResult<()> {
    clear_user_cache_now(ctx, None).await?;
    karat_perm::cache::clear(ctx);
    karat_http::after_commit_cache::clear_global_cache(ctx).await?;
    queue_repeat(ctx, None);
    Ok(())
}

/// Antre pengulangan sesudah commit dan sesudah rollback (M5-D11 a), lalu daftarkan badannya di jembatan
/// `karat-http` (sekali per proses).
fn queue_repeat(ctx: &mut Ctx, user: Option<&str>) {
    use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
    karat_http::after_commit_cache::register_user_cache(repeat_user_cache);
    let inv = Invalidate::UserCache(user.map(str::to_owned));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

/// Badan pengulangan untuk `karat_http::after_commit_cache` (tanpa antre ulang).
fn repeat_user_cache<'a>(
    ctx: &'a mut Ctx,
    user: Option<&'a str>,
) -> karat_core::BoxFuture<'a, FrappeResult<()>> {
    Box::pin(clear_user_cache_now(ctx, user))
}

/// Bagian Redis `clear_user_cache(user)` tanpa `clear_global_cache` dan tanpa antrean: `user` = field hash, kunci
/// `user:<user>*`, `defaults::<user>`/`__default`/`__global`; `None` = hash utuh dan `defaults::*`.
async fn clear_user_cache_now(ctx: &mut Ctx, user: Option<&str>) -> FrappeResult<()> {
    let cache = ctx.site.cache.clone();
    // `clear_notifications(user)` mendahului pembuangan lain (`cache_manager.py:clear_user_cache` 93-97):
    // `hdel_names(["notification_count:<grup>"], user)`, atau `delete_value` semua grup tanpa user.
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
/// Key `sid` selalu dibuang dari `form_dict`.
pub fn pop_sid(ctx: &mut Ctx) -> String {
    let from_form = ctx.form_dict.shift_remove("sid");
    match from_form {
        Some(v) if karat_core::pystr::truthy(&v) => crate::util::cstr(&v),
        _ => karat_core::cookies::unquote(ctx.request.cookie("sid").unwrap_or(GUEST_SID)),
    }
}

/// `Session(user, resume=False, full_name, user_type)` -> `start()`: sesi baru. Non-Guest: insert
/// `tabSessions`, cache, metadata login di `tabUser`, lalu commit (di dalam transaksi request).
pub async fn start(
    ctx: &mut Ctx,
    user: &str,
    user_type: Option<&str>,
    full_name: Option<&str>,
) -> FrappeResult<Session> {
    start_with(ctx, user, user_type, full_name, None, None).await
}

/// `Session.start(session_end, audit_user)` (`sessions.py` 295-345): sama dengan [`start`], ditambah `session_end`
/// dan `audit_user` di data sesi sesudah `user_agent` bila terisi (`LoginManager.login_as` dari `impersonate`, M5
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
        // Dua panggilan `now()` terpisah, urutan seperti upstream (`last_updated` lebih awal).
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
        ctx.db.commit_and_chain().await?;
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

/// `sessions.py:update_user_metadata` (tanpa `run_notifications`, lihat `login.rs`): satu `UPDATE tabUser`
/// untuk field yang diberikan, di dalam `savepoint(frappe.QueryDeadlockError)`: deadlock dan konflik snapshot
/// isolation MariaDB di-rollback ke savepoint lalu ditelan; error lain diteruskan.
pub async fn update_user_metadata(
    ctx: &mut Ctx,
    user: &str,
    last_login: Option<Value>,
    last_ip: Option<Value>,
    last_active: Option<Value>,
) -> FrappeResult<()> {
    let Some((sql, params)) = user_metadata_sql(user, last_login, last_ip, last_active) else {
        return Ok(());
    };
    karat_db::execute(&mut ctx.db, SAVEPOINT, &[]).await?;
    match karat_db::execute(&mut ctx.db, sql, &params).await {
        Ok(_) => {
            karat_db::execute(&mut ctx.db, RELEASE_SAVEPOINT, &[]).await?;
            Ok(())
        }
        Err(e) if is_deadlock(&e) => {
            tracing::warn!(error = %e, user, "update_user_metadata bentrok, diabaikan");
            karat_db::execute(&mut ctx.db, ROLLBACK_TO_SAVEPOINT, &[]).await?;
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Nama savepoint tetap (upstream: 10 huruf acak); blok ini tidak pernah bersarang.
const SAVEPOINT: &str = "savepoint karat_user_metadata";
const RELEASE_SAVEPOINT: &str = "release savepoint karat_user_metadata";
const ROLLBACK_TO_SAVEPOINT: &str = "rollback to savepoint karat_user_metadata";

/// SQL statis per kombinasi field (urutan `last_login`, `last_ip`, `last_active` seperti dict upstream).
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

/// `frappe.QueryDeadlockError`: `database/mariadb/mysqlclient.py:is_deadlocked` menganggap
/// `ER_LOCK_DEADLOCK` (1213) dan `ER_CHECKREAD` (1020, "Record has changed since last read" dari
/// `innodb_snapshot_isolation`) sebagai deadlock.
fn is_deadlock(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(db)) => db
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| matches!(m.number(), 1213 | 1020)),
        _ => false,
    }
}

/// `Session(resume=True)`: `get_session_record`, lalu `validate_ip_address` dan `get_user_lang` (oleh
/// pemanggil, karena butuh baris User). Mengembalikan sesi yang sudah terisi.
pub async fn resume(ctx: &mut Ctx) -> FrappeResult<Session> {
    let sid = pop_sid(ctx);
    let mut s = Session::empty(sid);
    let data = get_session_record(ctx, &mut s).await?;
    s.user = data.get("user").map(crate::util::cstr).unwrap_or_default();
    s.local_sid = s.sid.clone();
    s.data = data;
    Ok(s)
}

/// `Session.get_session_record`: data sesi, atau rekaman Guest dengan `session_expired = 1` dan
/// `clear_cookies()` bila sesi tidak ditemukan/kedaluwarsa.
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

/// `Session.get_session_data`: Guest, cache, lalu DB.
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

/// `Session.get_session_data_from_cache`: kedaluwarsa memakai `session_expiry` milik sesi.
async fn get_session_data_from_cache(
    ctx: &mut Ctx,
    sid_hash: &str,
) -> FrappeResult<Option<Map<String, Json>>> {
    let Some(data) = cache_get(&ctx.site, sid_hash).await? else {
        return Ok(None);
    };
    let now = ctx.now()?;
    // `get_datetime(None)` = sekarang, jadi `last_updated` kosong berarti selisih 0.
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

/// `session_end` (impersonation) sudah lewat. Format ISO dengan offset; bentuk lain diabaikan.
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
            tracing::warn!(error = %e, session_end = end, "session_end tidak bisa dibaca");
            false
        }
    }
}

/// `Session.get_session_data_from_db`: ambang dari System Settings saat ini.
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

/// `Session._delete_session()` dari `resume()`: `delete_session(sid_hash, reason="Session Expired")`. Saat itu
/// `frappe.local.session` baru `{"data": {}}` (`Session.__init__`), jadi `frappe.session.user` None: Activity Log
/// "Session Expired" ditulis tanpa `owner`/`modified_by` (docs/m2/auth.md jebakan 30, dari source).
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

/// `delete_session(sid_hash=..., user=..., reason=...)`: cari `user` di `tabSessions` bila tidak diberikan,
/// `logout_feed` (Activity Log), hapus baris, commit, buang field hash Redis.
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

/// Path bertitik job `clear_expired_sessions` (`hooks.py:scheduler_events` `daily_maintenance`).
pub const CLEAR_EXPIRED_SESSIONS: &str = "frappe.sessions.clear_expired_sessions";
/// Path bertitik job `clear_notifications` (`hooks.py:scheduler_events` `daily_maintenance`).
pub const CLEAR_NOTIFICATIONS: &str = "frappe.desk.notifications.clear_notifications";

/// `sessions.py:clear_expired_sessions()` (job scheduler): `get_expired_sessions()` (`sid` dengan `lastupdate <
/// get_expired_threshold()`, ambang `now - get_expiry_in_seconds()` dari System Settings), lalu
/// `delete_session(sid_hash=..., reason="Session Expired")` per sesi (Activity Log, hapus baris, commit, buang hash
/// Redis).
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

/// `desk/notifications.py:clear_notifications(user=None)` (job scheduler): `delete_value` kunci
/// `notification_count:<grup>` semua grup `get_notification_config()` (Karat: kelima grup
/// `NOTIFICATION_COUNT_GROUPS`, sama dengan `clear_user_cache`).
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

/// Daftarkan job terjadwal sesi dan notifikasi (M5 S20).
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

/// `OFFSET` `get_sessions_to_clear`: `simultaneous_sessions or 1` untuk user sesi sendiri (bukan `force`), dikurangi
/// satu bila sesi saat ini dikecualikan.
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

/// `sessions.py:get_sessions_to_clear(user, keep_current, force)`: sid (hash) sesi lain user, terbaru dulu.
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

/// Isi `sessiondata` setelah `update()` mengubah `last_updated`, `lang`, dan `session_ip`.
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

/// `Session.set_impersonated(original_user)` (`sessions.py` 491-494): `data.impersonated_by = original_user` lalu
/// `update(force=True)` (sesi ditulis ke DB dan cache). Tanpa sesi di `ctx.ext`: tidak melakukan apa pun.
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

/// `Session.update(force)` di dalam request (mis. `generate_csrf_token`): tulis DB, `update_user_metadata`,
/// commit (`commit(chain=True)`), lalu cache. Mengembalikan `True` bila DB ditulis.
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
    let ip = ctx.request_ip.clone();
    update_user_metadata(
        ctx,
        &user,
        None,
        ip.map(Value::Str),
        Some(Value::Datetime(now)),
    )
    .await?;
    ctx.db.commit_and_chain().await?;
    cache_set(&ctx.site, &sid_hash, &data).await?;
    if let Some(s) = ctx.ext.get_mut::<Session>() {
        s.data = data;
    }
    Ok(true)
}

/// Pekerjaan `Session.update()` setelah respons (`app.py:sync_database` ->
/// `request.after_response.add(session.update)`). Keputusan diambil sekarang; tulisan dikerjakan future
/// dengan koneksi pool sendiri. None bila tidak ada yang perlu ditulis.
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
            tracing::error!(error = %e, "Session.update setelah respons gagal");
            return None;
        }
    };
    let site = ctx.site.clone();
    let sid_hash = s.sid_hash();
    let user = s.user.clone();
    let ip = ctx.request_ip.clone();
    Some(Box::pin(async move {
        if let Err(e) = write_detached(&site, &sid_hash, &user, ip, now, data).await {
            // Upstream: exception di callback after_response hanya dicatat.
            tracing::error!(error = %e, "Session.update setelah respons gagal");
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
    // DEV-8: request lain (mis. /desk) mungkin sudah membuat token CSRF sejak data ini dibaca. Upstream
    // menimpanya (balapan Redis yang sama); Karat mempertahankan token yang sudah tersimpan supaya POST
    // berikutnya tidak ditolak.
    if !data.contains_key("csrf_token")
        && sid_hash != GUEST_SID
        && let Some(cached) = cache_get(site, sid_hash).await?
        && let Some(token) = cached.get("csrf_token")
    {
        data.insert("csrf_token".into(), token.clone());
    }
    let mut tx = site.pool.begin().await.map_err(karat_db::DbError::from)?;
    karat_db::execute_conn(
        &mut tx,
        UPDATE_SESSION_SQL,
        &[
            Value::Str(as_json_compact(&Json::Object(data.clone()))),
            Value::Datetime(now),
            Value::Str(sid_hash.to_owned()),
        ],
    )
    .await?;
    if let Some((sql, params)) =
        user_metadata_sql(user, None, ip.map(Value::Str), Some(Value::Datetime(now)))
    {
        karat_db::execute_conn(&mut tx, SAVEPOINT, &[]).await?;
        match karat_db::execute_conn(&mut tx, sql, &params).await {
            Ok(_) => {
                karat_db::execute_conn(&mut tx, RELEASE_SAVEPOINT, &[]).await?;
            }
            Err(e) if is_deadlock(&e) => {
                tracing::warn!(error = %e, user, "update_user_metadata bentrok, diabaikan");
                karat_db::execute_conn(&mut tx, ROLLBACK_TO_SAVEPOINT, &[]).await?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    tx.commit().await.map_err(karat_db::DbError::from)?;
    // Sesi token (`set_user`): sid sesi tetap "Guest" sehingga UPDATE tidak mengenai baris apa pun dan upstream
    // menulis field Redis "Guest" yang tidak pernah dibaca (`get_session_data` menjawab Guest tanpa cache).
    if sid_hash != GUEST_SID {
        cache_set(site, sid_hash, &data).await?;
    }
    Ok(())
}

/// Bahasa sesi yang sudah login (`translate.py:get_user_lang`): `User.language`, System Settings
/// `language`, `frappe.local.lang`, `"en"`.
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
    fn hash_sid_seperti_sha256_hash() {
        // hashlib.sha256(b"abc").hexdigest()
        assert_eq!(
            hash_sid("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash_sid("Guest"), "Guest");
        assert_eq!(hash_sid(""), "");
    }

    #[test]
    fn expiry_dari_system_settings() {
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
    fn format_dan_parse_datetime() {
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
    fn ambang_update() {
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
        // Ambang min(expiry/2, 600): expiry 200 detik -> 100 detik.
        assert!(needs_update(&fresh, now, 200, false, false));
        // expiry 0 -> `min(0, 600) or 600`.
        assert!(!needs_update(&fresh, now, 0, false, false));
    }

    #[test]
    fn touched_memakai_str_datetime() {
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
    fn sql_metadata_sesuai_field() {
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
    fn offset_sesi_yang_dihapus() {
        // simultaneous_sessions 2, sesi sendiri, keep_current: sisakan satu sesi lain terbaru.
        assert_eq!(sessions_to_clear_offset(2, true, true, false), 1);
        // 0 berarti `or 1`.
        assert_eq!(sessions_to_clear_offset(0, true, true, false), 0);
        assert_eq!(sessions_to_clear_offset(0, true, false, false), 1);
        // User lain (Administrator membersihkan sesi user) atau force: semua.
        assert_eq!(sessions_to_clear_offset(5, false, true, false), 0);
        assert_eq!(sessions_to_clear_offset(5, true, true, true), 0);
        assert_eq!(sessions_to_clear_offset(3, true, false, false), 3);
    }

    /// Ctx Administrator atas DB pribadi (`KARAT_TEST_SITES`) dengan prefix Redis acak (aturan A9); None = dilewati.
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

    /// M5-D11 a/b (S7): `clear_user_cache(user)` mengulang pembuangan sesudah commit (proses lain yang mengisi ulang
    /// `roles` di sela itu tidak menyimpan nilai basi); `clear_user_cache_all` membuang hash utuh, `defaults::*`, dan
    /// cache global (`clear_global_cache` lewat jembatan `karat-meta`).
    #[tokio::test]
    async fn clear_user_cache_diulang_dan_semua_user() {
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
        // Semua user: jembatan clear_global_cache terpasang begitu meta site dipakai (`karat_meta::cache::of`).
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

    /// `clear_user_cache(user)` -> `desk/notifications.py:clear_notifications(user)` (G2, sesudah S14 menulis
    /// `notification_count:<grup>`): field user dibuang dari setiap grup, field user lain tetap; tanpa user semua
    /// kunci grup dibuang. Cache memori (tanpa Redis dan DB).
    #[tokio::test]
    async fn clear_notifications_membuang_hitungan_user() {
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
