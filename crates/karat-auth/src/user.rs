//! Data User yang dibutuhkan login dan sesi: `get_cached_value("User", ...)` di `auth.py`,
//! `core/doctype/user/user.py:User.find_by_credentials`, dan `utils/password.py:check_password`.
//!
//! Cache info User (B7, NFR-2, M4-D15): [`get_user_info_cached`] memakai kunci Redis Karat
//! `<db_name>|karat:user_info:v1::<user>` ber-TTL 3600 detik, padanan `frappe.get_cached_value("User", ...)` ->
//! `model/document.py:get_cached_doc` (`document_cache::User::<user>`, `_set_document_in_cache(...,
//! expires_in_sec=3600)`). Isinya hanya kolom [`UserInfo`], bukan dokumen utuh, jadi kunci dan formatnya milik Karat
//! (versi `v1` di kunci; isi rusak diperlakukan sebagai miss lalu ditimpa). Titik panggilnya `Session.resume` ->
//! `set_user_info(resume=True)` (`login.rs:login_manager`; titik panggil dipasang G3 dari docs/m4/handoff-s17.md).
//!
//! - Invalidasi: padanan bagian User dari `model/document.py:clear_document_cache("User", name)` adalah
//!   [`clear_user_info_cache`]. User belum di-port di karat-doc (`Status::Unported`, simpan/hapus/rename D-4, S-DOC-12;
//!   uji `controller::tests::status_bawaan_sama_dengan_m2`), dan tidak ada jalur Karat lain yang menulis kolom
//!   [`UserInfo`] (tulisan `tabUser` Karat hanya `last_login`/`last_ip`/`last_active` dan `last_known_versions`,
//!   yang upstream juga tulis lewat `frappe.qb` tanpa `clear_document_cache`). Controller User yang di-port kelak
//!   wajib memanggil [`clear_user_info_cache`] sesudah commit dan rollback seperti `clear_in_redis`.
//! - Pemulihan DB (difftest, E2E, `karat-env.sh`) mengosongkan prefix `<db_name>|` di Redis Karat (`flush_karat_redis`).
//! - Login dengan kredensial ([`find_by_credentials`]) membuang kunci user itu, sehingga sesi baru mulai dari baris
//!   terbaru. Upstream tidak membuangnya saat login (`auth.py:LoginManager.login` hanya `frappe.clear_cache(user=...)`,
//!   yang tidak menyentuh `document_cache`); bedanya hanya terlihat bila `tabUser` diubah di luar jalur dokumen (SQL
//!   langsung), dan Karat paling lambat sama segarnya dengan upstream.
//! - Redis tidak terjangkau: miss, baca DB (fail-open, M2-D1).

use crate::password;
use karat_core::cache::SiteCache;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::time::Duration;

/// Kolom `tabUser` yang dibaca lapisan auth.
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

    /// `User.get_restricted_ip_list()`: None bila `restrict_ip` kosong.
    pub fn restricted_ip_list(&self) -> Option<Vec<String>> {
        let raw = self.restrict_ip.as_deref().filter(|s| !s.is_empty())?;
        Some(raw.trim().split(',').map(|s| s.trim().to_owned()).collect())
    }

    /// Isi kunci cache info User (format `v1`, B7).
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

    /// Kebalikan [`Self::to_cache_json`]; None bila ada key yang hilang atau bertipe lain (isi rusak = miss).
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

/// Kolom `tabUser` untuk [`UserInfo`].
const USER_INFO_SQL: &str = "select `name`, `enabled`, `user_type`, `first_name`, `last_name`, `user_image`, \
     `language`, `restrict_ip`, `bypass_restrict_ip_check_if_2fa_enabled`, `login_before`, `login_after`, \
     `default_app`, `default_workspace` \
     from `tabUser` where `name` = ? limit 1";

