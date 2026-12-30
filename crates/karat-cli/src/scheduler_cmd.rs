//! `karat scheduler enable|disable|pause|resume|status [-f text|json] [-v]` and the older commands `karat
//! enable-scheduler`/`karat disable-scheduler` (FR-CLI-10, M5-D9 f; port of `frappe/commands/scheduler.py:scheduler`,
//! `enable_scheduler`, `disable_scheduler`, cli.md 2.3).
//!
//! - `scheduler` only uses the first site (`get_site(context)`; global `--site`). `status`: `is_scheduler_inactive`
//!   (`maintenance_mode`, `pause_scheduler`, `disable_scheduler` of the site config, then
//!   `System Settings.enable_scheduler`) -> `Scheduler is enabled|disabled for site <s>` or
//!   `{"status": "...", "site": "..."}`; `-v`/`--verbose` prints the reason like `cprint` (only if stdout is a
//!   terminal). A site whose gate is closed (FR-CLI-12) is `disabled` too. `pause`/`resume`:
//!   `update_site_config( "pause_scheduler", state == "pause")` (bool). `enable`/`disable`: `toggle_scheduler`
//!   (`set_single_value("System Settings", "enable_scheduler", int)`, always writes) + commit. Output
//!   `Scheduler is {state}d for site <s>`.
//! - `enable-scheduler`/`disable-scheduler`: every site of `context.sites`, prints
//!   `Enabled for <s>`/`Disabled for <s>`; without a site `SiteNotSpecifiedError` after the loop.

use crate::sites::{SiteRunner, get_site, get_sites};
use crate::{CliError, GlobalOpts};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::cache::{CacheKind, Invalidation};
use karat_core::{Ctx, FrappeResult, SingleDoc, Value};
use karat_http::{GateState, gate_state};
use std::io::IsTerminal;

/// `state` (`click.Choice(["pause", "resume", "disable", "enable", "status"])`).
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerState {
    Pause,
    Resume,
    Disable,
    Enable,
    Status,
}

impl SchedulerState {
    fn as_str(self) -> &'static str {
        match self {
            SchedulerState::Pause => "pause",
            SchedulerState::Resume => "resume",
            SchedulerState::Disable => "disable",
            SchedulerState::Enable => "enable",
            SchedulerState::Status => "status",
        }
    }
}

/// `--format/-f` (`click.Choice(["json", "text"])`, default `text`).
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    Json,
    #[default]
    Text,
}

#[derive(clap::Args, Debug, Clone)]
pub struct SchedulerArgs {
    #[arg(value_enum)]
    pub state: SchedulerState,
    /// Output format.
    #[arg(short = 'f', long = "format", value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
    /// Verbose output (`-v`; `--verbose` is the same global option).
    #[arg(short = 'v')]
    pub v: bool,
}

/// `output[format].format(status=..., site=...)`.
pub fn render(format: OutputFormat, status: &str, site: &str) -> String {
    match format {
        OutputFormat::Text => format!("Scheduler is {status} for site {site}"),
        OutputFormat::Json => format!("{{\"status\": \"{status}\", \"site\": \"{site}\"}}"),
    }
}

/// The reason of `is_scheduler_inactive` with its `cprint` text (`utils/scheduler.py:153-180`), `None` = active.
pub fn inactive_reason(
    site: &str,
    conf: &karat_core::config::SiteConfig,
    ss: &SingleDoc,
) -> Option<String> {
    if conf.truthy("maintenance_mode") {
        return Some(format!("{site}: Maintenance mode is ON"));
    }
    if conf.truthy("pause_scheduler") {
        return Some(format!("{site}: frappe.conf.pause_scheduler is SET"));
    }
    if conf.truthy("disable_scheduler") {
        return Some(format!("{site}: frappe.conf.disable_scheduler is SET"));
    }
    if !ss.truthy("enable_scheduler") {
        return Some(format!("{site}: SystemSettings.enable_scheduler is UNSET"));
    }
    None
}

/// `toggle_scheduler(enable)` = `frappe.db.set_single_value("System Settings", "enable_scheduler", int(enable))`.
/// Upstream's `clear_document_cache` clears the shared Redis cache; Karat drops the Single L1 of other processes
/// through the invalidation bus after commit (and rollback, L5-02; D-13), so a running `karat serve`/`karat worker`
/// reads the new `enable_scheduler` (`is_scheduler_inactive`, the Submission Queue queue).
pub async fn toggle_scheduler(ctx: &mut Ctx, enable: bool) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let mut log = Vec::new();
    let mut env = karat_meta::query_env::CtxEnv::new(ctx);
    karat_db::query::dbutil::set_single_value(
        &mut env,
        &site,
        "System Settings",
        &[("enable_scheduler".to_owned(), Value::Int(i64::from(enable)))],
        &karat_db::query::dbutil::SetOpts::default(),
        &mut log,
    )
    .await?;
    let inv = Invalidate::Bus(Invalidation::doctype(CacheKind::Singles, "System Settings"));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
    Ok(())
}

