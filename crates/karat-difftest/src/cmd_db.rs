//! DB subcommands of the S2 harness (docs/m5/plan.md stage S2, ci.md 7.2 O1): `karat-difftest reset-db` and
//! `karat-difftest schema`. Used by `scripts/harness.sh` (`restore_oracle`, `restore_karat_db`,
//! `ensure_pristine_db`), `scripts/ci.sh: finalize_oracle` (`reset-db --verify-only`), and `scripts/roundtrip.sh`
//! (schema).
//!
//! Admin connection (root, the MariaDB server that holds the pristine DB and the target DB): `--admin-db` /
//! `DIFFTEST_ADMIN_DB`, or `DIFFTEST_ORACLE_DB` (the DB name in the URL is ignored). Exit codes: 0 success, 1 reset
//! or verification failed (including `NOT-RUN` from the live oracle guard and a `Plan` that triggers a full restore
//! in the caller), 2 wrong usage or connection error.

use crate::db;
use crate::dbdiff::{self, ResetError};
use crate::schema::SchemaDump;
use anyhow::{Context, bail};
use clap::Args;
use sqlx::mysql::MySqlConnectOptions;
use std::path::PathBuf;
use std::time::Instant;

/// `karat-difftest reset-db`.
#[derive(Args, Debug)]
pub struct ResetDbArgs {
    /// DB that is restored to the content and schema of the pristine DB (or verified with `--verify-only`).
    #[arg(long, value_name = "DB")]
    pub target: Option<String>,
    /// Pristine DB (built by `scripts/harness.sh: ensure_pristine_db`).
    #[arg(
        long,
        env = "DIFFTEST_PRISTINE_DB",
        default_value = "karat_pristine",
        value_name = "DB"
    )]
    pub pristine: String,
    /// Do not write: fail (exit code 1) when a checksum or schema fingerprint of the target differs from pristine.
    #[arg(long)]
    pub verify_only: bool,
    /// Manifest of the pristine DB (`fixtures/pristine-v<n>.sums`): the pristine DB must match it before a reset or
    /// verification (polluted pristine = exit code 1, the caller rebuilds pristine).
    #[arg(long, value_name = "FILE")]
    pub manifest: Option<PathBuf>,
    /// Write the manifest of the pristine DB to FILE (allowed without `--target`).
    #[arg(long, value_name = "FILE")]
    pub write_manifest: Option<PathBuf>,
    /// Header label of the manifest (e.g. `snapshot:<sha256 fixtures/snapshot.sql.gz>`).
    #[arg(long, default_value = "snapshot:?")]
    pub label: String,
    /// Admin connection URL, e.g. `mysql://root:…@127.0.0.1:3320` (default `DIFFTEST_ORACLE_DB`).
    #[arg(long, env = "DIFFTEST_ADMIN_DB", value_name = "URL")]
    pub admin_db: Option<String>,
}

/// `karat-difftest schema`.
#[derive(Args, Debug)]
pub struct SchemaArgs {
    /// DB whose schema is read.
    #[arg(long, value_name = "DB")]
    pub db: String,
    /// Compare with this DB (A = `--against`, B = `--db`); a difference = exit code 1.
    #[arg(long, value_name = "DB")]
    pub against: Option<String>,
    /// Write the dump (without `--against`) or the list of differences to FILE instead of stdout.
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,
    /// Admin connection URL (default `DIFFTEST_ORACLE_DB`).
    #[arg(long, env = "DIFFTEST_ADMIN_DB", value_name = "URL")]
    pub admin_db: Option<String>,
}

fn admin_options(url: Option<&str>) -> anyhow::Result<MySqlConnectOptions> {
    let url = match url.filter(|u| !u.is_empty()) {
        Some(u) => u.to_owned(),
        None => std::env::var("DIFFTEST_ORACLE_DB")
            .ok()
            .filter(|u| !u.is_empty())
            .context("requires --admin-db (DIFFTEST_ADMIN_DB) or DIFFTEST_ORACLE_DB")?,
    };
    Ok(db::options_from_url(&url)?)
}

/// DB name rules as in `scripts/harness.sh: _check_db_name`.
pub fn check_db_name(db: &str) -> anyhow::Result<()> {
    if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        bail!("invalid database name: `{db}`");
    }
    Ok(())
}

fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