/// Baris User, atau None bila tidak ada (`get_cached_value` mengembalikan None). Dibaca di transaksi request.
pub async fn get_user_info(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<UserInfo>> {
    let rows = karat_db::sql(&mut ctx.db, USER_INFO_SQL, &[Value::Str(name.to_owned())]).await?;
    Ok(rows.into_iter().next().map(|row| user_info_from_row(&row)))
}

/// [`get_user_info`] lewat koneksi lepas autocommit (`karat_db::detached`, di luar transaksi request). Untuk
/// `LoginManager.make_session(resume=True)` -> `set_user_info`, yang upstream membaca lewat
/// `frappe.get_cached_value("User", ...)` (cache dokumen Redis): menurut M3-D5 transaksi request tidak boleh
/// melakukan consistent read sebelum `getseries` untuk data yang upstream ambil dari cache. Bacaan di transaksi
/// membuka read view sehingga `SELECT ... FROM tabSeries ... FOR UPDATE` insert serentak gagal 1020
/// (`innodb_snapshot_isolation`); temuan S7, dipasang Gerbang 2. Nilainya baris terbaru yang sudah di-commit,
/// setara cache yang dibersihkan setiap User disimpan. Versi ber-cache Redis: [`get_user_info_cached`].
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

/// `frappe.get_cached_value("User", name, ...)` untuk kolom [`UserInfo`] (B7, dokumen modul): isi cache Redis, atau
/// saat miss [`get_user_info_detached`] (di luar transaksi request, M3-D5) yang lalu disimpan ber-TTL 3600 detik.
/// User yang tidak ada tidak disimpan (`get_cached_doc` melempar `DoesNotExistError` sebelum
/// `_set_document_in_cache`). Tanpa query dan tanpa membuka transaksi saat hit.
pub async fn get_user_info_cached(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<UserInfo>> {
    let key = user_info_cache_key(name);
    if let Some(info) = cached_user_info(&ctx.site.cache, &key).await {
        return Ok(Some(info));
    }
    let info = get_user_info_detached(ctx, name).await?;
    if let Some(info) = &info {
        // `_set_document_in_cache`: gagal tulis diabaikan (fail-open).
        let _ = ctx
            .site
            .cache
            .set(&key, &info.to_cache_json(), Some(USER_INFO_TTL))
            .await;
    }
    Ok(info)
}

/// Awalan kunci cache info User (tanpa prefix `<db_name>|`); `v1` = format [`UserInfo::to_cache_json`].
const USER_INFO_CACHE_PREFIX: &str = "karat:user_info:v1::";

/// `_set_document_in_cache(key, doc)`: `expires_in_sec=3600`.
const USER_INFO_TTL: Duration = Duration::from_secs(3600);

/// Kunci cache info User `name` (padanan `get_document_cache_key("User", name)`).
fn user_info_cache_key(name: &str) -> String {
    format!("{USER_INFO_CACHE_PREFIX}{name}")
}

/// Isi cache, atau None bila miss, Redis tidak terjangkau, atau isinya rusak (ditimpa pemanggil).
async fn cached_user_info(cache: &SiteCache, key: &str) -> Option<UserInfo> {
    let json = cache.get::<Json>(key).await.ok().flatten()?;
    UserInfo::from_cache_json(&json)
}

/// Bagian User dari `model/document.py:clear_document_cache("User", name)`: buang cache info User `name`, atau semua
/// user bila None (`delete_keys(get_document_cache_key(doctype, ""))`). Redis tidak terjangkau: no-op (fail-open).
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

/// Hasil `User.find_by_credentials`.
#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    pub name: String,
    pub enabled: bool,
    pub is_authenticated: bool,
}

/// Password yang dikirim klien. Bukan string (mis. list JSON) tetap boleh lolos sampai `check_password`,
/// lalu gagal di passlib seperti upstream.
#[derive(Debug, Clone, Copy)]
pub enum Password<'a> {
    Text(&'a str),
    /// `type(pwd).__name__`.
    Other(&'static str),
}

/// `User.find_by_credentials(user_name, password)`: cari lewat email (bukan user standar), `name =
/// 'Administrator'` bila `user_name.lower() == "administrator"`, `mobile_no`/`username` bila diizinkan System
/// Settings; lalu `check_password`.
pub async fn find_by_credentials(
    ctx: &mut Ctx,
    user_name: &str,
    pwd: Password<'_>,
) -> FrappeResult<Option<Credentials>> {
    let ss = ctx.system_settings.clone();
    let login_with_mobile = ss.get_int("allow_login_using_mobile_number") != 0;
    let login_with_username = ss.get_int("allow_login_using_user_name") != 0;
    // `user_name.strip()`: `str.strip()` Python juga membuang U+001C-U+001F (Isu 2 handoff-g1fix, K-M5-34; paritas).
    let user_name = karat_core::pystr::py_strip(user_name);
    let normalized = user_name.to_lowercase();
    // `Criterion.any(conditions)`; kondisi opsional dimatikan lewat parameter, teks SQL tetap statis (D-6).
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
    // B7: login dengan kredensial memulai dari baris User terbaru (dokumen modul).
    clear_user_info_cache(&ctx.site.cache, Some(&name)).await;
    let is_authenticated = check_password(ctx, &name, pwd).await?;
    Ok(Some(Credentials {
        name,
        enabled,
        is_authenticated,
    }))
}

/// `utils/password.py:check_password(user, pwd, delete_tracker_cache=False)`: `True` bila cocok. Hash yang
/// tidak dikenali passlib menjadi 500 (`ValueError` di upstream, tidak ditangkap). Hash yang cocok tetapi
/// `passlibctx.needs_update` di-hash ulang dengan skema default (`pbkdf2_sha256`, 29000 putaran) lewat
/// `update_password` (DEV-7: hanya argon2 di luar parameter default passlib yang bisa sampai di sini).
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
    // PBKDF2 29000 putaran: jangan menahan thread runtime.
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
        // update_password(user, pwd): `name` hasil query (`auth.name`), bukan teks masukan.
        update_password(ctx, &name, &new_hash).await?;
    }
    Ok(verified)
}

