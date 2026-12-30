//! `karat-difftest`: runs difftest scenarios against the oracle and Karat.
//!
//! Usually called through `scripts/difftest.sh` (which restores the DBs and starts Karat) or
//! `make difftest`/`make difftest-self`. See `docs/difftest.md`.
//!
//! - `karat-difftest [ROOT]`: scenarios; `--property N` runs the filter property test (M2-D15) first,
//!   right after the script has restored the DB.
//! - `karat-difftest gen [--check]`: generator of the matrix `scenarios/read/filter/` (docs/m2/plan.md S10) and of
//!   the meta of all DocTypes `scenarios/read/meta/` (S14).
//! - `karat-difftest dbdiff`: full dbdiff of two DBs (H6, M3-D13 item 2): checksums of all tables, then the content
//!   of the tables that differ, with the rules of `scenarios/write/dbdiff.yaml`.
//! - `karat-difftest parallel --target oracle|karat --variant p1 [--n 50]`: concurrent naming test (H9, M3-D13 item
//!   3).
//!
//! Loading of scenarios (handoff of wave 1 to S4): with `--only`/`--only-exact`, a file that fails to parse or to
//! validate is only fatal when it is part of the selection; `--check` and runs without a selection stay fatal for
//! all files. `--only` matches a substring of the name (`--only desk/` also selects `write/desk/*`); `--only-exact`
//! matches the whole name and fails when that name does not exist (G1 notes section 6, review G2).

mod smoke_site;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use karat_difftest::db::{self, options_from_site, options_from_url};
use karat_difftest::dbdiff;
use karat_difftest::diff::Labels;
use karat_difftest::fsdiff::FsSource;
use karat_difftest::generator::{self, Spec as GenSpec};
use karat_difftest::guard::{self, DenyList, OracleLock};
use karat_difftest::http::Target;
use karat_difftest::logattr::KaratLog;
use karat_difftest::oracle_jobs::{OE_HTTP_PORTS, OE_SOCKETIO_PORTS, is_oe_db_name};
use karat_difftest::parallel::{self, Variant};
use karat_difftest::property::{self, LiveJudge, Spec};
use karat_difftest::report::{DirDurations, ReadTally, is_gating};
use karat_difftest::runner::{
    CacheFlush, Config, DbDiffPolicy, FilesReset, JobsProbe, Options, RedisSource, ResetDb,
    ResetSetup, ResetSide, Runner, ScenarioReport, SidesMode, WebProbe,
};
use karat_difftest::scenario::{
    GENERATED_MARK, Isolation, Loaded, PROPERTY_DIR, RISK_FROM_MILESTONE, Scenario, ValidateCtx,
    deviation_refs, milestone_rank, risk_legacy, sink_literals, validate,
};
use karat_difftest::suite::{self, FullDbdiff};
use karat_difftest::template::SmtpSink;
use sqlx::mysql::MySqlConnectOptions;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(
    name = "karat-difftest",
    about = "Differential test of Karat against the Frappe oracle",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
    /// Scenario directory.
    #[arg(default_value = "scenarios")]
    root: PathBuf,
    /// Only validate the scenario schema (no server, no database).
    #[arg(long)]
    check: bool,
    /// List the scenarios that only run on the OE (`oracle: oe`, implied by `site: fresh`), without a server or DB: one
    /// line `<name>TAB<fresh|->` per scenario, sorted by name. A scenario file that fails to load = exit 2. Used by the
    /// OE lane of `scripts/ci.sh` (R0B-3).
    #[arg(long, conflicts_with_all = ["check", "self_check", "only", "only_exact", "without_oe", "without_fresh", "without"])]
    list_oe: bool,
    /// Run against the live oracle: leave `oracle: oe` scenarios out of the selection and print their number. Without
    /// this option a selection that contains marked scenarios is rejected. Rejected against the OE and for Karat vs
    /// Karat, and when `--only`/`--only-exact` names a marked scenario.
    #[arg(long)]
    without_oe: bool,
    /// Fixture run against the OE or Karat vs Karat: leave `site: fresh` scenarios out of the selection and print their
    /// number; they run in the newsite lane (`--site fresh`). Without this option a selection that contains them is
    /// rejected. Rejected against the live oracle (`--without-oe` already leaves them out), together with
    /// `--site fresh`, and when `--only`/`--only-exact` names a fresh scenario.
    #[arg(long)]
    without_fresh: bool,
    /// Leave scenarios whose name starts with this prefix out of a whole selection and print their number (repeatable).
    /// Used by the OE-1 lane: `app/` needs the sample app to be installed and runs in `scripts/demo-parity.sh`
    /// (K-M6-70). Rejected together with `--only`/`--only-exact`, and when the prefix matches no scenario.
    #[arg(long, value_name = "PREFIX", conflicts_with_all = ["only", "only_exact"])]
    without: Vec<String>,
    /// Site of this run (M6-D11): `fixture` (KT snapshot) or `fresh` (a site made by `new-site`). `fresh` only runs
    /// `site: fresh` scenarios, only against the OE or Karat vs Karat, and restores both DBs from the newsite snapshot
    /// (explicit `DIFFTEST_PRISTINE_DB`) before every scenario.
    #[arg(long, value_enum, env = "DIFFTEST_SITE", default_value_t = RunSite::Fixture)]
    site: RunSite,
    /// SMTP sink of this run for `${smtp_host}`/`${smtp_port}` (docs/m6/interfaces.md section 14), the same on both
    /// sides.
    #[arg(long, env = "DIFFTEST_SMTP_HOST", value_name = "HOST")]
    smtp_host: Option<String>,
    #[arg(long, env = "DIFFTEST_SMTP_PORT", value_name = "PORT")]
    smtp_port: Option<String>,
    /// JSONL record of that sink (`smtp-sink --out`), read by steps with `expect_mail`.
    #[arg(long, env = "DIFFTEST_SMTP_LOG", value_name = "FILE")]
    smtp_log: Option<PathBuf>,
    /// Both sides = oracle: proves that the scenarios and the normalization pass and are deterministic.
    #[arg(long)]
    self_check: bool,
    /// Only scenarios whose name contains this text (substring; repeatable). `--only desk/` also selects
    /// `write/desk/*`: use `--only-exact` for the live oracle.
    #[arg(long = "only", value_name = "TEXT")]
    only: Vec<String>,
    /// Only scenarios with exactly this name (repeatable; combined with `--only`). A name that does not exist
    /// fails the run.
    #[arg(long = "only-exact", value_name = "NAME")]
    only_exact: Vec<String>,
    /// Scenarios with a milestone above this one still run and are reported, but they do not
    /// decide the exit code. Ignored with --self-check (everything must pass against the oracle).
    #[arg(long, value_name = "Mn")]
    milestone: Option<String>,
    #[command(flatten)]
    sides: SideArgs,
    /// Self-check: both sides are the oracle (default) or both sides are Karat (`karat`: tests the harness, e.g.
    /// `isolation: reset`, without touching the oracle).
    #[arg(long, value_enum, default_value_t = SelfTarget::Oracle, requires = "self_check")]
    self_check_target: SelfTarget,
    /// Scenario dbdiff (H6): `auto` = `write/**` and `db_diff: auto`; `all` = all scenarios except `db_diff: off`.
    #[arg(long, value_enum, env = "DIFFTEST_DBDIFF", default_value_t = DbDiffPolicy::Auto)]
    db_diff: DbDiffPolicy,
    /// Deviations document used to check `deviation` references.
    #[arg(long, default_value = "docs/deviations.md")]
    deviations: PathBuf,
    /// Write the normalized responses per step to this directory.
    #[arg(long, value_name = "DIR")]
    dump: Option<PathBuf>,
    /// Repeat the whole suite (and the property test) N times (determinism test).
    #[arg(long, default_value_t = 1)]
    repeat: u32,
    /// Time limit per request (seconds).
    #[arg(long, default_value_t = 60)]
    timeout: u64,
    /// Filter property test (M2-D15): N valid cases, oracle vs side B, before the scenarios. 0 = off.
    #[arg(long, value_name = "N", default_value_t = 0)]
    property: u32,
    /// Seed of the property test (hex, 1-64 digits, or `random`); default from the specification.
    #[arg(long, value_name = "HEX", env = "KARAT_PROPTEST_SEED")]
    seed: Option<String>,
    /// Specification of the property test (default `<ROOT>/property/filters.yaml`).
    #[arg(long, value_name = "FILE")]
    property_spec: Option<PathBuf>,
    /// Only the property test (no scenarios).
    #[arg(long)]
    property_only: bool,
    /// Password policy property test (M5-D14, S6): N cases of `test_password_strength`, oracle vs side B (or
    /// self-check), then exit without scenarios. Shares `--seed` (default `property_password::DEFAULT_SEED`).
    #[arg(long, value_name = "N", default_value_t = 0)]
    property_password: u32,
    /// Full dbdiff (H6), oracle vs Karat, within the run (K17): with `--milestone` right after the group of gated
    /// scenarios, before the scenarios above the gate; without `--milestone` after all scenarios. Failure = exit 1.
    #[arg(long, conflicts_with = "self_check")]
    full_dbdiff: bool,
    /// Karat server log (H5): D-4 lines (`Karat M1:`) are attributed to steps. Strict (`FAILED D4-LOG`) for gated
    /// scenarios when `--milestone` ≥ M4, otherwise only printed (M4-D3). Ignored in an oracle self-check.
    #[arg(long, env = "DIFFTEST_KARAT_LOG", value_name = "FILE")]
    karat_log: Option<PathBuf>,
    /// Only check the live oracle guard (K-M5-8, M5-D21; [`live_scope_fence`]) for the scenario selection, then exit
    /// without a lock and without requests: 0 = allowed, 2 = rejected. Used by `scripts/difftest.sh` before a restore.
    #[arg(long, hide = true)]
    fence_check: bool,
    /// O4 (docs/m5/ci.md 7.5, stage S3b): oracle vs Karat in order as before O4 (side A is sent and answered
    /// first, then side B). Default: both sides concurrently. A self-check is always in order. Env
    /// `DIFFTEST_SERIAL_SIDES=1`.
    // The env value uses `FalseyValueParser` (empty/`0`/`false`/`no`/`off`/`n`/`f` = false, anything else is true),
    // the same as `runner::env_flag`. The default `bool` parser of clap only accepts `true`/`false`, so
    // `DIFFTEST_SERIAL_SIDES=1` from `scripts/difftest.sh` and `ci.sh` used to fail with a clap error (exit code 2).
    #[arg(long, env = "DIFFTEST_SERIAL_SIDES", value_parser = clap::builder::FalseyValueParser::new())]
    serial_sides: bool,
    /// O5 (K-M5-58): end an H5 scenario with a marker request to Karat (`karat serve` must have the env
    /// `KARAT_LOG_BARRIER=1`) instead of the fixed pause `END_PAUSE` of 200 ms; a marker that cannot be read fails a
    /// gated scenario. Only meaningful with `--karat-log`. Env `DIFFTEST_LOG_BARRIER` (`FalseyValueParser`; turned on
    /// by `scripts/difftest.sh`, `0` = back to END_PAUSE).
    #[arg(long, env = "DIFFTEST_LOG_BARRIER", value_parser = clap::builder::FalseyValueParser::new())]
    log_barrier: bool,
}

/// Addresses and databases of both sides (used by scenario runs, `dbdiff`, and `parallel`).
#[derive(Args, Debug, Clone)]
struct SideArgs {
    #[arg(
        long,
        env = "DIFFTEST_ORACLE_URL",
        default_value = "http://127.0.0.1:8020"
    )]
    oracle_url: String,
    #[arg(long, env = "DIFFTEST_ORACLE_HOST", default_value = "oracle.localhost")]
    oracle_host: String,
    /// `mysql://root:…@127.0.0.1:3320/<db site oracle>`; required for db_check and --property.
    #[arg(long, env = "DIFFTEST_ORACLE_DB")]
    oracle_db: Option<String>,
    #[arg(
        long,
        env = "DIFFTEST_KARAT_URL",
        default_value = "http://127.0.0.1:8022"
    )]
    karat_url: String,
    #[arg(long, env = "DIFFTEST_KARAT_HOST", default_value = "karat.localhost")]
    karat_host: String,
    /// URL of the Karat database; when empty it is read from the site config in --karat-sites.
    #[arg(long, env = "DIFFTEST_KARAT_DB")]
    karat_db: Option<String>,
    #[arg(
        long,
        env = "DIFFTEST_KARAT_SITES",
        default_value = "var/sites-difftest"
    )]
    karat_sites: PathBuf,
}

impl SideArgs {
    fn oracle_db(&self) -> anyhow::Result<Option<MySqlConnectOptions>> {
        Ok(self
            .oracle_db
            .as_deref()
            .map(options_from_url)
            .transpose()?)
    }

    /// `--karat-db`, or the site config of `--karat-sites`/`--karat-host` (`None` when it cannot be read).
    fn karat_db(&self) -> anyhow::Result<Option<MySqlConnectOptions>> {
        Ok(match &self.karat_db {
            Some(url) => Some(options_from_url(url)?),
            None => options_from_site(&self.karat_sites, &self.karat_host).ok(),
        })
    }

    fn karat(&self, label: &str) -> anyhow::Result<Target> {
        Ok(Target::new(label, &self.karat_url, &self.karat_host)?)
    }

    fn oracle(&self, label: &str) -> anyhow::Result<Target> {
        Ok(Target::new(label, &self.oracle_url, &self.oracle_host)?)
    }

    /// A key of `common_site_config.json`/`site_config.json` of the Karat site (string).
    fn karat_site_value(&self, key: &str) -> Option<String> {
        let read = |p: PathBuf| -> Option<serde_json::Map<String, serde_json::Value>> {
            serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
        };
        let mut conf = read(self.karat_sites.join("common_site_config.json")).unwrap_or_default();
        conf.extend(
            read(
                self.karat_sites
                    .join(&self.karat_host)
                    .join("site_config.json"),
            )
            .unwrap_or_default(),
        );
        conf.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    }
}

/// The site that both sides of this run serve (`--site`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum RunSite {
    Fixture,
    Fresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SelfTarget {
    Oracle,
    Karat,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Generate the operator × fieldtype matrix scenarios (`scenarios/read/filter/`) and the meta of all DocTypes
    /// (`scenarios/read/meta/`).
    Gen(GenArgs),
    /// Full dbdiff (H6): compare the whole content of the oracle DB and the Karat DB (checksums, then the content of
    /// the tables that differ).
    Dbdiff(DbdiffArgs),
    /// Concurrent naming test (H9, M3-D13): N simultaneous inserts on one series key, check the names and `tabSeries`.
    Parallel(ParallelArgs),
    /// Oracle counter guard (M4-D21 c): record `tabSeries`, the Document Naming Rule counters, the autoincrement
    /// sequences, and the trace rows forbidden by M4-D4 b/g (Dashboard Settings, Notification Settings
    /// `user_nosettings`, `last_synced_on` of Dashboard Chart) of the DB `--oracle-db` (`--out`), or compare with a
    /// recording (`--compare`; different = exit 1).
    Counters(CountersArgs),
    /// Generate the deny list of DocTypes with a counter (M4-D21 d) from a DB made from the snapshot (`--db`, default
    /// the Karat DB).
    CounterDoctypes(CounterDoctypesArgs),
    /// Generate the list of the snapshot's seed documents (review G3 A-5, the seed guard is part of `counters`) from a
    /// DB made from the snapshot (`--db`, default the Karat DB).
    SeedDocs(SeedDocsArgs),
    /// Schema-aware reset of the target DB from the pristine DB (S2 M5, ci.md 7.2 O1): DML for different content, a
    /// rebuild with `CREATE TABLE … LIKE` for a different schema, sequences; `--verify-only` only checks the checksums
    /// and schema fingerprints; `--manifest` / `--write-manifest` for `fixtures/pristine-v<n>.sums`. The live oracle DB
    /// only inside a window (M5-D18 h).
    ResetDb(karat_difftest::cmd_db::ResetDbArgs),
    /// `information_schema` schema of one DB (dump) or its difference from another DB (`--against`), S2 M5.
    Schema(karat_difftest::cmd_db::SchemaArgs),
    /// Use a site made by `karat new-site` over HTTP: login, setup wizard, Desk with its assets, and ToDo (M6
    /// acceptance 1, `scripts/probe/run.sh`). The site changes: the wizard is completed.
    SmokeSite(smoke_site::SmokeSiteArgs),
    /// Test SMTP server: receives and records emails, never forwards them.
    SmtpSink(karat_difftest::smtp_sink::SmtpSinkArgs),
}

