//! The User data that login and sessions need: `get_cached_value("User", ...)` in `auth.py`,
//! `core/doctype/user/user.py:User.find_by_credentials`, and `utils/password.py:check_password`.
//!
//! User info cache (B7, NFR-2, M4-D15): [`get_user_info_cached`] uses Karat's Redis key
//! `<db_name>|karat:user_info:v1::<user>` with a TTL of 3600 seconds, the equivalent of
//! `frappe.get_cached_value("User", ...)` -> `model/document.py:get_cached_doc` (`document_cache::User::<user>`,
//! `_set_document_in_cache(..., expires_in_sec=3600)`). It holds only the [`UserInfo`] columns, not the whole document,
//! so the key and its format are Karat's own (version `v1` in the key; corrupt content is treated as a miss and then
//! overwritten). It is called from `Session.resume` -> `set_user_info(resume=True)` (`login.rs:login_manager`; the call
//! site was installed by G3 from docs/m4/handoff-s17.md).
//!
//! - Invalidation: the equivalent of the User part of `model/document.py:clear_document_cache("User", name)` is
//!   [`clear_user_info_cache`]. The User controller (`karat_doc::user::update`) and `karat` admin commands call it when
//!   they write the [`UserInfo`] columns. Writes to `last_login`/`last_ip`/`last_active` and `last_known_versions` do
//!   not need it: upstream also writes them through `frappe.qb` without `clear_document_cache`.
//! - A DB restore (difftest, E2E, `karat-env.sh`) empties the `<db_name>|` prefix in Karat's Redis
//!   (`flush_karat_redis`).
//! - A login with credentials ([`find_by_credentials`]) drops that user's key, so a new session starts from the
//!   latest row. Upstream does not drop it at login (`auth.py:LoginManager.login` only does
//!   `frappe.clear_cache(user=...)`, which does not touch `document_cache`); the difference only shows if `tabUser` is
//!   changed outside the document path (direct SQL), and Karat is always at least as fresh as upstream.
//! - Redis unreachable: a miss, read the DB (fail-open, M2-D1).

use crate::password;
use karat_core::cache::SiteCache;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::time::Duration;

/// The `tabUser` columns that the auth layer reads.
#[derive(Debug, Clone, PartialEq)]
pub struct UserInfo {
    pub name: String,
    pub enabled: bool,
    pub user_type: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub user_image: Option<String>,
    pub language: Option<String>,
    pub restrict_ip: Option<String>,
    /// `bypass_restrict_ip_check_if_2fa_enabled` (Check).
    pub bypass_restrict_ip_check_if_2fa_enabled: bool,
    pub login_before: i64,
    pub login_after: i64,
    pub default_app: Option<String>,
    pub default_workspace: Option<String>,
}

