//! `karat-difftest`: jalankan skenario difftest terhadap oracle dan Karat.
//!
//! Biasanya dipanggil lewat `scripts/difftest.sh` (memulihkan DB dan menyalakan Karat) atau
//! `make difftest`/`make difftest-self`. Lihat `docs/difftest.md`.
//!
//! - `karat-difftest [ROOT]`: skenario; `--property N` menjalankan property test filter (M2-D15) lebih dulu,
//!   tepat setelah pemulihan DB oleh script.
//! - `karat-difftest gen [--check]`: generator matriks `scenarios/read/filter/` (docs/m2/plan.md S10) dan meta semua
//!   DocType `scenarios/read/meta/` (S14).

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};
use karat_difftest::db::{options_from_site, options_from_url};
use karat_difftest::generator::{self, Spec as GenSpec};
use karat_difftest::http::Target;
use karat_difftest::property::{self, LiveJudge, Spec};
use karat_difftest::report::{ReadTally, Summary, is_gating, render};
use karat_difftest::runner::{Config, Runner};
use karat_difftest::scenario::{ValidateCtx, deviation_refs, load_all, milestone_rank, validate};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(
    name = "karat-difftest",
    about = "Differential test Karat terhadap oracle Frappe",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
    /// Direktori skenario.
    #[arg(default_value = "scenarios")]
    root: PathBuf,
    /// Hanya validasi skema skenario (tanpa server, tanpa database).
    #[arg(long)]
    check: bool,
    /// Kedua sisi = oracle: membuktikan skenario dan normalisasi lulus dan deterministik.
    #[arg(long)]
    self_check: bool,
    /// Hanya skenario yang namanya memuat teks ini (boleh diulang).
    #[arg(long = "only", value_name = "TEKS")]
    only: Vec<String>,
    /// Skenario dengan milestone di atas ini tetap dijalankan dan dilaporkan, tetapi tidak
    /// menentukan exit code. Diabaikan pada --self-check (semua wajib lulus terhadap oracle).
    #[arg(long, value_name = "Mn")]
    milestone: Option<String>,
    #[arg(
        long,
        env = "DIFFTEST_ORACLE_URL",
        default_value = "http://127.0.0.1:8020"
    )]
    oracle_url: String,
    #[arg(long, env = "DIFFTEST_ORACLE_HOST", default_value = "oracle.localhost")]
    oracle_host: String,
    /// `mysql://root:…@127.0.0.1:3320/<db site oracle>`; wajib untuk db_check dan --property.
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
    /// URL database Karat; bila kosong dibaca dari config site di --karat-sites.
    #[arg(long, env = "DIFFTEST_KARAT_DB")]
    karat_db: Option<String>,
    #[arg(
        long,
        env = "DIFFTEST_KARAT_SITES",
        default_value = "var/sites-difftest"
    )]
    karat_sites: PathBuf,
    /// Dokumen deviasi untuk memeriksa rujukan `deviation`.
    #[arg(long, default_value = "docs/deviations.md")]
    deviations: PathBuf,
    /// Tulis respons ternormalisasi per langkah ke direktori ini.
    #[arg(long, value_name = "DIR")]
    dump: Option<PathBuf>,
    /// Ulangi seluruh suite (dan property test) N kali (uji determinisme).
    #[arg(long, default_value_t = 1)]
    repeat: u32,
    /// Batas waktu per request (detik).
    #[arg(long, default_value_t = 60)]
    timeout: u64,
    /// Property test filter (M2-D15): N kasus sah oracle vs sisi B, sebelum skenario. 0 = tidak.
    #[arg(long, value_name = "N", default_value_t = 0)]
    property: u32,
    /// Seed property test (hex 1-64 digit, atau `random`); bawaan dari spesifikasi.
    #[arg(long, value_name = "HEX", env = "KARAT_PROPTEST_SEED")]
    seed: Option<String>,
    /// Spesifikasi property test (bawaan `<ROOT>/property/filters.yaml`).
    #[arg(long, value_name = "FILE")]
    property_spec: Option<PathBuf>,
    /// Hanya property test (tanpa skenario).
    #[arg(long)]
    property_only: bool,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Bangkitkan skenario matriks operator × fieldtype (`scenarios/read/filter/`) dan meta semua DocType
    /// (`scenarios/read/meta/`).
    Gen(GenArgs),
}

#[derive(Args, Debug)]
struct GenArgs {
    /// Spesifikasi generator (boleh diulang; bawaan semua spesifikasi di `crates/karat-difftest/matrix/`).
    #[arg(long, default_values = generator::DEFAULT_SPECS)]
    matrix: Vec<PathBuf>,
    /// Direktori skenario.
    #[arg(long, default_value = "scenarios")]
    root: PathBuf,
    /// Jangan menulis: gagal bila file ter-commit berbeda dari hasil generator (tahap CI `rust`).
    #[arg(long)]
    check: bool,
    /// Dokumen deviasi untuk validasi skenario hasil.
    #[arg(long, default_value = "docs/deviations.md")]
    deviations: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let res = match &cli.cmd {
        Some(Cmd::Gen(args)) => run_gen(args),
        None => run(&cli),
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
                "dua spesifikasi menulis ke {out}: file hasil yang satu akan dianggap basi oleh yang lain"
            );
        }
        let source = path.to_string_lossy().replace('\\', "/");
        let generated = spec.generate(&source)?;
        generator::validate_generated(&generated, &ctx)?;
        if args.check {
            let d = generator::diff_tree(&args.root, &out, &generated)?;
            for (what, list) in [
                ("belum ada", &d.missing),
                ("berbeda", &d.changed),
                ("basi", &d.stale),
            ] {
                for f in list {
                    eprintln!("gen --check: {f} {what}");
                }
            }
            if d.is_empty() {
                println!(
                    "gen --check: {} file {out} sama dengan {}",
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
            "gen: {} file di {}/{out} (baru {}, diubah {}, dihapus {})",
            generated.files.len(),
            args.root.display(),
            d.missing.len(),
            d.changed.len(),
            d.stale.len()
        );
    }
    if !ok {
        eprintln!(
            "gen --check: jalankan `cargo run -q -p karat-difftest -- gen` lalu commit hasilnya"
        );
    }
    Ok(ok)
}

