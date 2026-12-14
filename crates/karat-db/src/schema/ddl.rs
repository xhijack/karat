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
