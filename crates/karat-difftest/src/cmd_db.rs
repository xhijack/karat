//! Subperintah DB harness S2 (docs/m5/plan.md tahap S2, ci.md 7.2 O1): `karat-difftest reset-db` dan
//! `karat-difftest schema`. Dipakai `scripts/harness.sh` (`restore_oracle`, `restore_karat_db`, `ensure_pristine_db`),
//! `scripts/ci.sh: finalize_oracle` (`reset-db --verify-only`), dan `scripts/roundtrip.sh` (skema).
//!
//! Koneksi admin (root, server MariaDB yang memuat DB pristine dan DB target): `--admin-db` / `DIFFTEST_ADMIN_DB`, atau
//! `DIFFTEST_ORACLE_DB` (nama DB di URL diabaikan). Kode keluar: 0 berhasil, 1 reset/verifikasi gagal (termasuk
//! `TIDAK-DIJALANKAN` pagar oracle hidup dan `Plan` yang memicu pemulihan penuh di pemanggil), 2 salah pakai atau galat
//! koneksi.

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
    /// DB yang dipulihkan ke isi dan skema DB pristine (atau diverifikasi dengan `--verify-only`).
    #[arg(long, value_name = "DB")]
    pub target: Option<String>,
    /// DB pristine (dibangun `scripts/harness.sh: ensure_pristine_db`).
    #[arg(
        long,
        env = "DIFFTEST_PRISTINE_DB",
        default_value = "karat_pristine",
        value_name = "DB"
    )]
    pub pristine: String,
    /// Jangan menulis: gagal (kode 1) bila checksum atau sidik skema target beda dari pristine.
    #[arg(long)]
    pub verify_only: bool,
    /// Manifest DB pristine (`fixtures/pristine-v<n>.sums`): DB pristine wajib cocok sebelum reset atau verifikasi
    /// (pristine tercemar = kode 1, pemanggil membangun ulang pristine).
    #[arg(long, value_name = "FILE")]
    pub manifest: Option<PathBuf>,
    /// Tulis manifest DB pristine ke FILE (boleh tanpa `--target`).
    #[arg(long, value_name = "FILE")]
    pub write_manifest: Option<PathBuf>,
    /// Label header manifest (mis. `snapshot:<sha256 fixtures/snapshot.sql.gz>`).
    #[arg(long, default_value = "snapshot:?")]
    pub label: String,
    /// URL koneksi admin, mis. `mysql://root:…@127.0.0.1:3320` (bawaan `DIFFTEST_ORACLE_DB`).
    #[arg(long, env = "DIFFTEST_ADMIN_DB", value_name = "URL")]
    pub admin_db: Option<String>,
}

/// `karat-difftest schema`.
#[derive(Args, Debug)]
pub struct SchemaArgs {
    /// DB yang skemanya dibaca.
    #[arg(long, value_name = "DB")]
    pub db: String,
    /// Bandingkan dengan DB ini (A = `--against`, B = `--db`); beda = kode 1.
    #[arg(long, value_name = "DB")]
    pub against: Option<String>,
    /// Tulis dump (tanpa `--against`) atau daftar beda ke FILE, bukan stdout.
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,
    /// URL koneksi admin (bawaan `DIFFTEST_ORACLE_DB`).
    #[arg(long, env = "DIFFTEST_ADMIN_DB", value_name = "URL")]
    pub admin_db: Option<String>,
}

fn admin_options(url: Option<&str>) -> anyhow::Result<MySqlConnectOptions> {
    let url = match url.filter(|u| !u.is_empty()) {
        Some(u) => u.to_owned(),
        None => std::env::var("DIFFTEST_ORACLE_DB")
            .ok()
            .filter(|u| !u.is_empty())
            .context("butuh --admin-db (DIFFTEST_ADMIN_DB) atau DIFFTEST_ORACLE_DB")?,
    };
    Ok(db::options_from_url(&url)?)
}

/// Nama DB seperti `scripts/harness.sh: _check_db_name`.
pub fn check_db_name(db: &str) -> anyhow::Result<()> {
    if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        bail!("nama database tidak valid: `{db}`");
    }
    Ok(())
}

fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

/// `reset-db`: manifest pristine (cek/tulis), lalu reset atau `--verify-only` terhadap `--target`.
pub fn run_reset_db(args: &ResetDbArgs) -> anyhow::Result<bool> {
    check_db_name(&args.pristine)?;
    if let Some(t) = &args.target {
        check_db_name(t)?;
    } else if args.write_manifest.is_none() && args.manifest.is_none() {
        bail!("reset-db butuh --target, --manifest, atau --write-manifest");
    }
    let opts = admin_options(args.admin_db.as_deref())?;
    runtime()?.block_on(async {
        let t0 = Instant::now();
        let mut conn = db::connect(&opts).await?;
        let p = dbdiff::load_pristine(&mut conn, &args.pristine).await?;
        if let Some(path) = &args.write_manifest {
            std::fs::write(path, dbdiff::pristine_manifest(&p, &args.label))
                .with_context(|| format!("gagal menulis {}", path.display()))?;
            println!(
                "manifest pristine `{}`: {} tabel, {} objek -> {}",
                p.db,
                p.sums.tables.len(),
                p.schema.objects.len(),
                path.display()
            );
        }
        if let Some(path) = &args.manifest {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("gagal membaca {}", path.display()))?;
            let drift = dbdiff::manifest_drift(&p, &text);
            if !drift.is_empty() {
                eprintln!(
                    "GAGAL: DB pristine `{}` tidak cocok dengan {} ({} baris; pristine tercemar atau manifest basi):",
                    p.db,
                    path.display(),
                    drift.len()
                );
                for d in drift.iter().take(20) {
                    eprintln!("  {d}");
                }
                return Ok(false);
            }
            println!("DB pristine `{}` cocok dengan {}", p.db, path.display());
        }
        let Some(target) = &args.target else {
            return Ok(true);
        };
        let res = if args.verify_only {
            dbdiff::verify_reset(&mut conn, target, &p).await.map(|()| {
                format!(
                    "verify-only `{target}`: checksum dan sidik skema sama dengan `{}`",
                    p.db
                )
            })
        } else {
            dbdiff::reset_db(&mut conn, target, &p).await.map(|st| {
                format!(
                    "reset-db `{target}` <- `{}`: {} DML, {} rebuild{}, {} sequence ({:.2} dtk)",
                    p.db,
                    st.tables.len(),
                    st.rebuilt.len(),
                    if st.rebuilt.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", st.rebuilt.join(", "))
                    },
                    st.sequences.len(),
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
                eprintln!("GAGAL: {e}");
                Ok(false)
            }
        }
    })
}

/// `schema`: dump skema `--db`, atau beda terhadap `--against`.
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
            bail!("DB `{}` kosong atau tidak ada", args.db);
        }
        let Some(against) = &args.against else {
            return Ok::<_, anyhow::Error>((b.lines(), true));
        };
        let a = SchemaDump::load(&mut conn, against).await?;
        if a.tables.is_empty() && a.objects.is_empty() {
            bail!("DB `{against}` kosong atau tidak ada");
        }
        let d: Vec<String> = a.diff(&b).iter().map(ToString::to_string).collect();
        let ok = d.is_empty();
        Ok((d, ok))
    })?;
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    match &args.out {
        Some(p) => {
            std::fs::write(p, &text).with_context(|| format!("gagal menulis {}", p.display()))?
        }
        None => print!("{text}"),
    }
    if let Some(against) = &args.against {
        if ok {
            eprintln!("skema `{}` sama dengan `{against}`", args.db);
        } else {
            eprintln!(
                "skema `{}` berbeda dari `{against}`: {} beda (A = `{against}`, B = `{}`)",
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
    fn nama_db() {
        assert!(check_db_name("karat_m5s02_oe").is_ok());
        assert!(check_db_name("_3e181f3821d6dfc2").is_ok());
        for bad in ["", "a-b", "a`b", "a;DROP", "a b"] {
            assert!(check_db_name(bad).is_err(), "{bad}");
        }
    }
}
