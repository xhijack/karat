//! DB of a new site: port of `frappe/database/mariadb/setup_db.py` (`setup_database`, `bootstrap_database`,
//! `check_compatible_versions`, `get_root_connection`, `drop_user_and_database`) on top of the native connection
//! [`karat_db::manager`].

use crate::restore::Stop;
use karat_core::apps::AppFiles;
use karat_core::config::SiteConfig;
use karat_db::manager::{DbManager, SiteConnection};
use std::io::{BufRead, IsTerminal, Write};

/// The chosen root credentials (`frappe.flags.root_login`, `frappe.flags.root_password`).
#[derive(Clone)]
pub(crate) struct Root {
    user: String,
    password: String,
}

impl std::fmt::Debug for Root {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Root")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl Root {
    /// `get_root_connection()` without its connection: CLI options, `mariadb_root_*`, `root_*` in the config, then a
    /// prompt. The user without a terminal = `root`.
    pub(crate) fn resolve(
        conf: &SiteConfig,
        user: Option<&str>,
        password: Option<&str>,
    ) -> Result<Root, Stop> {
        let given = |arg: Option<&str>, keys: [&str; 2]| {
            arg.filter(|s| !s.is_empty())
                .or_else(|| {
                    keys.iter()
                        .find_map(|k| conf.str(k).filter(|s| !s.is_empty()))
                })
                .map(str::to_owned)
        };
        let user = match given(user, ["mariadb_root_login", "root_login"]) {
            Some(user) => user,
            None if std::io::stdin().is_terminal() => {
                print!("Enter mysql super user [root]: ");
                let _ = std::io::stdout().flush();
                let mut line = String::new();
                let _ = std::io::stdin().lock().read_line(&mut line);
                match line.trim() {
                    "" => "root".to_owned(),
                    user => user.to_owned(),
                }
            }
            None => "root".to_owned(),
        };
        let password = match given(password, ["mariadb_root_password", "root_password"]) {
            Some(password) => password,
            None => crate::admin::getpass::getpass("MySQL root password: ")
                .map_err(|e| Stop::Err(format!("MySQL root password: {e}")))?,
        };
        Ok(Root { user, password })
    }

    async fn connect(&self, conf: &SiteConfig) -> Result<DbManager, Stop> {
        Ok(DbManager::connect(conf, &self.user, &self.password).await?)
    }
}

/// `db_name` and `db_user` of the config. An existing `site_config.json` file is used as is, so both can be
/// missing; an empty name in `CREATE USER` means the anonymous user.
fn names(conf: &SiteConfig) -> Result<(&str, &str), Stop> {
    let name = |key: &str| {
        conf.str(key).filter(|s| !s.is_empty()).ok_or_else(|| {
            Stop::Err(format!(
                "{key} in the site config is missing or is not text"
            ))
        })
    };
    Ok((name("db_name")?, name("db_user")?))
}

/// Rejects a config that cannot be used to connect, before the prompt and the first connection (`new-site`, `restore`).
/// A `db_password` that is not text would be read as missing, and `CREATE USER` without a password opens the site DB to
/// anyone; a password that really is empty is still accepted, as upstream.
pub(crate) fn check_conf(conf: &SiteConfig) -> Result<(), Stop> {
    karat_db::refuse_tls(conf).map_err(|e| Stop::Err(e.to_string()))?;
    names(conf)?;
    if conf.truthy("db_password") && conf.db_password().is_none() {
        return Err(Stop::Err(
            "db_password in the site config is not text".to_owned(),
        ));
    }
    Ok(())
}

/// `setup_database(force, verbose, mariadb_user_host_login_scope)`. Without `force`, an existing DB stops the
/// command before anything is deleted. Deletion only happens here: [`DbManager::create_database`] itself fails if
/// that DB appears between the check and the creation.
pub(crate) async fn setup_database(
    conf: &SiteConfig,
    root: &Root,
    force: bool,
    verbose: bool,
    scope: Option<&str>,
) -> Result<(), Stop> {
    let (db_name, db_user) = names(conf)?;
    let mut man = root.connect(conf).await?;
    man.create_user(db_user, conf.db_password(), scope).await?;
    if verbose {
        println!("Created or updated user {db_user}");
    }
    if force {
        man.drop_database(db_name).await?;
    } else if man.get_database_list().await?.iter().any(|d| d == db_name) {
        println!("Database {db_name} already exists, please drop it manually or pass `--force`.");
        return Err(Stop::Exit(1));
    }
    man.create_database(db_name).await?;
    if verbose {
        println!("Created database {db_name}");
    }
    let rds = conf.truthy("rds_db");
    man.grant_all_privileges(db_name, db_user, scope, rds)
        .await?;
    man.flush_privileges().await?;
    if verbose {
        println!("Granted privileges to user {db_user} and database {db_name}");
    }
    Ok(man.close().await?)
}

