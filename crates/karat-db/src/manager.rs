//! MariaDB root connection and site DB bootstrap (FR-CLI-2, DEV-60): port of `frappe/database/db_manager.py:DbManager`
//! and the SQL part of `frappe/database/mariadb/setup_db.py` (`setup_database`, `bootstrap_database`). The connection
//! is native (sqlx), so `karat new-site` does not need the `mariadb` client binary (docs/m6/newsite.md section 5.4).
//!
//! The statements here contain passwords. That is why the connection logs no statement at all
//! (`disable_statement_logging`; by default sqlx logs the SQL text of anything above 1 second at WARN), does not go
//! through this crate's query recorder, and its errors ([`ManagerError`]) never contain SQL text.
//!
//! DEV-60: the DB name, user, host, and password are escaped ([`sql_str`], [`ident`]), and
//! [`DbManager::create_database`] does not drop a DB that already exists: a drop only happens through
//! [`DbManager::drop_database`], which the caller calls explicitly.

use crate::sites::{connect_options, refuse_tls};
use karat_core::Value;
use karat_core::config::SiteConfig;
use sqlx::mysql::{MySqlConnectOptions, MySqlDatabaseError};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor, MySqlConnection};

/// Error of the root connection or the bootstrap, without SQL text.
#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    /// Server error, written like `str(MySQLdb.Error)`.
    #[error("({number}, \"{message}\")")]
    Server { number: u16, message: String },
    /// Connection, protocol, or config.
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, ManagerError>;

/// `ER_PARSE_ERROR`: its message quotes the piece of SQL after the error position.
const PARSE_ERROR: u16 = 1064;

impl From<sqlx::Error> for ManagerError {
    fn from(e: sqlx::Error) -> Self {
        let server = match &e {
            sqlx::Error::Database(d) => d.try_downcast_ref::<MySqlDatabaseError>(),
            _ => None,
        };
        match server {
            Some(d) => ManagerError::Server {
                number: d.number(),
                message: if d.number() == PARSE_ERROR {
                    "You have an error in your SQL syntax".to_owned()
                } else {
                    d.message().to_owned()
                },
            },
            None => ManagerError::Other(e.to_string()),
        }
    }
}

