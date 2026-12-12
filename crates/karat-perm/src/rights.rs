//! Hak permission (FR-PERM-1, docs/m2/perm.md 2.3): `permissions.py:std_rights`, `get_rights`,
//! `allow_everything`, dan `permission_type.py:get_doctype_ptype_map`.

use crate::cache;
use indexmap::IndexMap;
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{Ctx, FrappeResult, Value};
use std::sync::Arc;

/// Peta hak kustom per DocType (`get_doctype_ptype_map()`).
type PtypeMap = IndexMap<String, Vec<String>>;

/// L1 per proses per site (`site.ext`) setara `@site_cache` upstream (B8, M4-D15): dianggap kosong begitu epoch
/// [`CacheKind::Meta`] atau `All` naik (`clear_cache` DocType/Custom Field/Property Setter, `frappe.clear_cache()`,
/// bus invalidasi lintas proses). Upstream membuang cache ini di `PermissionType.on_update`/`on_trash`
/// (`get_doctype_ptype_map.clear_cache()`, hanya di proses yang menyimpan); di Karat controller Permission Type belum
/// di-port, jadi simpan/hapus Permission Type dijawab D-4 (S-DOC-12) dan isi tabel hanya berubah lewat migrasi atau
/// pemulihan DB (proses dinyalakan ulang).
#[derive(Debug)]
struct PtypeCache(EpochMap<Arc<PtypeMap>>);

impl Default for PtypeCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// Kunci tunggal [`PtypeCache`].
const PTYPE_KEY: &str = "doctype_ptype_map";

/// `permissions.py:std_rights` (urutan key `get_role_permissions`, `allow_everything`, boot).
pub const STD_RIGHTS: [&str; 14] = [
    "select", "read", "write", "create", "delete", "submit", "cancel", "amend", "print", "email",
    "report", "import", "export", "share",
];