/// `utils/password.py:update_password(user, pwd)` dengan hash yang sudah dihitung: upsert `__Auth`
/// (`doctype`, `name`, `fieldname`) `encrypted = 0`.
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
    fn full_name_seperti_set_user_info() {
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

    /// B7: isi cache bolak-balik tanpa kehilangan nilai; key hilang atau bertipe lain = miss.
    #[test]
    fn cache_json_bolak_balik() {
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
        let mut rusak = u.to_cache_json();
        rusak["enabled"] = Json::from(1);
        assert_eq!(UserInfo::from_cache_json(&rusak), None);
        let mut hilang = u.to_cache_json();
        if let Some(m) = hilang.as_object_mut() {
            m.remove("default_app");
        }
        assert_eq!(UserInfo::from_cache_json(&hilang), None);
        assert_eq!(UserInfo::from_cache_json(&Json::from("x")), None);
        assert_eq!(user_info_cache_key("a@b.c"), "karat:user_info:v1::a@b.c");
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use karat_core::{RequestHead, Site, SystemClock};
        use std::path::PathBuf;
        use std::sync::Arc;

        /// Site DB pribadi `KARAT_TEST_SITES` (None: uji dilewati).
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

        /// `get_user_info_cached` di request baru: hasil dan jumlah query; transaksi request tidak dibuka.
        async fn resume_info(site: &Arc<Site>, user: &str) -> (u64, Option<UserInfo>) {
            let mut c = ctx(site).await;
            let counter = karat_db::QueryCounter::new();
            let info = counter
                .clone()
                .scope(get_user_info_cached(&mut c, user))
                .await
                .unwrap();
            assert!(!c.db.in_transaction(), "cache info User membuka transaksi");
            c.db.rollback_and_chain().await.unwrap();
            (counter.get(), info)
        }

        /// B7: miss membaca `tabUser` sekali lewat koneksi lepas lalu mengisi Redis; request berikutnya tanpa query.
        /// Isi cache dipakai apa adanya (bukti tanpa menulis DB), isi rusak dan kunci yang dibuang membaca DB lagi,
        /// user yang tidak ada tidak disimpan, dan login dengan kredensial membuang kunci user itu.
        #[tokio::test]
        async fn info_user_dari_cache_redis() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            };
            // User fixture yang tidak dipakai uji DB lain di crate ini.
            let user = "user_website@example.com";
            let cache = &site.cache;
            let key = user_info_cache_key(user);
            clear_user_info_cache(cache, Some(user)).await;

            let (q1, dari_db) = resume_info(&site, user).await;
            assert_eq!(q1, 1, "miss membaca tabUser sekali");
            let dari_db = dari_db.expect("user fixture ada");
            assert_eq!(dari_db.user_type.as_deref(), Some("Website User"));
            assert!(cache.exists(&key).await.unwrap(), "miss mengisi Redis");
            let (q2, hit) = resume_info(&site, user).await;
            assert_eq!(q2, 0, "hit Redis tanpa query");
            assert_eq!(hit.as_ref(), Some(&dari_db));

            // Isi cache dibaca apa adanya (setara get_cached_doc yang tidak membaca DB).
            let mut palsu = dari_db.clone();
            palsu.first_name = Some("Dari Cache".into());
            cache
                .set(&key, &palsu.to_cache_json(), Some(USER_INFO_TTL))
                .await
                .unwrap();
            assert_eq!(resume_info(&site, user).await, (0, Some(palsu)));

            // Isi rusak: miss, baca DB, lalu ditimpa.
            cache
                .set(&key, &Json::from("rusak"), Some(USER_INFO_TTL))
                .await
                .unwrap();
            assert_eq!(resume_info(&site, user).await, (1, Some(dari_db.clone())));
            assert_eq!(resume_info(&site, user).await.0, 0);

            // clear_document_cache("User", user) dan clear_document_cache("User").
            clear_user_info_cache(cache, Some(user)).await;
            assert!(!cache.exists(&key).await.unwrap());
            assert_eq!(resume_info(&site, user).await.0, 1);
            clear_user_info_cache(cache, None).await;
            assert!(!cache.exists(&key).await.unwrap());

            // User yang tidak ada: None, tidak disimpan.
            let hantu = "b7-tidak-ada@example.com";
            assert_eq!(resume_info(&site, hantu).await, (1, None));
            assert!(!cache.exists(&user_info_cache_key(hantu)).await.unwrap());

            // find_by_credentials (login) membuang kunci user itu walau password salah.
            assert_eq!(resume_info(&site, user).await.0, 1);
            assert!(cache.exists(&key).await.unwrap());
            let mut c = ctx(&site).await;
            let cred = find_by_credentials(&mut c, user, Password::Text("salah"))
                .await
                .unwrap()
                .unwrap();
            c.db.rollback_and_chain().await.unwrap();
            assert!(!cred.is_authenticated);
            assert!(!cache.exists(&key).await.unwrap(), "login membuang kunci");
        }

        /// K-M5-34 (Isu 2 handoff-g1fix): `user_name.strip()` Python membuang U+001C-U+001F, jadi
        /// `administrator` berpinggiran karakter itu menemukan Administrator (OE 200 dengan sandi benar). Sandi salah:
        /// tanpa tulis (tracker hanya ditulis `LoginManager`), hanya kunci cache info User Administrator dibuang.
        #[tokio::test]
        async fn find_by_credentials_strip_python() {
            let Some(site) = site().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
                let cred = cred.unwrap_or_else(|| panic!("{raw:?}: user tidak ditemukan"));
                assert_eq!(cred.name, "Administrator", "{raw:?}");
                assert!(!cred.is_authenticated, "{raw:?}");
            }
            // Bukan spasi Python (U+200B): tetap tidak ditemukan, seperti oracle.
            let mut c = ctx(&site).await;
            let none = find_by_credentials(&mut c, "\u{200b}administrator", Password::Text("x"))
                .await
                .unwrap();
            c.db.rollback_and_chain().await.unwrap();
            assert!(none.is_none());
        }
    }
}