#[derive(Args, Debug)]
struct CountersArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Write the counter snapshot to this file.
    #[arg(
        long,
        value_name = "FILE",
        conflicts_with = "compare",
        required_unless_present = "compare"
    )]
    out: Option<PathBuf>,
    /// Compare the current counters with the snapshot in this file.
    #[arg(long, value_name = "FILE")]
    compare: Option<PathBuf>,
}

#[derive(Args, Debug)]
struct CounterDoctypesArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Source DB URL (default: the Karat DB from `--karat-db`/`--karat-sites`, restored from the snapshot).
    #[arg(long, value_name = "URL")]
    db: Option<String>,
    /// Target file.
    #[arg(long, default_value = guard::COUNTER_DOCTYPES_PATH)]
    out: PathBuf,
    /// Do not write: fail when the file differs from the result.
    #[arg(long)]
    check: bool,
}

#[derive(Args, Debug)]
struct SeedDocsArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// URL of a source DB that was just restored from the snapshot (default: the Karat DB from
    /// `--karat-db`/`--karat-sites`).
    #[arg(long, value_name = "URL")]
    db: Option<String>,
    /// Target file.
    #[arg(long, default_value = guard::SEED_DOCS_PATH)]
    out: PathBuf,
    /// Do not write: fail when the file differs from the result.
    #[arg(long)]
    check: bool,
}

#[derive(Args, Debug)]
struct DbdiffArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Scenario directory (rules `write/dbdiff.yaml`).
    #[arg(long, default_value = "scenarios")]
    root: PathBuf,
    #[arg(long, default_value = "docs/deviations.md")]
    deviations: PathBuf,
}

#[derive(Args, Debug)]
struct ParallelArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Target server.
    #[arg(long, value_enum)]
    target: ParallelTarget,
    /// Variant (repeatable).
    #[arg(long, value_enum, required = true)]
    variant: Vec<Variant>,
    /// Number of concurrent requests.
    #[arg(long, default_value_t = 50)]
    n: usize,
    /// At most K requests open at once; the rest are sent as soon as a response is received (K19: imitates the queue of
    /// the oracle's gunicorn, `workers × threads`, for Karat). Without this option all n are released at the same time.
    #[arg(long, env = "DIFFTEST_PARALLEL_IN_FLIGHT", value_name = "K")]
    in_flight: Option<usize>,
    /// Time limit per request (seconds).
    #[arg(long, default_value_t = 60)]
    timeout: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ParallelTarget {
    Oracle,
    Karat,
}

#[derive(Args, Debug)]
struct GenArgs {
    /// Generator specification (repeatable; default all specifications in `crates/karat-difftest/matrix/`).
    #[arg(long, default_values = generator::DEFAULT_SPECS)]
    matrix: Vec<PathBuf>,
    /// Scenario directory.
    #[arg(long, default_value = "scenarios")]
    root: PathBuf,
    /// Do not write: fail when a committed file differs from the generator result (CI stage `rust`).
    #[arg(long)]
    check: bool,
    /// Deviations document used to validate the generated scenarios.
    #[arg(long, default_value = "docs/deviations.md")]
    deviations: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // H6 (M4-D12, acceptance 5.7): the `current_thread` runtime runs parsing, normalization, `diff`, and the drop of
    // bodies on the thread that calls `block_on`, so the whole command runs on a thread with the stack `BIG_STACK` (64
    // MiB).
    match karat_difftest::normalize::on_big_stack("karat-difftest", move || dispatch(&cli)) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("karat-difftest: {e}");
            ExitCode::from(2)
        }
    }
}