/// `permission_type.py:get_doctype_ptype_map()`: hak kustom per DocType dari `tabPermission Type` (urut
/// `perm_type`), tanpa duplikat. Upstream `@site_cache`; Karat menyimpannya di L1 per proses ([`PtypeCache`], B8)
/// lalu di cache request. Miss dibaca lewat koneksi lepas ([`crate::sql::config_rows`], M3-D5) supaya tidak membuka
/// read view sebelum `getseries` (temuan S7 untuk insert serentak user non-Administrator, dipasang Gerbang 2).
/// Request yang sudah [`cache::bypass`] membaca di transaksinya dan tidak membaca atau mengisi L1.
pub async fn doctype_ptype_map(ctx: &mut Ctx) -> FrappeResult<Arc<IndexMap<String, Vec<String>>>> {
    if let Some(m) = cache::read(ctx, |c| c.ptype_map.clone()) {
        return Ok(m);
    }
    let shared = !cache::bypassed(ctx);
    let l1 = ctx.site.ext.get_or_default::<PtypeCache>();
    if shared && let Some(m) = l1.0.get(&ctx.site.epochs, PTYPE_KEY) {
        cache::write(ctx, |c| c.ptype_map = Some(m.clone()));
        return Ok(m);
    }
    // Penanda diambil sebelum memuat: invalidasi yang tiba selama memuat membuat nilai ini tidak disimpan.
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let rows = crate::sql::config_rows(
        ctx,
        "SELECT `perm_type`, `doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC",
        &[],
    )
    .await?;
    let mut map = PtypeMap::new();
    for r in rows {
        let ptype = r
            .get("perm_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let dt = r
            .get("doc_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let entry = map.entry(dt.to_owned()).or_default();
        if !entry.iter().any(|p| p == ptype) {
            entry.push(ptype.to_owned());
        }
    }
    let map = Arc::new(map);
    if shared {
        l1.0.insert(&ctx.site.epochs, stamp, PTYPE_KEY.to_owned(), map.clone());
    }
    let value = map.clone();
    cache::write(ctx, |c| c.ptype_map = Some(value));
    Ok(map)
}

/// Hak kustom DocType (`get_doctype_ptype_map().get(doctype, [])`).
pub async fn custom_rights(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    Ok(doctype_ptype_map(ctx)
        .await?
        .get(doctype)
        .cloned()
        .unwrap_or_default())
}

/// `permissions.py:get_rights(doctype)`: `std_rights` lalu hak kustom DocType.
pub async fn get_rights(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    let mut out: Vec<String> = STD_RIGHTS.iter().map(|s| (*s).to_owned()).collect();
    out.extend(custom_rights(ctx, doctype).await?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::{RequestHead, Site, SystemClock};
    use std::path::PathBuf;

    /// Ctx request baru atas DB pribadi `KARAT_TEST_SITES` (None: uji dilewati).
    async fn site() -> Option<Arc<Site>> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(PathBuf::from(sites));
        Some(sites.get("karat.localhost").await.unwrap())
    }

    async fn ctx(site: &Arc<Site>) -> Ctx {
        let ss = karat_db::singles::get_detached(site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site.clone(),
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        ctx
    }

    /// Jumlah query yang dijalankan `doctype_ptype_map` di request baru.
    async fn queries(site: &Arc<Site>, bypass: bool) -> (u64, Arc<PtypeMap>) {
        let mut c = ctx(site).await;
        if bypass {
            cache::bypass(&mut c);
        }
        let counter = karat_db::QueryCounter::new();
        let map = counter
            .clone()
            .scope(doctype_ptype_map(&mut c))
            .await
            .unwrap();
        c.db.rollback_and_chain().await.unwrap();
        (counter.get(), map)
    }

    /// B8: request kedua memakai L1 per proses tanpa query; epoch Meta (atau All) yang naik membuat L1 basi; request
    /// ber-`bypass` membaca di transaksinya tanpa mengisi atau memakai L1.
    #[tokio::test]
    async fn ptype_map_l1_per_proses() {
        let Some(site) = site().await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        site.epochs.bump(CacheKind::Meta);
        let (q1, m1) = queries(&site, false).await;
        assert_eq!(q1, 1, "miss membaca tabPermission Type sekali");
        let (q2, m2) = queries(&site, false).await;
        assert_eq!(q2, 0, "hit L1 tanpa query");
        assert_eq!(m1, m2);
        let (q3, m3) = queries(&site, true).await;
        assert_eq!(q3, 1, "bypass membaca di transaksi request");
        assert_eq!(m1, m3);
        site.epochs.bump(CacheKind::Meta);
        assert_eq!(queries(&site, false).await.0, 1, "epoch Meta naik: L1 basi");
        assert_eq!(queries(&site, false).await.0, 0);
        site.epochs.bump(CacheKind::All);
        assert_eq!(queries(&site, false).await.0, 1, "epoch All naik: L1 basi");
        // Dalam satu request, cache request menjawab tanpa query walau L1 basi.
        let mut c = ctx(&site).await;
        doctype_ptype_map(&mut c).await.unwrap();
        site.epochs.bump(CacheKind::Meta);
        let counter = karat_db::QueryCounter::new();
        counter
            .clone()
            .scope(doctype_ptype_map(&mut c))
            .await
            .unwrap();
        assert_eq!(counter.get(), 0);
        c.db.rollback_and_chain().await.unwrap();
    }

    /// B9 (`hooks::permission_query_scripts`, L1 `server_script_map`): request kedua tidak membaca
    /// `tabServer Script` lagi; epoch Meta yang naik membuat L1 basi. Diuji lewat `permission_query_conditions`
    /// DocType tanpa hook (satu-satunya query: peta Server Script).
    #[tokio::test]
    async fn server_script_map_l1_per_proses() {
        let Some(site) = site().await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        async fn run(site: &Arc<Site>) -> u64 {
            let mut c = ctx(site).await;
            // Meta Server Script (urutan) dimuat lebih dulu supaya hanya bacaan peta yang dihitung.
            karat_meta::get_meta(&mut c, "Server Script").await.unwrap();
            let counter = karat_db::QueryCounter::new();
            let conds = counter
                .clone()
                .scope(crate::hooks::permission_query_conditions(
                    &mut c,
                    "KT Simple",
                    "tabKT Simple",
                    false,
                    "Administrator",
                ))
                .await
                .unwrap();
            assert!(conds.is_empty());
            c.db.rollback_and_chain().await.unwrap();
            counter.get()
        }
        // Request pertama juga mengisi cache lain (manifest hook); sesudahnya hanya peta Server Script yang dihitung.
        assert!(run(&site).await >= 1);
        assert_eq!(run(&site).await, 0, "hit L1 tanpa query");
        site.epochs.bump(CacheKind::Meta);
        assert_eq!(
            run(&site).await,
            1,
            "epoch Meta naik: tabServer Script dibaca ulang sekali"
        );
        assert_eq!(run(&site).await, 0);
    }

    /// Nilai yang dimuat sesudah penanda diambil tidak disimpan bila epoch naik selama memuat.
    #[test]
    fn nilai_basi_tidak_disimpan() {
        let epochs = karat_core::cache::CacheEpochs::default();
        let l1 = PtypeCache::default();
        let stamp = epochs.stamp(CacheKind::Meta);
        epochs.bump(CacheKind::Meta);
        assert!(
            !l1.0
                .insert(&epochs, stamp, PTYPE_KEY.into(), Arc::new(PtypeMap::new()))
        );
        assert!(l1.0.get(&epochs, PTYPE_KEY).is_none());
        let stamp = epochs.stamp(CacheKind::Meta);
        assert!(l1.0.insert(&epochs, stamp, PTYPE_KEY.into(), Arc::new(PtypeMap::new())));
        assert!(l1.0.get(&epochs, PTYPE_KEY).is_some());
    }
}