/// `drop_user_and_database(db_name, db_user)`.
pub(crate) async fn drop_user_and_database(
    conf: &SiteConfig,
    root: &Root,
    db_name: &str,
    db_user: &str,
) -> Result<(), Stop> {
    let mut man = root.connect(conf).await?;
    man.drop_database(db_name).await?;
    man.delete_user(db_user, Some("%")).await?;
    man.delete_user(db_user, None).await?;
    Ok(man.close().await?)
}

/// `bootstrap_database(verbose)` with the embedded `framework_mariadb.sql`, then the helper tables of `install_db`
/// (`create_auth_table`, `create_global_search_table`, `create_user_settings_table`).
pub(crate) async fn bootstrap_database(
    site: &str,
    conf: &SiteConfig,
    apps: &AppFiles,
    verbose: bool,
) -> Result<(), Stop> {
    const SOURCE: &str = "database/mariadb/framework_mariadb.sql";
    let mut db = SiteConnection::connect(site, conf).await?;
    if let Some(warning) = version_warning(&db.server_version().await?) {
        println!("{warning}");
    }
    if verbose {
        println!("Starting database import...");
    }
    let sql = apps
        .read("frappe", SOURCE)
        .map_err(|e| Stop::Err(e.to_string()))?
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| Stop::Err(format!("frappe/{SOURCE} does not exist")))?;
    db.run_script(sql).await?;
    if verbose {
        println!("Imported from database frappe/{SOURCE}");
    }
    if !db.tables().await?.iter().any(|t| t == "tabDefaultValue") {
        println!(
            "Table 'tabDefaultValue' missing in the restored site. This happens when the backup fails to restore. \
             Please check that the file is valid\nDo go through the above output to check the exact error message \
             from MariaDB"
        );
        return Err(Stop::Exit(1));
    }
    db.run_script(crate::restore::AUX_TABLES_SQL.to_owned())
        .await?;
    Ok(db.close().await?)
}

/// `check_compatible_versions()`: a warning for servers outside 10.6 to 11.8, `None` if supported. The version is
/// printed as a Python list (`get_mariadb_version` returns `rsplit(".", 1)`), as upstream.
pub(crate) fn version_warning(version: &str) -> Option<String> {
    let base = version.split('-').next().unwrap_or_default();
    let (major, shown) = match base.rsplit_once('.') {
        Some((major, minor)) => (major, format!("['{major}', '{minor}']")),
        None => (base, format!("['{base}']")),
    };
    let parts: Result<Vec<u32>, _> = major.split('.').map(str::parse).collect();
    match parts {
        Ok(v) if v < vec![10, 6] => Some(format!(
            "Warning: MariaDB version {shown} is older than 10.6 which is not supported by Frappe"
        )),
        Ok(v) if v > vec![11, 8] => Some(format!(
            "Warning: MariaDB version {shown} is newer than 11.8 which is not yet tested with Frappe Framework."
        )),
        Ok(_) => None,
        Err(_) => Some(
            "MariaDB version compatibility checks failed, make sure you're running a supported version."
                .to_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_warning_text() {
        let older = version_warning("10.5.9-MariaDB").unwrap_or_default();
        assert_eq!(
            older,
            "Warning: MariaDB version ['10.5', '9'] is older than 10.6 which is not supported by Frappe"
        );
        assert_eq!(version_warning("10.6.0-MariaDB-log"), None);
        assert_eq!(version_warning("11.8.3-MariaDB-ubu2404"), None);
        assert_eq!(
            version_warning("12.0.2-MariaDB").unwrap_or_default(),
            "Warning: MariaDB version ['12.0', '2'] is newer than 11.8 which is not yet tested with Frappe Framework."
        );
        for bad in ["", "x.y.z", "MariaDB"] {
            assert_eq!(
                version_warning(bad).unwrap_or_default(),
                "MariaDB version compatibility checks failed, make sure you're running a supported version.",
                "{bad}"
            );
        }
    }
}