fn dispatch(cli: &Cli) -> ExitCode {
    let res = match &cli.cmd {
        Some(Cmd::Gen(args)) => run_gen(args),
        Some(Cmd::Dbdiff(args)) => run_dbdiff(args),
        Some(Cmd::Parallel(args)) => run_parallel(args),
        Some(Cmd::Counters(args)) => run_counters(args),
        Some(Cmd::CounterDoctypes(args)) => run_counter_doctypes(args),
        Some(Cmd::SeedDocs(args)) => run_seed_docs(args),
        Some(Cmd::ResetDb(args)) => karat_difftest::cmd_db::run_reset_db(args),
        Some(Cmd::Schema(args)) => karat_difftest::cmd_db::run_schema(args),
        Some(Cmd::SmokeSite(args)) => smoke_site::run(args),
        Some(Cmd::SmtpSink(args)) => karat_difftest::smtp_sink::run(args),
        None => run(cli),
    };
    match res {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("karat-difftest: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run_gen(args: &GenArgs) -> anyhow::Result<bool> {
    let ctx = ValidateCtx {
        deviations_doc: std::fs::read_to_string(&args.deviations).ok(),
    };
    let mut outs = std::collections::HashSet::new();
    let mut ok = true;
    for path in &args.matrix {
        let spec = GenSpec::load(path)?;
        let out = spec.out().trim_matches('/').to_owned();
        if !outs.insert(out.clone()) {
            bail!(
                "two specifications write to {out}: files generated by one would be seen as stale by the other"
            );
        }
        let source = path.to_string_lossy().replace('\\', "/");
        let generated = spec.generate(&source)?;
        generator::validate_generated(&generated, &ctx)?;
        if args.check {
            let d = generator::diff_tree(&args.root, &out, &generated)?;
            for (what, list) in [
                ("missing", &d.missing),
                ("differs", &d.changed),
                ("stale", &d.stale),
            ] {
                for f in list {
                    eprintln!("gen --check: {f} {what}");
                }
            }
            if d.is_empty() {
                println!(
                    "gen --check: {} files in {out} match {}",
                    generated.files.len(),
                    path.display()
                );
            } else {
                ok = false;
            }
            continue;
        }
        let d = generator::write_tree(&args.root, &out, &generated)?;
        println!(
            "gen: {} files in {}/{out} (new {}, changed {}, deleted {})",
            generated.files.len(),
            args.root.display(),
            d.missing.len(),
            d.changed.len(),
            d.stale.len()
        );
    }
    if args.check {
        let literals = tree_sink_literals(&args.root)?;
        if !literals.is_empty() {
            for l in &literals {
                eprintln!("gen --check: {l}");
            }
            bail!(
                "{} literal SMTP addresses in scenarios (use `${{smtp_host}}`/`${{smtp_port}}`)",
                literals.len()
            );
        }
    }
    if !ok {
        eprintln!(
            "gen --check: run `cargo run -q -p karat-difftest -- gen`, then commit the result"
        );
    }
    Ok(ok)
}

/// Literal SMTP sink addresses in all scenarios of `root`, hand-written and generated (S3, plan 3.2).
fn tree_sink_literals(root: &Path) -> anyhow::Result<Vec<String>> {
    let (all, broken) = load_scenarios(root)?;
    if let Some((_, e)) = broken.first() {
        bail!("{} scenario files failed to load: {e}", broken.len());
    }
    Ok(all
        .iter()
        .flat_map(|l| {
            sink_literals(&l.scenario)
                .into_iter()
                .map(|e| format!("{}: {e}", l.path.display()))
        })
        .collect())
}

fn run(cli: &Cli) -> anyhow::Result<bool> {
    let (all, broken) = load_scenarios(&cli.root)?;
    if cli.list_oe {
        print!("{}", oe_list(&all, &broken).map_err(anyhow::Error::msg)?);
        return Ok(true);
    }
    let ctx = ValidateCtx {
        deviations_doc: std::fs::read_to_string(&cli.deviations).ok(),
    };
    // `--only`/`--only-exact`: only selected files are fatal (wave 1 handoff); `--check` is always global.
    let sel = Selection {
        substrings: &cli.only,
        exact: &cli.only_exact,
    };
    let scoped = !sel.is_empty() && !cli.check;
    let picked = |rel: &str| !scoped || sel.matches(rel);
    let mut problems: Vec<String> = broken
        .iter()
        .filter(|(rel, _)| picked(rel))
        .map(|(_, e)| e.clone())
        .collect();
    let chosen: Vec<Loaded> = all
        .iter()
        .filter(|l| picked(&l.rel) || picked(&l.scenario.name))
        .cloned()
        .collect();
    problems.extend(validate(&chosen, &ctx));
    // M4-D21 d: `isolation: shared` scenarios of M4+ do not insert directly into a DocType with a counter.
    let deny = DenyList::embedded().map_err(anyhow::Error::msg)?;
    let deny_rep = guard::deny_check(&chosen, &deny);
    problems.extend(deny_rep.problems);
    let dbdiff_cfg = dbdiff::Config::load(&cli.root).map_err(anyhow::Error::msg)?;
    problems.extend(
        dbdiff_cfg
            .problems(ctx.deviations_doc.as_deref())
            .into_iter()
            .map(|p| format!("{}: {p}", cli.root.join(dbdiff::CONFIG_FILE).display())),
    );
    if !problems.is_empty() {
        for p in &problems {
            eprintln!("{p}");
        }
        bail!("{} problems in scenarios", problems.len());
    }
    let skipped = broken.len() - broken.iter().filter(|(rel, _)| picked(rel)).count();
    if skipped > 0 {
        eprintln!("warning: {skipped} scenario files outside --only failed to load (ignored)");
    }
    let spec_path = cli
        .property_spec
        .clone()
        .unwrap_or_else(|| Spec::default_path(&cli.root));
    if cli.check {
        let steps: usize = all.iter().map(|l| l.scenario.steps.len()).sum();
        println!("{} valid scenarios ({steps} steps)", all.len());
        println!(
            "dbdiff rules valid: {} ({} tables)",
            cli.root.join(dbdiff::CONFIG_FILE).display(),
            dbdiff_cfg.tables.len()
        );
        println!("{}", ReadTally::from_loaded(&all).render(false));
        for (dev, steps) in deviation_refs(&all) {
            println!("{dev}: {} steps ({})", steps.len(), steps.join(", "));
        }
        let loose = realtime_without_assertion(&all);
        println!(
            "realtime without a per-side assertion (review G1 B-1; add `require` or `expect_none`): {} steps{}",
            loose.len(),
            if loose.is_empty() {
                String::new()
            } else {
                format!(" ({})", loose.join(", "))
            }
        );
        println!(
            "counter deny list (M4-D21 d): {} DocTypes; {} shared scenarios before M4 insert into DocTypes \
             with a counter (to the oracle only within a restore){}",
            deny.entries.len(),
            deny_rep.legacy.len(),
            if deny_rep.legacy.is_empty() {
                String::new()
            } else {
                format!(": {}", deny_rep.legacy.join(", "))
            }
        );
        let risky = risk_legacy(&all);
        println!(
            "M5-D5 c risk steps in scenarios before M{RISK_FROM_MILESTONE} (legacy, recorded without being rejected): \
             {} steps{}",
            risky.len(),
            if risky.is_empty() {
                String::new()
            } else {
                format!(" ({})", risky.join("; "))
            }
        );
        let ddl: Vec<&str> = all
            .iter()
            .filter(|l| l.scenario.ddl)
            .map(|l| l.scenario.name.as_str())
            .collect();
        println!(
            "ddl: true scenarios (gate window/OE, M5-D5 c): {}{}",
            ddl.len(),
            if ddl.is_empty() {
                String::new()
            } else {
                format!(" ({})", ddl.join(", "))
            }
        );
        let marked = oe_marked(&all);
        println!(
            "oracle: oe scenarios (OE lane only, R0B-3): {}{}",
            marked.len(),
            if marked.is_empty() {
                String::new()
            } else {
                format!(" ({})", marked.join(", "))
            }
        );
        if spec_path.exists() {
            let spec = Spec::load(&spec_path)?;
            let p = spec.problems();
            if !p.is_empty() {
                bail!("{}: {}", spec_path.display(), p.join("; "));
            }
            println!(
                "property specification valid: {} ({} DocTypes)",
                spec_path.display(),
                spec.doctypes.len()
            );
        }
        return Ok(true);
    }
    let selected: Vec<_> = chosen
        .iter()
        .filter(|l| sel.is_empty() || sel.matches(&l.scenario.name))
        .collect();
    let missing = sel.missing_exact(selected.iter().map(|l| l.scenario.name.as_str()));
    if !missing.is_empty() {
        bail!("--only-exact: no scenario named: {}", missing.join(", "));
    }
    if selected.is_empty() && !cli.property_only {
        bail!("no scenario matches");
    }
    let (selected, without) = without_prefix(selected, &cli.without).map_err(anyhow::Error::msg)?;
    if cli.property_only && cli.property == 0 {
        bail!("--property-only requires --property N");
    }

    let sides = &cli.sides;
    let karat_self = cli.self_check && cli.self_check_target == SelfTarget::Karat;
    // M5-D18 h item 2: the oracle side = the live oracle (default) or an explicit OE (`DIFFTEST_ORACLE_KIND=oe`).
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let kind = oracle_kind(&env, sides).map_err(anyhow::Error::msg)?;
    let live = !karat_self && kind == OracleKind::Live;
    // K-M5-8, K-M5-14 (M5-D21): the live oracle scope guard, before the oracle lock and before any request. The
    // property tests (`--property-only`, `--property-password`) do not run selected scenarios.
    let runs_scenarios = !cli.property_only && cli.property_password == 0;
    // R0B-3: `oracle: oe` scenarios are never sent to the live oracle; before the scope guard, the lock, and requests.
    let selected = if runs_scenarios {
        oe_fence(selected, live, cli.without_oe, sel.is_empty())
    } else {
        without_oe_target(live, cli.without_oe).map(|()| (selected, None))
    };
    let (selected, oe_excluded) = selected.map_err(anyhow::Error::msg)?;
    without_fresh_target(cli.site, live, cli.without_fresh).map_err(anyhow::Error::msg)?;
    let (selected, other_site) = if runs_scenarios {
        site_select(selected, cli.site, live, cli.without_fresh, sel.is_empty())
            .map_err(anyhow::Error::msg)?
    } else if cli.site == RunSite::Fresh {
        bail!(
            "--site fresh is only for scenarios, not the property test (its catalog comes from the KT fixture)"
        );
    } else {
        (selected, None)
    };
    if cli.site == RunSite::Fresh && cli.property > 0 {
        bail!(
            "--site fresh does not run the property test (its catalog comes from the KT fixture)"
        );
    }
    let fenced: Vec<&Loaded> = if runs_scenarios {
        selected.clone()
    } else {
        Vec::new()
    };
    let inside_window = karat_difftest::fsrestore::inside_oracle_window();
    let not_run = live_scope_fence(&fenced, live, inside_window).map_err(anyhow::Error::msg)?;
    if cli.fence_check {
        println!(
            "live oracle guard (M5-D21): allowed ({}; {} scenarios selected)",
            if !live {
                "the oracle side is not the live oracle"
            } else if inside_window {
                "inside the oracle window"
            } else {
                "only read/ and www/"
            },
            fenced.len()
        );
        return Ok(true);
    }
    if let Some(n) = oe_excluded {
        println!("oracle: oe: {n} scenarios are run in the OE lane");
    }
    for (prefix, n) in cli.without.iter().zip(without) {
        println!("--without {prefix}: {n} scenarios excluded from this run");
    }
    match (cli.site, other_site) {
        (RunSite::Fresh, Some(n)) => println!(
            "site: fresh (M6-D11): {} scenarios; {n} scenarios for the fixture site are not part of this run",
            selected.len()
        ),
        (RunSite::Fixture, Some(n)) => {
            println!("site: fresh: {n} scenarios are run in the newsite lane (--site fresh)");
        }
        (_, None) => {}
    }
    if !not_run.is_empty() {
        println!(
            "live oracle guard (M5-D21): {} isolation: reset/ddl scenarios NOT-RUN outside the oracle window \
             (no request; reported as failed): {}",
            not_run.len(),
            not_run.join(", ")
        );
    }
    let gate = match (&cli.milestone, cli.self_check) {
        (_, true) | (None, _) => None,
        (Some(m), false) => {
            Some(milestone_rank(m).with_context(|| format!("invalid --milestone `{m}`"))?)
        }
    };
    if let Some(m) = require_karat_log(gate, cli.karat_log.is_some(), cli.property_only) {
        bail!("{m}");
    }

    // M4-D21 a: a run that calls the live oracle holds the shared lock until it is done; the OE does not (M5-D21).
    let _oracle_lock = if live { Some(oracle_lock()?) } else { None };
    let oracle_db = sides.oracle_db()?;
    let (mut oracle, a_db) = if karat_self {
        (sides.karat("karat")?, sides.karat_db()?)
    } else {
        (sides.oracle("oracle")?, oracle_db.clone())
    };
    let (mut karat, karat_db) = match (cli.self_check, karat_self) {
        (true, true) => (sides.karat("karat#2")?, a_db.clone()),
        (true, false) => (sides.oracle("oracle#2")?, oracle_db.clone()),
        _ => (sides.karat("karat")?, sides.karat_db()?),
    };
    // G2-fix-c: the OE's socket.io on its own port (`DIFFTEST_ORACLE_SOCKETIO`) for every side that is an OE.
    if let OracleKind::Oe(OeTarget {
        socketio: Some(addr),
        ..
    }) = &kind
        && !karat_self
    {
        oracle.socketio_addr = Some(addr.clone());
        if cli.self_check {
            karat.socketio_addr = Some(addr.clone());
        }
        println!("OE socket.io: {addr} (DIFFTEST_ORACLE_SOCKETIO)");
    }
    let run_id = format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    println!(
        "difftest {}: {} ({}) vs {} ({}), {} scenarios, run {run_id}",
        if karat_self {
            "self-check Karat"
        } else if cli.self_check {
            "self-check"
        } else {
            "oracle vs Karat"
        },
        oracle.addr,
        oracle.host,
        karat.addr,
        karat.host,
        if cli.property_only { 0 } else { selected.len() }
    );
    if let Some(m) = &cli.milestone
        && gate.is_some()
    {
        println!("gate milestone: {m} (scenarios above it do not affect the exit code)");
    }
    if let OracleKind::Oe(oe) = &kind
        && !karat_self
    {
        println!(
            "oracle side: OE (M5-D18 h): DB {}, Redis {}, files {}; no live oracle lock and no counter guard",
            oe.db,
            oe.redis,
            oe.files.display()
        );
    }
    let reset = reset_setup(cli, karat_self, &kind, &oracle_db, &a_db, &karat_db)?;
    match &reset {
        Some(r) => println!(
            "isolation: reset: pristine {} (side A: {}, side B: {})",
            r.pristine,
            describe_side(&r.sides[0]),
            describe_side(&r.sides[1])
        ),
        None => println!("isolation: reset: not configured (DIFFTEST_RESET)"),
    }
    if cli.site == RunSite::Fresh {
        let explicit = env("DIFFTEST_PRISTINE_DB").is_some();
        let r = fresh_reset(reset.as_ref(), explicit).map_err(anyhow::Error::msg)?;
        if let ResetDb::Mysql(admin) = &r.admin {
            check_fresh_pristine(admin, &r.pristine)?;
        }
        println!(
            "newsite snapshot: {} (no KT fixture DocTypes); restored to both sides before every scenario",
            r.pristine
        );
    }
    let cfg = Config {
        a: oracle,
        b: karat,
        a_db,
        b_db: karat_db,
        dump_dir: cli.dump.clone(),
        run_id,
        timeout: Duration::from_secs(cli.timeout),
        self_check: cli.self_check,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut opts = Options::from_env(&cfg.run_id);
    opts.db_diff = cli.db_diff;
    let set = |v: &'_ Option<String>| v.clone().filter(|v| !v.is_empty());
    opts.smtp = SmtpSink::parse(
        set(&cli.smtp_host).as_deref(),
        set(&cli.smtp_port).as_deref(),
    )
    .map_err(anyhow::Error::msg)?;
    opts.smtp_log = cli.smtp_log.clone().filter(|p| !p.as_os_str().is_empty());
    if let Some(s) = &opts.smtp {
        println!("SMTP sink (both sides): {}:{}", s.host, s.port);
    }
    opts.serial_sides = cli.serial_sides;
    let opts_cfg = std::sync::Arc::new(dbdiff_cfg);
    opts.dbdiff_cfg = opts_cfg.clone();
    opts.reset = reset;
    // H2: source of the `fs_check` files per side (oracle: backend container, read only; Karat: local site directory).
    let karat_fs = || FsSource::Local {
        site_dir: sides.karat_sites.join(&sides.karat_host),
    };
    let oracle_fs = || match &kind {
        OracleKind::Oe(oe) => FsSource::Local {
            site_dir: oe.files.clone(),
        },
        OracleKind::Live => FsSource::OracleCompose {
            project: opts
                .oracle_compose
                .clone()
                .unwrap_or_else(|| karat_difftest::oracle_jobs::DEFAULT_ORACLE_COMPOSE.to_owned()),
            site_dir: format!(
                "{}/{}",
                karat_difftest::fsrestore::ORACLE_SITES_DIR,
                sides.oracle_host
            ),
        },
    };
    // H5: D-4 log attribution only when there is a Karat side.
    opts.karat_log = cli
        .karat_log
        .clone()
        .filter(|_| !cli.self_check || karat_self)
        .map(|path| KaratLog {
            path,
            gate,
            barrier: cli.log_barrier,
        });
    let karat_log_on = opts.karat_log.is_some();
    if let Some(k) = &opts.karat_log {
        println!(
            "Karat log: {} (D-4 attribution {}; end of scenario: {})",
            k.path.display(),
            k.mode(),
            k.end_mode()
        );
    }
    opts.fs = match (cli.self_check, karat_self) {
        (true, true) => [Some(karat_fs()), Some(karat_fs())],
        (true, false) => [Some(oracle_fs()), Some(oracle_fs())],
        _ => [Some(oracle_fs()), Some(karat_fs())],
    };
    if karat_self {
        // There is no oracle in this run: no RQ job queue; the encryption key comes from the Karat site config.
        opts.jobs = JobsProbe::Off;
        opts.web = WebProbe::Off;
        opts.oracle_compose = None;
        if opts.encryption_key.is_none() {
            opts.encryption_key = sides.karat_site_value("encryption_key");
        }
    } else if let OracleKind::Oe(oe) = &kind {
        // OE: RQ queue over TCP to the OE's Redis, without docker compose; the encryption key from the OE's
        // `site_config.json`.
        if !matches!(opts.jobs, JobsProbe::Off) {
            opts.jobs = JobsProbe::Redis(oe.redis.clone());
        }
        opts.oracle_compose = None;
        if opts.encryption_key.is_none()
            && let (Some(sites), Some(site)) = (oe.files.parent(), oe.files.file_name())
        {
            opts.encryption_key = db::encryption_key_from_site(sites, &site.to_string_lossy())
                .ok()
                .flatten();
        }
    }
    // G2-fix-c: Redis source of `redis_check` per side (key `<db>|<key>`, read only).
    let karat_redis = |db: &Option<MySqlConnectOptions>| -> Option<RedisSource> {
        let addr = sides
            .karat_site_value("redis_cache")
            .and_then(|u| dbdiff::karat_redis_addr(&u).ok())?;
        Some(RedisSource::Tcp {
            addr,
            db: db.as_ref().and_then(db::database_name)?,
        })
    };
    let oracle_redis = || -> Option<RedisSource> {
        let db = cfg.a_db.as_ref().and_then(db::database_name)?;
        match &kind {
            OracleKind::Oe(oe) => Some(RedisSource::Tcp {
                addr: oe.redis.clone(),
                db,
            }),
            OracleKind::Live => Some(RedisSource::OracleCompose {
                project: env("DIFFTEST_ORACLE_COMPOSE").unwrap_or_else(|| {
                    karat_difftest::oracle_jobs::DEFAULT_ORACLE_COMPOSE.to_owned()
                }),
                db,
            }),
        }
    };
    opts.redis = match (cli.self_check, karat_self) {
        (true, true) => [karat_redis(&cfg.a_db), karat_redis(&cfg.b_db)],
        (true, false) => [oracle_redis(), oracle_redis()],
        _ => [oracle_redis(), karat_redis(&cfg.b_db)],
    };
    // W5: the job queue of the Karat side (`jobs_karat::select`, body from S10) is awaited concurrently with the
    // oracle queue.
    if !cli.self_check || karat_self {
        opts.karat_jobs =
            karat_difftest::jobs_karat::select(&karat_difftest::jobs_karat::KaratJobsTarget {
                db: cfg.b_db.as_ref().and_then(db::database_name),
                redis_url: sides.karat_site_value("redis_cache"),
            });
    }
    // Review G1 B-5: legacy shared scenarios that insert into a DocType with a counter are not sent to a live oracle
    // that this run does not restore (the same as `isolation: reset`); the list comes from `guard::deny_check` above.
    let restore_all = std::env::var("DIFFTEST_RESTORE").is_ok_and(|v| v == "all");
    if live && !restore_all {
        opts.counter_refuse = deny_rep.legacy_rels.iter().cloned().collect();
    }
    let mut runner = Runner::with_options(cfg, opts);
    println!(
        "sides A/B: {}",
        match runner.sides_mode() {
            SidesMode::Concurrent => {
                "concurrent (O4, docs/m5/ci.md 7.5; --serial-sides/DIFFTEST_SERIAL_SIDES=1 to run in order)"
            }
            SidesMode::Serial =>
                "in order (--serial-sides/DIFFTEST_SERIAL_SIDES, the O4 fallback path)",
            SidesMode::SelfCheck => "in order (self-check: one oracle serves both sides)",
        }
    );
    // K-M6-13: `seed:` leftovers of a run that was killed, before the property test and the first scenario.
    let left = rt.block_on(runner.restore_seed_leftovers(live));
    for l in left.map_err(anyhow::Error::msg)? {
        println!("{l}");
    }
    let mut ok = true;
    // M5-D14 (S6): `--property-password N` runs on its own (without scenarios) under the same oracle lock.
    if cli.property_password > 0 {
        let popts = karat_difftest::property_password::Options::new(
            cli.property_password,
            cli.seed.as_deref(),
        )?;
        for round in 0..cli.repeat.max(1) {
            println!(
                "\n### property password{}: {} cases, seed {} (rerun: --property-password {} --seed {})",
                if cli.repeat > 1 {
                    format!(" round {}/{}", round + 1, cli.repeat)
                } else {
                    String::new()
                },
                popts.cases,
                popts.seed_hex,
                popts.cases,
                popts.seed_hex
            );
            let rep = rt.block_on(karat_difftest::property_password::drive(
                &mut runner,
                &spec_path,
                &popts,
                &mut |l| println!("{l}"),
            ))?;
            print!("{}", rep.render(&popts.seed_hex));
            println!(
                "  => property password {}",
                if rep.ok() { "PASSED" } else { "FAILED" }
            );
            ok &= rep.ok();
        }
        return Ok(ok);
    }
    // Review G3 A-5 (the guard of M4-D21 c in the runner, not only in scripts/difftest.sh): a run that uses the live
    // oracle without a restore (not DIFFTEST_RESTORE=all) and has --oracle-db records the counters and the seed
    // summary before the scenarios and compares them after the suite. A shared scenario that writes a seed (e.g.
    // `save_report` `kt4-report-limited`, the S9 incident) passes the comparison between the sides because both write
    // the same thing; here the run fails with "the oracle counter/seed shifted".
    let live_guard = match (&oracle_db, !live || restore_all) {
        (Some(o), false) => {
            let before = rt.block_on(async {
                let mut conn = db::connect(o).await?;
                guard::read_counters(&mut conn).await
            })?;
            println!(
                "live oracle counter/seed guard: {} entries recorded (M4-D21 c, review G3 A-5)",
                before.entries.len()
            );
            Some((o.clone(), before))
        }
        _ => None,
    };

    let property_start = std::time::Instant::now();
    if cli.property > 0 {
        let spec = Spec::load(&spec_path)?;
        let opts_db = oracle_db
            .as_ref()
            .context("--property requires --oracle-db (value catalog from the oracle DB)")?;
        let (seed_hex, seed) = property::parse_seed(cli.seed.as_deref().unwrap_or(&spec.seed))?;
        let cat = rt.block_on(property::load_catalog(&spec, opts_db))?;
        let gating = is_gating(&spec.milestone, gate);
        for round in 0..cli.repeat.max(1) {
            let unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let opts = property::Options {
                cases: cli.property,
                seed_hex: seed_hex.clone(),
                seed,
                max_shrink_iters: spec.max_shrink_iters,
                skip_timespan: property::near_midnight_jakarta(unix),
            };
            println!(
                "\n### property test{}: {} cases, seed {seed_hex} (rerun: --property {} --seed {seed_hex}), \
                 {} DocTypes, {} fields, milestone {}{}",
                if cli.repeat > 1 {
                    format!(" round {}/{}", round + 1, cli.repeat)
                } else {
                    String::new()
                },
                cli.property,
                cli.property,
                cat.doctypes.len(),
                cat.fields_count(),
                spec.milestone,
                if opts.skip_timespan {
                    " (timespan skipped: close to midnight Asia/Jakarta)"
                } else {
                    ""
                }
            );
            let rep = rt.block_on(async {
                let mut judge = LiveJudge::new(&mut runner, &cat, &spec, &spec_path);
                let r =
                    property::drive(&cat, &spec, &opts, &mut judge, &mut |l| println!("{l}")).await;
                judge.close().await;
                r
            })?;
            println!("{}", rep.render(&seed_hex));
            let verdict = match (rep.ok(), gating) {
                (true, _) => "PASSED",
                (false, true) => "FAILED",
                (false, false) => {
                    "FAILED (outside the gate milestone, does not affect the exit code)"
                }
            };
            println!("  => property {verdict}");
            ok &= rep.ok() || !gating;
        }
        if cli.property_only {
            return Ok(ok);
        }
    }
    let property_seconds = property_start.elapsed().as_secs_f64();

    // The order (gated first) and the K17 point of the full dbdiff: `suite::drive`.
    let mut exec = LiveExec {
        runner: &mut runner,
        sides,
        cfg: &opts_cfg,
        durations: DirDurations::default(),
        ran: Vec::new(),
        full_dbdiff_seconds: 0.0,
        isolation_seconds: 0.0,
    };
    let outcome = rt.block_on(suite::drive(
        &mut exec,
        selected,
        gate,
        cli.repeat,
        cli.full_dbdiff,
        &mut |s| print!("{s}"),
    ));
    println!("\n{}", outcome.summary.render());
    for l in suite::segments_summary(&outcome.segments) {
        println!("{l}");
    }
    // K-M5-73 b: number of opt-in isolations of this run (also the TSV key `full_dbdiff_isolations`).
    for l in suite::isolations_summary(&outcome.isolations) {
        println!("{l}");
    }
    if let Some(full) = &outcome.full {
        println!("{}", full.summary_line());
    }
    // H5, H11, M4-D3: the summaries of D-4, 5xx (E-18), and duration per directory are printed separately.
    if karat_log_on {
        println!("{}", outcome.summary.render_d4());
    }
    println!("{}", outcome.summary.render_5xx());
    println!("{}", exec.durations.render());
    // W7, O3: details of the job queue waits (idle memo, persistent probe, fallback to the old probe).
    let jobs = exec.runner.jobs_stats();
    println!(
        "job queue wait: {} waits {:.1} s, {} from the idle memo (O3), persistent reads {} / old probe {}",
        jobs.waits, jobs.seconds, jobs.memo_hits, jobs.persistent_reads, jobs.fallback_reads
    );
    for n in &jobs.notes {
        println!("  {n}");
    }
    let harness = exec.runner.harness_stats();
    let times = RunTimes {
        myisam_mode: dbdiff::MyisamMode::from_env()
            .map(dbdiff::MyisamMode::key)
            .unwrap_or("?"),
        myisam_report_lines: harness.myisam_report_lines,
        myisam_report_scenarios: harness.myisam_report_scenarios,
        reset_count: harness.reset_count,
        reset_seconds: harness.reset_seconds,
        end_pause_seconds: harness.end_pause_seconds,
        log_barrier_count: harness.log_barrier_count,
        log_barrier_seconds: harness.log_barrier_seconds,
        log_barrier_failures: harness.log_barrier_failures,
        step_settle_count: harness.step_settle_count,
        step_settle_seconds: harness.step_settle_seconds,
        full_dbdiff_seconds: exec.full_dbdiff_seconds,
        isolations: outcome.isolations.len() as u64,
        isolation_failures: outcome.isolations.iter().filter(|i| !i.ok()).count() as u64,
        isolation_seconds: exec.isolation_seconds,
        property_seconds,
        sides_mode: exec.runner.sides_mode().key(),
        concurrent_steps: harness.concurrent_steps,
    };
    println!(
        "time breakdown (W7): reset {} times {:.1} s, END_PAUSE {:.1} s, O5 log barrier {} times {:.1} s ({} failed), \
         full dbdiff {:.1} s, opt-in isolation {} times {:.1} s, property {:.1} s",
        times.reset_count,
        times.reset_seconds,
        times.end_pause_seconds,
        times.log_barrier_count,
        times.log_barrier_seconds,
        times.log_barrier_failures,
        times.full_dbdiff_seconds,
        times.isolations,
        times.isolation_seconds,
        times.property_seconds
    );
    println!(
        "wait before writing steps (K-M6-139): {} times {:.1} s",
        times.step_settle_count, times.step_settle_seconds
    );
    println!("{}", myisam_line(&times));
    println!(
        "sides A/B (O4): {}, {} concurrent steps",
        times.sides_mode, times.concurrent_steps
    );
    println!(
        "oracle scheduler tick pause (scheduler activation, Email Queue/Prepared Report queue): {} times {:.1} s",
        harness.scheduler_tick_waits, harness.scheduler_tick_seconds
    );
    for e in &outcome.restore_errors {
        println!("FAILED: {e}");
    }
    if let Some((o, before)) = &live_guard {
        let now = rt.block_on(async {
            let mut conn = db::connect(o).await?;
            guard::read_counters(&mut conn).await
        })?;
        // M5-D21 (S2): informative values (Notification Settings, sessions, theme) are printed, they do not fail the
        // run.
        for d in guard::info_drift(before, &now) {
            println!("  note (informational, M5-D21): {d}");
        }
        let drift = guard::counter_drift(before, &now);
        if drift.is_empty() {
            println!(
                "live oracle counter/seed guard: {} entries unchanged",
                now.entries.len()
            );
        } else {
            println!(
                "FAILED: the oracle counter/seed shifted during a run without oracle restore ({} entries; M4-D4 b, M4-D21 c, \
                 review G3 A-5): stop the work that writes to the oracle and report it",
                drift.len()
            );
            for d in &drift {
                println!("  {d}");
            }
            ok = false;
        }
    }
    if let Some(path) = std::env::var_os("DIFFTEST_SUMMARY_OUT").filter(|v| !v.is_empty()) {
        let text = summary_tsv(
            &outcome.summary,
            &exec.durations,
            &exec.ran,
            &jobs,
            &times,
            gate,
            karat_log_on,
            outcome.ok() && ok,
        );
        std::fs::write(&path, text)
            .with_context(|| format!("failed to write {}", PathBuf::from(&path).display()))?;
    }
    Ok(outcome.ok() && ok)
}

/// Review G4 C-2: an oracle vs Karat run with a gate ≥ M4 requires D-4 log attribution (H5, `--karat-log` or
/// `DIFFTEST_KARAT_LOG`). Without it H5 is silently off (e.g. an inherited `DIFFTEST_KARAT_LOG=0` is dropped by
/// `scripts/difftest.sh`), so `Karat M1:` lines in steps whose responses are equal never fail the gate.
/// `--property-only` runs no scenarios, so it is exempt. An error message (exit 2) or None.
fn require_karat_log(gate: Option<u32>, karat_log: bool, property_only: bool) -> Option<String> {
    match gate {
        Some(g) if g >= 4 && !karat_log && !property_only => Some(format!(
            "--milestone M{g} against the Karat side requires --karat-log (DIFFTEST_KARAT_LOG): D-4 log attribution H5 is \
             mandatory at gates >= M4 (review G4 C-2)"
        )),
        _ => None,
    }
}

/// The `difftest:myisam` line (W4, S2) that names the `DIFFTEST_MYISAM` mode of this run (handoff-wave2 section 9
/// item 6, G2-fix-c): since S9 the default is `gate` (the difference of non-transactional tables is part of the
/// gated dbdiff, so the report count is always 0); `report` = the way back that only reports.
fn myisam_line(times: &RunTimes) -> String {
    let how = match times.myisam_mode {
        "gate" => {
            "gate mode: differences are part of the scenario dbdiff (gated), so nothing is report-only"
        }
        "report" => "report mode: report-only, not gated (fallback path DIFFTEST_MYISAM=report)",
        _ => "mode not readable",
    };
    format!(
        "difftest:myisam {} (W4, S2): {} scenarios, {} report-only difference lines in non-transactional tables ({how})",
        times.myisam_mode, times.myisam_report_scenarios, times.myisam_report_lines
    )
}

/// Details of the run time for the TSV summary (W7, docs/m5/ci.md 7.7).
#[derive(Debug, Clone, Default)]
struct RunTimes {
    /// `dbdiff::MyisamMode::key` of this run (`gate`/`report`).
    myisam_mode: &'static str,
    myisam_report_lines: u64,
    myisam_report_scenarios: u64,
    reset_count: u64,
    reset_seconds: f64,
    end_pause_seconds: f64,
    /// O5 (K-M5-58): the end-of-scenario markers, their wall clock seconds, and those that failed.
    log_barrier_count: u64,
    log_barrier_seconds: f64,
    log_barrier_failures: u64,
    /// K-M6-139: waits for the oracle's work after a response before a step that can write.
    step_settle_count: u64,
    step_settle_seconds: f64,
    full_dbdiff_seconds: f64,
    /// K-M5-73 b: opt-in isolations of the full dbdiff (number, failures, wall clock seconds of schema + restore).
    isolations: u64,
    isolation_failures: u64,
    isolation_seconds: f64,
    property_seconds: f64,
    /// O4 (S3b): `runner::SidesMode::key` of this run and the number of steps whose two sides were sent concurrently.
    sides_mode: &'static str,
    concurrent_steps: u64,
}

/// Machine summary `DIFFTEST_SUMMARY_OUT` (read by `scripts/ci.sh` and `scripts/report/ci-stats.py`):
/// `key<TAB>value`, then `dir<TAB>…`, then `ran<TAB><name>` for every scenario that really ran ([`LiveExec::ran`],
/// R0B-3).
#[allow(clippy::too_many_arguments)]
fn summary_tsv(
    sum: &karat_difftest::report::Summary,
    dur: &DirDurations,
    ran: &[String],
    jobs: &karat_difftest::runner::JobsStats,
    times: &RunTimes,
    gate: Option<u32>,
    d4_on: bool,
    ok: bool,
) -> String {
    let (above, above_ok) = sum.above_gate();
    let h = sum.http5xx();
    let mut out = String::new();
    for (k, v) in [
        ("ok", u8::from(ok).to_string()),
        ("gate", gate.map(|g| format!("M{g}")).unwrap_or_default()),
        ("scenarios", sum.scenarios.to_string()),
        ("failed_gating", sum.failed_gating.to_string()),
        ("above_gate", above.to_string()),
        ("above_gate_passed", above_ok.to_string()),
        // Review G4 C-2: the real state of H5 (`--karat-log` active) for `scripts/ci.sh:d4_mode`.
        ("d4_mode", if d4_on { "on" } else { "off" }.to_owned()),
        ("d4_lines", sum.d4_total().to_string()),
        ("karat_501", h.karat_501.len().to_string()),
        ("karat_only_5xx", h.karat_only.len().to_string()),
        ("mimic_5xx", h.mimic.len().to_string()),
        ("seconds", format!("{:.1}", dur.total().as_secs_f64())),
        // W7 (docs/m5/ci.md 7.7): waits for the job queue.
        ("jobs_wait_count", jobs.waits.to_string()),
        ("jobs_wait_seconds", format!("{:.1}", jobs.seconds)),
        ("jobs_memo_hits", jobs.memo_hits.to_string()),
        ("jobs_fallback_reads", jobs.fallback_reads.to_string()),
        ("reset_count", times.reset_count.to_string()),
        ("reset_seconds", format!("{:.1}", times.reset_seconds)),
        (
            "end_pause_seconds",
            format!("{:.1}", times.end_pause_seconds),
        ),
        // O5 (K-M5-58): the log barrier that replaces END_PAUSE.
        ("log_barrier_count", times.log_barrier_count.to_string()),
        (
            "log_barrier_seconds",
            format!("{:.1}", times.log_barrier_seconds),
        ),
        (
            "log_barrier_failures",
            times.log_barrier_failures.to_string(),
        ),
        // K-M6-139: waits for the oracle's work after a response before a step that can write.
        ("step_settle_count", times.step_settle_count.to_string()),
        (
            "step_settle_seconds",
            format!("{:.1}", times.step_settle_seconds),
        ),
        (
            "full_dbdiff_seconds",
            format!("{:.1}", times.full_dbdiff_seconds),
        ),
        // K-M5-73 b: opt-in isolations of the full dbdiff (`scripts/ci.sh` records them in history.tsv).
        ("full_dbdiff_isolations", times.isolations.to_string()),
        (
            "full_dbdiff_isolation_failures",
            times.isolation_failures.to_string(),
        ),
        (
            "full_dbdiff_isolation_seconds",
            format!("{:.1}", times.isolation_seconds),
        ),
        ("property_seconds", format!("{:.1}", times.property_seconds)),
        // W4 (S2): the `DIFFTEST_MYISAM` mode of this run and the differences of non-transactional tables that are only
        // reported (mode `report`; always 0 in mode `gate`).
        ("myisam_mode", times.myisam_mode.to_owned()),
        (
            "myisam_report_scenarios",
            times.myisam_report_scenarios.to_string(),
        ),
        ("myisam_report_lines", times.myisam_report_lines.to_string()),
        // O4 (S3b): the side mode that really ran (`scripts/ci.sh` records it in history.tsv).
        ("sides_mode", times.sides_mode.to_owned()),
        ("concurrent_steps", times.concurrent_steps.to_string()),
    ] {
        out.push_str(&format!("{k}\t{v}\n"));
    }
    for line in dur.tsv().lines() {
        out.push_str(&format!("dir\t{line}\n"));
    }
    for name in ran {
        out.push_str(&format!("ran\t{name}\n"));
    }
    out
}

/// The real suite executor: the scenario runner and the full dbdiff of both DBs (`--oracle-db`, the Karat DB).
struct LiveExec<'a> {
    runner: &'a mut Runner,
    sides: &'a SideArgs,
    cfg: &'a dbdiff::Config,
    /// Scenario duration per directory (M4-D3).
    durations: DirDurations,
    /// Names of the scenarios whose steps reached a verdict (passed or failed), in run order, without duplicates
    /// (`--repeat`). A scenario without a single step (`NOT-RUN`, a failed login or reset) is not recorded, so the CI
    /// lane check sees it as not run yet.
    ran: Vec<String>,
    /// Wall clock seconds of the full dbdiff (the K17 point and the L7-04 segments), W7.
    full_dbdiff_seconds: f64,
    /// Wall clock seconds of opt-in isolations (schema of both DBs + restore), K-M5-73 b.
    isolation_seconds: f64,
}

impl suite::Exec for LiveExec<'_> {
    async fn scenario(&mut self, l: &Loaded) -> ScenarioReport {
        let start = std::time::Instant::now();
        let rep = self.runner.run(l).await;
        self.durations.add(&l.scenario.name, start.elapsed());
        if !rep.steps.is_empty() && !self.ran.contains(&rep.name) {
            self.ran.push(rep.name.clone());
        }
        rep
    }

    async fn full_dbdiff(&mut self) -> Result<FullDbdiff, String> {
        let start = std::time::Instant::now();
        // The oracle RQ jobs (enqueue_after_commit) of the last scenario must be done before the checksums, as in the
        // scenario dbdiff. An exceeded wait limit is only recorded; a remaining difference stays visible in the report.
        if let Err(e) = self.runner.settle_oracle_jobs().await {
            println!("  warning: oracle job queue not idle before the full dbdiff: {e}");
        }
        let secrets = self.runner.secret_masks();
        let r = full_dbdiff(self.sides, self.cfg, &secrets)
            .await
            .map_err(|e| format!("{e:#}"));
        self.full_dbdiff_seconds += start.elapsed().as_secs_f64();
        r
    }

    async fn isolate(&mut self, _l: &Loaded) -> Result<Vec<String>, String> {
        let start = std::time::Instant::now();
        if let Err(e) = self.runner.settle_oracle_jobs().await {
            println!("  warning: oracle job queue not idle before isolation: {e}");
        }
        // The schema is not isolated: a schema difference between the two DBs fails the isolation (K-M5-73 a/b).
        let schema = schema_dbdiff(self.sides)
            .await
            .map_err(|e| format!("schema dbdiff: {e:#}"));
        // The restore still runs when the schema cannot be read, so that no residue is carried along.
        let reset = self.runner.isolate_reset().await;
        self.isolation_seconds += start.elapsed().as_secs_f64();
        match (schema, reset) {
            (Ok(lines), Ok(())) => Ok(lines),
            (Err(e), Ok(())) | (Ok(_), Err(e)) => Err(e),
            (Err(a), Err(b)) => Err(format!("{a}; {b}")),
        }
    }

    async fn restore(&mut self) -> Result<(), String> {
        self.runner.isolate_reset().await
    }
}

/// Schema difference between the DB `--oracle-db` and the Karat DB (the schema part of the full dbdiff,
/// `schema::delta_lines`; the DB name is normalized).
async fn schema_dbdiff(sides: &SideArgs) -> anyhow::Result<Vec<String>> {
    use karat_difftest::schema::{SchemaDump, delta_lines};
    let a = sides
        .oracle_db()?
        .context("schema dbdiff requires --oracle-db (DIFFTEST_ORACLE_DB)")?;
    let b = sides
        .karat_db()?
        .context("schema dbdiff requires --karat-db or the site config from --karat-sites")?;
    let mut dumps = Vec::with_capacity(2);
    for o in [&a, &b] {
        let name = db::database_name(o).context("DB URL without a database name")?;
        let mut conn = db::connect(o).await?;
        dumps.push(SchemaDump::load(&mut conn, &name).await?);
    }
    Ok(delta_lines(&dumps[0].diff(&dumps[1])))
}

/// `realtime` steps without `require` and without `expect_none` (`<scenario>#<step>`): only compared between the
/// sides, so two sides that both receive no event still pass (review G1 B-1). Reported by `--check`; the scenario's
/// owner adds a per-side assertion.
fn realtime_without_assertion(all: &[Loaded]) -> Vec<String> {
    let mut out = Vec::new();
    for l in all {
        for (i, st) in l.scenario.steps.iter().enumerate() {
            if let Some(rt) = &st.realtime
                && rt.require.is_empty()
                && !rt.expect_none
            {
                out.push(format!("{}#{}", l.scenario.name, i + 1));
            }
        }
    }
    out
}

/// Scenario files that failed to load: `(relative path without extension, message)`.
type Broken = Vec<(String, String)>;

/// Scenario selection: `--only` (substring of the name, the behaviour since M1) combined with `--only-exact` (whole
/// name).
struct Selection<'a> {
    substrings: &'a [String],
    exact: &'a [String],
}