/// `karat scheduler <state>`.
pub async fn scheduler(opts: &GlobalOpts, args: SchedulerArgs) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    let site = get_site(&sites)?.to_owned();
    match args.state {
        SchedulerState::Status => {
            let runner = SiteRunner::new(opts).await?;
            let verbose = args.v || opts.verbose;
            let reason = runner
                .run(&site, |ctx| {
                    Box::pin(async move {
                        let gate = gate_state(ctx).await?;
                        let site = &ctx.site.name;
                        let reason = inactive_reason(site, &ctx.site.config, &ctx.system_settings);
                        Ok(reason.or_else(|| {
                            (gate != GateState::Open).then(|| format!("{site}: Site is {gate:?}"))
                        }))
                    })
                })
                .await?;
            if verbose && let Some(r) = &reason {
                // `cprint`: only when called from a terminal.
                if std::io::stdout().is_terminal() {
                    println!("{r}");
                }
            }
            let status = if reason.is_some() {
                "disabled"
            } else {
                "enabled"
            };
            println!("{}", render(args.format, status, &site));
            return Ok(());
        }
        SchedulerState::Pause | SchedulerState::Resume => {
            let dir = opts.sites.join(&site);
            if !dir.join("site_config.json").is_file() {
                return Err(CliError::IncorrectSitePath(site).into());
            }
            let pause = args.state == SchedulerState::Pause;
            karat_core::config::update_site_config(&dir, "pause_scheduler", pause.into())
                .map_err(CliError::Config)?;
        }
        SchedulerState::Enable | SchedulerState::Disable => {
            let enable = args.state == SchedulerState::Enable;
            let runner = SiteRunner::new(opts).await?;
            runner
                .run(&site, move |ctx| Box::pin(toggle_scheduler(ctx, enable)))
                .await?;
        }
    }
    let status = format!("{}d", args.state.as_str());
    println!("{}", render(args.format, &status, &site));
    Ok(())
}

/// `karat enable-scheduler` / `karat disable-scheduler`.
pub async fn toggle_all(opts: &GlobalOpts, enable: bool) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    if !sites.is_empty() {
        let runner = SiteRunner::new(opts).await?;
        for site in &sites {
            runner
                .run(site, move |ctx| Box::pin(toggle_scheduler(ctx, enable)))
                .await?;
            if enable {
                println!("Enabled for {site}");
            } else {
                println!("Disabled for {site}");
            }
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
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    fn parse(args: &[&str]) -> (GlobalOpts, SchedulerArgs) {
        match Cli::try_parse_from(args) {
            Ok(Cli {
                global,
                command: Command::Scheduler(a),
            }) => (global, a),
            Ok(other) => panic!("{other:?}"),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn scheduler_arguments() {
        let (g, a) = parse(&["karat", "--site", "s1", "scheduler", "status"]);
        assert_eq!(g.site.as_deref(), Some("s1"));
        assert_eq!(
            (a.state, a.format, a.v),
            (SchedulerState::Status, OutputFormat::Text, false)
        );
        let (g, a) = parse(&["karat", "scheduler", "pause", "-f", "json", "-v"]);
        assert_eq!(
            (a.state, a.format, a.v),
            (SchedulerState::Pause, OutputFormat::Json, true)
        );
        assert!(!g.verbose);
        let (g, a) = parse(&["karat", "scheduler", "enable", "--verbose", "--site", "x"]);
        assert!(g.verbose && !a.v);
        assert_eq!(g.site.as_deref(), Some("x"));
        // A choice outside the list: usage error (click.Choice, exit 2).
        let e = Cli::try_parse_from(["karat", "scheduler", "restart"]).unwrap_err();
        assert_eq!(e.exit_code(), 2);
        let e = Cli::try_parse_from(["karat", "scheduler", "status", "-f", "yaml"]).unwrap_err();
        assert_eq!(e.exit_code(), 2);
    }

    #[test]
    fn output_matches_bench() {
        assert_eq!(
            render(OutputFormat::Text, "disabled", "rt2.localhost"),
            "Scheduler is disabled for site rt2.localhost"
        );
        assert_eq!(
            render(OutputFormat::Json, "enabled", "rt2.localhost"),
            r#"{"status": "enabled", "site": "rt2.localhost"}"#
        );
        assert_eq!(
            render(
                OutputFormat::Text,
                &format!("{}d", SchedulerState::Pause.as_str()),
                "a"
            ),
            "Scheduler is paused for site a"
        );
        assert_eq!(
            render(
                OutputFormat::Json,
                &format!("{}d", SchedulerState::Disable.as_str()),
                "a"
            ),
            r#"{"status": "disabled", "site": "a"}"#
        );
    }

    #[test]
    fn inactive_reasons_in_order() {
        let conf = |pairs: &[(&str, i64)]| {
            let mut c = karat_core::config::SiteConfig::default();
            for (k, v) in pairs {
                c.0.insert((*k).to_owned(), (*v).into());
            }
            c
        };
        let single = |v: &str| {
            let mut d = SingleDoc::new("System Settings");
            d.values
                .insert("enable_scheduler".into(), Some(v.to_owned()));
            d
        };
        let (on, off) = (single("1"), single("0"));
        assert_eq!(inactive_reason("s", &conf(&[]), &on), None);
        assert_eq!(
            inactive_reason("s", &conf(&[("maintenance_mode", 1)]), &off).unwrap(),
            "s: Maintenance mode is ON"
        );
        assert_eq!(
            inactive_reason("s", &conf(&[("pause_scheduler", 1)]), &on).unwrap(),
            "s: frappe.conf.pause_scheduler is SET"
        );
        assert_eq!(
            inactive_reason("s", &conf(&[("disable_scheduler", 1)]), &on).unwrap(),
            "s: frappe.conf.disable_scheduler is SET"
        );
        assert_eq!(
            inactive_reason("s", &conf(&[("pause_scheduler", 0)]), &off).unwrap(),
            "s: SystemSettings.enable_scheduler is UNSET"
        );
    }
}
