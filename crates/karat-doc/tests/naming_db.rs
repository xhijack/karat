//! Penamaan terhadap MariaDB nyata (FR-DOC-7, FR-DOC-8, FR-DOC-3 duplikat/unique; M3-D5, M3-D9): urutan
//! statement transaksi sebelum `getseries`, 20 `getseries` paralel, autoincrement, UUID, Document Naming Rule,
//! `format:` (counter `''`), `field:`, Prompt, amend, revert seri, DuplicateEntryError, UniqueValidationError,
//! retry hash, data terlalu panjang, dan UPDATE baris child berfilter (DEV-25). Semua tulisan dokumen di-rollback;
//! uji paralel memakai kunci seri unik dan menghapusnya. Sequence `autoincrement` tidak transaksional: uji hanya
//! memeriksa selisih relatif.
//!
//! Butuh DB pribadi berisi snapshot (`scripts/karat-env.sh`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_m3s07 KARAT_SITES_DIR=var/sites-karat_m3s07 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s07 cargo test -p karat-doc --test naming_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::tx::TxEvent;
use karat_core::{Ctx, Document, ExcType, RequestHead, SystemClock, Value};
use karat_doc::DocState;
use karat_doc::naming;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

async fn site() -> Option<Arc<karat_core::Site>> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    Some(sites.get("karat.localhost").await.unwrap())
}

async fn ctx_for(site: Arc<karat_core::Site>) -> Ctx {
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    ctx
}

async fn ctx() -> Option<Ctx> {
    Some(ctx_for(site().await?).await)
}

fn obj(v: Json) -> serde_json::Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("bukan objek"),
    }
}

fn unique(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("E2E{tag}{}", nanos % 1_000_000_000)
}

async fn insert(ctx: &mut Ctx, payload: Json) -> Result<DocState, karat_core::FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(payload)).await?;
    karat_doc::lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

async fn current(ctx: &mut Ctx, key: &str) -> Option<i64> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `current` FROM `tabSeries` WHERE `name` = ?",
        &[Value::from(key)],
    )
    .await
    .unwrap();
    rows.first()
        .and_then(|r| r.get("current"))
        .and_then(|v| match v {
            Value::Int(i) => Some(*i),
            _ => None,
        })
}

async fn meta(ctx: &mut Ctx, doctype: &str) -> Arc<karat_core::DocMeta> {
    karat_meta::get_meta(ctx, doctype).await.unwrap()
}

/// SQL statement transaksi request (tanpa `Detached`) setelah `Begin` pertama.
fn statements(events: &[TxEvent]) -> Vec<String> {
    events
        .iter()
        .skip_while(|e| !matches!(e, TxEvent::Begin))
        .filter_map(|e| match e {
            TxEvent::Statement { sql, .. } => Some(sql.clone()),
            _ => None,
        })
        .collect()
}

const GETSERIES_SQL: &str = "SELECT `current` FROM `tabSeries` WHERE `name`=? FOR UPDATE";

/// Buat baris `tabSeries` `<key>` (`current` 0) di transaksi sendiri lalu commit. Uji yang berjalan serentak dengan
/// kunci baru saling berebut gap lock `FOR UPDATE` lalu 1213 saat INSERT (naming.md 2.7, bahaya 2, sama dengan
/// oracle); dengan baris yang sudah ada `getseries` hanya mengambil kunci baris. Statement pertama tetap `getseries`.
async fn buat_kunci_seri(site: &Arc<karat_core::Site>, tag: &str) -> String {
    let key = format!("{}-", unique(tag));
    let mut setup = ctx_for(site.clone()).await;
    karat_db::execute(
        &mut setup.db,
        "INSERT INTO `tabSeries` (`name`, `current`) VALUES (?, 0)",
        &[Value::from(key.as_str())],
    )
    .await
    .unwrap();
    setup.db.commit_and_chain().await.unwrap();
    key
}