impl Selection<'_> {
    fn is_empty(&self) -> bool {
        self.substrings.is_empty() && self.exact.is_empty()
    }

    fn matches(&self, name: &str) -> bool {
        self.substrings.iter().any(|o| name.contains(o.as_str()))
            || self.exact.iter().any(|e| e == name)
    }

    /// `--only-exact` names that match no selected scenario (a typo must not pass silently).
    fn missing_exact<'n>(&self, names: impl Iterator<Item = &'n str> + Clone) -> Vec<String> {
        self.exact
            .iter()
            .filter(|e| !names.clone().any(|n| n == e.as_str()))
            .cloned()
            .collect()
    }
}

/// Load all scenarios like `scenario::load_all`, except the dbdiff rules (`write/dbdiff.yaml`), without stopping
/// at the first file that fails: failures are returned as `(relative path, message)`.
fn load_scenarios(root: &Path) -> anyhow::Result<(Vec<Loaded>, Broken)> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("failed to walk {}", root.display()))?
        .into_iter()
        .map(walkdir::DirEntry::into_path)
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml")))
        .filter(|p| {
            p.strip_prefix(root).map_or(true, |r| {
                !r.starts_with(PROPERTY_DIR) && r != Path::new(dbdiff::CONFIG_FILE)
            })
        })
        .collect();
    files.sort();
    let mut loaded = Vec::new();
    let mut broken = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let parsed = std::fs::read_to_string(&path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))
            .and_then(|text| {
                serde_yaml_ng::from_str::<Scenario>(&text)
                    .map(|sc| (sc, text.starts_with(GENERATED_MARK)))
                    .map_err(|e| format!("invalid scenario {}: {e}", path.display()))
            });
        match parsed {
            Ok((scenario, generated)) => loaded.push(Loaded {
                path,
                rel,
                scenario,
                generated,
            }),
            Err(e) => broken.push((rel, e)),
        }
    }
    Ok((loaded, broken))
}

