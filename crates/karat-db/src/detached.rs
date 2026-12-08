//! Baca konfigurasi di luar transaksi request (M3-D5, FR-DOC-8).
//!
//! Upstream mengambil hooks, `installed_apps`, defaults, roles, user permissions, peta Document Naming Rule,
//! `masked_fields`, dan meta dari cache Redis, sehingga transaksi request belum punya consistent read (snapshot
//! InnoDB) saat `getseries` mengunci `tabSeries ... FOR UPDATE`. Bila Karat membaca data itu lewat `ctx.db`, snapshot
//! dibuat lebih awal dan insert paralel ke seri yang sama menjawab 1020 (gaps V7). Miss cache-nya dibaca di sini:
//! koneksi pool lepas yang autocommit (setiap SELECT transaksinya sendiri, tanpa snapshot yang tertinggal), lalu
//! langsung dikembalikan ke pool. Isolation level transaksi request tidak diubah.
//!
//! Pool lepas terpisah dari `site.pool`: satu request memegang paling banyak satu koneksi transaksi (RF2-1), jadi
//! bacaan lepas di tengah transaksi tidak boleh menunggu koneksi kedua dari pool yang sama (bisa macet bila semua
//! koneksi dipegang request yang juga menunggu). Koneksi lepas hanya dipakai sebentar dan tidak pernah menunggu
//! sumber daya pool lain, jadi tidak ada tunggu melingkar.

use crate::{Result, Row, build, decode_row, detached_query};
use karat_core::{Site, Tx, Value};
use sqlx::MySqlPool;
use sqlx::mysql::MySqlPoolOptions;
use std::sync::OnceLock;
use std::time::Instant;

/// Ukuran pool lepas per site per proses.
pub const MAX_CONNECTIONS: u32 = 4;

/// Wadah pool lepas di `site.ext` (dibuat sekali per [`Site`]).
#[derive(Default)]
struct DetachedPool(OnceLock<MySqlPool>);

/// Pool lepas site ini: opsi koneksi `site.pool` (sesi seperti mysqlclient, `sites.rs:connect_options`), autocommit
/// bawaan server, paling banyak [`MAX_CONNECTIONS`] koneksi, dibuka lazy.
pub fn pool(site: &Site) -> MySqlPool {
    let holder = site.ext.get_or_default::<DetachedPool>();
    holder
        .0
        .get_or_init(|| {
            let opts = (*site.pool.connect_options()).clone();
            MySqlPoolOptions::new()
                .max_connections(MAX_CONNECTIONS)
                .acquire_timeout(crate::ACQUIRE_TIMEOUT)
                .connect_lazy_with(opts)
        })
        .clone()
}

/// SELECT konfigurasi lewat pool lepas (di luar transaksi request). `tx` hanya untuk perekam statement
/// ([`karat_core::tx::TxEvent::Detached`]); koneksinya tidak dipakai dan transaksinya tidak dibuka.
pub async fn sql(site: &Site, tx: &mut Tx, query: &str, params: &[Value]) -> Result<Vec<Row>> {
    let q = build(query, params)?;
    let pool = pool(site);
    let started = Instant::now();
    let rows = q.fetch_all(&pool).await;
    detached_query(query, started);
    tx.record_detached(query);
    rows?.iter().map(decode_row).collect()
}