async fn hapus_kunci_seri(site: &Arc<karat_core::Site>, key: &str) {
    let mut setup = ctx_for(site.clone()).await;
    karat_db::execute(
        &mut setup.db,
        "DELETE FROM `tabSeries` WHERE `name` = ?",
        &[Value::from(key)],
    )
    .await
    .unwrap();
    setup.db.commit_and_chain().await.unwrap();
}

/// Rekam insert KT Series (seri `<key>.####`, sesi Administrator) di `ctx`; kembalikan statement transaksi sebelum
/// `getseries`. `pemanasan` mengisi cache L1 lebih dulu (meta, hook, aturan DNR, default, setelan).
async fn rekam_insert_seri(ctx: &mut Ctx, key: &str, pemanasan: bool) -> Vec<String> {
    let payload = json!({"doctype": "KT Series", "naming_series": format!("{key}.####"),
                         "title": "e2e-naming-db-first"});
    if pemanasan {
        insert(ctx, payload.clone()).await.unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
    }
    ctx.db.start_recording();
    let st = insert(ctx, payload).await.unwrap();
    let events = ctx.db.stop_recording();
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(st.doc.name(), Some(format!("{key}0001").as_str()));
    let sqls = statements(&events);
    let pos = sqls
        .iter()
        .position(|s| s == GETSERIES_SQL)
        .unwrap_or_else(|| panic!("getseries tidak terekam: {sqls:#?}"));
    sqls[..pos].to_vec()
}

/// Gerbang M3-D5: statement pertama transaksi insert KT Series oleh Administrator bersesi adalah
/// `SELECT current ... FOR UPDATE` (`getseries`). Hooks, `GUARD_SQL` (S6), default dokumen baru
/// (`defaults::get_defaults_for`, S9 sejak 85ec471), aturan Document Naming Rule (S7), dan meta dibaca lewat cache
/// ber-epoch atau koneksi lepas, tidak di transaksi. Bila gagal, semua statement sebelum `getseries` dicetak.
#[tokio::test]
async fn statement_pertama_getseries() {
    let Some(site) = site().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let key = buat_kunci_seri(&site, "FS").await;
    let mut ctx = ctx_for(site.clone()).await;
    let before = rekam_insert_seri(&mut ctx, &key, true).await;
    hapus_kunci_seri(&site, &key).await;
    assert!(
        before.is_empty(),
        "bacaan transaksi sebelum penamaan: {before:#?}"
    );
}

/// Site baru dengan cache memori kosong dan epoch sendiri (pool dan config sama): setiap bacaan konfigurasi adalah
/// miss. Kembalikan statement transaksi sebelum `getseries` pada insert pertama site itu.
async fn rekam_insert_seri_dingin(warm_meta: bool) -> Option<Vec<String>> {
    let warm = site().await?;
    let key = buat_kunci_seri(&warm, "FC").await;
    let cold = Arc::new(karat_core::Site::with_memory_cache(
        warm.name.clone(),
        warm.config.clone(),
        warm.pool.clone(),
    ));
    let mut ctx = ctx_for(cold).await;
    if warm_meta {
        meta(&mut ctx, "KT Series").await;
        ctx.db.rollback_and_chain().await.unwrap();
    }
    let before = rekam_insert_seri(&mut ctx, &key, false).await;
    hapus_kunci_seri(&warm, &key).await;
    Some(before)
}

/// Cache dingin kecuali meta: hooks/`installed_apps` (`naming_series_variables`, guard), `GUARD_SQL`, default dokumen
/// baru, aturan Document Naming Rule, dan setelan yang miss wajib dibaca lewat koneksi lepas (`TxEvent::Detached`),
/// bukan transaksi request (M3-D5), sehingga statement pertama transaksi tetap `getseries`.
#[tokio::test]
async fn statement_pertama_getseries_cache_dingin() {
    let Some(before) = rekam_insert_seri_dingin(true).await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    assert!(
        before.is_empty(),
        "bacaan transaksi sebelum penamaan (cache dingin): {before:#?}"
    );
}