/// Archive of the snapshot's site files (H3, made in the G1 window with `scripts/snapshot.sh`).
const FILES_TAR: &str = "fixtures/files.tar";

/// Prefixes of scenario names that are never sent to the live oracle outside an exclusive window (K-M5-8, K-M5-14,
/// M5-D21): write, Desk, and auth scenarios leave traces on the live oracle even with `isolation: shared` and even
/// when its counters do not change (sessions, Deleted Document, Comment, Version, the Redis cache `_user_settings`;
/// S7 incident of 14 Dec 2026, docs/m5/handoff-s07.md section Lingkungan).
const LIVE_FENCED_PREFIXES: &[&str] = &["write/", "desk/", "auth/"];

/// Example scenario names in the rejection message of [`live_scope_fence`].
const LIVE_FENCE_EXAMPLES: usize = 5;

/// Names of the scenarios marked `oracle: oe` (including `site: fresh`), sorted.
fn oe_marked(all: &[Loaded]) -> Vec<&str> {
    let mut names: Vec<&str> = all
        .iter()
        .filter(|l| l.scenario.needs_oe())
        .map(|l| l.scenario.name.as_str())
        .collect();
    names.sort_unstable();
    names
}

/// Content of `--list-oe`: `<name>TAB<fresh|->` per marked scenario, sorted by name. A file that fails to load = an
/// error, because the list may be incomplete.
fn oe_list(all: &[Loaded], broken: &Broken) -> Result<String, String> {
    if !broken.is_empty() {
        let why: Vec<&str> = broken.iter().map(|(_, e)| e.as_str()).collect();
        return Err(format!(
            "--list-oe: {} scenario files failed to load: {}",
            broken.len(),
            why.join("; ")
        ));
    }
    let mut rows: Vec<(&str, bool)> = all
        .iter()
        .filter(|l| l.scenario.needs_oe())
        .map(|l| (l.scenario.name.as_str(), l.scenario.is_fresh()))
        .collect();
    rows.sort_unstable();
    Ok(rows
        .into_iter()
        .map(|(name, fresh)| format!("{name}\t{}\n", if fresh { "fresh" } else { "-" }))
        .collect())
}

/// `--without-oe` only makes sense against the live oracle; on the OE and for Karat vs Karat marked scenarios do
/// run.
fn without_oe_target(live: bool, without_oe: bool) -> Result<(), String> {
    if without_oe && !live {
        return Err(
            "--without-oe is only for the live oracle: against OE and Karat vs Karat, `oracle: oe` scenarios are run"
                .to_owned(),
        );
    }
    Ok(())
}

/// The `oracle: oe` guard (R0B-3): marked scenarios selected for the live oracle fail the run and are named, also
/// without `--only`. With `--without-oe` and a whole selection (`whole`: without `--only`/`--only-exact`) those
/// scenarios are left out and their number is returned to be printed; an explicit selection that names a marked
/// scenario is still an error.
fn oe_fence(
    selected: Vec<&Loaded>,
    live: bool,
    without_oe: bool,
    whole: bool,
) -> Result<(Vec<&Loaded>, Option<usize>), String> {
    without_oe_target(live, without_oe)?;
    if !live {
        return Ok((selected, None));
    }
    let (marked, rest): (Vec<_>, Vec<_>) =
        selected.into_iter().partition(|l| l.scenario.needs_oe());
    if marked.is_empty() || (without_oe && whole) {
        if rest.is_empty() {
            return Err("no scenario left after --without-oe".to_owned());
        }
        return Ok((rest, without_oe.then_some(marked.len())));
    }
    let names: Vec<&str> = marked.iter().map(|l| l.scenario.name.as_str()).collect();
    Err(format!(
        "NOT-RUN: {} scenarios marked `oracle: oe` are not sent to the live oracle (R0B-3, M6-D5): {}. Run them against \
         OE (`DIFFTEST_ORACLE_KIND=oe`, scripts/oracle-sandbox.sh){}",
        names.len(),
        names.join(", "),
        if without_oe {
            "; --without-oe does not exclude scenarios named by --only/--only-exact"
        } else {
            ", or exclude them from a globbed run with `--without-oe`"
        }
    ))
}

/// `--without-fresh` only makes sense in a fixture run that really runs `oracle: oe` scenarios.
fn without_fresh_target(site: RunSite, live: bool, without_fresh: bool) -> Result<(), String> {
    match (without_fresh, site) {
        (true, RunSite::Fresh) => {
            Err("--without-fresh conflicts with --site fresh (M6-D11)".to_owned())
        }
        (true, RunSite::Fixture) if live => Err(
            "--without-fresh is only for OE and Karat vs Karat: against the live oracle, `--without-oe` already excludes \
             `site: fresh` scenarios"
                .to_owned(),
        ),
        _ => Ok(()),
    }
}

/// `--without PREFIX`: leave out scenarios with that prefix; the result is the rest of the selection and the number
/// per prefix. An empty prefix, a prefix that matches no scenario (a typo), and a selection that becomes empty = an
/// error.
fn without_prefix<'a>(
    mut selected: Vec<&'a Loaded>,
    prefixes: &[String],
) -> Result<(Vec<&'a Loaded>, Vec<usize>), String> {
    let mut counts = Vec::new();
    for prefix in prefixes {
        let before = selected.len();
        selected.retain(|l| prefix.is_empty() || !l.scenario.name.starts_with(prefix.as_str()));
        match before - selected.len() {
            0 => {
                return Err(format!("--without `{prefix}`: no scenario has this prefix"));
            }
            n => counts.push(n),
        }
    }
    if selected.is_empty() && !prefixes.is_empty() {
        return Err("no scenario left after --without".to_owned());
    }
    Ok((selected, counts))
}

/// Scenario selection by the site of the run (`--site`, M6-D11): `site: fresh` scenarios never run against a site
/// with fixtures, and the other way round. A `fresh` run is rejected against the live oracle. With a whole
/// selection (`whole`: without `--only`/`--only-exact`) a `fresh` run selects only the fresh scenarios, and a
/// fixture run with `--without-fresh` leaves them out; the number left out is returned to be printed. An explicit
/// selection that does not match the site of the run = an error.
fn site_select(
    selected: Vec<&Loaded>,
    site: RunSite,
    live: bool,
    without_fresh: bool,
    whole: bool,
) -> Result<(Vec<&Loaded>, Option<usize>), String> {
    let names = |v: &[&Loaded]| -> String {
        let n: Vec<&str> = v.iter().map(|l| l.scenario.name.as_str()).collect();
        n.join(", ")
    };
    let (fresh, rest): (Vec<_>, Vec<_>) = selected.into_iter().partition(|l| l.scenario.is_fresh());
    match site {
        RunSite::Fixture if fresh.is_empty() || (without_fresh && whole) => {
            if rest.is_empty() {
                return Err("no scenario left after --without-fresh".to_owned());
            }
            Ok((rest, without_fresh.then_some(fresh.len())))
        }
        RunSite::Fixture => Err(format!(
            "NOT-RUN: {} scenarios marked `site: fresh` need a site made by `new-site`: {}. Run them separately with \
             `--site fresh` against OE and the newsite snapshot (docs/difftest.md){}",
            fresh.len(),
            names(&fresh),
            if without_fresh {
                "; --without-fresh does not exclude scenarios named by --only/--only-exact"
            } else {
                ", or exclude them from a globbed run with `--without-fresh`"
            }
        )),
        RunSite::Fresh if live => Err(
            "NOT-RUN: --site fresh only runs against OE (`DIFFTEST_ORACLE_KIND=oe`) or Karat vs Karat (M6-D11)"
                .to_owned(),
        ),
        RunSite::Fresh if fresh.is_empty() => Err("no scenario with `site: fresh` matches".to_owned()),
        RunSite::Fresh if !rest.is_empty() && !whole => Err(format!(
            "NOT-RUN: {} selected scenarios are not `site: fresh`: {}",
            rest.len(),
            names(&rest)
        )),
        RunSite::Fresh => Ok((fresh, Some(rest.len()))),
    }
}

/// The reset that a `--site fresh` run needs: both sides can be restored, and the pristine DB is given explicitly
/// so that the default `karat_pristine` (fixture snapshot) is never used.
fn fresh_reset(reset: Option<&ResetSetup>, explicit: bool) -> Result<&ResetSetup, String> {
    let r = reset.ok_or(
        "NOT-RUN: --site fresh requires DIFFTEST_RESET=all (the newsite snapshot is restored before every scenario)",
    )?;
    if !explicit {
        return Err(
            "NOT-RUN: --site fresh requires DIFFTEST_PRISTINE_DB = the newsite snapshot DB"
                .to_owned(),
        );
    }
    let errs: Vec<&str> = r
        .sides
        .iter()
        .filter_map(|s| s.as_ref().err().map(String::as_str))
        .collect();
    if errs.is_empty() {
        Ok(r)
    } else {
        Err(format!(
            "NOT-RUN: --site fresh: restore is not available: {}",
            errs.join("; ")
        ))
    }
}

/// The pristine DB of a `fresh` run = a newsite snapshot (`dbdiff::check_fresh_pristine`).
fn check_fresh_pristine(admin: &MySqlConnectOptions, db: &str) -> anyhow::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut conn = db::connect(admin).await?;
            dbdiff::check_fresh_pristine(&mut conn, db)
                .await
                .map_err(anyhow::Error::msg)
        })
}

/// Live oracle scope guard (K-M5-8, M5-D21, M5-D18 h). `selected` = the scenarios that this run is about to run,
/// `live` = the oracle side is the live oracle (not an OE, not a Karat vs Karat self-check), `inside_window` = the
/// token of the exclusive window is valid (`fsrestore::inside_oracle_window`).
///
/// - Not the live oracle, or inside a window: allowed, `Ok(vec![])`.
/// - There is a scenario under [`LIVE_FENCED_PREFIXES`] (including a run without `--only`): the whole run is
///   rejected before the lock and any request (`Err`, the error starts with `NOT-RUN`).
/// - Otherwise (read/, www/): allowed; the names of the `isolation: reset` or `ddl: true` scenarios among them are
///   returned: the runner reports them as `NOT-RUN` (failed, without a request; `reset_setup` and
///   `Runner::reset_side`), so they never pass silently.
fn live_scope_fence(
    selected: &[&Loaded],
    live: bool,
    inside_window: bool,
) -> Result<Vec<String>, String> {
    if !live || inside_window {
        return Ok(Vec::new());
    }
    let refused: Vec<&str> = selected
        .iter()
        .map(|l| l.scenario.name.as_str())
        .filter(|n| LIVE_FENCED_PREFIXES.iter().any(|p| n.starts_with(p)))
        .collect();
    if !refused.is_empty() {
        let mut shown = refused
            .iter()
            .take(LIVE_FENCE_EXAMPLES)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        if refused.len() > LIVE_FENCE_EXAMPLES {
            shown.push_str(&format!(", … (+{})", refused.len() - LIVE_FENCE_EXAMPLES));
        }
        return Err(format!(
            "NOT-RUN: live oracle guard (M5-D21, K-M5-8): {} scenarios under {} are not sent to the live oracle \
             without an exclusive window token (KARAT_ORACLE_WINDOW): {shown}. Outside the window the live oracle is only \
             for read/ and www/, e.g. `scripts/difftest.sh --self-check --only read/` (www/: `--only-exact www/<name>`, \
             because `--only www/` also selects write/www/*). Write paths: OE (`DIFFTEST_ORACLE_KIND=oe`, \
             scripts/oracle-sandbox.sh) or Karat vs Karat (`--self-check --self-check-target karat`); gate agent \
             in the window: `export KARAT_ORACLE_WINDOW=\"$(oracle_window_token)\"`",
            refused.len(),
            LIVE_FENCED_PREFIXES.join(", ")
        ));
    }
    Ok(selected
        .iter()
        .filter(|l| l.scenario.ddl || l.scenario.isolation() == Isolation::Reset)
        .map(|l| l.scenario.name.clone())
        .collect())
}

/// `isolation: reset` from env (H8): `DIFFTEST_RESET=all` (restoring the oracle is allowed, set by
/// `scripts/difftest.sh` when `DIFFTEST_RESTORE=all`), `karat` (only the Karat side; the oracle side is `NOT-RUN`),
/// empty/`0` = no. Pristine DB `DIFFTEST_PRISTINE_DB` (default `karat_pristine`) on the same MariaDB server, admin
/// connection `DIFFTEST_ADMIN_DB` or the URL `--oracle-db` with the database replaced by pristine.
fn reset_setup(
    cli: &Cli,
    karat_self: bool,
    kind: &OracleKind,
    oracle_db: &Option<MySqlConnectOptions>,
    a_db: &Option<MySqlConnectOptions>,
    b_db: &Option<MySqlConnectOptions>,
) -> anyhow::Result<Option<ResetSetup>> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mode = env("DIFFTEST_RESET").unwrap_or_default();
    let allow_oracle = match mode.as_str() {
        "" | "0" | "off" => return Ok(None),
        "all" => true,
        "karat" => false,
        other => bail!("unknown DIFFTEST_RESET=`{other}` (all, karat, 0)"),
    };
    let pristine = env("DIFFTEST_PRISTINE_DB").unwrap_or_else(|| "karat_pristine".to_owned());
    // H3 (M4-D1): the site files are restored too, from `fixtures/files.tar` (G1), when that archive exists; before
    // that it is not configured, so the M3 reset scenarios do not change. `DIFFTEST_FILES_TAR` overrides the archive
    // path. A `--site fresh` run does not use the fixture archive: only an archive that is given explicitly.
    let files_tar = env("DIFFTEST_FILES_TAR")
        .or_else(|| (cli.site == RunSite::Fixture).then(|| FILES_TAR.to_owned()))
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let admin = match env("DIFFTEST_ADMIN_DB") {
        Some(url) => options_from_url(&url)?,
        None => oracle_db
            .clone()
            .context("DIFFTEST_RESET requires --oracle-db or DIFFTEST_ADMIN_DB (a user with access to the pristine DB)")?,
    }
    .database(&pristine);
    let same_server = |o: &MySqlConnectOptions| {
        o.get_host() == admin.get_host() && o.get_port() == admin.get_port()
    };
    let karat_side = |o: &Option<MySqlConnectOptions>| -> Result<ResetSide, String> {
        let o = o.as_ref().ok_or("Karat database is not configured")?;
        if !same_server(o) {
            return Err("Karat DB is not on the same MariaDB server as the pristine DB".to_owned());
        }
        let db = db::database_name(o).ok_or("Karat DB name is missing")?;
        let url = cli
            .sides
            .karat_site_value("redis_cache")
            .ok_or("redis_cache is missing from the Karat site config")?;
        let addr = dbdiff::karat_redis_addr(&url)?;
        Ok(ResetSide {
            db: db.clone(),
            flush: CacheFlush::KaratRedis { addr, db },
            files: files_tar.clone().map(|tar| FilesReset::Karat {
                sites: cli.sides.karat_sites.clone(),
                host: cli.sides.karat_host.clone(),
                tar,
            }),
            live_oracle: false,
        })
    };
    let oracle_side = |o: &Option<MySqlConnectOptions>| -> Result<ResetSide, String> {
        if !allow_oracle {
            return Err(
                "live oracle, restore is not allowed (requires DIFFTEST_RESTORE=all / DIFFTEST_RESET=all)"
                    .to_owned(),
            );
        }
        let o = o.as_ref().ok_or("--oracle-db is missing")?;
        if !same_server(o) {
            return Err(
                "oracle DB is not on the same MariaDB server as the pristine DB".to_owned(),
            );
        }
        let db = db::database_name(o).ok_or("oracle DB name is missing")?;
        if let OracleKind::Oe(oe) = kind {
            // M5-D18 h item 2: an OE belongs to its stage, outside the lock and window of the live oracle.
            return Ok(ResetSide {
                db,
                files: files_tar.clone().map(|tar| FilesReset::Local {
                    site_dir: oe.files.clone(),
                    tar,
                }),
                flush: CacheFlush::OeRedis(oe.redis.clone()),
                live_oracle: false,
            });
        }
        // M5-D18 h item 1: the live oracle only inside a window (second guard in `Runner::reset_side`).
        if !karat_difftest::fsrestore::inside_oracle_window() {
            return Err(
                "live oracle outside the oracle window (M5-D18 h: oracle_window_begin, then export KARAT_ORACLE_WINDOW)"
                    .to_owned(),
            );
        }
        let project = env("DIFFTEST_ORACLE_COMPOSE")
            .unwrap_or_else(|| karat_difftest::oracle_jobs::DEFAULT_ORACLE_COMPOSE.to_owned());
        Ok(ResetSide {
            db,
            files: files_tar.clone().map(|tar| FilesReset::Oracle {
                project: project.clone(),
                host: cli.sides.oracle_host.clone(),
                tar,
            }),
            flush: CacheFlush::OracleCompose(project),
            live_oracle: true,
        })
    };
    let sides = if karat_self {
        [karat_side(a_db), karat_side(b_db)]
    } else {
        [oracle_side(a_db), karat_side(b_db)]
    };
    Ok(Some(ResetSetup {
        admin: ResetDb::Mysql(Box::new(admin)),
        pristine,
        sides,
    }))
}

