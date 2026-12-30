//! Site config (FR-SITE-1), a port of `frappe/config.py::_get_site_config` and `_get_common_site_config`.
//!
//! Order: `sites/common_site_config.json`, then `sites/<site>/site_config.json` overrides it, then the environment
//! overrides `FRAPPE_DB_*` and `FRAPPE_REDIS_*`, then the default values (db_type mariadb, db_host 127.0.0.1,
//! db_port 3306, db_user = db_name and the reverse). `extra_config` (a Python hook) is not supported.

use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is invalid: {source}")]
    Invalid {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{path} is not a JSON object")]
    NotObject { path: PathBuf },
    /// `frappe.exceptions.IncorrectSitePath`
    #[error("{0} does not exist.")]
    IncorrectSitePath(String),
    /// Writing the config file failed (`open(temp_file, "w")`, `shutil.copymode`, `os.replace` in
    /// `installer.py:_update_config_file`).
    #[error("cannot write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    /// `frappe.utils.file_lock.LockTimeoutError` from `utils/synchronization.py:filelock` (lock not obtained within
    /// 30 seconds); exact upstream message.
    #[error(
        "Failed to aquire lock: {lock_name}. Lock may be held by another process.<br>Wait for it to finish. \
         Deleting the lock file {} will not release the lock.",
        path.display()
    )]
    LockTimeout { lock_name: String, path: PathBuf },
}

/// Port default `MariaDBDatabase.default_port`.
pub const MARIADB_DEFAULT_PORT: u16 = 3306;

/// Effective config of a site (or the common config without a site), as a JSON map as is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SiteConfig(pub Map<String, Json>);

impl SiteConfig {
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0.get(key).filter(|v| !v.is_null())
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Json::as_str)
    }

    /// `cint`-like: a number or a numeric string.
    pub fn int(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            Json::Number(n) => n.as_i64(),
            Json::String(s) => s.trim().parse().ok(),
            Json::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    /// `bool(frappe.conf.get(key))`: `null`, `{}`, and `[]` are falsy as in Python.
    pub fn truthy(&self, key: &str) -> bool {
        self.get(key).is_some_and(truthy_json)
    }

    pub fn db_name(&self) -> Option<&str> {
        self.str("db_name")
    }
    pub fn db_user(&self) -> Option<&str> {
        self.str("db_user")
    }
    pub fn db_password(&self) -> Option<&str> {
        self.str("db_password")
    }
    pub fn db_host(&self) -> &str {
        self.str("db_host").unwrap_or("127.0.0.1")
    }
    pub fn db_port(&self) -> u16 {
        self.int("db_port")
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or(MARIADB_DEFAULT_PORT)
    }
    pub fn db_socket(&self) -> Option<&str> {
        self.str("db_socket")
    }
}

fn read_json(path: &Path) -> Result<Map<String, Json>, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
        path: path.to_owned(),
        source,
    })?;
    match serde_json::from_str(&text).map_err(|source| ConfigError::Invalid {
        path: path.to_owned(),
        source,
    })? {
        Json::Object(m) => Ok(m),
        _ => Err(ConfigError::NotObject {
            path: path.to_owned(),
        }),
    }
}

type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

fn env_or(env: Env<'_>, key: &str) -> Option<String> {
    env(key).filter(|v| !v.is_empty())
}

fn apply_common_env_overrides(config: &mut Map<String, Json>, env: Env<'_>) {
    for (key, var, default) in [
        (
            "redis_queue",
            "FRAPPE_REDIS_QUEUE",
            "redis://127.0.0.1:11311",
        ),
        (
            "redis_cache",
            "FRAPPE_REDIS_CACHE",
            "redis://127.0.0.1:13311",
        ),
    ] {
        let value = env_or(env, var)
            .map(Json::String)
            .or_else(|| config.get(key).filter(|v| truthy_json(v)).cloned())
            .unwrap_or_else(|| Json::String(default.to_owned()));
        config.insert(key.to_owned(), value);
    }
}