/// SQL string literal in `'...'` style (escapes `\` and `'`). Valid while `NO_BACKSLASH_ESCAPES` is off; [`DbManager`]
/// turns it off in its session.
pub fn sql_str(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// MariaDB identifier quoted with backticks.
pub fn ident(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}

/// DB name in `GRANT ... ON <db>.*`. There the name is a pattern with `\` escapes, so backslashes are doubled. `_` and
/// `%` stay wildcards as upstream.
fn grant_target(db: &str) -> String {
    ident(&db.replace('\\', "\\\\"))
}

/// `host or self.get_current_host()`: an empty host equals one that is not given.
fn host_or<'a>(host: Option<&'a str>, current: &'a str) -> &'a str {
    host.filter(|h| !h.is_empty()).unwrap_or(current)
}

fn account(user: &str, host: &str) -> String {
    format!("{}@{}", sql_str(user), sql_str(host))
}

async fn run(conn: &mut MySqlConnection, sql: String) -> Result<()> {
    conn.execute(sqlx::raw_sql(AssertSqlSafe(sql))).await?;
    Ok(())
}

/// Result rows as the text of the first column.
async fn first_column(conn: &mut MySqlConnection, sql: &'static str) -> Result<Vec<String>> {
    let rows = conn.fetch_all(sqlx::raw_sql(sql)).await?;
    rows.iter()
        .map(|row| {
            let row = crate::decode_row(row).map_err(|e| ManagerError::Other(e.to_string()))?;
            Ok(match row.into_iter().next() {
                Some((_, Value::Str(s))) => s,
                _ => String::new(),
            })
        })
        .collect()
}

/// `DbManager` on top of the `get_root_connection()` connection.
#[derive(Debug)]
pub struct DbManager {
    conn: MySqlConnection,
    host: String,
}

impl DbManager {
    /// Open the root connection to the MariaDB server of site `config` (socket, or host and port).
    pub async fn connect(config: &SiteConfig, user: &str, password: &str) -> Result<DbManager> {
        refuse_tls(config).map_err(|e| ManagerError::Other(e.to_string()))?;
        DbManager::open(root_options(config, user, password)).await
    }

    async fn open(options: MySqlConnectOptions) -> Result<DbManager> {
        DbManager::from_conn(options.disable_statement_logging().connect().await?).await
    }

    async fn from_conn(mut conn: MySqlConnection) -> Result<DbManager> {
        let mode = "SET SESSION sql_mode = REPLACE(@@SESSION.sql_mode, 'NO_BACKSLASH_ESCAPES', '')";
        run(&mut conn, mode.to_owned()).await?;
        let user = first_column(&mut conn, "select user()").await?;
        let host = user
            .first()
            .and_then(|u| u.split('@').nth(1))
            .unwrap_or_default()
            .to_owned();
        Ok(DbManager { conn, host })
    }

    /// `get_current_host()`: the client host as the server sees it, which a new user is limited to if no scope is
    /// given.
    pub fn current_host(&self) -> &str {
        &self.host
    }

    fn account(&self, user: &str, host: Option<&str>) -> String {
        account(user, host_or(host, &self.host))
    }

    /// `create_user(user, password, host)`. An existing user is not changed.
    pub async fn create_user(
        &mut self,
        user: &str,
        password: Option<&str>,
        host: Option<&str>,
    ) -> Result<()> {
        let password = password.filter(|p| !p.is_empty());
        let predicate =
            password.map_or_else(String::new, |p| format!(" IDENTIFIED BY {}", sql_str(p)));
        let sql = format!(
            "CREATE USER IF NOT EXISTS {}{predicate}",
            self.account(user, host)
        );
        run(&mut self.conn, sql).await
    }

    /// `delete_user(target, host)`.
    pub async fn delete_user(&mut self, user: &str, host: Option<&str>) -> Result<()> {
        let sql = format!("DROP USER IF EXISTS {}", self.account(user, host));
        run(&mut self.conn, sql).await
    }

    /// `create_database(target)`; fails (1007) if the DB already exists (see the module docs).
    pub async fn create_database(&mut self, db: &str) -> Result<()> {
        let sql = format!(
            "CREATE DATABASE {} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci",
            ident(db)
        );
        run(&mut self.conn, sql).await
    }

    /// `drop_database(target)`.
    pub async fn drop_database(&mut self, db: &str) -> Result<()> {
        run(
            &mut self.conn,
            format!("DROP DATABASE IF EXISTS {}", ident(db)),
        )
        .await
    }

    /// `grant_all_privileges(target, user, host)`; `rds` = `conf.rds_db`.
    pub async fn grant_all_privileges(
        &mut self,
        db: &str,
        user: &str,
        host: Option<&str>,
        rds: bool,
    ) -> Result<()> {
        let permissions = if rds {
            "SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, INDEX, ALTER, CREATE TEMPORARY TABLES, CREATE VIEW, EVENT, \
             TRIGGER, SHOW VIEW, CREATE ROUTINE, ALTER ROUTINE, EXECUTE, LOCK TABLES"
        } else {
            "ALL PRIVILEGES"
        };
        let sql = format!(
            "GRANT {permissions} ON {}.* TO {}",
            grant_target(db),
            self.account(user, host)
        );
        run(&mut self.conn, sql).await
    }

    /// `flush_privileges()`.
    pub async fn flush_privileges(&mut self) -> Result<()> {
        run(&mut self.conn, "FLUSH PRIVILEGES".to_owned()).await
    }

    /// `get_database_list()`.
    pub async fn get_database_list(&mut self) -> Result<Vec<String>> {
        first_column(&mut self.conn, "SHOW DATABASES").await
    }

    /// `root_conn.close()`.
    pub async fn close(self) -> Result<()> {
        Ok(self.conn.close().await?)
    }
}

/// Options of the root connection: like [`connect_options`], without a DB (the site DB may not exist yet).
fn root_options(config: &SiteConfig, user: &str, password: &str) -> MySqlConnectOptions {
    let options = MySqlConnectOptions::new()
        .host(config.db_host())
        .port(config.db_port())
        .username(user)
        .password(password)
        .charset("utf8mb4")
        .timezone(None)
        .pipes_as_concat(false)
        .no_engine_substitution(false);
    match config.db_socket() {
        Some(socket) => options.socket(socket),
        None => options,
    }
}

/// Connection of the site DB user before a `Site` can be built (the `tabSingles` table does not exist yet).
#[derive(Debug)]
pub struct SiteConnection(MySqlConnection);

impl SiteConnection {
    pub async fn connect(site: &str, config: &SiteConfig) -> Result<SiteConnection> {
        let options =
            connect_options(site, config).map_err(|e| ManagerError::Other(e.to_string()))?;
        Ok(SiteConnection(
            options.disable_statement_logging().connect().await?,
        ))
    }

    /// `select version()`.
    pub async fn server_version(&mut self) -> Result<String> {
        let rows = first_column(&mut self.0, "select version()").await?;
        Ok(rows.into_iter().next().unwrap_or_default())
    }

    /// Run a script with many statements (`DbManager.restore_database` for the framework's built-in SQL). Stops at the
    /// first error.
    pub async fn run_script(&mut self, sql: String) -> Result<()> {
        run(&mut self.0, sql).await
    }

    /// `frappe.db.get_tables(cached=False)`.
    pub async fn tables(&mut self) -> Result<Vec<String>> {
        first_column(&mut self.0, "SHOW TABLES").await
    }

    pub async fn close(self) -> Result<()> {
        Ok(self.0.close().await?)
    }
}

#[cfg(test)]
mod tests {
    //! The DB tests need `KARAT_TEST_SITES` (site `karat.localhost`, only its server address is used) and
    //! `KARAT_TEST_DB_ROOT_PASSWORD`; without both they are skipped. Test DBs and users start with `karat_m6s07_`.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::fmt::Write;
    use std::sync::{Arc, Mutex};

    fn env() -> Option<(SiteConfig, String)> {
        let sites = std::env::var_os("KARAT_TEST_SITES")?;
        let root = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
            .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
            .ok()?;
        let config =
            karat_core::config::site_config(std::path::Path::new(&sites), Some("karat.localhost"))
                .unwrap();
        Some((config, root))
    }

    /// Name of the test DB and user; the site DB name is part of it so that other runs do not collide.
    fn test_name(config: &SiteConfig, tag: &str) -> String {
        let site = config.db_name().unwrap();
        format!("karat_m6s07_{}_{tag}", site.trim_start_matches("karat_"))
    }

    /// Single quotes, backslashes, and backticks in every kind of value.
    const NASTY: &str = r"q'b\t`x";

    #[test]
    fn escape() {
        assert_eq!(sql_str(NASTY), r"'q\'b\\t`x'");
        assert_eq!(ident(NASTY), r"`q'b\t``x`");
        assert_eq!(grant_target(NASTY), r"`q'b\\t``x`");
        assert_eq!(account("a'b", r"h\"), r"'a\'b'@'h\\'");
    }

    #[test]
    fn host_scope() {
        for (host, expected) in [(None, "h"), (Some(""), "h"), (Some("%"), "%")] {
            assert_eq!(host_or(host, "h"), expected, "{host:?}");
        }
    }

    /// `db_ssl_*` is rejected before the root connection is tried: port 1 would answer with a connection error.
    #[tokio::test]
    async fn tls_rejected() {
        for key in ["db_ssl_ca", "db_ssl_cert", "db_ssl_key"] {
            let config = serde_json::json!({"db_name": "x", "db_host": "127.0.0.1", "db_port": 1, key: "/x.pem"});
            let config = SiteConfig(config.as_object().unwrap().clone());
            let root = DbManager::connect(&config, "root", "x").await.unwrap_err();
            let site = SiteConnection::connect("x", &config).await.unwrap_err();
            for e in [root, site] {
                assert!(e.to_string().starts_with(&format!("{key} is set")), "{e}");
            }
        }
    }

    /// Collects all `tracing` events as text.
    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<String>>);

    impl tracing::field::Visit for Capture {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let _ = writeln!(self.0.lock().unwrap(), "{field}={value:?}");
        }
    }

    impl tracing::Subscriber for Capture {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, attrs: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            attrs.record(&mut self.clone());
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
            values.record(&mut self.clone());
        }
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut self.clone());
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The password never gets into a log or an error. The comparison connection with sqlx's default logging proves
    /// that the capture works: there the password is logged.
    #[tokio::test]
    async fn password_is_not_logged() {
        let Some((config, root)) = env() else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
            return;
        };
        let user = test_name(&config, "log");
        let secret = "RahasiaUjiS07";
        let capture = Capture::default();
        // With a single dispatcher, `tracing` rates a callsite by the thread that calls it first; another test that
        // runs at the same time without a subscriber would switch off the sqlx callsite for the whole process.
        let _second = tracing::Dispatch::new(capture.clone());
        let guard = tracing::subscriber::set_default(capture.clone());
        let mut man = DbManager::connect(&config, "root", &root).await.unwrap();
        man.create_user(&user, Some(secret), Some("%"))
            .await
            .unwrap();
        // A syntax error from the server quotes a piece of the SQL: its message must not be passed on.
        let e = run(
            &mut man.conn,
            format!("CREATE USER x IDENTIFIED BY BY '{secret}'"),
        )
        .await
        .unwrap_err();
        assert!(matches!(e, ManagerError::Server { number: 1064, .. }));
        assert!(!format!("{e} {e:?}").contains(secret), "{e:?}");
        let quiet = std::mem::take(&mut *capture.0.lock().unwrap());
        assert!(!quiet.contains(secret), "{quiet}");

        let mut noisy = root_options(&config, "root", &root)
            .connect()
            .await
            .unwrap();
        run(
            &mut noisy,
            format!("CREATE USER IF NOT EXISTS '{user}'@'%' IDENTIFIED BY '{secret}'"),
        )
        .await
        .unwrap();
        drop(guard);
        man.delete_user(&user, Some("%")).await.unwrap();
        let noisy = capture.0.lock().unwrap();
        assert!(
            noisy.contains(secret),
            "the log capture does not work: {noisy}"
        );
    }

    /// DEV-60: a DB name, user, and password with single quotes, backslashes, and backticks work as they are, also on a
    /// server with `NO_BACKSLASH_ESCAPES`; that user can log in and create a table in its DB.
    #[tokio::test]
    async fn escaped_values() {
        let Some((config, root)) = env() else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
            return;
        };
        let name = test_name(&config, NASTY);
        let password = format!("{NASTY}\\");
        let mut conn = root_options(&config, "root", &root)
            .connect()
            .await
            .unwrap();
        run(
            &mut conn,
            "SET SESSION sql_mode = CONCAT(@@SESSION.sql_mode, ',NO_BACKSLASH_ESCAPES')".to_owned(),
        )
        .await
        .unwrap();
        let mut man = DbManager::from_conn(conn).await.unwrap();
        man.drop_database(&name).await.unwrap();
        man.delete_user(&name, Some("%")).await.unwrap();

        man.create_user(&name, Some(&password), Some("%"))
            .await
            .unwrap();
        man.create_database(&name).await.unwrap();
        man.grant_all_privileges(&name, &name, Some("%"), false)
            .await
            .unwrap();
        man.flush_privileges().await.unwrap();
        assert!(man.get_database_list().await.unwrap().contains(&name));
        let options = root_options(&config, &name, &password).database(&name);
        let outcome = async {
            let mut own = options.connect().await?;
            run(&mut own, "create table t (id int)".to_owned()).await
        }
        .await;
        // `create_database` never drops a DB that already exists.
        let again = man.create_database(&name).await;
        man.drop_database(&name).await.unwrap();
        man.delete_user(&name, Some("%")).await.unwrap();
        outcome.unwrap();
        assert!(matches!(
            again,
            Err(ManagerError::Server { number: 1007, .. })
        ));
        // The host of the login scope is escaped too: the user is created with exactly that host name.
        man.create_user(&name, None, Some("h'x")).await.unwrap();
        man.delete_user(&name, Some("h'x")).await.unwrap();
        assert!(!man.get_database_list().await.unwrap().contains(&name));
        man.close().await.unwrap();
    }
}
