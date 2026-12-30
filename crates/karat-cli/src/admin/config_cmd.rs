//! `karat set-config KEY VALUE [-g] [-p]` (`frappe/commands/utils.py:set_config`) and `karat set-maintenance-mode
//! on|off` (`frappe/commands/scheduler.py:set_maintenance_mode`), cli.md 2.3 and [C] 3.4.
//!
//! Both only write the config file through [`karat_core::config::update_site_config`] (file lock
//! `locks/site_config.lock`, coercion of `"0"`/`"1"`/`"true"`/`"false"`/`"None"`,
//! `json.dumps(indent=1, sort_keys=True)`, `<f>.<pid>.tmp` + `copymode` + `os.replace`). A running Karat process reads
//! the new value after the TTL of the site config cache (60 seconds, `karat_db::Sites`), the same as upstream: web
//! requests read the config through `frappe/config.py:_cached_get_site_config`/`_cached_get_common_site_config`
//! (`site_cache(ttl=60, maxsize=16)`, per gunicorn process), and `clear_site_config_cache()` in `set_config` only
//! clears that bench process itself (review G4 item C5; correction K-M5-76).
//!
//! `-p` is fail-closed (DEV-57, K-M5-76 a): an int outside i64/u64 and an infinite float are rejected by `literal_eval`
//! ([`super::literal::LiteralError::Unsupported`], `NotImplementedError`, exit 1) before any file is written,
//! not silently written as a float.

use super::literal::{LiteralError, literal_eval};
use crate::sites::{get_site, get_sites};
use crate::{CliError, GlobalOpts};
use std::path::Path;

/// Options of `set-config`.
#[derive(clap::Args, Debug, Clone)]
pub struct SetConfigArgs {
    pub key: String,
    pub value: String,
    /// Write `common_site_config.json` in the sites directory (bench: cwd `sites/`).
    #[arg(short = 'g', long = "global")]
    pub global: bool,
    /// Evaluate the value as a Python literal (`ast.literal_eval`).
    #[arg(short = 'p', long = "parse")]
    pub parse: bool,
}

/// `state` `set-maintenance-mode` (`click.Choice(["on", "off"])`).
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOff {
    On,
    Off,
}

/// Options of `set-maintenance-mode`. `--site` is the same global option (upstream has a local `--site` that overrides
/// `get_site(context)`).
#[derive(clap::Args, Debug, Clone)]
pub struct MaintenanceArgs {
    #[arg(value_enum)]
    pub state: OnOff,
}

/// The `set-config` value as JSON text: `-p` -> `ast.literal_eval(value)`, otherwise the string as is (coercion of
/// `"0"`/`"1"`/`"true"`/`"false"`/`"None"` in `update_site_config`). A literal that upstream rejects: `ValueError`;
/// a literal that is valid upstream but that Karat cannot write unchanged: `NotImplementedError` (DEV-57). Both exit 1.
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

/// `update_site_config(key, value, validate=False)` for one site; a site without `site_config.json` ->
/// `IncorrectSitePath` (bench: `frappe.init`, then `open()` fails). `value` = JSON text.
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

/// `karat set-maintenance-mode on|off`: `update_site_config("maintenance_mode", 1 if on else 0)` (int; the key stays
/// present after `off`). Its HTTP counterpart is `karat_http::pipeline` (S-HTTP-05, S21).
pub fn set_maintenance_mode(opts: &GlobalOpts, args: &MaintenanceArgs) -> Result<(), CliError> {
    let sites = get_sites(opts)?;
    let site = get_site(&sites)?.to_owned();
    let flag = if args.state == OnOff::On { "1" } else { "0" };
    // An int (`1 if on else 0`), not the string `"1"`.
    update_site(&opts.sites, &site, "maintenance_mode", flag)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn set_config_arguments() {
        let cli =
            Cli::try_parse_from(["karat", "set-config", "-g", "-p", "k", "{'a': 1}"]).unwrap();
        let Command::SetConfig(a) = cli.command else {
            panic!("not set-config");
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
        // G4C-2 (K-M5-76 a, DEV-57): fail-closed, not a float.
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
    fn maintenance_arguments() {
        let cli =
            Cli::try_parse_from(["karat", "set-maintenance-mode", "on", "--site", "s"]).unwrap();
        assert_eq!(cli.global.site.as_deref(), Some("s"));
        let Command::SetMaintenanceMode(a) = cli.command else {
            panic!("not set-maintenance-mode");
        };
        assert_eq!(a.state, OnOff::On);
        assert!(Cli::try_parse_from(["karat", "set-maintenance-mode", "x"]).is_err());
    }
}