/// Python's `a or b` for JSON values.
fn truthy_json(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

fn pick(env: Env<'_>, var: &str, config: &Map<String, Json>, key: &str) -> Option<Json> {
    env_or(env, var)
        .map(Json::String)
        .or_else(|| config.get(key).filter(|v| truthy_json(v)).cloned())
}

/// Content of `common_site_config.json`; empty if the file does not exist.
fn read_common(sites_path: &Path) -> Result<Map<String, Json>, ConfigError> {
    let path = sites_path.join("common_site_config.json");
    if path.exists() {
        read_json(&path)
    } else {
        Ok(Map::new())
    }
}

/// `get_common_site_config(sites_path)`.
pub fn common_site_config(sites_path: &Path) -> Result<SiteConfig, ConfigError> {
    common_site_config_with_env(sites_path, &|k| std::env::var(k).ok())
}

fn common_site_config_with_env(sites_path: &Path, env: Env<'_>) -> Result<SiteConfig, ConfigError> {
    let mut config = read_common(sites_path)?;
    apply_common_env_overrides(&mut config, env);
    Ok(SiteConfig(config))
}

/// `get_site_config(sites_path, site_path)`. `site` = None gives only the common config (with DB defaults).
pub fn site_config(sites_path: &Path, site: Option<&str>) -> Result<SiteConfig, ConfigError> {
    site_config_with_env(sites_path, site, &|k| std::env::var(k).ok())
}

fn site_config_with_env(
    sites_path: &Path,
    site: Option<&str>,
    env: Env<'_>,
) -> Result<SiteConfig, ConfigError> {
    let mut config = common_site_config_with_env(sites_path, env)?.0;
    if let Some(site) = site {
        let path = sites_path.join(site).join("site_config.json");
        if path.exists() {
            config.extend(read_json(&path)?);
        } else {
            return Err(ConfigError::IncorrectSitePath(site.to_owned()));
        }
    }
    apply_common_env_overrides(&mut config, env);

    let db_type = pick(env, "FRAPPE_DB_TYPE", &config, "db_type")
        .unwrap_or_else(|| Json::String("mariadb".into()));
    config.insert("db_type".into(), db_type);

    let socket = pick(env, "FRAPPE_DB_SOCKET", &config, "db_socket").unwrap_or(Json::Null);
    config.insert("db_socket".into(), socket);
    let host = pick(env, "FRAPPE_DB_HOST", &config, "db_host")
        .unwrap_or_else(|| Json::String("127.0.0.1".into()));
    config.insert("db_host".into(), host);
    let port = pick(env, "FRAPPE_DB_PORT", &config, "db_port")
        .and_then(|v| match v {
            Json::Number(n) => n.as_i64(),
            Json::String(s) => s.trim().parse().ok(),
            _ => None,
        })
        .unwrap_or(i64::from(MARIADB_DEFAULT_PORT));
    config.insert("db_port".into(), Json::from(port));
    let user = pick(env, "FRAPPE_DB_USER", &config, "db_user")
        .or_else(|| config.get("db_name").filter(|v| truthy_json(v)).cloned())
        .unwrap_or(Json::Null);
    config.insert("db_user".into(), user.clone());
    let password = pick(env, "FRAPPE_DB_PASSWORD", &config, "db_password").unwrap_or(Json::Null);
    config.insert("db_password".into(), password);
    let name = pick(env, "FRAPPE_DB_NAME", &config, "db_name").unwrap_or(user);
    config.insert("db_name".into(), name);

    Ok(SiteConfig(config))
}

/// Name of the lock `filelock("site_config", ...)` in `installer.py:update_site_config`.
const SITE_CONFIG_LOCK: &str = "site_config";

/// `filelock(..., timeout=30)` (`utils/synchronization.py:filelock`).
const FILELOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Default `poll_interval` of `filelock.FileLock.acquire` (0.05 seconds).
const FILELOCK_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// `installer.py:update_site_config(key, value, validate=False)` for the site in `site_dir` (`frappe.local.site_path`):
/// under the file lock `<site_dir>/locks/site_config.lock` (`filelock("site_config", is_global=False)` ->
/// `get_site_path("locks", "site_config.lock")`), read `site_config.json`, coerce the value, then write atomically
/// ([`update_config_file`]). `clear_site_config_cache()` has no equivalent here: other Karat processes re-read the
/// config after the TTL of `karat_db::Sites` (60 seconds, the same as upstream's `site_cache(ttl=60)`). A blocking
/// function (it waits up to 30 seconds for the lock); async callers use `spawn_blocking`.
pub fn update_site_config(site_dir: &Path, key: &str, value: Json) -> Result<(), ConfigError> {
    let lock = site_dir
        .join("locks")
        .join(format!("{SITE_CONFIG_LOCK}.lock"));
    with_filelock(SITE_CONFIG_LOCK, &lock, || {
        update_config_file(key, value, &site_dir.join("site_config.json"))
    })
}

/// The global variant `update_site_config(key, value, site_config_path=<sites>/common_site_config.json)`
/// (`bench set-config -g`, `commands/utils.py:set_config`): `"common_site_config" in site_config_path` makes the lock
/// global, `{bench}/config/site_config.lock` (`filelock(..., is_global=True)`). Bench = the parent of the sites
/// directory (`var/sites` -> `var/config/site_config.lock`). A missing file is an error, like upstream's
/// `open(config_file)`.
pub fn update_common_site_config(
    sites_dir: &Path,
    key: &str,
    value: Json,
) -> Result<(), ConfigError> {
    let bench = match sites_dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_owned(),
        _ => PathBuf::from("."),
    };
    let lock = bench
        .join("config")
        .join(format!("{SITE_CONFIG_LOCK}.lock"));
    with_filelock(SITE_CONFIG_LOCK, &lock, || {
        update_config_file(key, value, &sites_dir.join("common_site_config.json"))
    })
}

