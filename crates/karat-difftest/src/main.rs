//! `karat-difftest`: jalankan skenario difftest terhadap oracle dan Karat.
//!
//! Biasanya dipanggil lewat `scripts/difftest.sh` (memulihkan DB dan menyalakan Karat) atau
//! `make difftest`/`make difftest-self`. Lihat `docs/difftest.md`.
//!
//! - `karat-difftest [ROOT]`: skenario; `--property N` menjalankan property test filter (M2-D15) lebih dulu,
//!   tepat setelah pemulihan DB oleh script.
//! - `karat-difftest gen [--check]`: generator matriks `scenarios/read/filter/` (docs/m2/plan.md S10) dan meta semua
//!   DocType `scenarios/read/meta/` (S14).
//! - `karat-difftest dbdiff`: dbdiff penuh dua DB (H6, M3-D13 butir 2): checksum semua tabel lalu isi tabel yang
//!   berbeda, dengan aturan `scenarios/write/dbdiff.yaml`.
//! - `karat-difftest parallel --target oracle|karat --variant p1 [--n 50]`: uji naming serentak (H9, M3-D13 butir 3).
//!
//! Pemuatan skenario (handoff gelombang 1 ke S4): dengan `--only`/`--only-exact`, file yang gagal di-parse atau gagal
//! validasi hanya fatal bila termasuk pilihan; `--check` dan run tanpa pilihan tetap fatal untuk semua file.
//! `--only` mencocokkan substring nama (`--only desk/` ikut memilih `write/desk/*`); `--only-exact` mencocokkan nama
//! utuh dan gagal bila nama itu tidak ada (catatan G1 bagian 6, review G2).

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
use karat_difftest::parallel::{self, Variant};
use karat_difftest::property::{self, LiveJudge, Spec};
use karat_difftest::report::{DirDurations, ReadTally, is_gating};
use karat_difftest::runner::{
    CacheFlush, Config, DbDiffPolicy, FilesReset, JobsProbe, Options, RedisSource, ResetDb,
    ResetSetup, ResetSide, Runner, ScenarioReport, SidesMode,
};
use karat_difftest::scenario::{
    GENERATED_MARK, Isolation, Loaded, PROPERTY_DIR, RISK_FROM_MILESTONE, Scenario, ValidateCtx,
    deviation_refs, milestone_rank, risk_legacy, validate,
};
use karat_difftest::suite::{self, FullDbdiff};
use sqlx::mysql::MySqlConnectOptions;
use std::path::{Path, PathBuf};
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
    /// Hanya skenario yang namanya memuat teks ini (substring; boleh diulang). `--only desk/` ikut memilih
    /// `write/desk/*`: untuk oracle hidup pakai `--only-exact`.
    #[arg(long = "only", value_name = "TEKS")]
    only: Vec<String>,
    /// Hanya skenario yang namanya persis ini (boleh diulang; digabung dengan `--only`). Nama yang tidak ada
    /// menggagalkan run.
    #[arg(long = "only-exact", value_name = "NAMA")]
    only_exact: Vec<String>,
    /// Skenario dengan milestone di atas ini tetap dijalankan dan dilaporkan, tetapi tidak
    /// menentukan exit code. Diabaikan pada --self-check (semua wajib lulus terhadap oracle).
    #[arg(long, value_name = "Mn")]
    milestone: Option<String>,
    #[command(flatten)]
    sides: SideArgs,
    /// Self-check: kedua sisi oracle (bawaan) atau kedua sisi Karat (`karat`: menguji harness, mis. `isolation:
    /// reset`, tanpa menyentuh oracle).
    #[arg(long, value_enum, default_value_t = SelfTarget::Oracle, requires = "self_check")]
    self_check_target: SelfTarget,
    /// dbdiff skenario (H6): `auto` = `write/**` dan `db_diff: auto`; `all` = semua skenario kecuali `db_diff: off`.
    #[arg(long, value_enum, env = "DIFFTEST_DBDIFF", default_value_t = DbDiffPolicy::Auto)]
    db_diff: DbDiffPolicy,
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
    /// Property test kebijakan password (M5-D14, S6): N kasus `test_password_strength` oracle vs sisi B (atau
    /// self-check), lalu keluar tanpa skenario. `--seed` dipakai bersama (bawaan `property_password::DEFAULT_SEED`).
    #[arg(long, value_name = "N", default_value_t = 0)]
    property_password: u32,
    /// dbdiff penuh (H6) oracle vs Karat di dalam run (K17): dengan `--milestone` tepat setelah kelompok skenario
    /// bergerbang, sebelum skenario di atas gerbang; tanpa `--milestone` setelah semua skenario. Gagal = exit 1.
    #[arg(long, conflicts_with = "self_check")]
    full_dbdiff: bool,
    /// Log server Karat (H5): baris D-4 (`Karat M1:`) diatribusikan ke langkah. Tegas (`GAGAL D4-LOG`) untuk
    /// skenario bergerbang bila `--milestone` ≥ M4, selain itu hanya dicetak (M4-D3). Diabaikan pada self-check oracle.
    #[arg(long, env = "DIFFTEST_KARAT_LOG", value_name = "FILE")]
    karat_log: Option<PathBuf>,
    /// Hanya periksa pagar oracle hidup (K-M5-8, M5-D21; [`live_scope_fence`]) atas pilihan skenario lalu keluar
    /// tanpa kunci dan tanpa request: 0 = diizinkan, 2 = ditolak. Dipakai `scripts/difftest.sh` sebelum pemulihan.
    #[arg(long, hide = true)]
    fence_check: bool,
    /// O4 (docs/m5/ci.md 7.5, tahap S3b): oracle vs Karat berurutan seperti sebelum O4 (sisi A dikirim dan dijawab
    /// dulu, lalu sisi B). Bawaan: kedua sisi serentak. Self-check selalu berurutan. Env `DIFFTEST_SERIAL_SIDES=1`.
    // Nilai env memakai `FalseyValueParser` (kosong/`0`/`false`/`no`/`off`/`n`/`f` = salah, selain itu benar), sama
    // dengan `runner::env_flag`. Parser bawaan `bool` clap hanya menerima `true`/`false`, sehingga
    // `DIFFTEST_SERIAL_SIDES=1` dari `scripts/difftest.sh` dan `ci.sh` dulu gagal dengan galat clap (kode 2).
    #[arg(long, env = "DIFFTEST_SERIAL_SIDES", value_parser = clap::builder::FalseyValueParser::new())]
    serial_sides: bool,
    /// O5 (K-M5-58): akhir skenario H5 lewat request penanda ke Karat (`karat serve` wajib ber-env
    /// `KARAT_LOG_BARRIER=1`), bukan jeda tetap `END_PAUSE` 200 ms; penanda yang tidak terbaca menggagalkan skenario
    /// bergerbang. Hanya bermakna dengan `--karat-log`. Env `DIFFTEST_LOG_BARRIER` (`FalseyValueParser`; dinyalakan
    /// `scripts/difftest.sh`, `0` = jalan kembali END_PAUSE).
    #[arg(long, env = "DIFFTEST_LOG_BARRIER", value_parser = clap::builder::FalseyValueParser::new())]
    log_barrier: bool,
}

/// Alamat dan database kedua sisi (dipakai run skenario, `dbdiff`, dan `parallel`).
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
}

impl SideArgs {
    fn oracle_db(&self) -> anyhow::Result<Option<MySqlConnectOptions>> {
        Ok(self
            .oracle_db
            .as_deref()
            .map(options_from_url)
            .transpose()?)
    }

    /// `--karat-db`, atau config site `--karat-sites`/`--karat-host` (`None` bila tidak terbaca).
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

    /// Kunci `common_site_config.json`/`site_config.json` site Karat (string).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SelfTarget {
    Oracle,
    Karat,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Bangkitkan skenario matriks operator × fieldtype (`scenarios/read/filter/`) dan meta semua DocType
    /// (`scenarios/read/meta/`).
    Gen(GenArgs),
    /// dbdiff penuh (H6): bandingkan seluruh isi DB oracle dan Karat (checksum, lalu isi tabel yang berbeda).
    Dbdiff(DbdiffArgs),
    /// Uji naming serentak (H9, M3-D13): N insert bersamaan ke satu kunci seri, periksa nama dan `tabSeries`.
    Parallel(ParallelArgs),
    /// Penjaga counter oracle (M4-D21 c): rekam `tabSeries`, counter Document Naming Rule, sequence
    /// autoincrement, dan jejak baris terlarang M4-D4 b/g (Dashboard Settings, Notification Settings
    /// `user_nosettings`, `last_synced_on` Dashboard Chart) DB `--oracle-db` (`--out`), atau bandingkan dengan
    /// rekaman (`--compare`; berbeda = exit 1).
    Counters(CountersArgs),
    /// Bangkitkan daftar tolak DocType ber-counter (M4-D21 d) dari DB hasil snapshot (`--db`, bawaan DB Karat).
    CounterDoctypes(CounterDoctypesArgs),
    /// Bangkitkan daftar dokumen seed snapshot (review G3 A-5, penjaga seed ikut `counters`) dari DB hasil
    /// snapshot (`--db`, bawaan DB Karat).
    SeedDocs(SeedDocsArgs),
    /// Reset sadar-skema DB target dari DB pristine (S2 M5, ci.md 7.2 O1): DML untuk isi beda, rebuild `CREATE TABLE
    /// … LIKE` untuk skema beda, sequence; `--verify-only` hanya memeriksa checksum dan sidik skema; `--manifest` /
    /// `--write-manifest` untuk `fixtures/pristine-v<n>.sums`. DB oracle hidup hanya di dalam jendela (M5-D18 h).
    ResetDb(karat_difftest::cmd_db::ResetDbArgs),
    /// Skema `information_schema` satu DB (dump) atau bedanya terhadap DB lain (`--against`), S2 M5.
    Schema(karat_difftest::cmd_db::SchemaArgs),
}

