//! `karat set-admin-password [PASSWORD] [--logout-all-sessions]` (`frappe/commands/site.py:set_admin_password`,
//! `set_user_password`) and `karat add-system-manager EMAIL [--first-name] [--last-name] [--password]
//! [--send-welcome-email]` (`site.py:add_system_manager`, `frappe/utils/user.py:add_system_manager`); cli.md 2.3, [C]
//! 3.4.
//!
//! K-M5-52 (general rule of ADR 0003: a D-4 on a path with a mid-request commit is checked before the first commit):
//! - `set-admin-password` calls `utils/password.py:update_password` directly (not the User controller), so there is
//!   no Security Alert email and no D-4 on its path: upsert `__Auth`, `clear_sessions(force=True)` (a commit per
//!   session, Activity Log), then `set_value("User", ..., "last_password_reset_date", today())`.
//! - `add-system-manager` goes through the User controller: `insert` (with `--send-welcome-email` the welcome email
//!   goes to the Email Queue; without an outgoing Email Account only a message and an Error Log,
//!   `user.py:send_password_notification`) and `add_roles` (a save) without a commit in between (the new user is
//!   enabled: no `logout_user`; the password goes through `update_password` without `logout_all_sessions`). Every error
//!   (D-4 too) rolls back the whole command (`SiteRunner`).

use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};

/// Options of `set-admin-password`.
#[derive(clap::Args, Debug, Clone)]
pub struct SetAdminPasswordArgs {
    /// New password (without it: a prompt without echo per site).
    pub admin_password: Option<String>,
    /// Log out all sessions of Administrator.
    #[arg(long)]
    pub logout_all_sessions: bool,
}

/// Options of `add-system-manager`.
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

/// `frappe.db.set_value("User", user, values)` (updates `modified`/`modified_by`), then drops the user info cache.
async fn set_user_values(
    ctx: &mut Ctx,
    user: &str,
    values: &[(String, Value)],
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    // `serde_json::Value::String` (the type is inferred from `set_value`; karat-cli has no direct serde_json
    // dependency).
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

/// Body of `set_user_password` after `frappe.connect()`: `false` if the user does not exist (the caller prints the
/// message and exits with 1).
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
    let runner = SiteRunner::new(opts).await?;
    let logout = args.logout_all_sessions;
    each_site_password(
        &opts.sites,
        &sites,
        args.admin_password.as_deref(),
        |site| super::getpass::getpass(&format!("{user}'s password for {site}: ")),
        |site, pwd| {
            let runner = &runner;
            async move {
                let found = runner
                    .run(&site, move |ctx| {
                        Box::pin(async move { set_user_password(ctx, user, &pwd, logout).await })
                    })
                    .await?;
                if !found {
                    println!("User {user} does not exist");
                    crate::backup::exit_now(1);
                }
                Ok(())
            }
        },
    )
    .await
}