/// The oracle side of a scenario run (M5-D18 h item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
enum OracleKind {
    /// Live oracle (`karat-oracle`, port 8020): shared lock, counter/seed guard, reset only in a window.
    Live,
    /// Ephemeral oracle (`scripts/oracle-sandbox.sh`, M5-D5 d): the DB, Redis, and site directory belong to the stage.
    Oe(OeTarget),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OeTarget {
    /// OE site DB (`karat_m6<s|g|r|v>NN_oe`, `karat_citest_m6*`; M6-D7).
    db: String,
    /// OE Redis `127.0.0.1:208NN` (cache and queue).
    redis: String,
    /// OE site directory on the host (`site_config.json`, `public/files`, `private/files`).
    files: PathBuf,
    /// OE socket.io `127.0.0.1:209NN` (`DIFFTEST_ORACLE_SOCKETIO`, `oracle-sandbox.sh socketio`); `None` = realtime
    /// steps on the OE side cannot connect (the handshake goes to the OE's gunicorn).
    socketio: Option<String>,
}

/// OE socket.io address from `DIFFTEST_ORACLE_SOCKETIO` (G2-fix-c, handoff-wave2 section 9 item 2): `http://` is
/// optional, host `127.0.0.1`/`localhost`, port in [`OE_SOCKETIO_PORTS`], no path. The live oracle's socket.io
/// (nginx 8020) and other ports are rejected.
fn oe_socketio_addr(value: &str) -> Result<String, String> {
    let v = value.trim();
    let v = v.strip_prefix("http://").unwrap_or(v).trim_end_matches('/');
    let (host, port) = v.rsplit_once(':').ok_or_else(|| {
        format!("DIFFTEST_ORACLE_SOCKETIO `{value}`: format http://127.0.0.1:209NN")
    })?;
    let port: u16 = port
        .parse()
        .map_err(|_| format!("DIFFTEST_ORACLE_SOCKETIO `{value}`: port is not a number"))?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!(
            "DIFFTEST_ORACLE_SOCKETIO `{value}`: only 127.0.0.1 (the stage's own OE socket.io, M5-D18)"
        ));
    }
    if !OE_SOCKETIO_PORTS.contains(port) {
        return Err(format!(
            "DIFFTEST_ORACLE_SOCKETIO `{value}`: port outside {OE_SOCKETIO_PORTS} (OE socket.io M6-D6; the live oracle \
             is refused)"
        ));
    }
    Ok(format!("127.0.0.1:{port}"))
}

/// Host of an OE oracle URL: only local names (`oracle.localhost`, `localhost`, `127.0.0.1`), because the OE only
/// listens on 127.0.0.1 (M5-D18).
fn is_local_oe_host(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next().unwrap_or("");
    let host = authority.rsplit_once(':').map_or(authority, |(h, _)| h);
    host == "127.0.0.1" || host == "localhost" || host.ends_with(".localhost")
}

/// Port of the URL `http://host:port[/…]` (without a port: 80).
fn url_port(url: &str) -> Option<u16> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next().unwrap_or("");
    match authority.rsplit_once(':') {
        Some((_, p)) => p.parse().ok(),
        None => Some(80),
    }
}

/// `DIFFTEST_ORACLE_KIND` (M5-D18 h item 2): empty/`live` = live oracle; `oe` requires `DIFFTEST_ORACLE_DB` with an
/// OE DB, `DIFFTEST_ORACLE_REDIS=127.0.0.1:208NN`, `DIFFTEST_ORACLE_FILES=<OE site directory>`, and an oracle URL
/// on port `207NN` on a local host ([`OE_HTTP_PORTS`]); the DB, compose project, Redis, and port of the live oracle
/// are rejected. OE variables without `kind=oe` are rejected too.
fn oracle_kind(
    env: &dyn Fn(&str) -> Option<String>,
    sides: &SideArgs,
) -> Result<OracleKind, String> {
    let kind = env("DIFFTEST_ORACLE_KIND").unwrap_or_else(|| "live".to_owned());
    match kind.as_str() {
        "live" => {
            for k in [
                "DIFFTEST_ORACLE_REDIS",
                "DIFFTEST_ORACLE_FILES",
                "DIFFTEST_ORACLE_SOCKETIO",
            ] {
                if env(k).is_some() {
                    return Err(format!(
                        "{k} is only for DIFFTEST_ORACLE_KIND=oe (M5-D18 h)"
                    ));
                }
            }
            Ok(OracleKind::Live)
        }
        "oe" => {
            let url = sides.oracle_db.as_deref().ok_or(
                "DIFFTEST_ORACLE_KIND=oe requires DIFFTEST_ORACLE_DB (OE DB karat_m6sNN_oe)",
            )?;
            let db = options_from_url(url)
                .ok()
                .as_ref()
                .and_then(db::database_name)
                .unwrap_or_default();
            if !is_oe_db_name(&db) {
                return Err(format!(
                    "DIFFTEST_ORACLE_KIND=oe: DB `{db}` is not an OE DB (karat_m6<s|g|r|v>NN_oe, karat_citest_m6*; M6-D7); the live oracle DB is refused \
                     (M5-D18 h)"
                ));
            }
            if env("DIFFTEST_ORACLE_COMPOSE").as_deref()
                == Some(karat_difftest::oracle_jobs::DEFAULT_ORACLE_COMPOSE)
            {
                return Err(
                    "DIFFTEST_ORACLE_KIND=oe: the live oracle compose project `karat-oracle` is refused (M5-D18 h)"
                        .to_owned(),
                );
            }
            let redis = env("DIFFTEST_ORACLE_REDIS")
                .ok_or("DIFFTEST_ORACLE_KIND=oe requires DIFFTEST_ORACLE_REDIS=127.0.0.1:208NN")?;
            let redis = karat_difftest::oracle_jobs::oe_redis_addr(&redis)?;
            let files = PathBuf::from(env("DIFFTEST_ORACLE_FILES").ok_or(
                "DIFFTEST_ORACLE_KIND=oe requires DIFFTEST_ORACLE_FILES (OE site directory)",
            )?);
            if !files.is_dir() {
                return Err(format!(
                    "DIFFTEST_ORACLE_FILES `{}` is not a site directory of OE",
                    files.display()
                ));
            }
            match url_port(&sides.oracle_url) {
                Some(p) if OE_HTTP_PORTS.contains(p) && is_local_oe_host(&sides.oracle_url) => {}
                _ => {
                    return Err(format!(
                        "DIFFTEST_ORACLE_KIND=oe: oracle URL `{}` is not a local host on an OE port {OE_HTTP_PORTS} (the live \
                         oracle 8020 is refused)",
                        sides.oracle_url
                    ));
                }
            }
            let socketio = env("DIFFTEST_ORACLE_SOCKETIO")
                .map(|v| oe_socketio_addr(&v))
                .transpose()?;
            Ok(OracleKind::Oe(OeTarget {
                db,
                redis,
                files,
                socketio,
            }))
        }
        other => Err(format!("unknown DIFFTEST_ORACLE_KIND=`{other}` (live, oe)")),
    }
}

fn describe_side(s: &Result<ResetSide, String>) -> String {
    match s {
        Ok(side) => side.db.clone(),
        Err(e) => format!("no: {e}"),
    }
}

/// `karat-difftest dbdiff`: full dbdiff (H6) of the DB `--oracle-db` vs the Karat DB.
fn run_dbdiff(args: &DbdiffArgs) -> anyhow::Result<bool> {
    let cfg = dbdiff::Config::load(&args.root).map_err(anyhow::Error::msg)?;
    let doc = std::fs::read_to_string(&args.deviations).ok();
    let p = cfg.problems(doc.as_deref());
    if !p.is_empty() {
        bail!(
            "{}: {}",
            args.root.join(dbdiff::CONFIG_FILE).display(),
            p.join("; ")
        );
    }
    let _oracle_lock = oracle_lock()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let full = rt.block_on(full_dbdiff(&args.sides, &cfg, &Default::default()))?;
    print!("{}", suite::render_full(&full.label, &full.report));
    Ok(full.report.ok())
}

/// Full dbdiff of the DB `--oracle-db` vs the Karat DB with the rules `cfg` (the subcommand `dbdiff` and the K17
/// point of a run). `secrets`: the per-side masks of `capture` with `secret` since the last reset
/// (`Runner::secret_masks`; the subcommand `dbdiff` without scenarios: empty), set as in the dbdiff of the scenario
/// that declares them (L7-04).
async fn full_dbdiff(
    sides: &SideArgs,
    cfg: &dbdiff::Config,
    secrets: &[Vec<(String, String)>; 2],
) -> anyhow::Result<FullDbdiff> {
    let a = sides
        .oracle_db()?
        .context("dbdiff requires --oracle-db (DIFFTEST_ORACLE_DB)")?;
    let b = sides
        .karat_db()?
        .context("dbdiff requires --karat-db or the site config from --karat-sites")?;
    let key = std::env::var("DIFFTEST_ENCRYPTION_KEY")
        .ok()
        .filter(|k| !k.is_empty())
        .or_else(|| sides.karat_site_value("encryption_key"));
    let mut ca = db::connect(&a).await?;
    let mut cb = db::connect(&b).await?;
    let (ta, tb) = (sides.oracle("oracle")?, sides.karat("karat")?);
    let mut norms = dbdiff::full_side_norms(
        [&mut ca, &mut cb],
        [(&ta.host, &ta.origin), (&tb.host, &tb.origin)],
    )
    .await?;
    for (n, side) in norms.iter_mut().zip(secrets) {
        for (value, ph) in side {
            n.add_secret(value, ph);
        }
    }
    let report = dbdiff::full(
        [&mut ca, &mut cb],
        cfg,
        norms,
        key.as_deref(),
        Labels {
            a: "oracle",
            b: "karat",
        },
        // L7-05: aligned datetimes that drift by more than the scenarios' default limit stay visible.
        karat_difftest::runner::DEFAULT_TS_TOLERANCE as f64,
    )
    .await?;
    Ok(FullDbdiff {
        label: format!(
            "{} vs {}",
            db::database_name(&a).unwrap_or_default(),
            db::database_name(&b).unwrap_or_default()
        ),
        report,
    })
}

/// `karat-difftest parallel` (H9).
fn run_parallel(args: &ParallelArgs) -> anyhow::Result<bool> {
    if args.n == 0 {
        bail!("--n must be > 0");
    }
    if args.in_flight == Some(0) {
        bail!("--in-flight must be > 0");
    }
    let (target, conn_opts) = match args.target {
        ParallelTarget::Oracle => (
            args.sides.oracle("oracle")?,
            args.sides
                .oracle_db()?
                .context("parallel --target oracle requires --oracle-db")?,
        ),
        ParallelTarget::Karat => (
            args.sides.karat("karat")?,
            args.sides
                .karat_db()?
                .context("parallel --target karat requires --karat-db or --karat-sites")?,
        ),
    };
    let _oracle_lock = match args.target {
        ParallelTarget::Oracle => Some(oracle_lock()?),
        ParallelTarget::Karat => None,
    };
    let restore_all = std::env::var("DIFFTEST_RESTORE").is_ok_and(|v| v == "all");
    let uniq = format!(
        "{}{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        std::process::id() % 1000
    );
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    // Warm-up inserts before the initial counter is read (see `Plan::warmup`); `0` measures the cold cache state.
    let warmup = std::env::var("DIFFTEST_PARALLEL_WARMUP").map_or(true, |v| v != "0");
    let mut ok = true;
    for v in &args.variant {
        let mut plan = v.plan(&uniq);
        if !warmup {
            plan.warmup = None;
        }
        // K-M5-77 (G4E-4): the P1 warm-up against Karat is judged too.
        let plan = plan.for_target(args.target == ParallelTarget::Karat);
        // The built-in series counters (KT-, KTS-) of the oracle may only be written in a window with a restore
        // (M3-D13, suite.md 2.5).
        if args.target == ParallelTarget::Oracle && *v != Variant::P2 && !restore_all {
            println!(
                "parallel {} oracle: NOT-RUN: writes the default counter `{}` of the oracle, requires DIFFTEST_RESTORE=all",
                v.label(),
                plan.key
            );
            ok = false;
            continue;
        }
        let rep = rt.block_on(async {
            let mut conn = db::connect(&conn_opts).await.map_err(|e| e.to_string())?;
            parallel::run(
                &plan,
                &target,
                &mut conn,
                args.n,
                args.in_flight,
                Duration::from_secs(args.timeout),
            )
            .await
        });
        match rep {
            Ok(r) => {
                print!("{}", r.render());
                ok &= r.verdict.ok();
            }
            Err(e) => {
                println!("parallel {}: FAILED: {e}", v.label());
                ok = false;
            }
        }
    }
    Ok(ok)
}

/// The shared oracle lock (M4-D21 a) from env; the waiting message and description go to stderr.
fn oracle_lock() -> anyhow::Result<OracleLock> {
    let lock = guard::acquire_from_env(&mut |m| eprintln!("karat-difftest: {m}"))?;
    if !lock.held() {
        eprintln!("karat-difftest: {}", lock.note);
    }
    Ok(lock)
}

/// `karat-difftest counters` (M4-D21 c).
fn run_counters(args: &CountersArgs) -> anyhow::Result<bool> {
    let opts = args
        .sides
        .oracle_db()?
        .context("counters requires --oracle-db (DIFFTEST_ORACLE_DB)")?;
    let _oracle_lock = oracle_lock()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let now = rt.block_on(async {
        let mut conn = db::connect(&opts).await?;
        guard::read_counters(&mut conn).await
    })?;
    if let Some(out) = &args.out {
        std::fs::write(out, now.render())
            .with_context(|| format!("failed to write {}", out.display()))?;
        println!(
            "oracle counters recorded: {} entries to {}",
            now.entries.len(),
            out.display()
        );
        return Ok(true);
    }
    let Some(path) = &args.compare else {
        bail!("counters requires --out or --compare");
    };
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let before = guard::Counters::parse(&text)?;
    // M5-D21 (S2): informative values are printed as a note, they do not fail the run.
    for d in guard::info_drift(&before, &now) {
        println!("  note (informational, M5-D21): {d}");
    }
    let drift = guard::counter_drift(&before, &now);
    if drift.is_empty() {
        println!(
            "oracle counters unchanged: {} entries equal {}",
            now.entries.len(),
            path.display()
        );
        return Ok(true);
    }
    println!(
        "oracle counters shifted ({} entries; M4-D4 b, M4-D21 c; `seed` entries = shifted oracle seed, review G3 A-5): \
         restore only in the next gate window, stop the work that writes to the oracle and report it",
        drift.len()
    );
    for d in &drift {
        println!("  {d}");
    }
    Ok(false)
}