#[derive(Args, Debug)]
struct CountersArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Tulis snapshot counter ke file ini.
    #[arg(
        long,
        value_name = "FILE",
        conflicts_with = "compare",
        required_unless_present = "compare"
    )]
    out: Option<PathBuf>,
    /// Bandingkan counter sekarang dengan snapshot di file ini.
    #[arg(long, value_name = "FILE")]
    compare: Option<PathBuf>,
}

#[derive(Args, Debug)]
struct CounterDoctypesArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// URL DB sumber (bawaan: DB Karat dari `--karat-db`/`--karat-sites`, dipulihkan dari snapshot).
    #[arg(long, value_name = "URL")]
    db: Option<String>,
    /// File tujuan.
    #[arg(long, default_value = guard::COUNTER_DOCTYPES_PATH)]
    out: PathBuf,
    /// Jangan menulis: gagal bila file berbeda dari hasil.
    #[arg(long)]
    check: bool,
}

#[derive(Args, Debug)]
struct SeedDocsArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// URL DB sumber yang baru dipulihkan dari snapshot (bawaan: DB Karat dari `--karat-db`/`--karat-sites`).
    #[arg(long, value_name = "URL")]
    db: Option<String>,
    /// File tujuan.
    #[arg(long, default_value = guard::SEED_DOCS_PATH)]
    out: PathBuf,
    /// Jangan menulis: gagal bila file berbeda dari hasil.
    #[arg(long)]
    check: bool,
}

#[derive(Args, Debug)]
struct DbdiffArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Direktori skenario (aturan `write/dbdiff.yaml`).
    #[arg(long, default_value = "scenarios")]
    root: PathBuf,
    #[arg(long, default_value = "docs/deviations.md")]
    deviations: PathBuf,
}