impl UserInfo {
    /// `" ".join(filter(None, [first_name, last_name]))` (`LoginManager.set_user_info`).
    pub fn full_name(&self) -> String {
        [self.first_name.as_deref(), self.last_name.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `User.get_restricted_ip_list()`: None if `restrict_ip` is empty.
    pub fn restricted_ip_list(&self) -> Option<Vec<String>> {
        let raw = self.restrict_ip.as_deref().filter(|s| !s.is_empty())?;
        Some(raw.trim().split(',').map(|s| s.trim().to_owned()).collect())
    }

    /// Content of the user info cache key (format `v1`, B7).
    fn to_cache_json(&self) -> Json {
        let opt = |v: &Option<String>| v.clone().map_or(Json::Null, Json::String);
        let mut m = Map::new();
        m.insert("name".into(), Json::String(self.name.clone()));
        m.insert("enabled".into(), Json::Bool(self.enabled));
        m.insert("user_type".into(), opt(&self.user_type));
        m.insert("first_name".into(), opt(&self.first_name));
        m.insert("last_name".into(), opt(&self.last_name));
        m.insert("user_image".into(), opt(&self.user_image));
        m.insert("language".into(), opt(&self.language));
        m.insert("restrict_ip".into(), opt(&self.restrict_ip));
        m.insert(
            "bypass_restrict_ip_check_if_2fa_enabled".into(),
            Json::Bool(self.bypass_restrict_ip_check_if_2fa_enabled),
        );
        m.insert("login_before".into(), Json::from(self.login_before));
        m.insert("login_after".into(), Json::from(self.login_after));
        m.insert("default_app".into(), opt(&self.default_app));
        m.insert("default_workspace".into(), opt(&self.default_workspace));
        Json::Object(m)
    }

    /// The inverse of [`Self::to_cache_json`]; None if a key is missing or has another type (corrupt content = a miss).
    fn from_cache_json(j: &Json) -> Option<Self> {
        let m = j.as_object()?;
        let opt = |k: &str| -> Option<Option<String>> {
            match m.get(k)? {
                Json::Null => Some(None),
                Json::String(s) => Some(Some(s.clone())),
                _ => None,
            }
        };
        let flag = |k: &str| m.get(k).and_then(Json::as_bool);
        let num = |k: &str| m.get(k).and_then(Json::as_i64);
        Some(Self {
            name: m.get("name")?.as_str()?.to_owned(),
            enabled: flag("enabled")?,
            user_type: opt("user_type")?,
            first_name: opt("first_name")?,
            last_name: opt("last_name")?,
            user_image: opt("user_image")?,
            language: opt("language")?,
            restrict_ip: opt("restrict_ip")?,
            bypass_restrict_ip_check_if_2fa_enabled: flag(
                "bypass_restrict_ip_check_if_2fa_enabled",
            )?,
            login_before: num("login_before")?,
            login_after: num("login_after")?,
            default_app: opt("default_app")?,
            default_workspace: opt("default_workspace")?,
        })
    }
}

fn opt_str(row: &karat_db::Row, col: &str) -> Option<String> {
    match row.get(col) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

fn int(row: &karat_db::Row, col: &str) -> i64 {
    match row.get(col) {
        Some(Value::Int(i)) => *i,
        Some(Value::Str(s)) => karat_core::pystr::cint_str(s),
        _ => 0,
    }
}

/// The `tabUser` columns for [`UserInfo`].
const USER_INFO_SQL: &str = "select `name`, `enabled`, `user_type`, `first_name`, `last_name`, `user_image`, \
     `language`, `restrict_ip`, `bypass_restrict_ip_check_if_2fa_enabled`, `login_before`, `login_after`, \
     `default_app`, `default_workspace` \
     from `tabUser` where `name` = ? limit 1";

/// The User row, or None if it does not exist (`get_cached_value` returns None). Read in the request transaction.
pub async fn get_user_info(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<UserInfo>> {
    let rows = karat_db::sql(&mut ctx.db, USER_INFO_SQL, &[Value::Str(name.to_owned())]).await?;
    Ok(rows.into_iter().next().map(|row| user_info_from_row(&row)))
}

/// [`get_user_info`] through a detached autocommit connection (`karat_db::detached`, outside the request transaction).
/// For `LoginManager.make_session(resume=True)` -> `set_user_info`, which upstream reads through
/// `frappe.get_cached_value("User", ...)` (Redis document cache): by M3-D5 the request transaction must not do a
/// consistent read before `getseries` for data that upstream takes from a cache. A read in the transaction opens a read
/// view, so `SELECT ... FROM tabSeries ... FOR UPDATE` of concurrent inserts fails with 1020
/// (`innodb_snapshot_isolation`); finding of S7, installed at Gate 2. The value is the latest committed row, equivalent
/// to a cache that is cleared every time User is saved. Redis-cached version: [`get_user_info_cached`].
pub async fn get_user_info_detached(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<UserInfo>> {
    let rows = karat_db::detached::sql(
        &ctx.site,
        &mut ctx.db,
        USER_INFO_SQL,
        &[Value::Str(name.to_owned())],
    )
    .await?;
    Ok(rows.into_iter().next().map(|row| user_info_from_row(&row)))
}

/// `frappe.get_cached_value("User", name, ...)` for the [`UserInfo`] columns (B7, module docs): the content of the
/// Redis cache, or on a miss [`get_user_info_detached`] (outside the request transaction, M3-D5), which is then stored
/// with a TTL of 3600 seconds. A User that does not exist is not stored (`get_cached_doc` raises `DoesNotExistError`
/// before `_set_document_in_cache`). On a hit there is no query and no transaction is opened. After storing, the row is
/// read once more: if it has changed, the cache entry is dropped and the second read is used (DEV-102).
pub async fn get_user_info_cached(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<UserInfo>> {
    let key = user_info_cache_key(name);
    if let Some(info) = cached_user_info(&ctx.site.cache, &key).await {
        return Ok(Some(info));
    }
    let Some(info) = get_user_info_detached(ctx, name).await? else {
        return Ok(None);
    };
    store_user_info(ctx, name, info).await
}

/// Stores an `info` that was just read, then compares it with its current row ([`get_user_info_cached`]).
async fn store_user_info(
    ctx: &mut Ctx,
    name: &str,
    info: UserInfo,
) -> FrappeResult<Option<UserInfo>> {
    // `_set_document_in_cache`: a failed write is ignored (fail-open).
    let _ = ctx
        .site
        .cache
        .set(
            &user_info_cache_key(name),
            &info.to_cache_json(),
            Some(USER_INFO_TTL),
        )
        .await;
    match get_user_info_detached(ctx, name).await {
        Ok(Some(again)) if again == info => Ok(Some(info)),
        again => {
            clear_user_info_cache(&ctx.site.cache, Some(name)).await;
            again
        }
    }
}

/// Prefix of the user info cache key (without the `<db_name>|` prefix); `v1` = the format of
/// [`UserInfo::to_cache_json`].
const USER_INFO_CACHE_PREFIX: &str = "karat:user_info:v1::";

/// `_set_document_in_cache(key, doc)`: `expires_in_sec=3600`.
const USER_INFO_TTL: Duration = Duration::from_secs(3600);

/// The user info cache key of `name` (equivalent of `get_document_cache_key("User", name)`).
fn user_info_cache_key(name: &str) -> String {
    format!("{USER_INFO_CACHE_PREFIX}{name}")
}

/// The cache content, or None on a miss, if Redis is unreachable, or if the content is corrupt (the caller overwrites
/// it).
async fn cached_user_info(cache: &SiteCache, key: &str) -> Option<UserInfo> {
    let json = cache.get::<Json>(key).await.ok().flatten()?;
    UserInfo::from_cache_json(&json)
}

/// The User part of `model/document.py:clear_document_cache("User", name)`: drops the user info cache of `name`, or of
/// all users if None (`delete_keys(get_document_cache_key(doctype, ""))`). Redis unreachable: a no-op (fail-open).
pub async fn clear_user_info_cache(cache: &SiteCache, name: Option<&str>) {
    match name {
        Some(name) => {
            let _ = cache.delete(&[user_info_cache_key(name).as_str()]).await;
        }
        None => {
            let _ = cache.delete_keys(USER_INFO_CACHE_PREFIX).await;
        }
    }
}

fn user_info_from_row(row: &karat_db::Row) -> UserInfo {
    UserInfo {
        name: opt_str(row, "name").unwrap_or_default(),
        enabled: int(row, "enabled") != 0,
        user_type: opt_str(row, "user_type"),
        first_name: opt_str(row, "first_name"),
        last_name: opt_str(row, "last_name"),
        user_image: opt_str(row, "user_image"),
        language: opt_str(row, "language"),
        restrict_ip: opt_str(row, "restrict_ip"),
        bypass_restrict_ip_check_if_2fa_enabled: int(
            row,
            "bypass_restrict_ip_check_if_2fa_enabled",
        ) != 0,
        login_before: int(row, "login_before"),
        login_after: int(row, "login_after"),
        default_app: opt_str(row, "default_app"),
        default_workspace: opt_str(row, "default_workspace"),
    }
}

/// Result of `User.find_by_credentials`.
#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    pub name: String,
    pub enabled: bool,
    pub is_authenticated: bool,
}

/// The password the client sent. A value that is not a string (e.g. a JSON list) may still get as far as
/// `check_password`, and then fails in passlib as upstream.
#[derive(Debug, Clone, Copy)]
pub enum Password<'a> {
    Text(&'a str),
    /// `type(pwd).__name__`.
    Other(&'static str),
}

/// `User.find_by_credentials(user_name, password)`: looks up by email (not a standard user), `name =
/// 'Administrator'` if `user_name.lower() == "administrator"`, `mobile_no`/`username` if System Settings allows
/// it; then `check_password`.
pub async fn find_by_credentials(
    ctx: &mut Ctx,
    user_name: &str,
    pwd: Password<'_>,
) -> FrappeResult<Option<Credentials>> {
    let ss = ctx.system_settings.clone();
    let login_with_mobile = ss.get_int("allow_login_using_mobile_number") != 0;
    let login_with_username = ss.get_int("allow_login_using_user_name") != 0;
    // `user_name.strip()`: Python's `str.strip()` also strips U+001C-U+001F (Issue 2 of handoff-g1fix, K-M5-34;
    // parity).
    let user_name = karat_core::pystr::py_strip(user_name);
    let normalized = user_name.to_lowercase();
    // `Criterion.any(conditions)`; optional conditions are switched off through parameters, the SQL text stays static
    // (D-6).
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `enabled` from `tabUser` \
         where (`email` = ? and `name` not in ('Guest', 'Administrator')) \
         or (? = 1 and `name` = 'Administrator') \
         or (? = 1 and `mobile_no` = ?) \
         or (? = 1 and `username` = ?) \
         limit 1",
        &[
            Value::Str(normalized.clone()),
            Value::Int(i64::from(normalized == "administrator")),
            Value::Int(i64::from(login_with_mobile)),
            Value::Str(user_name.to_owned()),
            Value::Int(i64::from(login_with_username)),
            Value::Str(user_name.to_owned()),
        ],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    let name = opt_str(&row, "name").unwrap_or_default();
    let enabled = int(&row, "enabled") != 0;
    // B7: a login with credentials starts from the latest User row (module docs).
    clear_user_info_cache(&ctx.site.cache, Some(&name)).await;
    let is_authenticated = check_password(ctx, &name, pwd).await?;
    Ok(Some(Credentials {
        name,
        enabled,
        is_authenticated,
    }))
}

/// `utils/password.py:check_password(user, pwd, delete_tracker_cache=False)`: `True` on a match. A hash that
/// passlib does not recognise becomes a 500 (`ValueError` upstream, not caught). A hash that matches but
/// `passlibctx.needs_update` is hashed again with the default scheme (`pbkdf2_sha256`, 29000 rounds) through
/// `update_password` (DEV-7: only argon2 outside passlib's default parameters can get here).
pub async fn check_password(ctx: &mut Ctx, user: &str, pwd: Password<'_>) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `password` from `__Auth` \
         where `doctype` = ? and `name` = ? and `fieldname` = ? and `encrypted` = 0 limit 1",
        &[
            Value::from("User"),
            Value::Str(user.to_owned()),
            Value::from("password"),
        ],
    )
    .await?;
    let Some((name, hash)) = rows.into_iter().next().and_then(|r| {
        let name = opt_str(&r, "name")?;
        let hash = opt_str(&r, "password")?;
        Some((name, hash))
    }) else {
        return Ok(false);
    };
    let pwd = match pwd {
        Password::Text(p) => p.to_owned(),
        Password::Other(ty) => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("secret must be unicode or bytes, not {ty}"),
            ));
        }
    };
    // PBKDF2 with 29000 rounds: do not block a runtime thread.
    let hash_for_verify = hash.clone();
    let pwd_for_verify = pwd.clone();
    let verified =
        tokio::task::spawn_blocking(move || password::verify(&pwd_for_verify, &hash_for_verify))
            .await
            .map_err(FrappeError::internal)?
            .map_err(|e| FrappeError::new(ExcType::ValueError, e.to_string()))?;
    if verified && password::needs_update(&hash) {
        let salt = password::new_salt()?;
        let new_hash = tokio::task::spawn_blocking(move || password::hash_default(&pwd, &salt))
            .await
            .map_err(FrappeError::internal)?;
        // update_password(user, pwd): the `name` from the query (`auth.name`), not the input text.
        update_password(ctx, &name, &new_hash).await?;
    }
    Ok(verified)
}

/// `utils/password.py:update_password(user, pwd)` with a hash that is already computed: upsert `__Auth`
/// (`doctype`, `name`, `fieldname`) with `encrypted = 0`.
pub async fn update_password(ctx: &mut Ctx, user: &str, hash: &str) -> FrappeResult<()> {
    karat_db::execute(
        &mut ctx.db,
        "insert into `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
         values ('User', ?, 'password', ?, 0) on duplicate key update `password` = ?, `encrypted` = 0",
        &[
            Value::Str(user.to_owned()),
            Value::Str(hash.to_owned()),
            Value::Str(hash.to_owned()),
        ],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> UserInfo {
        UserInfo {
            name: "x".into(),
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
        }
    }

    #[test]
    fn full_name_like_set_user_info() {
        let mut u = info();
        assert_eq!(u.full_name(), "");
        u.first_name = Some("Administrator".into());
        assert_eq!(u.full_name(), "Administrator");
        u.last_name = Some(String::new());
        assert_eq!(u.full_name(), "Administrator");
        u.first_name = None;
        u.last_name = Some("Doe".into());
        assert_eq!(u.full_name(), "Doe");
        u.first_name = Some("Jane".into());
        assert_eq!(u.full_name(), "Jane Doe");
    }

    #[test]
    fn restrict_ip_list() {
        let mut u = info();
        assert_eq!(u.restricted_ip_list(), None);
        u.restrict_ip = Some(" 10.0.0.1, 192.168. ".into());
        assert_eq!(
            u.restricted_ip_list(),
            Some(vec!["10.0.0.1".to_owned(), "192.168.".to_owned()])
        );
    }

    /// B7: a round trip of the cache content loses no value; a missing key or one of another type = a miss.
    #[test]
    fn cache_json_round_trip() {
        let mut u = info();
        assert_eq!(
            UserInfo::from_cache_json(&u.to_cache_json()),
            Some(u.clone())
        );
        u.first_name = Some("Jane".into());
        u.restrict_ip = Some("10.0.0.".into());
        u.bypass_restrict_ip_check_if_2fa_enabled = true;
        u.enabled = false;
        u.login_before = 17;
        u.login_after = -3;
        u.default_workspace = Some("Build".into());
        assert_eq!(
            UserInfo::from_cache_json(&u.to_cache_json()),
            Some(u.clone())
        );
        let mut broken = u.to_cache_json();
        broken["enabled"] = Json::from(1);
        assert_eq!(UserInfo::from_cache_json(&broken), None);
        let mut missing = u.to_cache_json();
        if let Some(m) = missing.as_object_mut() {
            m.remove("default_app");
        }
        assert_eq!(UserInfo::from_cache_json(&missing), None);
        assert_eq!(UserInfo::from_cache_json(&Json::from("x")), None);
        assert_eq!(user_info_cache_key("a@b.c"), "karat:user_info:v1::a@b.c");
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use karat_core::{RequestHead, Site, SystemClock};
        use std::path::PathBuf;
        use std::sync::Arc;

        /// The private DB site of `KARAT_TEST_SITES` (None: the test is skipped).
        async fn site() -> Option<Arc<Site>> {
            let sites = std::env::var("KARAT_TEST_SITES").ok()?;
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            Some(sites.get("karat.localhost").await.unwrap())
        }

        async fn ctx(site: &Arc<Site>) -> Ctx {
            let ss = karat_db::singles::get_detached(site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site.clone(),
                RequestHead::for_test("GET", "/api/method/x", &[]),
                Arc::new(SystemClock),
                ss,
            );
            ctx.set_user("Guest", Some("Website User".into()));
            ctx
        }

        /// `get_user_info_cached` in a new request: the result and the number of queries; the request transaction is
        /// not opened.
        async fn resume_info(site: &Arc<Site>, user: &str) -> (u64, Option<UserInfo>) {
            let mut c = ctx(site).await;
            let counter = karat_db::QueryCounter::new();
            let info = counter
                .clone()
                .scope(get_user_info_cached(&mut c, user))
                .await
                .unwrap();
            assert!(
                !c.db.in_transaction(),
                "the User info cache opens a transaction"
            );
            c.db.rollback_and_chain().await.unwrap();
            (counter.get(), info)
        }

        /// B7: a miss reads `tabUser` through a detached connection, fills Redis, then reads once more (DEV-102); the
        /// next request runs no query. The cache content is used as is (proof without writing the DB), corrupt content
        /// and a dropped key read the DB again, a user that does not exist is not stored, and a login with credentials
        /// drops that user's key.
        #[tokio::test]
        async fn user_info_from_redis_cache() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            // A fixture User that no other DB test in this crate uses.
            let user = "user_website@example.com";
            let cache = &site.cache;
            let key = user_info_cache_key(user);
            clear_user_info_cache(cache, Some(user)).await;

            let (q1, from_db) = resume_info(&site, user).await;
            assert_eq!(q1, 2, "a miss reads tabUser before and after storing");
            let from_db = from_db.expect("the fixture user exists");
            assert_eq!(from_db.user_type.as_deref(), Some("Website User"));
            assert!(cache.exists(&key).await.unwrap(), "a miss fills Redis");
            let (q2, hit) = resume_info(&site, user).await;
            assert_eq!(q2, 0, "a Redis hit runs no query");
            assert_eq!(hit.as_ref(), Some(&from_db));

            // The cache content is read as is (equivalent to get_cached_doc, which does not read the DB).
            let mut fake = from_db.clone();
            fake.first_name = Some("Dari Cache".into());
            cache
                .set(&key, &fake.to_cache_json(), Some(USER_INFO_TTL))
                .await
                .unwrap();
            assert_eq!(resume_info(&site, user).await, (0, Some(fake)));

            // Corrupt content: a miss, read the DB, then overwrite.
            cache
                .set(&key, &Json::from("rusak"), Some(USER_INFO_TTL))
                .await
                .unwrap();
            assert_eq!(resume_info(&site, user).await, (2, Some(from_db.clone())));
            assert_eq!(resume_info(&site, user).await.0, 0);

            // clear_document_cache("User", user) and clear_document_cache("User").
            clear_user_info_cache(cache, Some(user)).await;
            assert!(!cache.exists(&key).await.unwrap());
            assert_eq!(resume_info(&site, user).await.0, 2);
            clear_user_info_cache(cache, None).await;
            assert!(!cache.exists(&key).await.unwrap());

            // A User that does not exist: None, not stored.
            let ghost = "b7-tidak-ada@example.com";
            assert_eq!(resume_info(&site, ghost).await, (1, None));
            assert!(!cache.exists(&user_info_cache_key(ghost)).await.unwrap());

            // find_by_credentials (login) drops that user's key even if the password is wrong.
            assert_eq!(resume_info(&site, user).await.0, 2);
            assert!(cache.exists(&key).await.unwrap());
            let mut c = ctx(&site).await;
            let cred = find_by_credentials(&mut c, user, Password::Text("salah"))
                .await
                .unwrap()
                .unwrap();
            c.db.rollback_and_chain().await.unwrap();
            assert!(!cred.is_authenticated);
            assert!(!cache.exists(&key).await.unwrap(), "login drops the key");
        }

        /// DEV-102: a row that changes between the first read and the store does not stay in Redis, and that request
        /// uses the new row; the same for a user that was deleted. Without a change the content stays.
        #[tokio::test]
        async fn changed_user_info_is_not_stored() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            // A fixture User that no other DB test in this crate uses.
            let user = "user_nosettings@example.com";
            let key = user_info_cache_key(user);
            let mut c = ctx(&site).await;
            let current = get_user_info_detached(&mut c, user).await.unwrap().unwrap();
            let mut earlier = current.clone();
            earlier.restrict_ip = Some("10.99.".into());
            let outcome = store_user_info(&mut c, user, earlier).await.unwrap();
            assert_eq!(outcome.as_ref(), Some(&current));
            assert!(!site.cache.exists(&key).await.unwrap());

            let outcome = store_user_info(&mut c, user, current.clone())
                .await
                .unwrap();
            assert_eq!(outcome.as_ref(), Some(&current));
            assert!(site.cache.exists(&key).await.unwrap());
            clear_user_info_cache(&site.cache, Some(user)).await;

            let ghost = "dev102-tidak-ada@example.com";
            let mut missing = current;
            missing.name = ghost.into();
            assert_eq!(store_user_info(&mut c, ghost, missing).await.unwrap(), None);
            assert!(
                !site
                    .cache
                    .exists(&user_info_cache_key(ghost))
                    .await
                    .unwrap()
            );
            assert!(!c.db.in_transaction());
        }

        /// K-M5-34 (Issue 2 of handoff-g1fix): Python's `user_name.strip()` strips U+001C-U+001F, so `administrator`
        /// surrounded by those characters finds Administrator (OE 200 with the correct password). Wrong password: no
        /// writes (only `LoginManager` writes the tracker), only Administrator's user info cache key is dropped.
        #[tokio::test]
        async fn find_by_credentials_strip_python() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            for raw in [
                "administrator\u{1c}",
                "\u{1d}administrator",
                "\u{1e}Administrator\u{1f}",
                "\u{1c}\u{1d}ADMINISTRATOR\u{1e}\u{1f}",
                " administrator\u{85}",
            ] {
                let mut c = ctx(&site).await;
                let cred = find_by_credentials(&mut c, raw, Password::Text("salah-g2fix"))
                    .await
                    .unwrap();
                c.db.rollback_and_chain().await.unwrap();
                let cred = cred.unwrap_or_else(|| panic!("{raw:?}: user not found"));
                assert_eq!(cred.name, "Administrator", "{raw:?}");
                assert!(!cred.is_authenticated, "{raw:?}");
            }
            // Not a Python space (U+200B): still not found, like the oracle.
            let mut c = ctx(&site).await;
            let none = find_by_credentials(&mut c, "\u{200b}administrator", Password::Text("x"))
                .await
                .unwrap();
            c.db.rollback_and_chain().await.unwrap();
            assert!(none.is_none());
        }
    }
}
