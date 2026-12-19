//! `karat set-admin-password [PASSWORD] [--logout-all-sessions]` (`frappe/commands/site.py:set_admin_password`,
//! `set_user_password`) dan `karat add-system-manager EMAIL [--first-name] [--last-name] [--password]
//! [--send-welcome-email]` (`site.py:add_system_manager`, `frappe/utils/user.py:add_system_manager`); cli.md 2.3, [C]
//! 3.4.
//!
//! K-M5-52 (aturan umum ADR 0003: D-4 di jalur bercommit tengah diperiksa sebelum commit pertama):
//! - `set-admin-password` memanggil `utils/password.py:update_password` langsung (bukan controller User), jadi tidak
//!   ada email Security Alert dan tidak ada D-4 di jalurnya: upsert `__Auth`, `clear_sessions(force=True)` (commit per
//!   sesi, Activity Log), lalu `set_value("User", ..., "last_password_reset_date", today())`.
//! - `add-system-manager` lewat controller User (S17): `insert` (D-4 S-AUTH-13 email selamat datang bila
//!   `--send-welcome-email` dan Email Account keluar ada; tanpa akun -> `OutgoingEmailError` seperti `frappe.sendmail`
//!   upstream) dan `add_roles` (simpan) tanpa commit tengah (user baru aktif: tanpa `logout_user`; password lewat
//!   `update_password` tanpa `logout_all_sessions`). Semua galat (D-4 juga) me-rollback seluruh perintah
//!   (`SiteRunner`).

use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};

/// Opsi `set-admin-password`.
#[derive(clap::Args, Debug, Clone)]
pub struct SetAdminPasswordArgs {
    /// Password baru (tanpa argumen: prompt tanpa echo per site).
    pub admin_password: Option<String>,
    /// Keluarkan semua sesi Administrator.
    #[arg(long)]
    pub logout_all_sessions: bool,
}

/// Opsi `add-system-manager`.
#[derive(clap::Args, Debug, Clone)]
pub struct AddSystemManagerArgs {
    pub email: String,
    #[arg(long)]
    pub first_name: Option<String>,
    #[arg(long)]
    pub last_name: Option<String>,
    #[arg(long)]
    pub password: Option<String>,
    #[arg(long)]
    pub send_welcome_email: bool,
}