/// `with filelock(lock_name, timeout=30)` ([`FileLock`]). Upstream also writes an Error Log on timeout
/// (`frappe.log_error`); Karat's CLI path has no DB connection and only returns the error.
fn with_filelock<T>(
    lock_name: &str,
    lock_path: &Path,
    f: impl FnOnce() -> Result<T, ConfigError>,
) -> Result<T, ConfigError> {
    let _lock = FileLock::at(lock_name, lock_path, FILELOCK_TIMEOUT)?;
    f()
}

/// `utils/synchronization.py:filelock(lock_name, timeout=...)`: exclusive `flock` (the same as upstream's
/// `filelock.UnixFileLock`, so Karat and a bench that share a sites directory lock each other out), polled every 50 ms
/// until the timeout, then [`ConfigError::LockTimeout`]. The parent directory is created as `filelock` 3.x does; the
/// lock file is left in place after the release (`UnixFileLock` behaviour). The lock is released when this value is
/// dropped.
#[derive(Debug)]
pub struct FileLock(std::fs::File);

impl FileLock {
    /// Site lock `<site_dir>/locks/<name>.lock`. A blocking function.
    pub fn acquire(
        site_dir: &Path,
        name: &str,
        timeout: std::time::Duration,
    ) -> Result<FileLock, ConfigError> {
        let path = site_dir.join("locks").join(format!("{name}.lock"));
        FileLock::at(name, &path, timeout)
    }

    fn at(name: &str, path: &Path, timeout: std::time::Duration) -> Result<FileLock, ConfigError> {
        let io_err = |path: &Path| {
            let path = path.to_owned();
            move |source| ConfigError::Write { path, source }
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(io_err(path))?;
        let started = std::time::Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(FileLock(file)),
                Err(std::fs::TryLockError::WouldBlock) if started.elapsed() < timeout => {
                    std::thread::sleep(FILELOCK_POLL);
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err(ConfigError::LockTimeout {
                        lock_name: name.to_owned(),
                        path: std::path::absolute(path).unwrap_or_else(|_| path.to_owned()),
                    });
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(io_err(path)(e)),
            }
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // The lock is also released when the file is closed.
        let _ = self.0.unlock();
    }
}

/// The value of `key` in the config of the site `site_dir`, read fresh: `site_config.json`, or
/// `common_site_config.json` in its parent if the key is not there (the merge of `config.py:_get_site_config`). If it
/// is missing or empty, `make()` is written to `site_config.json` and returned. Reading and writing happen under the
/// same `site_config` lock, so two concurrent callers (also in different processes) get the same value. A blocking
/// function.
pub fn get_or_create_site_config_value(
    site_dir: &Path,
    key: &str,
    make: impl FnOnce() -> Json,
) -> Result<Json, ConfigError> {
    let _lock = FileLock::acquire(site_dir, SITE_CONFIG_LOCK, FILELOCK_TIMEOUT)?;
    let path = site_dir.join("site_config.json");
    let current = match (read_json(&path)?.shift_remove(key), site_dir.parent()) {
        (None, Some(sites)) => read_common(sites)?.shift_remove(key),
        (own, _) => own,
    };
    if let Some(value) = current.filter(truthy_json) {
        return Ok(value);
    }
    let value = make();
    update_config_file(key, value.clone(), &path)?;
    Ok(value)
}

/// Value coercion of `installer.py:_update_config_file`: `"0"`/`"1"` -> int, `"false"`/`"true"` -> bool, `"None"` ->
/// `None` (the key is deleted); other values as is (`"2"` stays a string, `bench set-config -p` already passes the
/// result of `ast.literal_eval`).
fn coerce_config_value(value: Json) -> Option<Json> {
    match value {
        Json::String(s) => match s.as_str() {
            "0" => Some(Json::from(0)),
            "1" => Some(Json::from(1)),
            "false" => Some(Json::Bool(false)),
            "true" => Some(Json::Bool(true)),
            "None" => None,
            _ => Some(Json::String(s)),
        },
        other => Some(other),
    }
}

/// Write a new file (or overwrite) with mode 0600, all the way to disk.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    // Before the caller's `rename`: a machine that dies afterwards does not leave an empty config.
    file.sync_all()
}

