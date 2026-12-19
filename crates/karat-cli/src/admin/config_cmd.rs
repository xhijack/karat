//! `karat set-config KEY VALUE [-g] [-p]` (`frappe/commands/utils.py:set_config`) dan `karat set-maintenance-mode
//! on|off` (`frappe/commands/scheduler.py:set_maintenance_mode`), cli.md 2.3 dan [C] 3.4.
//!
//! Keduanya hanya menulis berkas config lewat [`karat_core::config::update_site_config`] (kunci berkas
//! `locks/site_config.lock`, koersi `"0"`/`"1"`/`"true"`/`"false"`/`"None"`, `json.dumps(indent=1, sort_keys=True)`,
//! `<f>.<pid>.tmp` + `copymode` + `os.replace`). Proses Karat yang sedang hidup membaca nilai baru sesudah TTL cache
//! config site (60 detik, `karat_db::Sites`), sama dengan upstream: request web membaca config lewat
//! `frappe/config.py:_cached_get_site_config`/`_cached_get_common_site_config` (`site_cache(ttl=60, maxsize=16)`, per
//! proses gunicorn), dan `clear_site_config_cache()` di `set_config` hanya membersihkan proses bench itu sendiri
//! (review G4 butir C5; koreksi K-M5-76).
//!
//! `-p` fail-closed (DEV-57, K-M5-76 a): int di luar i64/u64 dan float tak hingga ditolak `literal_eval`
//! ([`super::literal::LiteralError::Unsupported`], `NotImplementedError`, exit 1) sebelum berkas apa pun ditulis,
//! bukan ditulis diam-diam sebagai float.

use super::literal::{LiteralError, literal_eval};
use crate::sites::{get_site, get_sites};
use crate::{CliError, GlobalOpts};
use std::path::Path;

/// Opsi `set-config`.
#[derive(clap::Args, Debug, Clone)]
pub struct SetConfigArgs {
    pub key: String,
    pub value: String,
    /// Tulis `common_site_config.json` direktori sites (bench: cwd `sites/`).
    #[arg(short = 'g', long = "global")]
    pub global: bool,
    /// Evaluasi nilai sebagai literal Python (`ast.literal_eval`).
    #[arg(short = 'p', long = "parse")]
    pub parse: bool,
}

/// `state` `set-maintenance-mode` (`click.Choice(["on", "off"])`).
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOff {
    On,
    Off,
}

/// Opsi `set-maintenance-mode`. `--site` adalah opsi global yang sama (upstream punya `--site` lokal yang menimpa
/// `get_site(context)`).
#[derive(clap::Args, Debug, Clone)]
pub struct MaintenanceArgs {
    #[arg(value_enum)]
    pub state: OnOff,
}

/// Nilai `set-config` sebagai teks JSON: `-p` -> `ast.literal_eval(value)`, selain itu string apa adanya (koersi
/// `"0"`/`"1"`/`"true"`/`"false"`/`"None"` di `update_site_config`). Literal yang ditolak upstream: `ValueError`;
/// literal sah upstream yang tidak bisa ditulis Karat tanpa berubah: `NotImplementedError` (DEV-57). Keduanya exit 1.
pub fn config_value_json(args: &SetConfigArgs) -> Result<String, CliError> {
    if args.parse {
        return literal_eval(&args.value).map_err(|e| {
            let exc = match e {
                LiteralError::Invalid(_) => karat_core::ExcType::ValueError,
                LiteralError::Unsupported(_) => karat_core::ExcType::NotImplementedError,
            };
            CliError::Frappe(karat_core::FrappeError::new(exc, e.to_string()))
        });
    }
    Ok(karat_core::json::py_json_dumps(&args.value.clone().into()))
}

/// `update_site_config(key, value, validate=False)` untuk satu site; site tanpa `site_config.json` ->
/// `IncorrectSitePath` (bench: `frappe.init` lalu `open()` gagal). `value` = teks JSON.
fn update_site(sites: &Path, site: &str, key: &str, value: &str) -> Result<(), CliError> {
    let dir = sites.join(site);
    if !dir.join("site_config.json").is_file() {
        return Err(CliError::IncorrectSitePath(site.to_owned()));
    }
    let v = karat_core::json::orjson_loads(value).map_err(CliError::CommandFailed)?;
    karat_core::config::update_site_config(&dir, key, v).map_err(CliError::Config)
}

/// `karat set-config`.
pub fn set_config(opts: &GlobalOpts, args: &SetConfigArgs) -> Result<(), CliError> {
    let value = config_value_json(args)?;
    if args.global {
        let v = karat_core::json::orjson_loads(&value).map_err(CliError::CommandFailed)?;
        return karat_core::config::update_common_site_config(&opts.sites, &args.key, v)
            .map_err(CliError::Config);
    }
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified);
    }
    for site in &sites {
        update_site(&opts.sites, site, &args.key, &value)?;
    }
    Ok(())
}

/// `karat set-maintenance-mode on|off`: `update_site_config("maintenance_mode", 1 if on else 0)` (int; kunci tetap
/// ada sesudah `off`). Pasangan HTTP-nya `karat_http::pipeline` (S-HTTP-05, S21).
pub fn set_maintenance_mode(opts: &GlobalOpts, args: &MaintenanceArgs) -> Result<(), CliError> {
    let sites = get_sites(opts)?;
    let site = get_site(&sites)?.to_owned();
    let flag = if args.state == OnOff::On { "1" } else { "0" };
    // Int (`1 if on else 0`), bukan string `"1"`.
    update_site(&opts.sites, &site, "maintenance_mode", flag)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn argumen_set_config() {
        let cli =
            Cli::try_parse_from(["karat", "set-config", "-g", "-p", "k", "{'a': 1}"]).unwrap();
        let Command::SetConfig(a) = cli.command else {
            panic!("bukan set-config");
        };
        assert!(a.global && a.parse);
        assert_eq!((a.key.as_str(), a.value.as_str()), ("k", "{'a': 1}"));
        assert_eq!(config_value_json(&a).unwrap(), r#"{"a":1}"#);
        let a = SetConfigArgs {
            key: "k".into(),
            value: "abc".into(),
            global: false,
            parse: true,
        };
        let e = config_value_json(&a).unwrap_err();
        assert_eq!(e.exit_code(), 1);
        assert_eq!(e.to_string(), "ValueError: malformed node or string");
        // G4C-2 (K-M5-76 a, DEV-57): fail-closed, bukan float.
        for (value, msg) in [
            (
                "18446744073709551616",
                super::super::literal::INT_OUT_OF_RANGE,
            ),
            ("1e999", super::super::literal::NON_FINITE_FLOAT),
        ] {
            let a = SetConfigArgs {
                key: "k".into(),
                value: value.into(),
                global: false,
                parse: true,
            };
            let e = config_value_json(&a).unwrap_err();
            assert_eq!(e.exit_code(), 1);
            assert_eq!(e.to_string(), format!("NotImplementedError: {msg}"));
        }
    }

    #[test]
    fn argumen_maintenance() {
        let cli =
            Cli::try_parse_from(["karat", "set-maintenance-mode", "on", "--site", "s"]).unwrap();
        assert_eq!(cli.global.site.as_deref(), Some("s"));
        let Command::SetMaintenanceMode(a) = cli.command else {
            panic!("bukan set-maintenance-mode");
        };
        assert_eq!(a.state, OnOff::On);
        assert!(Cli::try_parse_from(["karat", "set-maintenance-mode", "x"]).is_err());
    }
}
