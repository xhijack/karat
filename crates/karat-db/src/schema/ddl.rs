//! Satu pintu DDL (M5-D10 b): `frappe/database/database.py:Database.sql_ddl` (471-478) = `commit()` lalu DDL, tanpa
//! commit eksplisit sesudahnya.
//!
//! `Database.commit` (1224-1244): `before_rollback`/`after_rollback` di-reset, `before_commit.run()`, `COMMIT`,
//! `begin()` (`START TRANSACTION`), `value_cache.clear()`, lalu `after_commit` dijalankan. Padanan Karat:
//! [`karat_core::Tx::commit_and_chain`] (COMMIT, `value_cache` dikosongkan, antrean after-commit siap dan antrean
//! after-rollback dibuang) lalu [`karat_core::Ctx::flush_after_commit`] (invalidasi, enqueue, realtime dijalankan saat
//! commit itu; `Job` in-process tetap di akhir request, DEV-29). Karat tidak punya antrean `before_commit`.
//!
//! DDL MariaDB meng-commit implisit transaksi yang terbuka. Upstream (mysqlclient `autocommit=False`) membuka
//! transaksi implisit baru pada statement berikutnya; koneksi sqlx ber-`autocommit=1` dengan `BEGIN` eksplisit, jadi
//! sesudah DDL (berhasil maupun gagal) `BEGIN` dikirim lagi di koneksi yang sama supaya statement sesudahnya tetap di
//! dalam transaksi yang bisa di-rollback, seperti upstream. `BEGIN` itu bukan statement upstream, jadi tidak
//! dihitung sebagai query dan tidak direkam [`karat_core::tx::TxEvent`]; DDL-nya direkam sebagai
//! `TxEvent::Statement { write: true }`.

use crate::DbError;
use karat_core::{Ctx, FrappeResult};
use sqlx::Executor;
use std::time::Instant;

/// `frappe.db.sql_ddl(query)`: commit (dengan after-commit), lalu DDL di transaksi baru tanpa commit sesudahnya.
/// Galat DDL menjadi exception mysqlclient (`From<DbError>`).
pub async fn sql_ddl(ctx: &mut Ctx, sql: &str) -> FrappeResult<()> {
    sql_ddl_raw(ctx, sql).await.map_err(Into::into)
}

/// [`sql_ddl`] dengan galat DB mentah (nomor error MariaDB tetap terbaca untuk `run_alter`).
pub async fn sql_ddl_raw(ctx: &mut Ctx, sql: &str) -> Result<(), DbError> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    let started = Instant::now();
    let res = ctx
        .db
        .conn()
        .await?
        .execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned())))
        .await;
    ctx.db.record_query(sql, started.elapsed(), true);
    crate::counter::note_query();
    // Transaksi implisit sesudah DDL (lihat dok modul).
    let reopen = ctx.db.conn().await?.execute(sqlx::raw_sql("BEGIN")).await;
    res?;
    reopen?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::path::{Path, PathBuf};

    fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rs_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Syarat selesai S12 (plan bagian 3.2, M5-D10 b): tidak ada DDL di kode produksi di luar `sql_ddl`. Dipindai:
    /// `crates/*/src/**/*.rs` sebelum `#[cfg(test)]` pertama, tanpa baris komentar. Dikecualikan: modul
    /// `karat_db::schema` (menyusun teks DDL yang hanya dijalankan lewat [`super::sql_ddl`]) dan `karat-difftest`
    /// (harness: `reset-db`, klona pristine, bukan jalur request).
    #[test]
    fn tidak_ada_ddl_di_luar_sql_ddl() {
        let pat = regex::Regex::new(
            r"(?i)\b(alter|create|drop|rename)\s+(temporary\s+)?(table|index|sequence|database|view|column|user)\b|\btruncate\s+(table\s+)?`",
        )
        .unwrap();
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&crates).unwrap() {
            let dir = entry.unwrap().path();
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            if name == "karat-difftest" || !dir.join("src").is_dir() {
                continue;
            }
            rs_files(&dir.join("src"), &mut files);
        }
        assert!(
            files.len() > 100,
            "pemindai menemukan {} berkas",
            files.len()
        );
        // Pengecualian sementara (baris persis): `clear_error_logs` S9 (gelombang 2, belum ter-commit saat S12
        // menulis uji ini) menjalankan `truncate` lewat `commit_and_chain` + `flush_after_commit` + `execute`, bukan
        // `karat_db::schema::sql_ddl`. Permintaan S12 ke S9/G2 di docs/m5/handoff-s12.md bagian "Permintaan": ganti
        // dengan `sql_ddl` lalu hapus entri ini.
        let pending: [(&str, &str); 1] = [(
            "karat-desk/src/misc/error_log.rs",
            r#"karat_db::execute(&mut ctx.db, "truncate `tabError Log`", &[]).await?;"#,
        )];
        let mut hits = Vec::new();
        for f in files {
            let rel = f
                .strip_prefix(&crates)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if rel.starts_with("karat-db/src/schema/") {
                continue;
            }
            let src = std::fs::read_to_string(&f).unwrap();
            let prod = src.split("#[cfg(test)]").next().unwrap_or_default();
            for (n, line) in prod.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if pat.is_match(line)
                    && !pending
                        .iter()
                        .any(|(file, text)| rel == *file && line.trim() == *text)
                {
                    hits.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(hits.is_empty(), "DDL di luar sql_ddl:\n{}", hits.join("\n"));
    }

    /// Pemindai di atas benar-benar menangkap DDL (uji negatif pola).
    #[test]
    fn pola_ddl_menangkap() {
        let pat = regex::Regex::new(
            r"(?i)\b(alter|create|drop|rename)\s+(temporary\s+)?(table|index|sequence|database|view|column|user)\b|\btruncate\s+(table\s+)?`",
        )
        .unwrap();
        for line in [
            r#"sql(tx, "ALTER TABLE `tabX` ADD COLUMN `y` int")"#,
            r#"format!("create table if not exists x (id int)")"#,
            r#""truncate `tabError Log`""#,
            r#""DROP INDEX `a` ON t" ; "drop  table x""#,
        ] {
            assert!(pat.is_match(line), "{line}");
        }
        assert!(!pat.is_match("cause truncation of data"));
    }
}
