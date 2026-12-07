//! Config site (FR-SITE-1), port `frappe/config.py::_get_site_config` dan `_get_common_site_config`.
//!
//! Urutan: `sites/common_site_config.json`, lalu `sites/<site>/site_config.json` menimpanya, lalu override
//! environment `FRAPPE_DB_*` dan `FRAPPE_REDIS_*`, lalu nilai default (db_type mariadb, db_host 127.0.0.1,
//! db_port 3306, db_user = db_name dan sebaliknya). `extra_config` (hook Python) tidak didukung.

use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path} tidak bisa dibaca: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is invalid: {source}")]
    Invalid {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{path} bukan objek JSON")]
    NotObject { path: PathBuf },
    /// `frappe.exceptions.IncorrectSitePath`
    #[error("{0} does not exist.")]
    IncorrectSitePath(String),
}

/// Port default `MariaDBDatabase.default_port`.
pub const MARIADB_DEFAULT_PORT: u16 = 3306;

/// Config efektif sebuah site (atau common bila tanpa site), sebagai map JSON apa adanya.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SiteConfig(pub Map<String, Json>);

impl SiteConfig {
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0.get(key).filter(|v| !v.is_null())
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Json::as_str)
    }

    /// `cint`-seperti: angka atau string angka.
    pub fn int(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            Json::Number(n) => n.as_i64(),
            Json::String(s) => s.trim().parse().ok(),
            Json::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    /// `bool(frappe.conf.get(key))`: `null`, `{}`, dan `[]` falsy seperti Python.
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

/// `a or b` Python untuk nilai JSON.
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

/// `get_common_site_config(sites_path)`.
pub fn common_site_config(sites_path: &Path) -> Result<SiteConfig, ConfigError> {
    common_site_config_with_env(sites_path, &|k| std::env::var(k).ok())
}

fn common_site_config_with_env(sites_path: &Path, env: Env<'_>) -> Result<SiteConfig, ConfigError> {
    let path = sites_path.join("common_site_config.json");
    let mut config = if path.exists() {
        read_json(&path)?
    } else {
        Map::new()
    };
    apply_common_env_overrides(&mut config, env);
    Ok(SiteConfig(config))
}

/// `get_site_config(sites_path, site_path)`. `site` = None memberi config common saja (dengan default DB).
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
    fn truthy_seperti_python() {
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
    fn site_menimpa_common_dan_default_db() {
        let dir = tmp_sites(
            r#"{"db_host":"db","db_port":3320,"default_site":"a.localhost"}"#,
            Some(("a.localhost", r#"{"db_name":"_abc","db_password":"x"}"#)),
        );
        let c = site_config_with_env(&dir, Some("a.localhost"), &|_| None).unwrap();
        assert_eq!(c.db_host(), "db");
        assert_eq!(c.db_port(), 3320);
        assert_eq!(c.db_name(), Some("_abc"));
        assert_eq!(c.db_user(), Some("_abc"), "db_user jatuh ke db_name");
        assert_eq!(c.str("db_type"), Some("mariadb"));
        assert_eq!(c.str("redis_cache"), Some("redis://127.0.0.1:13311"));
    }

    #[test]
    fn env_menang() {
        let dir = tmp_sites(
            r#"{"db_host":"db"}"#,
            Some(("b.localhost", r#"{"db_name":"_b"}"#)),
        );
        let env = |k: &str| (k == "FRAPPE_DB_HOST").then(|| "envhost".to_owned());
        let c = site_config_with_env(&dir, Some("b.localhost"), &env).unwrap();
        assert_eq!(c.db_host(), "envhost");
    }

    #[test]
    fn site_tidak_ada() {
        let dir = tmp_sites("{}", None);
        let err = site_config_with_env(&dir, Some("x.localhost"), &|_| None).unwrap_err();
        assert!(matches!(err, ConfigError::IncorrectSitePath(_)));
    }
}