#[derive(Args, Debug)]
struct ParallelArgs {
    #[command(flatten)]
    sides: SideArgs,
    /// Server sasaran.
    #[arg(long, value_enum)]
    target: ParallelTarget,
    /// Varian (boleh diulang).
    #[arg(long, value_enum, required = true)]
    variant: Vec<Variant>,
    /// Jumlah request serentak.
    #[arg(long, default_value_t = 50)]
    n: usize,
    /// Paling banyak K request terbuka sekaligus; sisanya dikirim begitu respons diterima (K19: meniru antrean
    /// gunicorn oracle `workers × threads` terhadap Karat). Tanpa opsi: semua n dilepas bersamaan.
    #[arg(long, env = "DIFFTEST_PARALLEL_IN_FLIGHT", value_name = "K")]
    in_flight: Option<usize>,
    /// Batas waktu per request (detik).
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
    // H6 (M4-D12, acceptance 5.7): runtime `current_thread` menjalankan parse, normalisasi, `diff`, dan drop body
    // di thread pemanggil `block_on`, jadi seluruh perintah berjalan di thread ber-stack `BIG_STACK` (64 MiB).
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
    let (all, broken) = load_scenarios(&cli.root)?;
    let ctx = ValidateCtx {
        deviations_doc: std::fs::read_to_string(&cli.deviations).ok(),
    };
    // `--only`/`--only-exact`: hanya file pilihan yang fatal (handoff gelombang 1); `--check` selalu global.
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
    // M4-D21 d: skenario `isolation: shared` M4+ tidak menyisip langsung ke DocType ber-counter.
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
        bail!("{} masalah di skenario", problems.len());
    }
    let skipped = broken.len() - broken.iter().filter(|(rel, _)| picked(rel)).count();
    if skipped > 0 {
        eprintln!("peringatan: {skipped} file skenario di luar --only gagal dimuat (diabaikan)");
    }
    let spec_path = cli
        .property_spec
        .clone()
        .unwrap_or_else(|| Spec::default_path(&cli.root));
    if cli.check {
        let steps: usize = all.iter().map(|l| l.scenario.steps.len()).sum();
        println!("{} skenario valid ({steps} langkah)", all.len());
        println!(
            "aturan dbdiff valid: {} ({} tabel)",
            cli.root.join(dbdiff::CONFIG_FILE).display(),
            dbdiff_cfg.tables.len()
        );
        println!("{}", ReadTally::from_loaded(&all).render(false));
        for (dev, steps) in deviation_refs(&all) {
            println!("{dev}: {} langkah ({})", steps.len(), steps.join(", "));
        }
        let loose = realtime_without_assertion(&all);
        println!(
            "realtime tanpa asersi per sisi (review G1 B-1; tambahkan `require` atau `expect_none`): {} langkah{}",
            loose.len(),
            if loose.is_empty() {
                String::new()
            } else {
                format!(" ({})", loose.join(", "))
            }
        );
        println!(
            "daftar tolak counter (M4-D21 d): {} DocType; {} skenario shared sebelum M4 menyisip ke DocType \
             ber-counter (ke oracle hanya dalam pemulihan){}",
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
            "langkah berisiko M5-D5 c di skenario sebelum M{RISK_FROM_MILESTONE} (warisan, dicatat tanpa ditolak): \
             {} langkah{}",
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
            "skenario ddl: true (jendela gerbang/OE, M5-D5 c): {}{}",
            ddl.len(),
            if ddl.is_empty() {
                String::new()
            } else {
                format!(" ({})", ddl.join(", "))
            }
        );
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
    let selected: Vec<_> = chosen
        .iter()
        .filter(|l| sel.is_empty() || sel.matches(&l.scenario.name))
        .collect();
    let missing = sel.missing_exact(selected.iter().map(|l| l.scenario.name.as_str()));
    if !missing.is_empty() {
        bail!(
            "--only-exact tanpa skenario bernama: {}",
            missing.join(", ")
        );
    }
    if selected.is_empty() && !cli.property_only {
        bail!("tidak ada skenario yang cocok");
    }
    if cli.property_only && cli.property == 0 {
        bail!("--property-only butuh --property N");
    }

    let sides = &cli.sides;
    let karat_self = cli.self_check && cli.self_check_target == SelfTarget::Karat;
    // M5-D18 h butir 2: sisi oracle = oracle hidup (bawaan) atau OE eksplisit (`DIFFTEST_ORACLE_KIND=oe`).
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let kind = oracle_kind(&env, sides).map_err(anyhow::Error::msg)?;
    let live = !karat_self && kind == OracleKind::Live;
    // K-M5-8, K-M5-14 (M5-D21): pagar cakupan oracle hidup, sebelum kunci oracle dan sebelum request apa pun.
    // Property (`--property-only`, `--property-password`) tidak menjalankan skenario terpilih.
    let runs_scenarios = !cli.property_only && cli.property_password == 0;
    let fenced: Vec<&Loaded> = if runs_scenarios {
        selected.clone()
    } else {
        Vec::new()
    };
    let inside_window = karat_difftest::fsrestore::inside_oracle_window();
    let not_run = live_scope_fence(&fenced, live, inside_window).map_err(anyhow::Error::msg)?;
    if cli.fence_check {
        println!(
            "pagar oracle hidup (M5-D21): diizinkan ({}; {} skenario terpilih)",
            if !live {
                "sisi oracle bukan oracle hidup"
            } else if inside_window {
                "di dalam jendela oracle"
            } else {
                "hanya read/ dan www/"
            },
            fenced.len()
        );
        return Ok(true);
    }
    if !not_run.is_empty() {
        println!(
            "pagar oracle hidup (M5-D21): {} skenario isolation: reset/ddl TIDAK-DIJALANKAN di luar jendela oracle \
             (tanpa request; dilaporkan gagal): {}",
            not_run.len(),
            not_run.join(", ")
        );
    }
    let gate = match (&cli.milestone, cli.self_check) {
        (_, true) | (None, _) => None,
        (Some(m), false) => {
            Some(milestone_rank(m).with_context(|| format!("--milestone `{m}` tidak valid"))?)
        }
    };
    if let Some(m) = require_karat_log(gate, cli.karat_log.is_some(), cli.property_only) {
        bail!("{m}");
    }

    // M4-D21 a: run yang memanggil oracle hidup memegang kunci bersama sampai selesai; OE tidak (M5-D21).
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
    // G2-fix-c: socket.io OE di port sendiri (`DIFFTEST_ORACLE_SOCKETIO`) untuk setiap sisi yang OE.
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
        println!("socket.io OE: {addr} (DIFFTEST_ORACLE_SOCKETIO)");
    }
    let run_id = format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    println!(
        "difftest {}: {} ({}) vs {} ({}), {} skenario, run {run_id}",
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
        println!("milestone gerbang: {m} (skenario di atasnya tidak menentukan exit code)");
    }
    if let OracleKind::Oe(oe) = &kind
        && !karat_self
    {
        println!(
            "sisi oracle: OE (M5-D18 h): DB {}, Redis {}, berkas {}; tanpa kunci oracle hidup dan penjaga counter",
            oe.db,
            oe.redis,
            oe.files.display()
        );
    }
    let reset = reset_setup(cli, karat_self, &kind, &oracle_db, &a_db, &karat_db)?;
    match &reset {
        Some(r) => println!(
            "isolation: reset: pristine {} (sisi A: {}, sisi B: {})",
            r.pristine,
            describe_side(&r.sides[0]),
            describe_side(&r.sides[1])
        ),
        None => println!("isolation: reset: tidak dikonfigurasi (DIFFTEST_RESET)"),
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
    opts.serial_sides = cli.serial_sides;
    let opts_cfg = std::sync::Arc::new(dbdiff_cfg);
    opts.dbdiff_cfg = opts_cfg.clone();
    opts.reset = reset;
    // H2: sumber berkas `fs_check` per sisi (oracle: container backend, hanya baca; Karat: direktori site lokal).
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
    // H5: atribusi log D-4 hanya bila ada sisi Karat.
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
            "log Karat: {} (atribusi D-4 {}; akhir skenario: {})",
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
        // Tidak ada oracle di run ini: tanpa antrean job RQ; kunci enkripsi dari config site Karat.
        opts.jobs = JobsProbe::Off;
        opts.oracle_compose = None;
        if opts.encryption_key.is_none() {
            opts.encryption_key = sides.karat_site_value("encryption_key");
        }
    } else if let OracleKind::Oe(oe) = &kind {
        // OE: antrean RQ lewat TCP ke Redis OE, tanpa docker compose; kunci enkripsi dari `site_config.json` OE.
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
    // G2-fix-c: sumber Redis `redis_check` per sisi (kunci `<db>|<key>`, hanya baca).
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
    // W5: antrean job sisi Karat (`jobs_karat::select`, badan S10) ditunggu serentak dengan antrean oracle.
    if !cli.self_check || karat_self {
        opts.karat_jobs =
            karat_difftest::jobs_karat::select(&karat_difftest::jobs_karat::KaratJobsTarget {
                db: cfg.b_db.as_ref().and_then(db::database_name),
                redis_url: sides.karat_site_value("redis_cache"),
            });
    }
    // Review G1 B-5: skenario shared warisan yang menyisip ke DocType ber-counter tidak dikirim ke oracle hidup yang
    // tidak dipulihkan run ini (sama dengan `isolation: reset`); daftar dari `guard::deny_check` di atas.
    let restore_all = std::env::var("DIFFTEST_RESTORE").is_ok_and(|v| v == "all");
    if live && !restore_all {
        opts.counter_refuse = deny_rep.legacy_rels.iter().cloned().collect();
    }
    let mut runner = Runner::with_options(cfg, opts);
    println!(
        "sisi A/B: {}",
        match runner.sides_mode() {
            SidesMode::Concurrent => {
                "serentak (O4, docs/m5/ci.md 7.5; --serial-sides/DIFFTEST_SERIAL_SIDES=1 untuk berurutan)"
            }
            SidesMode::Serial =>
                "berurutan (--serial-sides/DIFFTEST_SERIAL_SIDES, jalan kembali O4)",
            SidesMode::SelfCheck => "berurutan (self-check: satu oracle melayani kedua sisi)",
        }
    );
    let mut ok = true;
    // M5-D14 (S6): `--property-password N` berjalan sendiri (tanpa skenario) di bawah kunci oracle yang sama.
    if cli.property_password > 0 {
        let popts = karat_difftest::property_password::Options::new(
            cli.property_password,
            cli.seed.as_deref(),
        )?;
        for round in 0..cli.repeat.max(1) {
            println!(
                "\n### property password{}: {} kasus, seed {} (ulang: --property-password {} --seed {})",
                if cli.repeat > 1 {
                    format!(" putaran {}/{}", round + 1, cli.repeat)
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
                if rep.ok() { "LULUS" } else { "GAGAL" }
            );
            ok &= rep.ok();
        }
        return Ok(ok);
    }
    // Review G3 A-5 (penjaga M4-D21 c di runner, bukan hanya scripts/difftest.sh): run yang memakai oracle hidup tanpa
    // pemulihan (bukan DIFFTEST_RESTORE=all) dan punya --oracle-db merekam counter dan ringkasan seed sebelum
    // skenario lalu membandingkannya sesudah suite. Skenario shared yang menulis seed (mis. `save_report`
    // `kt4-report-limited`, insiden S9) lolos perbandingan antarsisi karena kedua sisi menulis hal yang sama; di sini
    // run gagal "counter/seed oracle bergeser".
    let live_guard = match (&oracle_db, !live || restore_all) {
        (Some(o), false) => {
            let before = rt.block_on(async {
                let mut conn = db::connect(o).await?;
                guard::read_counters(&mut conn).await
            })?;
            println!(
                "penjaga counter/seed oracle hidup: {} entri direkam (M4-D21 c, review G3 A-5)",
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
    let property_seconds = property_start.elapsed().as_secs_f64();

    // Urutan (bergerbang dulu) dan titik dbdiff penuh K17: `suite::drive`.
    let mut exec = LiveExec {
        runner: &mut runner,
        sides,
        cfg: &opts_cfg,
        durations: DirDurations::default(),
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
    // K-M5-73 b: jumlah isolasi opt-in run ini (juga kunci TSV `full_dbdiff_isolations`).
    for l in suite::isolations_summary(&outcome.isolations) {
        println!("{l}");
    }
    if let Some(full) = &outcome.full {
        println!("{}", full.summary_line());
    }
    // H5, H11, M4-D3: ringkasan D-4, 5xx (E-18), dan durasi per direktori dicetak terpisah.
    if karat_log_on {
        println!("{}", outcome.summary.render_d4());
    }
    println!("{}", outcome.summary.render_5xx());
    println!("{}", exec.durations.render());
    // W7, O3: rincian tunggu antrean job (memo idle, probe persisten, jatuh ke probe lama).
    let jobs = exec.runner.jobs_stats();
    println!(
        "tunggu antrean job: {} tunggu {:.1} dtk, {} dari memo idle (O3), pembacaan persisten {} / probe lama {}",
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
        full_dbdiff_seconds: exec.full_dbdiff_seconds,
        isolations: outcome.isolations.len() as u64,
        isolation_failures: outcome.isolations.iter().filter(|i| !i.ok()).count() as u64,
        isolation_seconds: exec.isolation_seconds,
        property_seconds,
        sides_mode: exec.runner.sides_mode().key(),
        concurrent_steps: harness.concurrent_steps,
    };
    println!(
        "rincian waktu (W7): reset {} kali {:.1} dtk, END_PAUSE {:.1} dtk, penghalang log O5 {} kali {:.1} dtk ({} gagal), \
         dbdiff penuh {:.1} dtk, isolasi opt-in {} kali {:.1} dtk, property {:.1} dtk",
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
    println!("{}", myisam_line(&times));
    println!(
        "sisi A/B (O4): {}, {} langkah serentak",
        times.sides_mode, times.concurrent_steps
    );
    println!(
        "jeda tick scheduler oracle (activate_scheduler, gladi ulang G4): {} kali {:.1} dtk",
        harness.scheduler_tick_waits, harness.scheduler_tick_seconds
    );
    if let Some((o, before)) = &live_guard {
        let now = rt.block_on(async {
            let mut conn = db::connect(o).await?;
            guard::read_counters(&mut conn).await
        })?;
        // M5-D21 (S2): nilai informatif (Notification Settings, sesi, tema) dicetak, tidak menggagalkan.
        for d in guard::info_drift(before, &now) {
            println!("  catatan (informatif, M5-D21): {d}");
        }
        let drift = guard::counter_drift(before, &now);
        if drift.is_empty() {
            println!(
                "penjaga counter/seed oracle hidup: {} entri tetap",
                now.entries.len()
            );
        } else {
            println!(
                "GAGAL: counter/seed oracle bergeser selama run tanpa pemulihan oracle ({} entri; M4-D4 b, M4-D21 c, \
                 review G3 A-5): hentikan kerja yang menulis oracle dan laporkan",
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
            &jobs,
            &times,
            gate,
            karat_log_on,
            outcome.ok() && ok,
        );
        std::fs::write(&path, text)
            .with_context(|| format!("gagal menulis {}", PathBuf::from(&path).display()))?;
    }
    Ok(outcome.ok() && ok)
}

/// Review G4 C-2: run oracle vs Karat dengan gerbang ≥ M4 wajib atribusi log D-4 (H5, `--karat-log` atau
/// `DIFFTEST_KARAT_LOG`). Tanpanya H5 diam-diam mati (mis. `DIFFTEST_KARAT_LOG=0` terwaris dibuang `scripts/difftest.sh`),
/// sehingga baris `Karat M1:` pada langkah yang responsnya sama tidak pernah menggagalkan gerbang. `--property-only`
/// tidak menjalankan skenario, jadi dikecualikan. Pesan galat (exit 2) atau None.
fn require_karat_log(gate: Option<u32>, karat_log: bool, property_only: bool) -> Option<String> {
    match gate {
        Some(g) if g >= 4 && !karat_log && !property_only => Some(format!(
            "--milestone M{g} terhadap sisi Karat butuh --karat-log (DIFFTEST_KARAT_LOG): atribusi log D-4 H5 wajib di \
             gerbang >= M4 (review G4 C-2)"
        )),
        _ => None,
    }
}

/// Baris `difftest:myisam` (W4, S2) yang menyebut mode `DIFFTEST_MYISAM` run ini (handoff-wave2 bagian 9 butir 6,
/// G2-fix-c): sejak S9 bawaan `gate` (selisih tabel non-transaksional ikut dbdiff bergerbang, jadi hitungan laporan
/// selalu 0); `report` = jalan kembali yang hanya melaporkan.
fn myisam_line(times: &RunTimes) -> String {
    let how = match times.myisam_mode {
        "gate" => {
            "mode gate: selisih ikut dbdiff skenario (bergerbang), jadi tidak ada yang hanya dilaporkan"
        }
        "report" => {
            "mode report: hanya dilaporkan, tidak bergerbang (jalan kembali DIFFTEST_MYISAM=report)"
        }
        _ => "mode tidak terbaca",
    };
    format!(
        "difftest:myisam {} (W4, S2): {} skenario, {} baris selisih tabel non-transaksional yang hanya dilaporkan ({how})",
        times.myisam_mode, times.myisam_report_scenarios, times.myisam_report_lines
    )
}

/// Ringkasan mesin `DIFFTEST_SUMMARY_OUT` (dibaca `scripts/ci.sh`): `kunci<TAB>nilai`, lalu `dir<TAB>…`.
/// Rincian waktu run untuk ringkasan TSV (W7, docs/m5/ci.md 7.7).
#[derive(Debug, Clone, Default)]
struct RunTimes {
    /// `dbdiff::MyisamMode::key` run ini (`gate`/`report`).
    myisam_mode: &'static str,
    myisam_report_lines: u64,
    myisam_report_scenarios: u64,
    reset_count: u64,
    reset_seconds: f64,
    end_pause_seconds: f64,
    /// O5 (K-M5-58): penanda akhir skenario, detik dindingnya, dan yang gagal.
    log_barrier_count: u64,
    log_barrier_seconds: f64,
    log_barrier_failures: u64,
    full_dbdiff_seconds: f64,
    /// K-M5-73 b: isolasi opt-in dbdiff penuh (jumlah, yang gagal, detik dinding skema + pemulihan).
    isolations: u64,
    isolation_failures: u64,
    isolation_seconds: f64,
    property_seconds: f64,
    /// O4 (S3b): `runner::SidesMode::key` run ini dan jumlah langkah yang kedua sisinya dikirim serentak.
    sides_mode: &'static str,
    concurrent_steps: u64,
}

fn summary_tsv(
    sum: &karat_difftest::report::Summary,
    dur: &DirDurations,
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
        // Review G4 C-2: keadaan H5 sebenarnya (`--karat-log` aktif) untuk `scripts/ci.sh:d4_mode`.
        ("d4_mode", if d4_on { "on" } else { "off" }.to_owned()),
        ("d4_lines", sum.d4_total().to_string()),
        ("karat_501", h.karat_501.len().to_string()),
        ("karat_only_5xx", h.karat_only.len().to_string()),
        ("mimic_5xx", h.mimic.len().to_string()),
        ("seconds", format!("{:.1}", dur.total().as_secs_f64())),
        // W7 (docs/m5/ci.md 7.7): tunggu antrean job.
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
        // O5 (K-M5-58): penghalang log pengganti END_PAUSE.
        ("log_barrier_count", times.log_barrier_count.to_string()),
        (
            "log_barrier_seconds",
            format!("{:.1}", times.log_barrier_seconds),
        ),
        (
            "log_barrier_failures",
            times.log_barrier_failures.to_string(),
        ),
        (
            "full_dbdiff_seconds",
            format!("{:.1}", times.full_dbdiff_seconds),
        ),
        // K-M5-73 b: isolasi opt-in dbdiff penuh (`scripts/ci.sh` mencatatnya di history.tsv).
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
        // W4 (S2): mode `DIFFTEST_MYISAM` run ini dan selisih tabel non-transaksional yang hanya dilaporkan (mode
        // `report`; selalu 0 di mode `gate`).
        ("myisam_mode", times.myisam_mode.to_owned()),
        (
            "myisam_report_scenarios",
            times.myisam_report_scenarios.to_string(),
        ),
        ("myisam_report_lines", times.myisam_report_lines.to_string()),
        // O4 (S3b): mode sisi yang benar-benar berjalan (`scripts/ci.sh` mencatatnya di history.tsv).
        ("sides_mode", times.sides_mode.to_owned()),
        ("concurrent_steps", times.concurrent_steps.to_string()),
    ] {
        out.push_str(&format!("{k}\t{v}\n"));
    }
    for line in dur.tsv().lines() {
        out.push_str(&format!("dir\t{line}\n"));
    }
    out
}

/// Pelaksana suite sungguhan: runner skenario dan dbdiff penuh kedua DB (`--oracle-db`, DB Karat).
struct LiveExec<'a> {
    runner: &'a mut Runner,
    sides: &'a SideArgs,
    cfg: &'a dbdiff::Config,
    /// Durasi skenario per direktori (M4-D3).
    durations: DirDurations,
    /// Detik dinding dbdiff penuh (titik K17 dan segmen L7-04), W7.
    full_dbdiff_seconds: f64,
    /// Detik dinding isolasi opt-in (skema kedua DB + pemulihan), K-M5-73 b.
    isolation_seconds: f64,
}

impl suite::Exec for LiveExec<'_> {
    async fn scenario(&mut self, l: &Loaded) -> ScenarioReport {
        let start = std::time::Instant::now();
        let rep = self.runner.run(l).await;
        self.durations.add(&l.scenario.name, start.elapsed());
        rep
    }

    async fn full_dbdiff(&mut self) -> Result<FullDbdiff, String> {
        let start = std::time::Instant::now();
        // Job RQ oracle (enqueue_after_commit) skenario terakhir harus selesai sebelum checksum, seperti dbdiff
        // skenario. Batas tunggu lewat hanya dicatat; selisih yang tersisa tetap terlihat di laporan.
        if let Err(e) = self.runner.settle_oracle_jobs().await {
            println!("  peringatan: antrean job oracle belum idle sebelum dbdiff penuh: {e}");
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
            println!("  peringatan: antrean job oracle belum idle sebelum isolasi: {e}");
        }
        // Skema tidak diisolasi: beda skema kedua DB menggagalkan isolasi (K-M5-73 a/b).
        let schema = schema_dbdiff(self.sides)
            .await
            .map_err(|e| format!("dbdiff skema: {e:#}"));
        // Pemulihan tetap dijalankan walau skema tidak terbaca, supaya residu tidak terbawa.
        let reset = self.runner.isolate_reset().await;
        self.isolation_seconds += start.elapsed().as_secs_f64();
        match (schema, reset) {
            (Ok(lines), Ok(())) => Ok(lines),
            (Err(e), Ok(())) | (Ok(_), Err(e)) => Err(e),
            (Err(a), Err(b)) => Err(format!("{a}; {b}")),
        }
    }
}

/// Beda skema DB `--oracle-db` vs DB Karat (bagian skema dbdiff penuh, `schema::delta_lines`; nama DB dinormalisasi).
async fn schema_dbdiff(sides: &SideArgs) -> anyhow::Result<Vec<String>> {
    use karat_difftest::schema::{SchemaDump, delta_lines};
    let a = sides
        .oracle_db()?
        .context("dbdiff skema butuh --oracle-db (DIFFTEST_ORACLE_DB)")?;
    let b = sides
        .karat_db()?
        .context("dbdiff skema butuh --karat-db atau config site --karat-sites")?;
    let mut dumps = Vec::with_capacity(2);
    for o in [&a, &b] {
        let name = db::database_name(o).context("URL DB tanpa nama database")?;
        let mut conn = db::connect(o).await?;
        dumps.push(SchemaDump::load(&mut conn, &name).await?);
    }
    Ok(delta_lines(&dumps[0].diff(&dumps[1])))
}

/// Langkah `realtime` tanpa `require` dan tanpa `expect_none` (`<skenario>#<langkah>`): hanya dibandingkan antarsisi,
/// jadi kedua sisi yang sama-sama tidak menerima event tetap lulus (review G1 B-1). Dilaporkan `--check`; pemilik
/// skenario menambah asersi per sisi.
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

/// File skenario yang gagal dimuat: `(path relatif tanpa ekstensi, pesan)`.
type Broken = Vec<(String, String)>;

/// Pilihan skenario: `--only` (substring nama, perilaku sejak M1) digabung `--only-exact` (nama utuh).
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

    /// Nama `--only-exact` yang tidak cocok dengan skenario terpilih mana pun (salah ketik tidak boleh lulus diam).
    fn missing_exact<'n>(&self, names: impl Iterator<Item = &'n str> + Clone) -> Vec<String> {
        self.exact
            .iter()
            .filter(|e| !names.clone().any(|n| n == e.as_str()))
            .cloned()
            .collect()
    }
}

/// Muat semua skenario seperti `scenario::load_all`, kecuali aturan dbdiff (`write/dbdiff.yaml`), tanpa berhenti
/// di file pertama yang gagal: kegagalan dikembalikan sebagai `(path relatif, pesan)`.
fn load_scenarios(root: &Path) -> anyhow::Result<(Vec<Loaded>, Broken)> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("gagal menelusuri {}", root.display()))?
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
            .map_err(|e| format!("gagal membaca {}: {e}", path.display()))
            .and_then(|text| {
                serde_yaml_ng::from_str::<Scenario>(&text)
                    .map(|sc| (sc, text.starts_with(GENERATED_MARK)))
                    .map_err(|e| format!("skenario tidak valid {}: {e}", path.display()))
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

/// Arsip berkas site snapshot (H3, dibuat jendela G1 dengan `scripts/snapshot.sh`).
const FILES_TAR: &str = "fixtures/files.tar";

/// Awalan nama skenario yang tidak pernah dikirim ke oracle hidup di luar jendela eksklusif (K-M5-8, K-M5-14,
/// M5-D21): skenario tulis, Desk, dan auth meninggalkan jejak di oracle hidup walau `isolation: shared` dan walau
/// counternya tetap (sesi, Deleted Document, Comment, Version, cache Redis `_user_settings`; insiden S7 14 Des 2026,
/// docs/m5/handoff-s07.md bagian Lingkungan).
const LIVE_FENCED_PREFIXES: &[&str] = &["write/", "desk/", "auth/"];

/// Contoh nama skenario di pesan tolak [`live_scope_fence`].
const LIVE_FENCE_EXAMPLES: usize = 5;

/// Pagar cakupan oracle hidup (K-M5-8, M5-D21, M5-D18 h). `selected` = skenario yang akan dijalankan run ini,
/// `live` = sisi oracle adalah oracle hidup (bukan OE, bukan self-check Karat vs Karat), `inside_window` = token
/// jendela eksklusif valid (`fsrestore::inside_oracle_window`).
///
/// - Bukan oracle hidup, atau di dalam jendela: diizinkan, `Ok(vec![])`.
/// - Ada skenario di bawah [`LIVE_FENCED_PREFIXES`] (termasuk run tanpa `--only`): seluruh run ditolak sebelum kunci
///   dan request apa pun (`Err`, galat diawali `TIDAK-DIJALANKAN`).
/// - Selain itu (read/, www/): diizinkan; skenario `isolation: reset` atau `ddl: true` di dalamnya dikembalikan
///   namanya: runner melaporkannya `TIDAK-DIJALANKAN` (gagal, tanpa request; `reset_setup` dan
///   `Runner::reset_side`), jadi tidak pernah lulus diam-diam.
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
            "TIDAK-DIJALANKAN: pagar oracle hidup (M5-D21, K-M5-8): {} skenario di bawah {} tidak dikirim ke oracle \
             hidup tanpa token jendela eksklusif (KARAT_ORACLE_WINDOW): {shown}. Di luar jendela oracle hidup hanya \
             untuk read/ dan www/, mis. `scripts/difftest.sh --self-check --only read/` (www/: `--only-exact www/<nama>`, \
             karena `--only www/` ikut memilih write/www/*). Jalur tulis: OE (`DIFFTEST_ORACLE_KIND=oe`, \
             scripts/oracle-sandbox.sh) atau Karat vs Karat (`--self-check --self-check-target karat`); agen gerbang \
             di jendela: `export KARAT_ORACLE_WINDOW=\"$(oracle_window_token)\"`",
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

/// `isolation: reset` dari env (H8): `DIFFTEST_RESET=all` (pemulihan oracle diizinkan, diset `scripts/difftest.sh`
/// saat `DIFFTEST_RESTORE=all`), `karat` (hanya sisi Karat; sisi oracle `TIDAK-DIJALANKAN`), kosong/`0` = tidak.
/// DB pristine `DIFFTEST_PRISTINE_DB` (bawaan `karat_pristine`) di server MariaDB yang sama, koneksi admin
/// `DIFFTEST_ADMIN_DB` atau URL `--oracle-db` dengan database diganti pristine.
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
        other => bail!("DIFFTEST_RESET=`{other}` tidak dikenal (all, karat, 0)"),
    };
    let pristine = env("DIFFTEST_PRISTINE_DB").unwrap_or_else(|| "karat_pristine".to_owned());
    // H3 (M4-D1): berkas site ikut dipulihkan dari `fixtures/files.tar` (G1) bila arsipnya ada; sebelum itu tidak
    // dikonfigurasi, jadi skenario reset M3 tidak berubah. `DIFFTEST_FILES_TAR` menimpa path arsip.
    let files_tar = Some(PathBuf::from(
        env("DIFFTEST_FILES_TAR").unwrap_or_else(|| FILES_TAR.to_owned()),
    ))
    .filter(|p| p.is_file());
    let admin = match env("DIFFTEST_ADMIN_DB") {
        Some(url) => options_from_url(&url)?,
        None => oracle_db
            .clone()
            .context("DIFFTEST_RESET butuh --oracle-db atau DIFFTEST_ADMIN_DB (user dengan akses DB pristine)")?,
    }
    .database(&pristine);
    let same_server = |o: &MySqlConnectOptions| {
        o.get_host() == admin.get_host() && o.get_port() == admin.get_port()
    };
    let karat_side = |o: &Option<MySqlConnectOptions>| -> Result<ResetSide, String> {
        let o = o.as_ref().ok_or("database Karat tidak dikonfigurasi")?;
        if !same_server(o) {
            return Err("DB Karat tidak di server MariaDB yang sama dengan DB pristine".to_owned());
        }
        let db = db::database_name(o).ok_or("nama DB Karat tidak ada")?;
        let url = cli
            .sides
            .karat_site_value("redis_cache")
            .ok_or("redis_cache tidak ada di config site Karat")?;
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
                "oracle hidup, pemulihan tidak diizinkan (butuh DIFFTEST_RESTORE=all / DIFFTEST_RESET=all)"
                    .to_owned(),
            );
        }
        let o = o.as_ref().ok_or("--oracle-db tidak ada")?;
        if !same_server(o) {
            return Err(
                "DB oracle tidak di server MariaDB yang sama dengan DB pristine".to_owned(),
            );
        }
        let db = db::database_name(o).ok_or("nama DB oracle tidak ada")?;
        if let OracleKind::Oe(oe) = kind {
            // M5-D18 h butir 2: OE milik tahap, di luar kunci dan jendela oracle hidup.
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
        // M5-D18 h butir 1: oracle hidup hanya di dalam jendela (pagar kedua di `Runner::reset_side`).
        if !karat_difftest::fsrestore::inside_oracle_window() {
            return Err(
                "oracle hidup di luar jendela oracle (M5-D18 h: oracle_window_begin, lalu export KARAT_ORACLE_WINDOW)"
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

/// Sisi oracle run skenario (M5-D18 h butir 2).
#[derive(Debug, Clone, PartialEq, Eq)]
enum OracleKind {
    /// Oracle hidup (`karat-oracle`, port 8020): kunci bersama, penjaga counter/seed, reset hanya di jendela.
    Live,
    /// Oracle efemeral (`scripts/oracle-sandbox.sh`, M5-D5 d): DB, Redis, dan direktori site milik tahap.
    Oe(OeTarget),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OeTarget {
    /// DB site OE (`karat_m5<s|g|r>NN_oe`).
    db: String,
    /// Redis OE `127.0.0.1:198NN` (cache dan antrean).
    redis: String,
    /// Direktori site OE di host (`site_config.json`, `public/files`, `private/files`).
    files: PathBuf,
    /// socket.io OE `127.0.0.1:199NN` (`DIFFTEST_ORACLE_SOCKETIO`, `oracle-sandbox.sh socketio`); `None` = langkah
    /// realtime sisi OE tidak bisa tersambung (handshake ke gunicorn OE).
    socketio: Option<String>,
}

/// Rentang port socket.io OE (M5-D6: tahap `199NN`, gerbang `1999N`, reviewer `1997L`).
const OE_SOCKETIO_PORTS: std::ops::RangeInclusive<u16> = 19900..=19999;

/// Alamat socket.io OE dari `DIFFTEST_ORACLE_SOCKETIO` (G2-fix-c, handoff-wave2 bagian 9 butir 2): `http://` opsional,
/// host `127.0.0.1`/`localhost`, port di [`OE_SOCKETIO_PORTS`], tanpa path. socket.io oracle hidup (nginx 8020) dan
/// port lain ditolak.
fn oe_socketio_addr(value: &str) -> Result<String, String> {
    let v = value.trim();
    let v = v.strip_prefix("http://").unwrap_or(v).trim_end_matches('/');
    let (host, port) = v.rsplit_once(':').ok_or_else(|| {
        format!("DIFFTEST_ORACLE_SOCKETIO `{value}`: format http://127.0.0.1:199NN")
    })?;
    let port: u16 = port
        .parse()
        .map_err(|_| format!("DIFFTEST_ORACLE_SOCKETIO `{value}`: port bukan angka"))?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!(
            "DIFFTEST_ORACLE_SOCKETIO `{value}`: hanya 127.0.0.1 (socket.io OE milik tahap, M5-D18)"
        ));
    }
    if !OE_SOCKETIO_PORTS.contains(&port) {
        return Err(format!(
            "DIFFTEST_ORACLE_SOCKETIO `{value}`: port di luar {}-{} (socket.io OE M5-D6; oracle hidup ditolak)",
            OE_SOCKETIO_PORTS.start(),
            OE_SOCKETIO_PORTS.end()
        ));
    }
    Ok(format!("127.0.0.1:{port}"))
}

/// Rentang port OE yang diterima untuk URL oracle `DIFFTEST_ORACLE_KIND=oe`: 19700-19999, sama dengan pagar TS
/// `e2e/tests/target-kind.ts` (`OE_PORT_MIN`/`OE_PORT_MAX`) menurut teks K-M5-20 "197NN-199NN" (K-M5-30, G2-fix-c;
/// dulu Rust 19700-19799, handoff-wave2 bagian 9 butir 4). HTTP OE M5-D6 tetap `197NN` (tahap), `1979N` (gerbang),
/// `1977L` (reviewer); oracle hidup 8020 tetap ditolak.
const OE_HTTP_PORTS: std::ops::RangeInclusive<u16> = 19700..=19999;

/// Nama DB OE yang diterima (M5-D18: pola `oracle-sandbox.sh` dibatasi akhiran `_oe`; kelas `s` tahap, `g` gerbang
/// dan `G<n>-fix*`, `r` reviewer, `v` verifikator gerbang sejak G2-fix-c, K-M5-37). Nama DB oracle hidup (`_<hex>`
/// buatan `bench new-site`) tidak pernah cocok.
fn is_oe_db_name(db: &str) -> bool {
    let Some(rest) = db.strip_prefix("karat_m5") else {
        return false;
    };
    let mut it = rest.chars();
    let class_ok = matches!(it.next(), Some('s' | 'g' | 'r' | 'v'));
    let rest: String = it.collect();
    let Some(num) = rest.strip_suffix("_oe") else {
        return false;
    };
    class_ok && (1..=2).contains(&num.len()) && num.bytes().all(|b| b.is_ascii_digit())
}

/// Port URL `http://host:port[/…]` (tanpa port: 80).
fn url_port(url: &str) -> Option<u16> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next().unwrap_or("");
    match authority.rsplit_once(':') {
        Some((_, p)) => p.parse().ok(),
        None => Some(80),
    }
}

/// `DIFFTEST_ORACLE_KIND` (M5-D18 h butir 2): kosong/`live` = oracle hidup; `oe` wajib `DIFFTEST_ORACLE_DB` ber-DB
/// OE, `DIFFTEST_ORACLE_REDIS=127.0.0.1:198NN`, `DIFFTEST_ORACLE_FILES=<direktori site OE>`, dan URL oracle di port
/// `197NN`; DB, proyek compose, Redis, dan port oracle hidup ditolak. Variabel OE tanpa `kind=oe` juga ditolak.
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
                        "{k} hanya untuk DIFFTEST_ORACLE_KIND=oe (M5-D18 h)"
                    ));
                }
            }
            Ok(OracleKind::Live)
        }
        "oe" => {
            let url = sides
                .oracle_db
                .as_deref()
                .ok_or("DIFFTEST_ORACLE_KIND=oe butuh DIFFTEST_ORACLE_DB (DB OE karat_m5sNN_oe)")?;
            let db = options_from_url(url)
                .ok()
                .as_ref()
                .and_then(db::database_name)
                .unwrap_or_default();
            if !is_oe_db_name(&db) {
                return Err(format!(
                    "DIFFTEST_ORACLE_KIND=oe: DB `{db}` bukan DB OE (karat_m5<s|g|r|v>NN_oe); DB oracle hidup ditolak \
                     (M5-D18 h)"
                ));
            }
            if env("DIFFTEST_ORACLE_COMPOSE").as_deref()
                == Some(karat_difftest::oracle_jobs::DEFAULT_ORACLE_COMPOSE)
            {
                return Err(
                    "DIFFTEST_ORACLE_KIND=oe: proyek compose oracle hidup `karat-oracle` ditolak (M5-D18 h)"
                        .to_owned(),
                );
            }
            let redis = env("DIFFTEST_ORACLE_REDIS")
                .ok_or("DIFFTEST_ORACLE_KIND=oe butuh DIFFTEST_ORACLE_REDIS=127.0.0.1:198NN")?;
            let redis = karat_difftest::oracle_jobs::oe_redis_addr(&redis)?;
            let files = PathBuf::from(env("DIFFTEST_ORACLE_FILES").ok_or(
                "DIFFTEST_ORACLE_KIND=oe butuh DIFFTEST_ORACLE_FILES (direktori site OE)",
            )?);
            if !files.is_dir() {
                return Err(format!(
                    "DIFFTEST_ORACLE_FILES `{}` bukan direktori site OE",
                    files.display()
                ));
            }
            match url_port(&sides.oracle_url) {
                Some(p) if OE_HTTP_PORTS.contains(&p) => {}
                _ => {
                    return Err(format!(
                        "DIFFTEST_ORACLE_KIND=oe: URL oracle `{}` di luar port OE {}-{} (oracle hidup 8020 ditolak)",
                        sides.oracle_url,
                        OE_HTTP_PORTS.start(),
                        OE_HTTP_PORTS.end()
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
        other => Err(format!(
            "DIFFTEST_ORACLE_KIND=`{other}` tidak dikenal (live, oe)"
        )),
    }
}

fn describe_side(s: &Result<ResetSide, String>) -> String {
    match s {
        Ok(side) => side.db.clone(),
        Err(e) => format!("tidak: {e}"),
    }
}

/// `karat-difftest dbdiff`: dbdiff penuh (H6) DB `--oracle-db` vs DB Karat.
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

/// dbdiff penuh DB `--oracle-db` vs DB Karat dengan aturan `cfg` (subperintah `dbdiff` dan titik K17 di run).
/// `secrets`: masker `capture` ber-`secret` per sisi sejak reset terakhir (`Runner::secret_masks`; subperintah
/// `dbdiff` tanpa skenario: kosong), dipasang seperti di dbdiff skenario yang mendeklarasikannya (L7-04).
async fn full_dbdiff(
    sides: &SideArgs,
    cfg: &dbdiff::Config,
    secrets: &[Vec<(String, String)>; 2],
) -> anyhow::Result<FullDbdiff> {
    let a = sides
        .oracle_db()?
        .context("dbdiff butuh --oracle-db (DIFFTEST_ORACLE_DB)")?;
    let b = sides
        .karat_db()?
        .context("dbdiff butuh --karat-db atau config site --karat-sites")?;
    let key = std::env::var("DIFFTEST_ENCRYPTION_KEY")
        .ok()
        .filter(|k| !k.is_empty())
        .or_else(|| sides.karat_site_value("encryption_key"));
    let mut ca = db::connect(&a).await?;
    let mut cb = db::connect(&b).await?;
    let origin = |t: &str| format!("http://{t}");
    let (oa, ob) = (origin(&sides.oracle_host), origin(&sides.karat_host));
    let mut norms = dbdiff::full_side_norms(
        [&mut ca, &mut cb],
        [(&sides.oracle_host, &oa), (&sides.karat_host, &ob)],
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
        // L7-05: datetime sejajar yang bergeser lebih dari batas bawaan skenario tetap terlihat.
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
        bail!("--n harus > 0");
    }
    if args.in_flight == Some(0) {
        bail!("--in-flight harus > 0");
    }
    let (target, conn_opts) = match args.target {
        ParallelTarget::Oracle => (
            args.sides.oracle("oracle")?,
            args.sides
                .oracle_db()?
                .context("parallel --target oracle butuh --oracle-db")?,
        ),
        ParallelTarget::Karat => (
            args.sides.karat("karat")?,
            args.sides
                .karat_db()?
                .context("parallel --target karat butuh --karat-db atau --karat-sites")?,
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
    // Insert pemanasan sebelum counter awal dibaca (lihat `Plan::warmup`); `0` mengukur keadaan cache dingin.
    let warmup = std::env::var("DIFFTEST_PARALLEL_WARMUP").map_or(true, |v| v != "0");
    let mut ok = true;
    for v in &args.variant {
        let mut plan = v.plan(&uniq);
        if !warmup {
            plan.warmup = None;
        }
        // K-M5-77 (G4E-4): pemanasan P1 terhadap Karat ikut dinilai.
        let plan = plan.for_target(args.target == ParallelTarget::Karat);
        // Counter seri bawaan (KT-, KTS-) oracle hanya boleh ditulis di jendela berpemulihan (M3-D13, suite.md 2.5).
        if args.target == ParallelTarget::Oracle && *v != Variant::P2 && !restore_all {
            println!(
                "parallel {} oracle: TIDAK-DIJALANKAN: menulis counter bawaan `{}` oracle, butuh DIFFTEST_RESTORE=all",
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
                println!("parallel {}: GAGAL: {e}", v.label());
                ok = false;
            }
        }
    }
    Ok(ok)
}

/// Kunci bersama oracle (M4-D21 a) dari env; pesan tunggu dan keterangan ke stderr.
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
        .context("counters butuh --oracle-db (DIFFTEST_ORACLE_DB)")?;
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
            .with_context(|| format!("gagal menulis {}", out.display()))?;
        println!(
            "counter oracle direkam: {} entri ke {}",
            now.entries.len(),
            out.display()
        );
        return Ok(true);
    }
    let Some(path) = &args.compare else {
        bail!("counters butuh --out atau --compare");
    };
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("gagal membaca {}", path.display()))?;
    let before = guard::Counters::parse(&text)?;
    // M5-D21 (S2): nilai informatif dicetak sebagai catatan, tidak menggagalkan.
    for d in guard::info_drift(&before, &now) {
        println!("  catatan (informatif, M5-D21): {d}");
    }
    let drift = guard::counter_drift(&before, &now);
    if drift.is_empty() {
        println!(
            "counter oracle tetap: {} entri sama dengan {}",
            now.entries.len(),
            path.display()
        );
        return Ok(true);
    }
    println!(
        "counter oracle bergeser ({} entri; M4-D4 b, M4-D21 c; entri `seed` = seed oracle bergeser, review G3 A-5): \
         pulihkan hanya di jendela gerbang berikutnya, hentikan kerja yang menulis oracle dan laporkan",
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
            .context("counter-doctypes butuh --db atau --karat-db/--karat-sites")?,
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
                "counter-doctypes --check: {} sama ({entries} DocType)",
                args.out.display()
            );
            return Ok(true);
        }
        eprintln!(
            "counter-doctypes --check: {} berbeda dari DB {}; bangkitkan ulang lalu commit",
            args.out.display(),
            db::database_name(&opts).unwrap_or_default()
        );
        return Ok(false);
    }
    std::fs::write(&args.out, &text)
        .with_context(|| format!("gagal menulis {}", args.out.display()))?;
    println!(
        "counter-doctypes: {entries} DocType dari DB {} ke {}",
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
            .context("seed-docs butuh --db atau --karat-db/--karat-sites")?,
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
                "seed-docs --check: {} sama ({} dokumen, {} tabel)",
                args.out.display(),
                list.len(),
                list.tables.len()
            );
            return Ok(true);
        }
        eprintln!(
            "seed-docs --check: {} berbeda dari DB {source}; bangkitkan ulang lalu commit",
            args.out.display()
        );
        return Ok(false);
    }
    std::fs::write(&args.out, &text)
        .with_context(|| format!("gagal menulis {}", args.out.display()))?;
    println!(
        "seed-docs: {} dokumen dari {} tabel DB {source} ke {}",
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

    /// M5-D18 h butir 2: `DIFFTEST_ORACLE_KIND=oe` wajib DB/Redis/berkas OE eksplisit; DB, proyek compose, Redis, dan
    /// port oracle hidup ditolak; variabel OE tanpa `kind=oe` ditolak.
    #[test]
    fn target_oe_eksplisit_dan_oracle_hidup_ditolak() {
        let dir = std::env::temp_dir();
        let files = dir.to_string_lossy().into_owned();
        let oe_db = "mysql://karat_m5s03_oe:x@127.0.0.1:3320/karat_m5s03_oe";
        let env_of = |pairs: Vec<(&'static str, String)>| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())
        };
        let base = || {
            vec![
                ("DIFFTEST_ORACLE_KIND", "oe".to_owned()),
                ("DIFFTEST_ORACLE_REDIS", "127.0.0.1:19803".to_owned()),
                ("DIFFTEST_ORACLE_FILES", files.clone()),
            ]
        };
        let good = sides_with("http://127.0.0.1:19703", Some(oe_db));
        let k = oracle_kind(&env_of(base()), &good).unwrap();
        assert_eq!(
            k,
            OracleKind::Oe(OeTarget {
                db: "karat_m5s03_oe".into(),
                redis: "127.0.0.1:19803".into(),
                files: dir.clone(),
                socketio: None,
            })
        );
        // G2-fix-c: DIFFTEST_ORACLE_SOCKETIO hanya socket.io OE 127.0.0.1:199NN; oracle hidup dan port lain ditolak.
        for (val, want) in [
            ("http://127.0.0.1:19903", "127.0.0.1:19903"),
            ("127.0.0.1:19999", "127.0.0.1:19999"),
            ("http://localhost:19900/", "127.0.0.1:19900"),
        ] {
            let mut v = base();
            v.push(("DIFFTEST_ORACLE_SOCKETIO", val.into()));
            match oracle_kind(&env_of(v), &good).unwrap() {
                OracleKind::Oe(oe) => assert_eq!(oe.socketio.as_deref(), Some(want), "{val}"),
                OracleKind::Live => panic!("{val}: bukan OE"),
            }
        }
        for bad in [
            "http://127.0.0.1:8020",
            "http://127.0.0.1:9000",
            "http://127.0.0.1:19899",
            "http://127.0.0.1:20000",
            "http://10.0.0.5:19903",
            "http://127.0.0.1",
        ] {
            let mut v = base();
            v.push(("DIFFTEST_ORACLE_SOCKETIO", bad.into()));
            assert!(oracle_kind(&env_of(v), &good).is_err(), "{bad}");
        }
        let e = oracle_kind(
            &env_of(vec![(
                "DIFFTEST_ORACLE_SOCKETIO",
                "http://127.0.0.1:19903".into(),
            )]),
            &good,
        )
        .unwrap_err();
        assert!(
            e.contains("DIFFTEST_ORACLE_SOCKETIO hanya untuk DIFFTEST_ORACLE_KIND=oe"),
            "{e}"
        );
        // Bawaan: oracle hidup; variabel OE tanpa kind ditolak.
        assert_eq!(
            oracle_kind(&env_of(vec![]), &good).unwrap(),
            OracleKind::Live
        );
        let e = oracle_kind(
            &env_of(vec![("DIFFTEST_ORACLE_REDIS", "127.0.0.1:19803".into())]),
            &good,
        )
        .unwrap_err();
        assert!(e.contains("hanya untuk DIFFTEST_ORACLE_KIND=oe"), "{e}");
        // DB oracle hidup.
        let live_db = sides_with(
            "http://127.0.0.1:19703",
            Some("mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2"),
        );
        let e = oracle_kind(&env_of(base()), &live_db).unwrap_err();
        assert!(e.contains("bukan DB OE"), "{e}");
        assert!(oracle_kind(&env_of(base()), &sides_with("http://127.0.0.1:19703", None)).is_err());
        // Proyek compose oracle hidup.
        let mut v = base();
        v.push(("DIFFTEST_ORACLE_COMPOSE", "karat-oracle".into()));
        assert!(
            oracle_kind(&env_of(v), &good)
                .unwrap_err()
                .contains("karat-oracle")
        );
        // Redis di luar 198NN (Karat 6320, layanan lain 6379).
        for bad in [
            "127.0.0.1:6320",
            "127.0.0.1:6379",
            "10.0.0.5:19803",
            "19803",
        ] {
            let mut v = base();
            v[1].1 = bad.into();
            assert!(oracle_kind(&env_of(v), &good).is_err(), "{bad}");
        }
        // URL oracle hidup 8020.
        let e = oracle_kind(
            &env_of(base()),
            &sides_with("http://127.0.0.1:8020", Some(oe_db)),
        )
        .unwrap_err();
        assert!(e.contains("8020"), "{e}");
        // Rentang port OE 19700-19999 sama dengan pagar TS `target-kind.ts` (teks K-M5-20, G2-fix-c): batas dalam
        // diterima, batas luar ditolak.
        for port in [19700, 19797, 19861, 19999] {
            let url = format!("http://127.0.0.1:{port}");
            assert!(
                oracle_kind(&env_of(base()), &sides_with(&url, Some(oe_db))).is_ok(),
                "{port}"
            );
        }
        for port in [19699, 20000, 8021] {
            let url = format!("http://127.0.0.1:{port}");
            let e = oracle_kind(&env_of(base()), &sides_with(&url, Some(oe_db))).unwrap_err();
            assert!(e.contains("19700-19999"), "{port}: {e}");
        }
        // Direktori berkas tidak ada.
        let mut v = base();
        v[2].1 = "/tidak/ada/oe-s03".into();
        assert!(oracle_kind(&env_of(v), &good).is_err());
        // Nama DB OE.
        for ok in [
            "karat_m5s03_oe",
            "karat_m5g1_oe",
            "karat_m5r12_oe",
            "karat_m5g23_oe",
            "karat_m5v31_oe",
        ] {
            assert!(is_oe_db_name(ok), "{ok}");
        }
        for bad in [
            "_3e181f3821d6dfc2",
            "karat_m5s03",
            "karat_m5x03_oe",
            "karat_m5w03_oe",
            "karat_m5v123_oe",
            "karat_m5s123_oe",
            "karat_dev",
        ] {
            assert!(!is_oe_db_name(bad), "{bad}");
        }
    }

    /// Review G4 C-2: gerbang ≥ M4 terhadap Karat tanpa `--karat-log` ditolak; self-check (gate None), gerbang M3, dan
    /// `--property-only` tidak.
    #[test]
    fn gerbang_m4_wajib_karat_log() {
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
    fn ringkasan_memuat_d4_mode() {
        let sum = karat_difftest::report::Summary::default();
        let dur = DirDurations::default();
        let on = summary_tsv(
            &sum,
            &dur,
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
            &Default::default(),
            &Default::default(),
            Some(4),
            false,
            true,
        );
        assert!(off.lines().any(|l| l == "d4_mode\toff"), "{off}");
    }

    /// Handoff-wave2 bagian 9 butir 6 (G2-fix-c): baris `difftest:myisam` dan ringkasan menyebut mode W4; mode `gate`
    /// tidak lagi dicetak sebagai "laporan ... (tidak bergerbang)".
    #[test]
    fn baris_myisam_menyebut_mode() {
        let gate = RunTimes {
            myisam_mode: "gate",
            ..Default::default()
        };
        let line = myisam_line(&gate);
        assert!(
            line.starts_with("difftest:myisam gate (W4, S2): 0 skenario, 0 baris"),
            "{line}"
        );
        assert!(
            line.contains("bergerbang") && !line.contains("tidak bergerbang"),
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
            line.starts_with("difftest:myisam report (W4, S2): 2 skenario, 5 baris"),
            "{line}"
        );
        assert!(line.contains("tidak bergerbang"), "{line}");
        let sum = karat_difftest::report::Summary::default();
        let tsv = summary_tsv(
            &sum,
            &DirDurations::default(),
            &Default::default(),
            &gate,
            Some(4),
            true,
            true,
        );
        assert!(tsv.lines().any(|l| l == "myisam_mode\tgate"), "{tsv}");
        // O5 (K-M5-58): kunci penghalang log di ringkasan W7.
        let o5 = RunTimes {
            log_barrier_count: 538,
            log_barrier_seconds: 12.34,
            log_barrier_failures: 1,
            ..Default::default()
        };
        let tsv = summary_tsv(
            &sum,
            &DirDurations::default(),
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
            "end_pause_seconds\t0.0",
            "full_dbdiff_isolations\t0",
        ] {
            assert!(tsv.lines().any(|l| l == want), "{want}: {tsv}");
        }
        // K-M5-73 b: jumlah isolasi opt-in, yang gagal, dan detiknya di ringkasan W7.
        let iso = RunTimes {
            isolations: 2,
            isolation_failures: 1,
            isolation_seconds: 1.26,
            ..Default::default()
        };
        let tsv = summary_tsv(
            &sum,
            &DirDurations::default(),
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
    fn only_substring_tetap_bawaan_dan_only_exact_nama_utuh() {
        let only = vec!["desk/".to_owned()];
        let none: Vec<String> = Vec::new();
        let sub = Selection {
            substrings: &only,
            exact: &none,
        };
        // Perilaku bawaan `--only` tidak berubah: substring ikut memilih write/desk/*.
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
        // Gabungan: salah satu cocok sudah cukup.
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

    /// K-M5-8 (M5-D21): oracle hidup tanpa token jendela menolak run yang memuat write/, desk/, auth/ (termasuk run
    /// tanpa `--only`); read/ dan www/ boleh dengan skenario reset/ddl dicatat TIDAK-DIJALANKAN; jendela, OE, dan Karat
    /// vs Karat tidak terkena.
    #[test]
    fn pagar_cakupan_oracle_hidup_write_desk_auth() {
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

        // Run tanpa `--only` (mis. `--milestone M4` atau `make difftest-self`): ditolak, pesan menyebut M5-D21 dan
        // cara menjalankan `--only read/`.
        let full = pick(&[], &[]);
        let e = fence(&full, true, false).unwrap_err();
        assert!(e.starts_with("TIDAK-DIJALANKAN"), "{e}");
        assert!(e.contains("M5-D21"), "{e}");
        assert!(e.contains("--only read/"), "{e}");
        assert!(e.contains("5 skenario"), "{e}");
        for n in ["write/x", "desk/d", "auth/l", "write/www/f"] {
            assert!(e.contains(n), "{n}: {e}");
        }
        // Satu skenario di tiap direktori yang dipagari cukup untuk menolak.
        for one in ["write/x", "desk/d", "auth/l", "write/harness/ddl"] {
            assert!(fence(&pick(&[], &[one]), true, false).is_err(), "{one}");
        }
        // `--only www/` ikut memilih write/www/*: ditolak; `--only-exact www/w` boleh.
        assert!(fence(&pick(&["www/"], &[]), true, false).is_err());
        assert_eq!(
            fence(&pick(&[], &["www/w"]), true, false).unwrap(),
            Vec::<String>::new()
        );
        // `--only read/`: diizinkan; skenario reset di read/ dicatat TIDAK-DIJALANKAN (bukan lulus diam-diam).
        let read = pick(&["read/"], &[]);
        assert_eq!(read.len(), 2);
        assert_eq!(fence(&read, true, false).unwrap(), ["read/bench/r"]);
        // Token jendela valid: semua boleh (ci.sh full, agen gerbang).
        assert_eq!(fence(&full, true, true).unwrap(), Vec::<String>::new());
        // OE dan Karat vs Karat (live = false): tidak terkena, dengan atau tanpa token.
        assert_eq!(fence(&full, false, false).unwrap(), Vec::<String>::new());
        assert_eq!(fence(&full, false, true).unwrap(), Vec::<String>::new());
        // Property saja: tanpa skenario yang dijalankan, tidak ada yang dipagari.
        assert_eq!(fence(&[], true, false).unwrap(), Vec::<String>::new());
        // Daftar contoh dipotong.
        let many: Vec<Loaded> = (0..7)
            .map(|i| {
                let mut l = full[0].clone();
                l.scenario.name = format!("write/m{i}");
                l
            })
            .collect();
        let e = fence(&many, true, false).unwrap_err();
        assert!(e.contains("7 skenario") && e.contains("(+2)"), "{e}");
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
        assert!(
            broken[0].1.contains("skenario tidak valid"),
            "{}",
            broken[0].1
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