/// Cache dingin penuh, termasuk meta. Gagal secara sengaja: miss `karat_meta::get_meta` membaca 14 statement
/// (tabDocType, tabDocField, tabDocPerm, tabCustom Field, Property Setter, information_schema, ...) lewat transaksi
/// request (`crates/karat-meta/src/loader.rs`, `schema.rs`). Penutupan M3 (K19, catatan M3-D5 di
/// `docs/m3/decisions.md`) menerimanya: upstream `model/meta.py:Meta.__init__` dengan Redis kosong juga membaca lewat
/// `frappe.db` request, dan rekamannya tidak memuat tabel yang tidak dibaca upstream. Uji ini dipertahankan sebagai
/// pengukur bila loader meta kelak pindah ke koneksi lepas; jalankan dengan `--ignored` untuk melihat daftarnya.
#[tokio::test]
#[ignore = "M3-D5 catatan K19: bacaan meta dingin lewat transaksi request setara upstream (frappe.get_meta)"]
async fn statement_pertama_getseries_meta_dingin() {
    let Some(before) = rekam_insert_seri_dingin(false).await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    assert!(
        before.is_empty(),
        "bacaan transaksi sebelum penamaan (meta dingin): {before:#?}"
    );
}

/// 20 task paralel, masing-masing transaksi sendiri: `getseries` lalu commit. Kunci baris `FOR UPDATE` membuat
/// nomor unik dan berurutan; `current` akhir = awal + 20.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn getseries_paralel_20() {
    let Some(site) = site().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    // Baris kunci dibuat lebih dulu: INSERT serentak pada kunci baru berebut gap lock (1213), sama dengan oracle.
    let key = buat_kunci_seri(&site, "PAR").await;
    let mut setup = ctx_for(site.clone()).await;

    let mut tasks = Vec::new();
    for _ in 0..20 {
        let site = site.clone();
        let key = key.clone();
        tasks.push(tokio::spawn(async move {
            let mut ctx = ctx_for(site).await;
            let n = naming::getseries(&mut ctx, &key, 4).await.unwrap();
            ctx.db.commit_and_chain().await.unwrap();
            n
        }));
    }
    let mut names = Vec::new();
    for t in tasks {
        names.push(t.await.unwrap());
    }
    names.sort();
    let expected: Vec<String> = (1..=20).map(|i| format!("{i:04}")).collect();
    assert_eq!(names, expected);
    assert_eq!(current(&mut setup, &key).await, Some(20));
    setup.db.rollback_and_chain().await.unwrap();
    hapus_kunci_seri(&site, &key).await;
}