/// `reset-db`: the pristine manifest (check/write), then reset or `--verify-only` against `--target`.
pub fn run_reset_db(args: &ResetDbArgs) -> anyhow::Result<bool> {
    check_db_name(&args.pristine)?;
    if let Some(t) = &args.target {
        check_db_name(t)?;
    } else if args.write_manifest.is_none() && args.manifest.is_none() {
        bail!("reset-db requires --target, --manifest, or --write-manifest");
    }
    let opts = admin_options(args.admin_db.as_deref())?;
    runtime()?.block_on(async {
        let t0 = Instant::now();
        let mut conn = db::connect(&opts).await?;
        let p = dbdiff::load_pristine(&mut conn, &args.pristine).await?;
        if let Some(path) = &args.write_manifest {
            std::fs::write(path, dbdiff::pristine_manifest(&p, &args.label))
                .with_context(|| format!("failed to write {}", path.display()))?;
            println!(
                "pristine manifest `{}`: {} tables, {} objects -> {}",
                p.db,
                p.sums.tables.len(),
                p.schema.objects.len(),
                path.display()
            );
        }
        if let Some(path) = &args.manifest {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            let drift = dbdiff::manifest_drift(&p, &text);
            if !drift.is_empty() {
                eprintln!(
                    "FAILED: pristine DB `{}` does not match {} ({} lines; pristine is polluted or the manifest is stale):",
                    p.db,
                    path.display(),
                    drift.len()
                );
                for d in drift.iter().take(20) {
                    eprintln!("  {d}");
                }
                return Ok(false);
            }
            println!("pristine DB `{}` matches {}", p.db, path.display());
        }
        let Some(target) = &args.target else {
            return Ok(true);
        };
        let res = if args.verify_only {
            dbdiff::verify_reset(&mut conn, target, &p).await.map(|()| {
                format!(
                    "verify-only `{target}`: checksums and schema fingerprint equal `{}`",
                    p.db
                )
            })
        } else {
            // A suite starts from here, so the statistics of every table are checked, not only of the restored ones.
            let done = async {
                let mut st = dbdiff::reset_db(&mut conn, target, &p).await?;
                let all: Vec<String> = p.sums.tables.keys().cloned().collect();
                let more = dbdiff::refresh_stats(&mut conn, target, &all).await?;
                st.analyzed.extend(more);
                Ok::<_, ResetError>(st)
            };
            done.await.map(|st| {
                format!(
                    "reset-db `{target}` <- `{}`: {} DML, {} rebuild{}, {} sequence, {} analyzed ({:.2} s)",
                    p.db,
                    st.tables.len(),
                    st.rebuilt.len(),
                    if st.rebuilt.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", st.rebuilt.join(", "))
                    },
                    st.sequences.len(),
                    st.analyzed.len(),
                    t0.elapsed().as_secs_f64()
                )
            })
        };
        match res {
            Ok(msg) => {
                println!("{msg}");
                Ok(true)
            }
            Err(ResetError::Db(e)) => Err(e.into()),
            Err(e) => {
                eprintln!("FAILED: {e}");
                Ok(false)
            }
        }
    })
}

/// `schema`: dump the schema of `--db`, or its difference from `--against`.
pub fn run_schema(args: &SchemaArgs) -> anyhow::Result<bool> {
    check_db_name(&args.db)?;
    if let Some(a) = &args.against {
        check_db_name(a)?;
    }
    let opts = admin_options(args.admin_db.as_deref())?;
    let (lines, ok) = runtime()?.block_on(async {
        let mut conn = db::connect(&opts).await?;
        let b = SchemaDump::load(&mut conn, &args.db).await?;
        if b.tables.is_empty() && b.objects.is_empty() {
            bail!("DB `{}` is empty or missing", args.db);
        }
        let Some(against) = &args.against else {
            return Ok::<_, anyhow::Error>((b.lines(), true));
        };
        let a = SchemaDump::load(&mut conn, against).await?;
        if a.tables.is_empty() && a.objects.is_empty() {
            bail!("DB `{against}` is empty or missing");
        }
        let d = crate::schema::delta_lines(&a.diff(&b));
        let ok = d.is_empty();
        Ok((d, ok))
    })?;
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    match &args.out {
        Some(p) => {
            std::fs::write(p, &text).with_context(|| format!("failed to write {}", p.display()))?
        }
        None => print!("{text}"),
    }
    if let Some(against) = &args.against {
        if ok {
            eprintln!("schema `{}` equals `{against}`", args.db);
        } else {
            eprintln!(
                "schema `{}` differs from `{against}`: {} differences (A = `{against}`, B = `{}`)",
                args.db,
                lines.len(),
                args.db
            );
        }
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn db_names() {
        assert!(check_db_name("karat_m5s02_oe").is_ok());
        assert!(check_db_name("_3e181f3821d6dfc2").is_ok());
        for bad in ["", "a-b", "a`b", "a;DROP", "a b"] {
            assert!(check_db_name(bad).is_err(), "{bad}");
        }
    }
}