/// `karat-difftest counter-doctypes` (M4-D21 d).
fn run_counter_doctypes(args: &CounterDoctypesArgs) -> anyhow::Result<bool> {
    let opts = match &args.db {
        Some(url) => options_from_url(url)?,
        None => args
            .sides
            .karat_db()?
            .context("counter-doctypes requires --db or --karat-db/--karat-sites")?,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let reg = rt.block_on(async {
        let mut conn = db::connect(&opts).await?;
        guard::read_registry(&mut conn).await
    })?;
    let text = guard::build_deny(&reg).render();
    let entries = text.lines().filter(|l| !l.starts_with('#')).count();
    if args.check {
        let cur = std::fs::read_to_string(&args.out).unwrap_or_default();
        if cur == text {
            println!(
                "counter-doctypes --check: {} is the same ({entries} DocTypes)",
                args.out.display()
            );
            return Ok(true);
        }
        eprintln!(
            "counter-doctypes --check: {} differs from DB {}; regenerate, then commit",
            args.out.display(),
            db::database_name(&opts).unwrap_or_default()
        );
        return Ok(false);
    }
    std::fs::write(&args.out, &text)
        .with_context(|| format!("failed to write {}", args.out.display()))?;
    println!(
        "counter-doctypes: {entries} DocTypes from DB {} to {}",
        db::database_name(&opts).unwrap_or_default(),
        args.out.display()
    );
    Ok(true)
}

/// `karat-difftest seed-docs` (review G3 A-5).
fn run_seed_docs(args: &SeedDocsArgs) -> anyhow::Result<bool> {
    let opts = match &args.db {
        Some(url) => options_from_url(url)?,
        None => args
            .sides
            .karat_db()?
            .context("seed-docs requires --db or --karat-db/--karat-sites")?,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let list = rt.block_on(async {
        let mut conn = db::connect(&opts).await?;
        guard::read_seed_list(&mut conn).await
    })?;
    let text = list.render();
    let source = db::database_name(&opts).unwrap_or_default();
    if args.check {
        let cur = std::fs::read_to_string(&args.out).unwrap_or_default();
        if cur == text {
            println!(
                "seed-docs --check: {} is the same ({} documents, {} tables)",
                args.out.display(),
                list.len(),
                list.tables.len()
            );
            return Ok(true);
        }
        eprintln!(
            "seed-docs --check: {} differs from DB {source}; regenerate, then commit",
            args.out.display()
        );
        return Ok(false);
    }
    std::fs::write(&args.out, &text)
        .with_context(|| format!("failed to write {}", args.out.display()))?;
    println!(
        "seed-docs: {} documents from {} tables of DB {source} to {}",
        list.len(),
        list.tables.len(),
        args.out.display()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn sides_with(oracle_url: &str, oracle_db: Option<&str>) -> SideArgs {
        SideArgs {
            oracle_url: oracle_url.into(),
            oracle_host: "oe.localhost".into(),
            oracle_db: oracle_db.map(str::to_owned),
            karat_url: "http://127.0.0.1:19303".into(),
            karat_host: "karat.localhost".into(),
            karat_db: None,
            karat_sites: PathBuf::from("var/sites-karat_m5s03"),
        }
    }

    /// M5-D18 h item 2: `DIFFTEST_ORACLE_KIND=oe` requires explicit OE DB/Redis/files; the DB, compose project, Redis,
    /// and port of the live oracle are rejected; OE variables without `kind=oe` are rejected.
    #[test]
    fn explicit_oe_target_and_live_oracle_rejected() {
        let dir = std::env::temp_dir();
        let files = dir.to_string_lossy().into_owned();
        let oe_db = "mysql://karat_m6s03_oe:x@127.0.0.1:3320/karat_m6s03_oe";
        let env_of = |pairs: Vec<(&'static str, String)>| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())
        };
        let base = || {
            vec![
                ("DIFFTEST_ORACLE_KIND", "oe".to_owned()),
                ("DIFFTEST_ORACLE_REDIS", "127.0.0.1:20803".to_owned()),
                ("DIFFTEST_ORACLE_FILES", files.clone()),
            ]
        };
        let good = sides_with("http://127.0.0.1:20703", Some(oe_db));
        let k = oracle_kind(&env_of(base()), &good).unwrap();
        assert_eq!(
            k,
            OracleKind::Oe(OeTarget {
                db: "karat_m6s03_oe".into(),
                redis: "127.0.0.1:20803".into(),
                files: dir.clone(),
                socketio: None,
            })
        );
        // G2-fix-c: DIFFTEST_ORACLE_SOCKETIO only takes the OE socket.io 127.0.0.1:209NN; the live oracle and other
        // ports are rejected.
        for (val, want) in [
            ("http://127.0.0.1:20903", "127.0.0.1:20903"),
            ("127.0.0.1:20999", "127.0.0.1:20999"),
            ("127.0.0.1:20082", "127.0.0.1:20082"),
            ("http://127.0.0.1:20097", "127.0.0.1:20097"),
            ("http://localhost:20900/", "127.0.0.1:20900"),
        ] {
            let mut v = base();
            v.push(("DIFFTEST_ORACLE_SOCKETIO", val.into()));
            match oracle_kind(&env_of(v), &good).unwrap() {
                OracleKind::Oe(oe) => assert_eq!(oe.socketio.as_deref(), Some(want), "{val}"),
                OracleKind::Live => panic!("{val}: not OE"),
            }
        }
        for bad in [
            "http://127.0.0.1:8020",
            "http://127.0.0.1:9000",
            "http://127.0.0.1:20899",
            "http://127.0.0.1:19903",
            "http://127.0.0.1:20081",
            "http://127.0.0.1:20303",
            "http://127.0.0.1:16398",
            "http://127.0.0.1:21000",
            "http://10.0.0.5:20903",
            "http://127.0.0.1",
        ] {
            let mut v = base();
            v.push(("DIFFTEST_ORACLE_SOCKETIO", bad.into()));
            assert!(oracle_kind(&env_of(v), &good).is_err(), "{bad}");
        }
        let e = oracle_kind(
            &env_of(vec![(
                "DIFFTEST_ORACLE_SOCKETIO",
                "http://127.0.0.1:20903".into(),
            )]),
            &good,
        )
        .unwrap_err();
        assert!(
            e.contains("DIFFTEST_ORACLE_SOCKETIO is only for DIFFTEST_ORACLE_KIND=oe"),
            "{e}"
        );
        // Default: the live oracle; OE variables without a kind are rejected.
        assert_eq!(
            oracle_kind(&env_of(vec![]), &good).unwrap(),
            OracleKind::Live
        );
        let e = oracle_kind(
            &env_of(vec![("DIFFTEST_ORACLE_REDIS", "127.0.0.1:20803".into())]),
            &good,
        )
        .unwrap_err();
        assert!(e.contains("is only for DIFFTEST_ORACLE_KIND=oe"), "{e}");
        // Live oracle DB.
        let live_db = sides_with(
            "http://127.0.0.1:20703",
            Some("mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2"),
        );
        let e = oracle_kind(&env_of(base()), &live_db).unwrap_err();
        assert!(e.contains("is not an OE DB"), "{e}");
        assert!(oracle_kind(&env_of(base()), &sides_with("http://127.0.0.1:20703", None)).is_err());
        // Live oracle compose project.
        let mut v = base();
        v.push(("DIFFTEST_ORACLE_COMPOSE", "karat-oracle".into()));
        assert!(
            oracle_kind(&env_of(v), &good)
                .unwrap_err()
                .contains("karat-oracle")
        );
        // Redis outside 208NN (Karat 6320, another service 6379).
        for bad in [
            "127.0.0.1:6320",
            "127.0.0.1:6379",
            "10.0.0.5:20803",
            "20803",
        ] {
            let mut v = base();
            v[1].1 = bad.into();
            assert!(oracle_kind(&env_of(v), &good).is_err(), "{bad}");
        }
        // Live oracle URL 8020.
        let e = oracle_kind(
            &env_of(base()),
            &sides_with("http://127.0.0.1:8020", Some(oe_db)),
        )
        .unwrap_err();
        assert!(e.contains("8020"), "{e}");
        // The OE ports of M6-D6 equal the TS guard `target-kind.ts`: the inner bounds and the CI ports are accepted;
        // the outer bounds, other OE services, Karat `203NN`, and the M5 OE ports are rejected.
        for port in [20700, 20751, 20761, 20799, 20080, 20095] {
            let url = format!("http://127.0.0.1:{port}");
            assert!(
                oracle_kind(&env_of(base()), &sides_with(&url, Some(oe_db))).is_ok(),
                "{port}"
            );
        }
        for port in [
            8021, 8024, 8025, 16398, 19703, 20081, 20094, 20303, 20403, 20699, 20800, 20903,
        ] {
            let url = format!("http://127.0.0.1:{port}");
            let e = oracle_kind(&env_of(base()), &sides_with(&url, Some(oe_db))).unwrap_err();
            assert!(e.contains("20700-20799, 20080, 20095"), "{port}: {e}");
        }
        // Local hosts only; an OE port on another host is not an OE of this server.
        for (url, ok) in [
            ("http://oracle.localhost:20703", true),
            ("http://localhost:20703/", true),
            ("http://10.0.0.5:20703", false),
            ("http://oracle.localhost.example.com:20703", false),
            ("http://127.0.0.1@example.com:20703", false),
            ("http://127.0.0.1", false),
        ] {
            assert_eq!(
                oracle_kind(&env_of(base()), &sides_with(url, Some(oe_db))).is_ok(),
                ok,
                "{url}"
            );
        }
        // The file directory does not exist.
        let mut v = base();
        v[2].1 = "/tidak/ada/oe-s03".into();
        assert!(oracle_kind(&env_of(v), &good).is_err());
        // OE DB names (`oracle_jobs::is_oe_db_name`): CI lanes are accepted, the main CI DB and Karat DBs are rejected.
        for (db, ok) in [
            ("karat_citest_m6oe", true),
            ("karat_citest_m6a6a", true),
            ("karat_citest", false),
            ("karat_m6s03", false),
            ("karat_dev", false),
        ] {
            let url = format!("mysql://u:x@127.0.0.1:3320/{db}");
            let sides = sides_with("http://127.0.0.1:20703", Some(&url));
            assert_eq!(oracle_kind(&env_of(base()), &sides).is_ok(), ok, "{db}");
        }
    }

    /// Review G4 C-2: a gate ≥ M4 against Karat without `--karat-log` is rejected; a self-check (gate None), the M3
    /// gate, and `--property-only` are not.
    #[test]
    fn m4_gate_requires_karat_log() {
        assert!(
            require_karat_log(Some(4), false, false).is_some_and(|m| m.contains("--karat-log"))
        );
        assert!(require_karat_log(Some(5), false, false).is_some());
        assert_eq!(require_karat_log(Some(4), true, false), None);
        assert_eq!(require_karat_log(Some(3), false, false), None);
        assert_eq!(require_karat_log(None, false, false), None);
        assert_eq!(require_karat_log(Some(4), false, true), None);
    }

    #[test]
    fn summary_contains_d4_mode() {
        let sum = karat_difftest::report::Summary::default();
        let dur = DirDurations::default();
        let on = summary_tsv(
            &sum,
            &dur,
            &[],
            &Default::default(),
            &Default::default(),
            Some(4),
            true,
            true,
        );
        assert!(on.lines().any(|l| l == "d4_mode\ton"), "{on}");
        let off = summary_tsv(
            &sum,
            &dur,
            &[],
            &Default::default(),
            &Default::default(),
            Some(4),
            false,
            true,
        );
        assert!(off.lines().any(|l| l == "d4_mode\toff"), "{off}");
    }

    /// Handoff-wave2 section 9 item 6 (G2-fix-c): the `difftest:myisam` line and the summary name the W4 mode; mode
    /// `gate` is no longer printed as "report ... (not gated)".
    #[test]
    fn myisam_line_names_mode() {
        let gate = RunTimes {
            myisam_mode: "gate",
            ..Default::default()
        };
        let line = myisam_line(&gate);
        assert!(
            line.starts_with(
                "difftest:myisam gate (W4, S2): 0 scenarios, 0 report-only difference lines"
            ),
            "{line}"
        );
        assert!(
            line.contains("gated") && !line.contains("not gated"),
            "{line}"
        );
        let report = RunTimes {
            myisam_mode: "report",
            myisam_report_scenarios: 2,
            myisam_report_lines: 5,
            ..Default::default()
        };
        let line = myisam_line(&report);
        assert!(
            line.starts_with(
                "difftest:myisam report (W4, S2): 2 scenarios, 5 report-only difference lines"
            ),
            "{line}"
        );
        assert!(line.contains("not gated"), "{line}");
        let sum = karat_difftest::report::Summary::default();
        let tsv = summary_tsv(
            &sum,
            &DirDurations::default(),
            &[],
            &Default::default(),
            &gate,
            Some(4),
            true,
            true,
        );
        assert!(tsv.lines().any(|l| l == "myisam_mode\tgate"), "{tsv}");
        // O5 (K-M5-58): the log barrier keys in the W7 summary.
        let o5 = RunTimes {
            log_barrier_count: 538,
            log_barrier_seconds: 12.34,
            log_barrier_failures: 1,
            step_settle_count: 7,
            step_settle_seconds: 0.25,
            ..Default::default()
        };
        let tsv = summary_tsv(
            &sum,
            &DirDurations::default(),
            &[],
            &Default::default(),
            &o5,
            Some(4),
            true,
            true,
        );
        for want in [
            "log_barrier_count\t538",
            "log_barrier_seconds\t12.3",
            "log_barrier_failures\t1",
            "step_settle_count\t7",
            "step_settle_seconds\t0.2",
            "end_pause_seconds\t0.0",
            "full_dbdiff_isolations\t0",
        ] {
            assert!(tsv.lines().any(|l| l == want), "{want}: {tsv}");
        }
        // K-M5-73 b: number of opt-in isolations, those that failed, and their seconds in the W7 summary.
        let iso = RunTimes {
            isolations: 2,
            isolation_failures: 1,
            isolation_seconds: 1.26,
            ..Default::default()
        };
        let tsv = summary_tsv(
            &sum,
            &DirDurations::default(),
            &[],
            &Default::default(),
            &iso,
            Some(5),
            true,
            true,
        );
        for want in [
            "full_dbdiff_isolations\t2",
            "full_dbdiff_isolation_failures\t1",
            "full_dbdiff_isolation_seconds\t1.3",
        ] {
            assert!(tsv.lines().any(|l| l == want), "{want}: {tsv}");
        }
    }

    #[test]
    fn only_substring_stays_default_and_only_exact_whole_name() {
        let only = vec!["desk/".to_owned()];
        let none: Vec<String> = Vec::new();
        let sub = Selection {
            substrings: &only,
            exact: &none,
        };
        // The default behaviour of `--only` does not change: a substring also selects write/desk/*.
        assert!(sub.matches("desk/boot_admin"));
        assert!(sub.matches("write/desk/savedocs"));
        let exact = vec!["desk/boot_admin".to_owned()];
        let ex = Selection {
            substrings: &none,
            exact: &exact,
        };
        assert!(ex.matches("desk/boot_admin"));
        assert!(!ex.matches("desk/boot_admin_v4"));
        assert!(!ex.matches("write/desk/boot_admin"));
        assert!(!ex.is_empty());
        assert!(
            Selection {
                substrings: &none,
                exact: &none
            }
            .is_empty()
        );
        // Combined: one of the two matching is enough.
        let both = Selection {
            substrings: &only,
            exact: &exact,
        };
        assert!(both.matches("write/desk/savedocs"));
        let names = ["desk/boot_admin", "read/a"];
        assert!(ex.missing_exact(names.iter().copied()).is_empty());
        let typo = vec!["desk/boot_admn".to_owned(), "read/a".to_owned()];
        let ty = Selection {
            substrings: &none,
            exact: &typo,
        };
        assert_eq!(ty.missing_exact(names.iter().copied()), ["desk/boot_admn"]);
    }

    fn marked(name: &str, extra: &str) -> Loaded {
        let yaml = format!(
            "name: {name}\n{extra}steps:\n  - name: x\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n"
        );
        Loaded {
            path: PathBuf::from(format!("scenarios/{name}.yaml")),
            rel: name.to_owned(),
            scenario: serde_yaml_ng::from_str(&yaml).unwrap(),
            generated: false,
        }
    }

    /// R0B-3: `oracle: oe` scenarios are rejected against the live oracle (also in a whole run), are left out and
    /// counted only with `--without-oe` in a whole run, and that option is rejected outside the live oracle.
    #[test]
    fn oe_oracle_fence() {
        let all = [
            marked("read/a", ""),
            marked("write/server_script/x", "oracle: oe\n"),
            marked("newsite/boot", "site: fresh\n"),
        ];
        let pick = |idx: &[usize]| idx.iter().map(|i| &all[*i]).collect::<Vec<&Loaded>>();
        let names = |v: Vec<&Loaded>| v.iter().map(|l| l.rel.clone()).collect::<Vec<_>>();
        // Without the option: a whole run and an explicit selection are both rejected with the names of the scenarios.
        for whole in [true, false] {
            let e = oe_fence(pick(&[0, 1, 2]), true, false, whole).unwrap_err();
            assert!(e.starts_with("NOT-RUN: 2 scenarios"), "{e}");
            assert!(e.contains("write/server_script/x, newsite/boot"), "{e}");
        }
        // `--without-oe` in a whole run: left out and counted; without marked scenarios the count is 0.
        let (rest, n) = oe_fence(pick(&[0, 1, 2]), true, true, true).unwrap();
        assert_eq!((names(rest), n), (vec!["read/a".to_owned()], Some(2)));
        let (rest, n) = oe_fence(pick(&[0]), true, true, false).unwrap();
        assert_eq!((names(rest), n), (vec!["read/a".to_owned()], Some(0)));
        // `--without-oe` together with --only/--only-exact that names a marked scenario: still an error.
        for idx in [&[1usize][..], &[0, 1]] {
            let e = oe_fence(pick(idx), true, true, false).unwrap_err();
            assert!(e.contains("write/server_script/x"), "{e}");
            assert!(e.contains("--without-oe does not exclude"), "{e}");
        }
        assert!(
            oe_fence(pick(&[1, 2]), true, true, true).is_err(),
            "empty run"
        );
        // OE and Karat vs Karat: they run, without a count; the option is rejected.
        let (rest, n) = oe_fence(pick(&[0, 1]), false, false, true).unwrap();
        assert_eq!((rest.len(), n), (2, None));
        let e = oe_fence(pick(&[0]), false, true, true).unwrap_err();
        assert!(e.contains("is only for the live oracle"), "{e}");
        // `site: fresh` in a fixture run.
        let fixture = |idx: &[usize], without: bool, whole: bool| {
            site_select(pick(idx), RunSite::Fixture, false, without, whole)
        };
        let (rest, n) = fixture(&[0, 1], false, true).unwrap();
        assert_eq!((rest.len(), n), (2, None));
        for whole in [true, false] {
            let e = fixture(&[0, 2], false, whole).unwrap_err();
            assert!(e.contains("newsite/boot") && !e.contains("read/a"), "{e}");
            assert!(e.contains("or exclude"), "{e}");
        }
    }

    /// `--without-fresh`: a fixture run against the OE leaves fresh scenarios out of a whole selection and counts them;
    /// an explicit selection, an empty run, the live oracle, and `--site fresh` are rejected.
    #[test]
    fn without_fresh_excludes_newsite_scenarios() {
        let all = [
            marked("read/a", ""),
            marked("write/server_script/x", "oracle: oe\n"),
            marked("newsite/boot", "site: fresh\n"),
        ];
        let pick = |idx: &[usize]| -> Vec<&Loaded> { idx.iter().map(|i| &all[*i]).collect() };
        let go = |idx: &[usize], whole: bool| {
            site_select(pick(idx), RunSite::Fixture, false, true, whole)
        };
        let (rest, n) = go(&[0, 1, 2], true).unwrap();
        let names: Vec<&str> = rest.iter().map(|l| l.scenario.name.as_str()).collect();
        assert_eq!(
            (names, n),
            (vec!["read/a", "write/server_script/x"], Some(1))
        );
        // Without fresh scenarios the count is 0, also with an explicit selection.
        for whole in [true, false] {
            let (rest, n) = go(&[0], whole).unwrap();
            assert_eq!((rest.len(), n), (1, Some(0)));
        }
        for idx in [&[2usize][..], &[0, 2]] {
            let e = go(idx, false).unwrap_err();
            assert!(e.contains("newsite/boot"), "{e}");
            assert!(e.contains("--without-fresh does not exclude"), "{e}");
        }
        assert!(go(&[2], true).is_err(), "empty run");

        assert!(without_fresh_target(RunSite::Fixture, false, true).is_ok());
        for (site, live, text) in [
            (RunSite::Fixture, true, "--without-oe"),
            (RunSite::Fresh, false, "conflicts"),
            (RunSite::Fresh, true, "conflicts"),
        ] {
            let e = without_fresh_target(site, live, true).unwrap_err();
            assert!(e.contains(text), "{e}");
            assert!(without_fresh_target(site, live, false).is_ok());
        }
    }

    /// `--without`: only name prefixes, counted per prefix; an empty prefix, a prefix without a match, and an empty run
    /// are rejected.
    #[test]
    fn without_excludes_by_prefix() {
        let all = [
            marked("read/app/a", ""),
            marked("app/hello", "oracle: oe\n"),
            marked("app/report", "oracle: oe\n"),
            marked("write/x", ""),
        ];
        let go = |prefixes: &[&str]| {
            let prefixes: Vec<String> = prefixes.iter().map(|p| (*p).to_owned()).collect();
            without_prefix(all.iter().collect(), &prefixes).map(|(rest, n)| {
                let names: Vec<&str> = rest.iter().map(|l| l.scenario.name.as_str()).collect();
                (names, n)
            })
        };
        assert_eq!(go(&[]).unwrap().0.len(), 4);
        let (names, n) = go(&["app/"]).unwrap();
        assert_eq!(names, ["read/app/a", "write/x"]);
        assert_eq!(n, [2]);
        for bad in [&["ap/"][..], &[""], &["app/", "app/hello"]] {
            let e = go(bad).unwrap_err();
            assert!(e.contains("no scenario has this prefix"), "{e}");
        }
        let e = go(&["read/", "app/", "write/"]).unwrap_err();
        assert!(e.contains("no scenario left"), "{e}");
    }

    /// `--site fresh` (M6-D11): only fresh scenarios, never the live oracle, and an explicit pristine on both sides.
    #[test]
    fn fresh_site_fence() {
        let all = [
            marked("read/a", ""),
            marked("write/server_script/x", "oracle: oe\n"),
            marked("newsite/boot", "site: fresh\n"),
        ];
        let pick = |idx: &[usize]| -> Vec<&Loaded> { idx.iter().map(|i| &all[*i]).collect() };
        // Whole selection: only fresh, the rest are counted.
        let (sel, other) =
            site_select(pick(&[0, 1, 2]), RunSite::Fresh, false, false, true).unwrap();
        assert_eq!(
            (sel.len(), sel[0].scenario.name.as_str(), other),
            (1, "newsite/boot", Some(2))
        );
        // An explicit selection that contains a fixture scenario: an error with its name.
        let e = site_select(pick(&[0, 2]), RunSite::Fresh, false, false, false).unwrap_err();
        assert!(e.contains("read/a") && !e.contains("newsite/boot"), "{e}");
        assert!(site_select(pick(&[2]), RunSite::Fresh, false, false, false).is_ok());
        // The live oracle is rejected even when the whole selection is fresh.
        let e = site_select(pick(&[2]), RunSite::Fresh, true, false, true).unwrap_err();
        assert!(e.contains("only runs against OE"), "{e}");
        let e = site_select(pick(&[0, 1]), RunSite::Fresh, false, false, true).unwrap_err();
        assert!(e.contains("no scenario"), "{e}");

        let side = || ResetSide {
            db: "karat_m6s03".into(),
            flush: CacheFlush::Fake(std::sync::Arc::new(|_| Ok(()))),
            files: None,
            live_oracle: false,
        };
        let setup = |b: Result<ResetSide, String>| ResetSetup {
            admin: ResetDb::Fake(
                std::sync::Arc::new(|_| Ok(())),
                std::sync::Arc::new(|_, _| Ok(())),
            ),
            pristine: "karat_m6s03_pristine_fresh".into(),
            sides: [Ok(side()), b],
        };
        assert!(fresh_reset(Some(&setup(Ok(side()))), true).is_ok());
        for (reset, explicit, why) in [
            (None, true, "DIFFTEST_RESET=all"),
            (Some(setup(Ok(side()))), false, "DIFFTEST_PRISTINE_DB"),
            (
                Some(setup(Err("Karat database is not configured".into()))),
                true,
                "Karat database",
            ),
        ] {
            let e = fresh_reset(reset.as_ref(), explicit).err().unwrap();
            assert!(e.starts_with("NOT-RUN") && e.contains(why), "{e}");
        }
    }

    /// `gen --check` rejects a literal sink in the scenario tree, not only in the generator result.
    #[test]
    fn literal_sink_in_scenario_tree() {
        let dir = std::env::temp_dir().join(format!("karat-difftest-sink-{}", std::process::id()));
        let write = |port: &str| {
            let sub = dir.join("write/email");
            std::fs::create_dir_all(&sub).unwrap();
            std::fs::write(
                sub.join("a.yaml"),
                format!(
                    "name: write/email/a\nmilestone: M6\nas: Administrator\nisolation: reset\nsteps:\n  - name: x\n    \
                     request:\n      method: POST\n      path: /api/resource/Email Account\n      json: {{ smtp_port: \"{port}\" }}\n    \
                     expect_same: [status]\n"
                ),
            )
            .unwrap();
        };
        write("${smtp_port}");
        assert_eq!(tree_sink_literals(&dir).unwrap(), Vec::<String>::new());
        write("20083");
        let e = tree_sink_literals(&dir).unwrap();
        assert!(
            e.len() == 1 && e[0].contains("20083") && e[0].contains("a.yaml"),
            "{e:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `--list-oe`: format `<name>TAB<fresh|->` sorted by name, empty is valid, a broken file = an error.
    #[test]
    fn oe_listing() {
        let all = [
            marked("write/z", "oracle: oe\n"),
            marked("read/a", ""),
            marked("newsite/boot", "site: fresh\n"),
        ];
        assert_eq!(
            oe_list(&all, &Vec::new()).unwrap(),
            "newsite/boot\tfresh\nwrite/z\t-\n"
        );
        assert_eq!(oe_list(&all[1..2], &Vec::new()).unwrap(), "");
        let e = oe_list(
            &all,
            &vec![("write/r".into(), "invalid scenario write/r.yaml".into())],
        )
        .unwrap_err();
        assert!(e.contains("write/r.yaml"), "{e}");
    }

    /// The `ran` lines of the summary: only the names that are given, after the `dir` lines; the old keys do not
    /// change.
    #[test]
    fn summary_contains_ran() {
        let sum = karat_difftest::report::Summary::default();
        let tsv = |ran: &[String]| {
            summary_tsv(
                &sum,
                &DirDurations::default(),
                ran,
                &Default::default(),
                &RunTimes::default(),
                None,
                false,
                true,
            )
        };
        let base = tsv(&[]);
        assert!(!base.contains("ran\t"), "{base}");
        let with = tsv(&["read/a".to_owned(), "write/x".to_owned()]);
        assert_eq!(with, format!("{base}ran\tread/a\nran\twrite/x\n"));
    }

    /// K-M5-8 (M5-D21): the live oracle without a window token rejects a run that contains write/, desk/, auth/
    /// (including a run without `--only`); read/ and www/ are allowed, with reset/ddl scenarios recorded as NOT-RUN; a
    /// window, the OE, and Karat vs Karat are not affected.
    #[test]
    fn live_oracle_scope_fence_write_desk_auth() {
        let dir = std::env::temp_dir().join(format!("karat-difftest-fence-{}", std::process::id()));
        let step = "steps:\n  - name: x\n    request: { method: GET, path: /x }\n    expect_same: [status]\n";
        let files = [
            ("read/a", ""),
            ("read/bench/r", "isolation: reset\n"),
            ("www/w", ""),
            ("write/www/f", ""),
            ("write/x", ""),
            ("desk/d", ""),
            ("auth/l", ""),
            ("write/harness/ddl", "isolation: reset\nddl: true\n"),
        ];
        for (name, extra) in files {
            let path = dir.join(format!("{name}.yaml"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, format!("name: {name}\n{extra}{step}")).unwrap();
        }
        let (all, broken) = load_scenarios(&dir).unwrap();
        assert!(broken.is_empty(), "{broken:?}");
        let pick = |only: &[&str], exact: &[&str]| -> Vec<Loaded> {
            let only: Vec<String> = only.iter().map(|s| (*s).to_owned()).collect();
            let exact: Vec<String> = exact.iter().map(|s| (*s).to_owned()).collect();
            let sel = Selection {
                substrings: &only,
                exact: &exact,
            };
            all.iter()
                .filter(|l| sel.is_empty() || sel.matches(&l.scenario.name))
                .cloned()
                .collect()
        };
        let fence = |v: &[Loaded], live: bool, window: bool| {
            let r: Vec<&Loaded> = v.iter().collect();
            live_scope_fence(&r, live, window)
        };

        // A run without `--only` (e.g. `--milestone M4` or `make difftest-self`): rejected, the message names M5-D21
        // and how to run `--only read/`.
        let full = pick(&[], &[]);
        let e = fence(&full, true, false).unwrap_err();
        assert!(e.starts_with("NOT-RUN"), "{e}");
        assert!(e.contains("M5-D21"), "{e}");
        assert!(e.contains("--only read/"), "{e}");
        assert!(e.contains("5 scenarios"), "{e}");
        for n in ["write/x", "desk/d", "auth/l", "write/www/f"] {
            assert!(e.contains(n), "{n}: {e}");
        }
        // One scenario in each fenced directory is enough for a rejection.
        for one in ["write/x", "desk/d", "auth/l", "write/harness/ddl"] {
            assert!(fence(&pick(&[], &[one]), true, false).is_err(), "{one}");
        }
        // `--only www/` also selects write/www/*: rejected; `--only-exact www/w` is allowed.
        assert!(fence(&pick(&["www/"], &[]), true, false).is_err());
        assert_eq!(
            fence(&pick(&[], &["www/w"]), true, false).unwrap(),
            Vec::<String>::new()
        );
        // `--only read/`: allowed; a reset scenario in read/ is recorded as NOT-RUN (it does not pass silently).
        let read = pick(&["read/"], &[]);
        assert_eq!(read.len(), 2);
        assert_eq!(fence(&read, true, false).unwrap(), ["read/bench/r"]);
        // Valid window token: everything is allowed (ci.sh full, gate agents).
        assert_eq!(fence(&full, true, true).unwrap(), Vec::<String>::new());
        // OE and Karat vs Karat (live = false): not affected, with or without a token.
        assert_eq!(fence(&full, false, false).unwrap(), Vec::<String>::new());
        assert_eq!(fence(&full, false, true).unwrap(), Vec::<String>::new());
        // Property only: no scenarios run, so nothing is fenced.
        assert_eq!(fence(&[], true, false).unwrap(), Vec::<String>::new());
        // The list of examples is truncated.
        let many: Vec<Loaded> = (0..7)
            .map(|i| {
                let mut l = full[0].clone();
                l.scenario.name = format!("write/m{i}");
                l
            })
            .collect();
        let e = fence(&many, true, false).unwrap_err();
        assert!(e.contains("7 scenarios") && e.contains("(+2)"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn loader_skips_dbdiff_rules_and_collects_broken_files() {
        let dir = std::env::temp_dir().join(format!("karat-difftest-load-{}", std::process::id()));
        for d in ["read", "write", "property"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let ok = "name: read/a\nsteps:\n  - name: x\n    request: { method: GET, path: /x }\n    expect_same: [status]\n";
        std::fs::write(dir.join("read/a.yaml"), ok).unwrap();
        std::fs::write(dir.join("write/dbdiff.yaml"), "tables: {}\n").unwrap();
        std::fs::write(dir.join("write/b.yaml"), "name: write/b\nsteps: [ {\n").unwrap();
        std::fs::write(dir.join("property/filters.yaml"), "seed: x\n").unwrap();
        let (loaded, broken) = load_scenarios(&dir).unwrap();
        let rels: Vec<&str> = loaded.iter().map(|l| l.rel.as_str()).collect();
        assert_eq!(rels, ["read/a"]);
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].0, "write/b");
        assert!(broken[0].1.contains("invalid scenario"), "{}", broken[0].1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