/// `frappe.db.set_value("User", user, values)` (perbarui `modified`/`modified_by`) lalu buang cache info User.
async fn set_user_values(
    ctx: &mut Ctx,
    user: &str,
    values: &[(String, Value)],
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    // `serde_json::Value::String` (tipe disimpulkan dari `set_value`; karat-cli tanpa dependensi langsung serde_json).
    let dn = user.to_owned().into();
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

/// `frappe.db.exists("User", user)`.
async fn user_exists(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabUser` where `name` = ? limit 1",
        &[Value::from(user)],
    )
    .await
    .map_err(FrappeError::internal)?;
    Ok(!rows.is_empty())
}

/// Badan `set_user_password` sesudah `frappe.connect()`: `false` bila user tidak ada (pemanggil mencetak pesan dan
/// keluar 1).
pub async fn set_user_password(
    ctx: &mut Ctx,
    user: &str,
    password: &str,
    logout_all_sessions: bool,
) -> FrappeResult<bool> {
    if !user_exists(ctx, user).await? {
        return Ok(false);
    }
    karat_auth::password::update_password(ctx, user, password, logout_all_sessions).await?;
    let today = karat_core::value::py_str_date(&ctx.now()?.date());
    set_user_values(
        ctx,
        user,
        &[("last_password_reset_date".to_owned(), Value::Str(today))],
    )
    .await?;
    Ok(true)
}

/// `karat set-admin-password`.
pub async fn set_admin_password(
    opts: &GlobalOpts,
    args: SetAdminPasswordArgs,
) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    let user = "Administrator";
    let mut password = args.admin_password.clone().unwrap_or_default();
    let runner = SiteRunner::new(opts).await?;
    for site in &sites {
        // `frappe.init(site)` sebelum prompt: site yang tidak ada gagal lebih dulu.
        if !opts.sites.join(site).join("site_config.json").is_file() {
            return Err(CliError::IncorrectSitePath(site.clone()).into());
        }
        // `while not password: password = getpass(...)` (sekali terisi, site berikutnya tidak ditanya lagi).
        while password.is_empty() {
            password = rpassword::prompt_password(format!("{user}'s password for {site}: "))
                .map_err(|source| CliError::Io {
                    path: "/dev/tty".into(),
                    source,
                })?;
        }
        let pwd = password.clone();
        let logout = args.logout_all_sessions;
        let found = runner
            .run(site, move |ctx| {
                Box::pin(async move { set_user_password(ctx, user, &pwd, logout).await })
            })
            .await?;
        if !found {
            println!("User {user} does not exist");
            crate::backup::exit_now(1);
        }
    }
    Ok(())
}

/// `frappe.utils.user.add_system_manager(email, first_name, last_name, send_welcome_email, password)`.
pub async fn add_system_manager(
    ctx: &mut Ctx,
    args: &AddSystemManagerArgs,
) -> FrappeResult<String> {
    let mut st = karat_doc::DocState::new_doc(ctx, "User").await?;
    let email = args.email.as_str();
    st.doc.set("name", Value::from(email));
    st.doc.set("email", Value::from(email));
    st.doc.set("enabled", Value::Int(1));
    st.doc.set(
        "first_name",
        Value::from(
            args.first_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(email),
        ),
    );
    st.doc.set(
        "last_name",
        args.last_name.as_deref().map_or(Value::Null, Value::from),
    );
    st.doc.set("user_type", Value::from("System User"));
    st.doc.set(
        "send_welcome_email",
        Value::Int(i64::from(args.send_welcome_email)),
    );
    karat_doc::lifecycle::insert(ctx, &mut st).await?;
    // `frappe.get_all("Role", fields=["name"], filters={"name": ["not in", AUTOMATIC_ROLES]})`: tanpa cek izin,
    // urutan bawaan `creation desc`.
    let placeholders = vec!["?"; karat_perm::roles::AUTOMATIC_ROLES.len()].join(", ");
    let params: Vec<Value> = karat_perm::roles::AUTOMATIC_ROLES
        .iter()
        .map(|r| Value::from(*r))
        .collect();
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "select `name` from `tabRole` where `name` not in ({placeholders}) order by `creation` desc"
        ),
        &params,
    )
    .await
    .map_err(FrappeError::internal)?;
    let roles: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    karat_doc::user::roles::add_roles(ctx, &mut st, &roles).await?;
    let name = st
        .doc
        .get("name")
        .map(karat_doc::pyval::cstr)
        .unwrap_or_default();
    if let Some(pwd) = args.password.as_deref().filter(|p| !p.is_empty()) {
        karat_auth::password::update_password(ctx, &name, pwd, false).await?;
    }
    Ok(name)
}

/// `karat add-system-manager`.
pub async fn add_system_manager_cmd(
    opts: &GlobalOpts,
    args: AddSystemManagerArgs,
) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    if !sites.is_empty() {
        let runner = SiteRunner::new(opts).await?;
        for site in &sites {
            let a = args.clone();
            runner
                .run(site, move |ctx| {
                    Box::pin(async move { add_system_manager(ctx, &a).await })
                })
                .await?;
        }
    }
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn argumen_admin_user() {
        let cli = Cli::try_parse_from([
            "karat",
            "set-admin-password",
            "rahasia",
            "--logout-all-sessions",
        ])
        .unwrap();
        let Command::SetAdminPassword(a) = cli.command else {
            panic!("bukan set-admin-password");
        };
        assert_eq!(a.admin_password.as_deref(), Some("rahasia"));
        assert!(a.logout_all_sessions);
        let cli = Cli::try_parse_from(["karat", "set-admin-password"]).unwrap();
        let Command::SetAdminPassword(a) = cli.command else {
            panic!("bukan set-admin-password");
        };
        assert_eq!(a.admin_password, None);

        let cli = Cli::try_parse_from([
            "karat",
            "add-system-manager",
            "sm@example.com",
            "--first-name",
            "Riset",
            "--send-welcome-email",
        ])
        .unwrap();
        let Command::AddSystemManager(a) = cli.command else {
            panic!("bukan add-system-manager");
        };
        assert_eq!(a.email, "sm@example.com");
        assert_eq!(a.first_name.as_deref(), Some("Riset"));
        assert!(a.send_welcome_email && a.password.is_none() && a.last_name.is_none());
    }
}