/// `installer.py:make_site_config`: write `<site_dir>/site_config.json` (`json.dumps(indent=1, sort_keys=True)`) if it
/// does not exist; `false` if it exists (its content is not touched). File mode 0600 (DEV-59; upstream follows the
/// umask).
pub fn make_site_config(site_dir: &Path, config: Map<String, Json>) -> Result<bool, ConfigError> {
    let path = site_dir.join("site_config.json");
    if path.exists() {
        return Ok(false);
    }
    let text = crate::json::as_json(&Json::Object(config));
    write_private(&path, &text).map_err(|source| ConfigError::Write { path, source })?;
    Ok(true)
}

/// `installer.py:_update_config_file(key, value, config_file)`: read the JSON file, coerce the value
/// ([`coerce_config_value`]; `"None"` deletes the key, and the file is rewritten even if the key is missing), write to
/// `<config_file>.<pid>.tmp` with `json.dumps(site_config, indent=1, sort_keys=True)` (= [`crate::json::as_json`]:
/// `ensure_ascii`, separators `", "`/`": "`, no trailing newline), copy the mode of the old file (`shutil.copymode`),
/// then `os.replace`. The temporary file is deleted if a later step fails (upstream leaves it behind; not visible from
/// outside).
fn update_config_file(key: &str, value: Json, config_file: &Path) -> Result<(), ConfigError> {
    let mut site_config = read_json(config_file)?;
    match coerce_config_value(value) {
        Some(v) => {
            site_config.insert(key.to_owned(), v);
        }
        None => {
            site_config.shift_remove(key);
        }
    }
    let text = crate::json::as_json(&Json::Object(site_config));
    let mut temp = config_file.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    let write_err = |source| ConfigError::Write {
        path: config_file.to_owned(),
        source,
    };
    // The file holds the DB password, so other users can never read it between the write and the copy of the mode.
    write_private(&temp, &text).map_err(write_err)?;
    let finish = std::fs::metadata(config_file)
        .and_then(|m| std::fs::set_permissions(&temp, m.permissions()))
        .and_then(|()| std::fs::rename(&temp, config_file));
    if let Err(e) = finish {
        let _ = std::fs::remove_file(&temp);
        return Err(write_err(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_sites(common: &str, site: Option<(&str, &str)>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "karat-config-{}-{}",
            std::process::id(),
            site.map_or("none", |s| s.0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("common_site_config.json"), common).unwrap();
        if let Some((name, body)) = site {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            std::fs::write(dir.join(name).join("site_config.json"), body).unwrap();
        }
        dir
    }

    /// `bool(frappe.conf.x)` Python: `null`, `{}`, `[]`, `""`, `0` falsy (RULE-DOC-4: `rate_limit: {}`).
    #[test]
    fn truthy_like_python() {
        let c = SiteConfig(
            serde_json::from_str(
                r#"{"n":null,"o":{},"a":[],"s":"","z":0,"t":{"limit":1},"l":[1],"b":true}"#,
            )
            .unwrap(),
        );
        for k in ["n", "o", "a", "s", "z", "tidak-ada"] {
            assert!(!c.truthy(k), "{k}");
        }
        for k in ["t", "l", "b"] {
            assert!(c.truthy(k), "{k}");
        }
    }

    #[test]
    fn site_overrides_common_and_default_db() {
        let dir = tmp_sites(
            r#"{"db_host":"db","db_port":3320,"default_site":"a.localhost"}"#,
            Some(("a.localhost", r#"{"db_name":"_abc","db_password":"x"}"#)),
        );
        let c = site_config_with_env(&dir, Some("a.localhost"), &|_| None).unwrap();
        assert_eq!(c.db_host(), "db");
        assert_eq!(c.db_port(), 3320);
        assert_eq!(c.db_name(), Some("_abc"));
        assert_eq!(c.db_user(), Some("_abc"), "db_user falls back to db_name");
        assert_eq!(c.str("db_type"), Some("mariadb"));
        assert_eq!(c.str("redis_cache"), Some("redis://127.0.0.1:13311"));
    }

    #[test]
    fn env_wins() {
        let dir = tmp_sites(
            r#"{"db_host":"db"}"#,
            Some(("b.localhost", r#"{"db_name":"_b"}"#)),
        );
        let env = |k: &str| (k == "FRAPPE_DB_HOST").then(|| "envhost".to_owned());
        let c = site_config_with_env(&dir, Some("b.localhost"), &env).unwrap();
        assert_eq!(c.db_host(), "envhost");
    }

    #[test]
    fn site_does_not_exist() {
        let dir = tmp_sites("{}", None);
        let err = site_config_with_env(&dir, Some("x.localhost"), &|_| None).unwrap_err();
        assert!(matches!(err, ConfigError::IncorrectSitePath(_)));
    }

    /// Golden `json.dumps(indent=1, sort_keys=True)` from the Python 3 stdlib for the `set-config` sequence below
    /// (docs/m5/cli.md 3.4 [C]: `"1"` -> 1, `"true"` -> true, `"2"` stays a string, `-p` object indent 1, `-p 1.5`,
    /// `"None"` deletes).
    const GOLDEN_SET_CONFIG: &str = "{\n \"db_name\": \"_x\",\n \"db_password\": \"p\",\n \"maintenance_mode\": 0,\n \
        \"research_a\": 1,\n \"research_b\": true,\n \"research_c\": \"2\",\n \"research_d\": {\n  \"x\": [\n   1,\n   \
        2\n  ],\n  \"y\": {},\n  \"z\": []\n },\n \"research_e\": \"caf\\u00e9\",\n \"research_f\": false,\n \
        \"research_g\": 1.5,\n \"research_h\": 1e+20,\n \"research_i\": null\n}";

    fn set_config_sequence(site: &Path) {
        for (k, v) in [
            ("research_a", Json::from("1")),
            ("research_b", Json::from("true")),
            ("research_c", Json::from("2")),
            (
                "research_d",
                serde_json::json!({"x": [1, 2], "y": {}, "z": []}),
            ),
            ("research_g", serde_json::json!(1.5)),
            ("research_e", Json::from("caf\u{e9}")),
            ("research_f", Json::from("false")),
            ("research_h", serde_json::json!(1e20)),
            ("research_i", Json::Null),
        ] {
            update_site_config(site, k, v).unwrap();
        }
    }

    /// `installer.py:_update_config_file`: coercion, sorted keys, indent 1, `ensure_ascii`, no trailing newline; file
    /// mode kept (`shutil.copymode`); no leftover temporary file; the lock is `<site>/locks/site_config.lock`.
    #[test]
    fn update_site_config_golden_cli() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp_sites(
            "{}",
            Some((
                "usc.localhost",
                r#"{"db_password":"p","db_name":"_x","maintenance_mode":0}"#,
            )),
        );
        let site = dir.join("usc.localhost");
        let file = site.join("site_config.json");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        set_config_sequence(&site);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), GOLDEN_SET_CONFIG);
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(site.join("locks").join("site_config.lock").is_file());

        // "None" deletes the key; a missing key still rewrites the file without an error.
        update_site_config(&site, "research_a", Json::from("None")).unwrap();
        update_site_config(&site, "tidak_ada", Json::from("None")).unwrap();
        let expected = GOLDEN_SET_CONFIG.replace(" \"research_a\": 1,\n", "");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);

        let leftovers: Vec<_> = std::fs::read_dir(&site)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    /// Coercion exactly as upstream: only the strings `"0"`, `"1"`, `"false"`, `"true"`, `"None"`; numbers/bool/null as
    /// is.
    #[test]
    fn config_value_coercion() {
        assert_eq!(coerce_config_value(Json::from("0")), Some(Json::from(0)));
        assert_eq!(coerce_config_value(Json::from("1")), Some(Json::from(1)));
        assert_eq!(coerce_config_value(Json::from("2")), Some(Json::from("2")));
        assert_eq!(
            coerce_config_value(Json::from("True")),
            Some(Json::from("True"))
        );
        assert_eq!(
            coerce_config_value(Json::from("false")),
            Some(Json::Bool(false))
        );
        assert_eq!(coerce_config_value(Json::from("None")), None);
        assert_eq!(
            coerce_config_value(Json::from("none")),
            Some(Json::from("none"))
        );
        assert_eq!(coerce_config_value(Json::Null), Some(Json::Null));
        assert_eq!(coerce_config_value(Json::from(0)), Some(Json::from(0)));
        assert_eq!(
            coerce_config_value(Json::Bool(true)),
            Some(Json::Bool(true))
        );
    }

    /// `bench set-config -g`: `common_site_config.json` in the sites directory, global lock in `<bench>/config/`; a
    /// missing file = error (`open(config_file)`).
    #[test]
    fn update_common_site_config_global() {
        // Its own temporary bench: the global lock lives in the parent of the sites directory, not in the shared
        // temp_dir.
        let bench = tmp_sites("{}", Some(("g.localhost", "{}")));
        let sites = bench.join("sites");
        std::fs::create_dir_all(&sites).unwrap();
        std::fs::write(
            sites.join("common_site_config.json"),
            r#"{"redis_cache":"redis://127.0.0.1:6320"}"#,
        )
        .unwrap();
        update_common_site_config(&sites, "research_glob", Json::from("0")).unwrap();
        assert_eq!(
            std::fs::read_to_string(sites.join("common_site_config.json")).unwrap(),
            "{\n \"redis_cache\": \"redis://127.0.0.1:6320\",\n \"research_glob\": 0\n}"
        );
        assert!(bench.join("config").join("site_config.lock").is_file());
        let missing = bench.join("g.localhost");
        let err = update_common_site_config(&missing, "k", Json::from("v")).unwrap_err();
        assert!(matches!(err, ConfigError::Io { .. }), "{err}");
        let _ = std::fs::remove_dir_all(&bench);
    }

    /// The value is looked up in the merge of the common and site config; an empty site value hides the common one, so
    /// it is still generated.
    #[test]
    fn values_from_merged_config() {
        let dir = tmp_sites(r#"{"k": "common"}"#, Some(("gab.localhost", "{}")));
        let site = dir.join("gab.localhost");
        let get = || get_or_create_site_config_value(&site, "k", || "baru".into()).unwrap();
        assert_eq!(get(), Json::from("common"));
        let path = site.join("site_config.json");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
        std::fs::write(&path, r#"{"k": ""}"#).unwrap();
        assert_eq!(get(), Json::from("baru"));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\n \"k\": \"baru\"\n}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reading and writing happen under one lock: the lock is held while `make` runs, and a second caller that starts
    /// at that moment gets the first one's value.
    #[test]
    fn value_created_under_lock() {
        use std::time::Duration;
        let dir = tmp_sites("{}", Some(("kunci.localhost", "{}")));
        let site = dir.join("kunci.localhost");
        let mut second = None;
        let first = get_or_create_site_config_value(&site, "k", || {
            let held = FileLock::acquire(&site, SITE_CONFIG_LOCK, Duration::ZERO);
            assert!(
                matches!(held, Err(ConfigError::LockTimeout { .. })),
                "{held:?}"
            );
            let (tx, rx) = std::sync::mpsc::channel();
            let site = site.clone();
            second = Some(std::thread::spawn(move || {
                let value = get_or_create_site_config_value(&site, "k", || "kedua".into()).unwrap();
                let _ = tx.send(());
                value
            }));
            assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
            "pertama".into()
        });
        assert_eq!(first.unwrap(), Json::from("pertama"));
        assert_eq!(second.unwrap().join().unwrap(), Json::from("pertama"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `filelock` held by another process/handle: wait, then `LockTimeoutError` with the upstream message; after the
    /// release the write succeeds.
    #[test]
    fn file_lock_waits_then_times_out() {
        let dir = tmp_sites("{}", Some(("lock.localhost", "{}")));
        let lock = dir
            .join("lock.localhost")
            .join("locks")
            .join("site_config.lock");
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
        let holder = std::fs::File::create(&lock).unwrap();
        holder.lock().unwrap();
        let started = std::time::Instant::now();
        let err = FileLock::acquire(
            &dir.join("lock.localhost"),
            SITE_CONFIG_LOCK,
            std::time::Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(started.elapsed() >= std::time::Duration::from_millis(200));
        let msg = err.to_string();
        assert!(
            msg.starts_with(
                "Failed to aquire lock: site_config. Lock may be held by another process.<br>Wait for it to \
                 finish. Deleting the lock file /"
            ),
            "{msg}"
        );
        assert!(
            msg.ends_with("site_config.lock will not release the lock."),
            "{msg}"
        );
        holder.unlock().unwrap();
        update_site_config(&dir.join("lock.localhost"), "k", Json::from("1")).unwrap();
    }
}
