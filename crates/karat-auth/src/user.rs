//! Data User yang dibutuhkan login dan sesi: `get_cached_value("User", ...)` di `auth.py`,
//! `core/doctype/user/user.py:User.find_by_credentials`, dan `utils/password.py:check_password`.
//!
//! M1 membaca `tabUser` langsung per request (satu query ber-PK); upstream memakai cache dokumen Redis.

use crate::password;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};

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
/// setara cache yang dibersihkan setiap User disimpan.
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
    let user_name = user_name.trim();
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
}