/// `getseries` kunci baru: INSERT `current=1`; kunci lama: UPDATE +1; rollback memulihkan counter.
#[tokio::test]
async fn seri_baru_lama_dan_rollback() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let key = format!("{}-", unique("SR"));
    assert_eq!(naming::getseries(&mut ctx, &key, 5).await.unwrap(), "00001");
    assert_eq!(naming::getseries(&mut ctx, &key, 3).await.unwrap(), "002");
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(current(&mut ctx, &key).await, None);

    // KT Series lewat lifecycle: naming_series klien + `.#####`? Tidak: seri sudah memuat `#`.
    let st = insert(
        &mut ctx,
        json!({"doctype": "KT Series", "naming_series": format!("{key}.####"), "title": "e2e-naming-db"}),
    )
    .await
    .unwrap();
    assert_eq!(st.doc.name(), Some(format!("{key}0001").as_str()));
    ctx.db.rollback_and_chain().await.unwrap();

    // Seri tanpa `#`: `naming_series + ".#####"`.
    let st = insert(
        &mut ctx,
        json!({"doctype": "KT Series", "naming_series": key.clone(), "title": "e2e-naming-db"}),
    )
    .await
    .unwrap();
    assert_eq!(st.doc.name(), Some(format!("{key}00001").as_str()));
    ctx.db.rollback_and_chain().await.unwrap();

    // Seri bukan str: TypeError dari `doc.naming_series + ".#####"`.
    let err = insert(
        &mut ctx,
        json!({"doctype": "KT Series", "naming_series": 5, "title": "e2e-naming-db"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.exc, ExcType::TypeError);
    assert_eq!(
        err.message,
        "unsupported operand type(s) for +: 'int' and 'str'"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `revert_series_if_last`: hanya nomor terakhir yang memundurkan counter.
#[tokio::test]
async fn revert_seri_terakhir() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let prefix = format!("{}-", unique("RV"));
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSeries` (`name`, `current`) VALUES (?, 5)",
        &[Value::from(prefix.as_str())],
    )
    .await
    .unwrap();
    let key = format!("{prefix}.####");
    naming::revert_series_if_last(&mut ctx, &key, &format!("{prefix}0004"), None)
        .await
        .unwrap();
    assert_eq!(current(&mut ctx, &prefix).await, Some(5));
    naming::revert_series_if_last(&mut ctx, &key, &format!("{prefix}0005"), None)
        .await
        .unwrap();
    assert_eq!(current(&mut ctx, &prefix).await, Some(4));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// KT AutoInc: `nextval` tanpa `validate_name`, nama int; nama int eksplisit memajukan sequence (`SETVAL`).
#[tokio::test]
async fn autoincrement_relatif() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let m = meta(&mut ctx, "KT AutoInc").await;
    let mut a = Document::new("KT AutoInc");
    a.set("name", Value::from("diabaikan"));
    naming::set_new_name(&mut ctx, &mut a, &m).await.unwrap();
    let Some(Value::Int(first)) = a.get("name").cloned() else {
        panic!("nama bukan int: {:?}", a.get("name"));
    };
    let mut b = Document::new("KT AutoInc");
    naming::set_new_name(&mut ctx, &mut b, &m).await.unwrap();
    assert_eq!(b.get("name"), Some(&Value::Int(first + 1)));
    // `validate_name(int)` pada DocType autoincrement: SETVAL(n, used) -> nextval berikutnya n + 1.
    let target = first + 10;
    let v = naming::validate_name_value(&mut ctx, &m, &Value::Int(target))
        .await
        .unwrap();
    assert_eq!(v, Value::Int(target));
    let mut c = Document::new("KT AutoInc");
    naming::set_new_name(&mut ctx, &mut c, &m).await.unwrap();
    assert_eq!(c.get("name"), Some(&Value::Int(target + 1)));
    // DocType varchar: nama int ditolak.
    let simple = meta(&mut ctx, "KT Simple").await;
    let err = naming::validate_name_value(&mut ctx, &simple, &Value::Int(5))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::NameError);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// KT UUID: tanpa nama -> uuid7; nama tidak valid -> InvalidUUIDValue 417; nama valid disimpan apa adanya.
#[tokio::test]
async fn uuid_nama() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let m = meta(&mut ctx, "KT UUID").await;
    let mut d = Document::new("KT UUID");
    naming::set_new_name(&mut ctx, &mut d, &m).await.unwrap();
    let name = d.name().unwrap().to_owned();
    assert_eq!(name.len(), 36);
    assert_eq!(&name[14..15], "7");
    let mut bad = Document::new("KT UUID");
    bad.set("name", Value::from("e2e-bukan-uuid"));
    let err = naming::set_new_name(&mut ctx, &mut bad, &m)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::InvalidUUIDValue);
    assert_eq!(err.http_status_code(), 417);
    assert_eq!(
        err.message,
        "Invalid value specified for UUID: e2e-bukan-uuid"
    );
    let mut braced = Document::new("KT UUID");
    braced.set(
        "name",
        Value::from("{01A231E7-BEE8-7000-8000-000000000001}"),
    );
    naming::set_new_name(&mut ctx, &mut braced, &m)
        .await
        .unwrap();
    assert_eq!(
        braced.name(),
        Some("{01A231E7-BEE8-7000-8000-000000000001}")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Document Naming Rule `kt-rule-naming` (KT Rule, `category = Rule`, `KTR-` 4 digit): counter `FOR UPDATE` +1 di
/// transaksi; kondisi tidak cocok -> hash; rollback memulihkan counter.
#[tokio::test]
async fn document_naming_rule() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let counter = |rows: Vec<indexmap::IndexMap<String, Value>>| {
        rows.first()
            .and_then(|r| r.get("counter"))
            .and_then(|v| match v {
                Value::Int(i) => Some(*i),
                _ => None,
            })
            .unwrap()
    };
    let q = "SELECT `counter` FROM `tabDocument Naming Rule` WHERE `name` = 'kt-rule-naming'";
    let before = counter(karat_db::sql(&mut ctx.db, q, &[]).await.unwrap());
    let m = meta(&mut ctx, "KT Rule").await;
    let mut d = Document::new("KT Rule");
    d.set("category", Value::from("Rule"));
    naming::set_new_name(&mut ctx, &mut d, &m).await.unwrap();
    assert_eq!(d.name(), Some(format!("KTR-{:04}", before + 1).as_str()));
    assert_eq!(
        counter(karat_db::sql(&mut ctx.db, q, &[]).await.unwrap()),
        before + 1
    );
    let mut plain = Document::new("KT Rule");
    plain.set("category", Value::from("Plain"));
    naming::set_new_name(&mut ctx, &mut plain, &m)
        .await
        .unwrap();
    assert_eq!(plain.name().unwrap().len(), 10);
    assert!(!plain.name().unwrap().starts_with("KTR-"));
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(
        counter(karat_db::sql(&mut ctx.db, q, &[]).await.unwrap()),
        before
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `format:`: KT Format `KTF-{YYYY}-{category}-{code}` tanpa counter; KT Parent `KTP-{#####}` memakai counter kunci
/// `''` (bug upstream ditiru).
#[tokio::test]
async fn format_dan_counter_kosong() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let m = meta(&mut ctx, "KT Format").await;
    let mut d = Document::new("KT Format");
    d.set("category", Value::from("Alpha"));
    d.set("code", Value::from("e2e-x"));
    naming::set_new_name(&mut ctx, &mut d, &m).await.unwrap();
    let year = ctx.now().unwrap().year();
    assert_eq!(d.name(), Some(format!("KTF-{year}-Alpha-e2e-x").as_str()));

    let empty_before = current(&mut ctx, "").await.unwrap_or(0);
    let p = meta(&mut ctx, "KT Parent").await;
    let mut parent = Document::new("KT Parent");
    parent.set("title", Value::from("e2e-naming-db-parent"));
    naming::set_new_name(&mut ctx, &mut parent, &p)
        .await
        .unwrap();
    assert_eq!(
        parent.name(),
        Some(format!("KTP-{:05}", empty_before + 1).as_str())
    );
    assert_eq!(current(&mut ctx, "").await, Some(empty_before + 1));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `field:node_name` (strip; kosong -> "{label} is required"), Prompt (`__newname`/nama; kosong -> "Please set the
/// document name"), amend (`amended_from + "-1"`).
#[tokio::test]
async fn field_prompt_amend() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let tree = meta(&mut ctx, "KT Tree").await;
    let mut d = Document::new("KT Tree");
    d.set("node_name", Value::from("  e2e-node  "));
    d.set("name", Value::from("diabaikan"));
    naming::set_new_name(&mut ctx, &mut d, &tree).await.unwrap();
    assert_eq!(d.name(), Some("e2e-node"));
    let mut empty = Document::new("KT Tree");
    let err = naming::set_new_name(&mut ctx, &mut empty, &tree)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert_eq!(err.message, "Node Name is required");

    let types = meta(&mut ctx, "KT Types").await;
    let mut t = Document::new("KT Types");
    t.set("name", Value::from(" e2e-prompt "));
    naming::set_new_name(&mut ctx, &mut t, &types)
        .await
        .unwrap();
    assert_eq!(t.name(), Some("e2e-prompt"));
    let mut none = Document::new("KT Types");
    let err = naming::set_new_name(&mut ctx, &mut none, &types)
        .await
        .unwrap_err();
    assert_eq!(err.message, "Please set the document name");

    let sub = meta(&mut ctx, "KT Submittable").await;
    let mut a = Document::new("KT Submittable");
    a.set("amended_from", Value::from("KTS-00004"));
    naming::set_new_name(&mut ctx, &mut a, &sub).await.unwrap();
    assert_eq!(a.name(), Some("KTS-00004-1"));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// M3-D9: PK ganda non-hash -> DuplicateEntryError 409 (msgprint "Duplicate Name" tanpa raise); unique lain ->
/// UniqueValidationError 417 "Title must be unique"; PK ganda autoname hash -> nama baru.
#[tokio::test]
async fn duplikat_unique_dan_retry_hash() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let err = insert(
        &mut ctx,
        json!({"doctype": "KT Tree", "node_name": "tree-a", "parent_kt_tree": null}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.exc, ExcType::DuplicateEntryError);
    assert_eq!(err.http_status_code(), 409);
    assert_eq!(
        err.message,
        "('KT Tree', 'tree-a', IntegrityError(1062, \"Duplicate entry 'tree-a' for key 'PRIMARY'\"))"
    );
    let last = ctx.message_log.last().unwrap();
    let j = last.to_json();
    assert_eq!(
        j["message"],
        json!("KT Tree <strong>tree-a</strong> already exists")
    );
    assert_eq!(j["title"], json!("Duplicate Name"));
    assert_eq!(j["indicator"], json!("red"));
    assert!(j.get("raise_exception").is_none());
    ctx.db.rollback_and_chain().await.unwrap();
    ctx.clear_messages();

    let err = insert(
        &mut ctx,
        json!({"doctype": "KT Parent", "title": "KT Parent 01"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.exc, ExcType::UniqueValidationError);
    assert_eq!(err.http_status_code(), 417);
    assert!(
        err.message
            .ends_with("IntegrityError(1062, \"Duplicate entry 'KT Parent 01' for key 'title'\"))"),
        "{}",
        err.message
    );
    let j = ctx.message_log.last().unwrap().to_json();
    assert_eq!(j["message"], json!("Title must be unique"));
    ctx.db.rollback_and_chain().await.unwrap();
    ctx.clear_messages();

    // Retry hash: KT Simple (autoname hash) dengan nama seed -> nama baru.
    let m = meta(&mut ctx, "KT Simple").await;
    let mut doc = Document::new("KT Simple");
    doc.set("name", Value::from("kt-simple-seed-1"));
    doc.set("title", Value::from("e2e-naming-db-hash"));
    doc.set("docstatus", Value::Int(0));
    doc.set("idx", Value::Int(0));
    karat_doc::db::db_insert(&mut ctx, &mut doc, &m)
        .await
        .unwrap();
    assert_ne!(doc.name(), Some("kt-simple-seed-1"));
    assert_eq!(doc.name().unwrap().len(), 10);
    assert!(doc.get("creation").is_some_and(|v| !v.is_null()));
    assert_eq!(doc.get("owner"), Some(&Value::from("Administrator")));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// M3-D9: data terlalu panjang. Insert -> `MySQLdb.DataError` 1406 (500); update -> "Value Too Long" 417.
#[tokio::test]
async fn data_terlalu_panjang() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let m = meta(&mut ctx, "KT Types").await;
    let big = "x".repeat(70_000);
    let mut doc = Document::new("KT Types");
    doc.set(
        "name",
        Value::from(format!("{}-long", unique("TL")).as_str()),
    );
    doc.set("title", Value::from("e2e-naming-db-long"));
    doc.set("summary", Value::from(big.as_str()));
    doc.set("docstatus", Value::Int(0));
    doc.set("idx", Value::Int(0));
    let err = karat_doc::db::db_insert(&mut ctx, &mut doc, &m)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::MySqlDataError);
    assert_eq!(err.http_status_code(), 500);
    assert_eq!(
        err.message,
        "(1406, \"Data too long for column 'summary' at row 1\")"
    );
    ctx.db.rollback_and_chain().await.unwrap();

    let loaded = karat_doc::get_doc(&mut ctx, "KT Types", "ktt-001", false)
        .await
        .unwrap()
        .unwrap();
    let mut doc = loaded.doc.clone();
    doc.set("summary", Value::from(big.as_str()));
    let err = karat_doc::db::db_update(&mut ctx, &doc, &m)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert_eq!(
        err.message,
        "The value of the field <strong>Summary</strong> is too long in the <strong>KT Types</strong> document. To resolve this issue, please reduce the value length or change the <strong>Summary</strong> field Type to Long Text using customize form, and then try again."
    );
    let j = ctx.message_log.last().unwrap().to_json();
    assert_eq!(j["title"], json!("Value Too Long"));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `item` baris KT Child `t6c7ijk9kk` (seed, induk KTP-00001) di transaksi `ctx`.
async fn item_baris_child(ctx: &mut Ctx) -> Option<Value> {
    karat_db::sql(
        &mut ctx.db,
        "SELECT `item` FROM `tabKT Child` WHERE `name` = 't6c7ijk9kk'",
        &[],
    )
    .await
    .unwrap()
    .first()
    .and_then(|r| r.get("item"))
    .cloned()
}

/// `db::db_update_filtered` (UPDATE baris child DEV-25): filter induk yang tidak cocok tidak mengubah baris dan
/// bukan error; filter cocok menulis; 1406 pada baris yang cocok menjadi "Value Too Long" 417 seperti `db_update`.
#[tokio::test]
async fn update_baris_child_berfilter() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let m = meta(&mut ctx, "KT Child").await;
    let parent = karat_doc::get_doc(&mut ctx, "KT Parent", "KTP-00001", false)
        .await
        .unwrap()
        .unwrap();
    let mut row = parent.doc.children["items"]
        .iter()
        .find(|r| r.name() == Some("t6c7ijk9kk"))
        .cloned()
        .unwrap();
    let before = item_baris_child(&mut ctx).await;
    let filters = |p: &str| {
        [
            ("parent", Value::from(p)),
            ("parenttype", Value::from("KT Parent")),
            ("parentfield", Value::from("items")),
        ]
    };
    row.set("item", Value::from("e2e-naming-db-filter"));
    karat_doc::db::db_update_filtered(&mut ctx, &row, &m, &filters("KTP-00002"))
        .await
        .unwrap();
    assert_eq!(item_baris_child(&mut ctx).await, before);
    karat_doc::db::db_update_filtered(&mut ctx, &row, &m, &filters("KTP-00001"))
        .await
        .unwrap();
    assert_eq!(
        item_baris_child(&mut ctx).await,
        Some(Value::from("e2e-naming-db-filter"))
    );
    row.set("item", Value::from("x".repeat(200).as_str()));
    let err = karat_doc::db::db_update_filtered(&mut ctx, &row, &m, &filters("KTP-00001"))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert!(
        err.message.starts_with(
            "The value of the field <strong>Item</strong> is too long in the <strong>KT Child</strong> document."
        ),
        "{}",
        err.message
    );
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(item_baris_child(&mut ctx).await, before);
    ctx.db.rollback_and_chain().await.unwrap();
}