/// The `set_admin_password` loop: for every site `set_user_password(site, "Administrator", admin_password, ...)`, which
/// calls `frappe.init(site)` (a missing site fails before the prompt) and then
/// `while not password: password = getpass(...)` with a `password` LOCAL to the call. Without a password argument every
/// site is asked separately (G4C-3, K-M5-76; the first site's password used to be silently used for the next sites);
/// with the argument all sites use it.
async fn each_site_password<A>(
    sites_dir: &std::path::Path,
    sites: &[String],
    given: Option<&str>,
    mut ask: impl FnMut(&str) -> Result<String, super::getpass::GetpassError>,
    mut apply: impl FnMut(String, String) -> A,
) -> anyhow::Result<()>
where
    A: std::future::Future<Output = anyhow::Result<()>>,
{
    for site in sites {
        if !sites_dir.join(site).join("site_config.json").is_file() {
            return Err(CliError::IncorrectSitePath(site.clone()).into());
        }
        let mut password = given.unwrap_or_default().to_owned();
        while password.is_empty() {
            password = ask(site).map_err(CliError::from)?;
        }
        apply(site.clone(), password).await?;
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
    // `frappe.get_all("Role", fields=["name"], filters={"name": ["not in", AUTOMATIC_ROLES]})`: without a permission
    // check, default order `creation desc`.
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
    use super::each_site_password;
    use crate::admin::getpass::GetpassError;
    use crate::{Cli, Command};
    use clap::Parser;
    use std::cell::RefCell;

    /// G4C-3 (K-M5-76): without a password argument every site is asked (`set_user_password` per site with a local
    /// `password`), an empty answer is asked again (`while not password`), a site without `site_config.json` fails
    /// before the prompt.
    #[tokio::test]
    async fn password_asked_per_site() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("g4fixj-sap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for s in ["a.localhost", "b.localhost"] {
            std::fs::create_dir_all(dir.join(s)).unwrap();
            std::fs::write(dir.join(s).join("site_config.json"), "{}").unwrap();
        }
        let sites = vec!["a.localhost".to_owned(), "b.localhost".to_owned()];
        let run = async |given: Option<&str>, answers: &[&str], sites: &[String]| {
            let asked = RefCell::new(Vec::new());
            let applied = RefCell::new(Vec::new());
            let mut answers = answers.iter().map(|a| (*a).to_owned());
            let r = each_site_password(
                &dir,
                sites,
                given,
                |site| {
                    asked.borrow_mut().push(site.to_owned());
                    answers.next().ok_or(GetpassError::Eof)
                },
                |site, pwd| {
                    applied.borrow_mut().push((site, pwd));
                    async { Ok(()) }
                },
            )
            .await;
            (
                r.map_err(|e| e.to_string()),
                asked.into_inner(),
                applied.into_inner(),
            )
        };
        let (r, asked, applied) = run(None, &["p1", "", "p2"], &sites).await;
        assert_eq!(r, Ok(()));
        assert_eq!(asked, ["a.localhost", "b.localhost", "b.localhost"]);
        let pair = |s: &str, p: &str| (s.to_owned(), p.to_owned());
        assert_eq!(
            applied,
            [pair("a.localhost", "p1"), pair("b.localhost", "p2")]
        );
        let (r, asked, applied) = run(Some("x"), &[], &sites).await;
        assert_eq!(r, Ok(()));
        assert!(asked.is_empty());
        assert_eq!(
            applied,
            [pair("a.localhost", "x"), pair("b.localhost", "x")]
        );
        // stdin exhausted: EOFError, the next site is not touched.
        let (r, _, applied) = run(None, &["p1"], &sites).await;
        assert_eq!(r, Err("<stdin>: EOFError".to_owned()));
        assert_eq!(applied, [pair("a.localhost", "p1")]);
        let bad = vec!["c.localhost".to_owned()];
        let (r, asked, _) = run(None, &["p"], &bad).await;
        assert_eq!(r, Err("c.localhost does not exist.".to_owned()));
        assert!(asked.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn admin_user_arguments() {
        let cli = Cli::try_parse_from([
            "karat",
            "set-admin-password",
            "rahasia",
            "--logout-all-sessions",
        ])
        .unwrap();
        let Command::SetAdminPassword(a) = cli.command else {
            panic!("not set-admin-password");
        };
        assert_eq!(a.admin_password.as_deref(), Some("rahasia"));
        assert!(a.logout_all_sessions);
        let cli = Cli::try_parse_from(["karat", "set-admin-password"]).unwrap();
        let Command::SetAdminPassword(a) = cli.command else {
            panic!("not set-admin-password");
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
            panic!("not add-system-manager");
        };
        assert_eq!(a.email, "sm@example.com");
        assert_eq!(a.first_name.as_deref(), Some("Riset"));
        assert!(a.send_welcome_email && a.password.is_none() && a.last_name.is_none());
    }
}