fn run(cli: &Cli) -> anyhow::Result<bool> {
    let all = load_all(&cli.root)?;
    let ctx = ValidateCtx {
        deviations_doc: std::fs::read_to_string(&cli.deviations).ok(),
    };
    let problems = validate(&all, &ctx);
    if !problems.is_empty() {
        for p in &problems {
            eprintln!("{p}");
        }
        bail!("{} masalah di skenario", problems.len());
    }
    let spec_path = cli
        .property_spec
        .clone()
        .unwrap_or_else(|| Spec::default_path(&cli.root));
    if cli.check {
        let steps: usize = all.iter().map(|l| l.scenario.steps.len()).sum();
        println!("{} skenario valid ({steps} langkah)", all.len());
        println!("{}", ReadTally::from_loaded(&all).render(false));
        for (dev, steps) in deviation_refs(&all) {
            println!("{dev}: {} langkah ({})", steps.len(), steps.join(", "));
        }
        if spec_path.exists() {
            let spec = Spec::load(&spec_path)?;
            let p = spec.problems();
            if !p.is_empty() {
                bail!("{}: {}", spec_path.display(), p.join("; "));
            }
            println!(
                "spesifikasi property valid: {} ({} DocType)",
                spec_path.display(),
                spec.doctypes.len()
            );
        }
        return Ok(true);
    }
    let selected: Vec<_> = all
        .iter()
        .filter(|l| cli.only.is_empty() || cli.only.iter().any(|o| l.scenario.name.contains(o)))
        .collect();
    if selected.is_empty() && !cli.property_only {
        bail!("tidak ada skenario yang cocok");
    }
    if cli.property_only && cli.property == 0 {
        bail!("--property-only butuh --property N");
    }
    let gate = match (&cli.milestone, cli.self_check) {
        (_, true) | (None, _) => None,
        (Some(m), false) => {
            Some(milestone_rank(m).with_context(|| format!("--milestone `{m}` tidak valid"))?)
        }
    };

    let oracle = Target::new("oracle", &cli.oracle_url, &cli.oracle_host)?;
    let oracle_db = cli.oracle_db.as_deref().map(options_from_url).transpose()?;
    let (karat, karat_db) = if cli.self_check {
        (
            Target::new("oracle#2", &cli.oracle_url, &cli.oracle_host)?,
            oracle_db.clone(),
        )
    } else {
        let t = Target::new("karat", &cli.karat_url, &cli.karat_host)?;
        let db = match &cli.karat_db {
            Some(url) => Some(options_from_url(url)?),
            None => options_from_site(&cli.karat_sites, &cli.karat_host).ok(),
        };
        (t, db)
    };
    let run_id = format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    println!(
        "difftest {}: {} ({}) vs {} ({}), {} skenario, run {run_id}",
        if cli.self_check {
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
        println!("milestone gerbang: {m} (skenario di atasnya tidak menentukan exit code)");
    }
    let cfg = Config {
        a: oracle,
        b: karat,
        a_db: oracle_db.clone(),
        b_db: karat_db,
        dump_dir: cli.dump.clone(),
        run_id,
        timeout: Duration::from_secs(cli.timeout),
        self_check: cli.self_check,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut runner = Runner::new(cfg);
    let mut ok = true;

    if cli.property > 0 {
        let spec = Spec::load(&spec_path)?;
        let opts_db = oracle_db
            .as_ref()
            .context("--property butuh --oracle-db (katalog nilai dari DB oracle)")?;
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
                "\n### property test{}: {} kasus, seed {seed_hex} (ulang: --property {} --seed {seed_hex}), \
                 {} DocType, {} field, milestone {}{}",
                if cli.repeat > 1 {
                    format!(" putaran {}/{}", round + 1, cli.repeat)
                } else {
                    String::new()
                },
                cli.property,
                cli.property,
                cat.doctypes.len(),
                cat.fields_count(),
                spec.milestone,
                if opts.skip_timespan {
                    " (timespan dilewati: dekat tengah malam Asia/Jakarta)"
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
                (true, _) => "LULUS",
                (false, true) => "GAGAL",
                (false, false) => "GAGAL (di luar milestone gerbang, tidak menentukan exit code)",
            };
            println!("  => property {verdict}");
            ok &= rep.ok() || !gating;
        }
        if cli.property_only {
            return Ok(ok);
        }
    }

    let mut summary = Summary::default();
    for round in 0..cli.repeat.max(1) {
        if cli.repeat > 1 {
            println!("\n### putaran {}/{}", round + 1, cli.repeat);
        }
        for l in &selected {
            let report = rt.block_on(runner.run(l));
            let gating = is_gating(&report.milestone, gate);
            print!("{}", render(&report, gating));
            summary.add(&report, gating);
        }
    }
    println!("\n{}", summary.render());
    Ok(summary.ok() && ok)
}
