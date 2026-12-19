//! G4 (M4-D13, gaps G4, `docs/m3/report.md` "Jalur `not_implemented` belum diperiksa"): jalur D-4 `karat-doc` yang
//! tidak dicapai skenario difftest maupun uji lain, masing-masing satu uji Karat-only "fail-closed + log". Setiap uji
//! memeriksa `ExcType::NotImplementedError` (501), pesan `Karat M1: <fitur>` (teks yang dicetak baris log pipeline
//! `tracing::error!(error = %err)` dan dihitung atribusi D-4 harness H5), dan bahwa tidak ada efek yang tertinggal
//! sebelum galat bila jalurnya menulis.
//!
//! Semua uji berjalan di transaksi request yang di-rollback saat `Ctx` di-drop, kecuali [`konfigurasi_aktif`]: pagar
//! konfigurasi (`guard::active_config`) membaca lewat koneksi lepas (M3-D5), jadi baris Notification/Milestone
//! Tracker uji di-commit lalu dihapus lagi (nama `d4-paths-*`, juga dibersihkan di awal uji).
//!
//! Inventaris 57 titik `not_implemented` di `crates/karat-doc/src` dan jalur yang sengaja tidak diuji di sini (sudah
//! diuji di tempat lain, atau tidak terjangkau dengan hooks `frappe` + `karat_fixtures` dan fixture v4): lihat
//! `docs/m4/handoff-s14.md` bagian "G4".
//!
//! ```sh
//! KARAT_DB=karat_m4s14 KARAT_SITES_DIR=var/sites-karat_m4s14 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m4s14 cargo test -p karat-doc --test d4_paths
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::controller::Event;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::lifecycle::{self, DbSetOpts};
use karat_doc::{AsDict, DocState};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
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
    Some(ctx)
}

macro_rules! db_ctx {
    () => {
        match ctx().await {
            Some(c) => c,
            None => {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            }
        }
    };
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("bukan objek"),
    }
}

/// D-4 fail-closed: 501 `NotImplementedError`, pesan `Karat M1: ...` yang memuat `needle`.
#[track_caller]
fn assert_d4(err: &FrappeError, needle: &str) {
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert_eq!(err.http_status_code(), 501, "{err:?}");
    assert!(
        err.message.starts_with("Karat M1: "),
        "pesan D-4 tanpa penanda: {}",
        err.message
    );
    assert!(
        err.message.contains(needle),
        "{} (dicari {needle:?})",
        err.message
    );
    // Baris log pipeline (`pipeline.rs:handle_exception`, `error = %err`) memuat penanda yang dihitung harness.
    assert!(err.to_string().contains("Karat M1: "), "{err}");
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    match rows.first().and_then(|r| r.get("n")) {
        Some(Value::Int(n)) => *n,
        other => panic!("count: {other:?}"),
    }
}

async fn insert_err(ctx: &mut Ctx, doc: Json) -> FrappeError {
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap_err()
}

async fn title_count(ctx: &mut Ctx, doctype: &str, title: &str) -> i64 {
    count(
        ctx,
        &format!("SELECT COUNT(*) AS n FROM `tab{doctype}` WHERE `title` = ?"),
        &[Value::from(title)],
    )
    .await
}

/// `load.rs:get_doc_by` (STUB S-DOC-12): DocType `DocType` dan DocType virtual (`RQ Job`) tidak dimuat.
#[tokio::test]
async fn muat_doctype_dan_virtual() {
    let mut ctx = db_ctx!();
    for (dt, name) in [("DocType", "KT Simple"), ("RQ Job", "d4-paths-job")] {
        let err = karat_doc::get_doc(&mut ctx, dt, name, false)
            .await
            .err()
            .unwrap_or_else(|| panic!("{dt} harus D-4"));
        assert_d4(&err, &format!("memuat dokumen {dt} (DocType atau virtual)"));
    }
}

/// `load.rs:get_doc_by` child table virtual terdaftar (M5 S7, K-G2-8; dulu D-4 S-DOC-12): `User.active_sessions`
/// dihitung penyedia `karat_doc::virtuals` (`user.py` 160-195): kosong untuk User lain, satu baris per sesi tersimpan
/// untuk user sesi, dibungkus `_init_child` (parent/parenttype/parentfield, idx 1..n, `id` bertopeng).
#[tokio::test]
async fn muat_child_table_virtual() {
    let mut ctx = db_ctx!();
    let other = karat_doc::get_doc(&mut ctx, "User", "user_limited@example.com", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        other.doc.children.get("active_sessions").map(Vec::len),
        Some(0)
    );
    let sid = "d4-paths-sid-0123456789";
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) VALUES ('Administrator', ?, ?, NOW(), 'Active')",
        &[
            Value::from(sid),
            Value::from(r#"{"session_ip":"127.0.0.9","last_updated":"2026-12-14 01:02:03.000004","creation":"2026-12-14 01:00:00.000001","user_agent":"d4"}"#),
        ],
    )
    .await
    .unwrap();
    let loaded = karat_doc::get_doc(&mut ctx, "User", "Administrator", false)
        .await
        .unwrap()
        .unwrap();
    let rows = loaded.doc.children.get("active_sessions").unwrap();
    let row = rows
        .iter()
        .find(|r| r.get("name") == Some(&Value::from(sid)))
        .unwrap();
    assert_eq!(row.doctype, "User Session Display");
    assert_eq!(row.get("id"), Some(&Value::from("d4-p**********")));
    assert_eq!(row.get("parent"), Some(&Value::from("Administrator")));
    assert_eq!(
        row.get("parentfield"),
        Some(&Value::from("active_sessions"))
    );
    assert_eq!(row.get("ip_address"), Some(&Value::from("127.0.0.9")));
    assert!(
        rows.iter()
            .enumerate()
            .all(|(i, r)| r.get("idx") == Some(&Value::Int(i as i64 + 1)))
    );
    let d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    let out = d["active_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == sid)
        .unwrap();
    assert_eq!(out["is_current"], json!(0));
    assert_eq!(out["session_created"], json!("2026-12-14 01:00:00.000001"));
    assert!(out.get("creation").is_none());
}

/// `load.rs:fast_path_key` (STUB S-DOC-12): `frappe.get_doc(doctype, <dict/list>)` (`Document.load_from_db` ->
/// `frappe.db.get_value(doctype, filters=name, fieldname="*")`, lalu dokumen dengan `name` bukan teks).
#[tokio::test]
async fn muat_nama_dict_list() {
    let mut ctx = db_ctx!();
    for (name, tp) in [
        (json!({"title": "x"}), "dict"),
        (json!(["kt-m2-001"]), "list"),
    ] {
        let err = karat_doc::load::get_doc_by(&mut ctx, "KT Simple", &Value::Json(name), false)
            .await
            .err()
            .unwrap_or_else(|| panic!("{tp} harus D-4"));
        assert_d4(&err, &format!("memuat dokumen dengan nama bertipe {tp}"));
    }
}

/// `child.rs:update_values` (M5 S7, K-G2-8; dulu D-4 S-DOC-16): baris klien untuk child table virtual terdaftar
/// (`User.active_sessions`) diabaikan (`update_child_table` keluar untuk `df.is_virtual`); `as_dict` dokumen yang
/// tidak dimuat (baris virtual belum dihitung) tetap D-4.
#[tokio::test]
async fn baris_child_table_virtual() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "User", "email": "d4-paths@example.com", "first_name": "D4",
        "active_sessions": [{"session_created": "2026-12-01 00:00:00"}]});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    assert!(!st.doc.children.contains_key("active_sessions"));
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "child table virtual User.active_sessions");
}

/// `serialize.rs:as_dict` (STUB S-DOC-16): `as_dict` dokumen dengan field Table virtual (`User.active_sessions`).
#[tokio::test]
async fn as_dict_child_table_virtual() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "User", "email": "d4-paths@example.com", "first_name": "D4"});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "child table virtual User.active_sessions");
}

/// `serialize.rs:get_valid_dict` (STUB S-DOC-16): field virtual tanpa penyedia (`Prepared Report.queued_by`,
/// properti `PreparedReport.queued_by`, field virtual pertama di `field_order`). `Scheduled Job Type.next_execution`
/// terdaftar sejak M5 S11 (`karat_doc::scheduled_job_type`), jadi tidak lagi D-4.
#[tokio::test]
async fn as_dict_field_virtual() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "Prepared Report", "report_name": "d4-paths-x",
        "queued_by": "Administrator"});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "field virtual Prepared Report.queued_by");
}

/// `links.rs:get_invalid_links` (STUB S-DOC-16): Link ke DocType virtual (`Submission Queue.job_id` -> `RQ Job`).
#[tokio::test]
async fn link_ke_doctype_virtual() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "Submission Queue", "job_id": "d4-paths-job"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::links::validate_links(&mut ctx, &mut st)
        .await
        .unwrap_err();
    assert_d4(&err, "Link ke DocType virtual RQ Job");
}

/// `delete.rs:delete_doc` (STUB S-DOC-12): DocType virtual, lalu DocType `DocType` (baris DocType tetap ada).
#[tokio::test]
async fn hapus_virtual_dan_doctype() {
    let mut ctx = db_ctx!();
    let opts = DeleteOpts {
        ignore_missing: false,
        ..DeleteOpts::default()
    };
    let err = delete_doc(&mut ctx, "RQ Job", &Value::from("d4-paths-job"), &opts)
        .await
        .unwrap_err();
    assert_d4(&err, "hapus RQ Job (DocType virtual)");
    let err = delete_doc(&mut ctx, "DocType", &Value::from("KT Disable"), &opts)
        .await
        .unwrap_err();
    assert_d4(&err, "hapus DocType");
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabDocType` WHERE `name` = 'KT Disable'",
        &[],
    )
    .await;
    assert_eq!(n, 1);
}

/// `guard.rs:check_status` (STUB S-DOC-12): controller Python yang belum di-port (Note) menolak simpan.
#[tokio::test]
async fn simpan_controller_python() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "Note", "title": "d4-paths-note", "content": "x"}),
    )
    .await;
    assert_d4(&err, "simpan Note (controller Python)");
    assert_eq!(title_count(&mut ctx, "Note", "d4-paths-note").await, 0);
}

/// `validate.rs:validate_data_fields_doc` (STUB S-DOC-13) dan `validate_code_fields_doc` (STUB S-DOC-14): fieldtype
/// Phone terisi (`phonenumbers`) dan Code Python terisi (`validate_python_code`).
#[tokio::test]
async fn validasi_phone_dan_kode_python() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-phone", "title": "d4-paths-phone",
            "phone": "+62 21 2992 4000"}),
    )
    .await;
    assert_d4(&err, "validasi fieldtype Phone phone (phonenumbers)");
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-code", "title": "d4-paths-code", "code": "x = 1"}),
    )
    .await;
    assert_d4(&err, "validasi kode Python code");
    for t in ["d4-paths-phone", "d4-paths-code"] {
        assert_eq!(title_count(&mut ctx, "KT Types", t).await, 0, "{t}");
    }
}

/// Simpan ulang KT Validate `ktv-seed-2` (docstatus 1) dengan `field` diganti `value`: jalur
/// `validate_update_after_submit` (`docstatus.rs`, `Document.get_value` -> `cast_fieldtype`, `model/document.py`
/// 3656-3663). Upstream hanya mencapai `cast_fieldtype` di sini dan di `_sync_autoname_field`; insert biasa meneruskan
/// teks ke MariaDB (1292, sama dengan Karat).
async fn simpan_submitted(ctx: &mut Ctx, field: &str, value: Json) -> FrappeError {
    let loaded = karat_doc::get_doc(ctx, "KT Validate", "ktv-seed-2", false)
        .await
        .unwrap()
        .unwrap();
    let mut payload =
        karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    payload.insert(field.into(), value);
    let mut st = DocState::from_dict(ctx, payload).await.unwrap();
    lifecycle::save(ctx, &mut st).await.unwrap_err()
}

async fn seed_2_utuh(ctx: &mut Ctx) {
    let n = count(
        ctx,
        "SELECT COUNT(*) AS n FROM `tabKT Validate` WHERE `name` = 'ktv-seed-2' AND `docstatus` = 1 \
         AND `start_time` = '23:59:59.999999' AND `posting_dt` = '2026-12-02 09:00:00.000001'",
        &[],
    )
    .await;
    assert_eq!(n, 1, "ktv-seed-2 berubah");
}

/// `validate.rs:to_timedelta` (dulu D-4 S-DOC-15, di-port S23 lewat `karat_core::dateutil`): teks Time di luar
/// `H:MM[:SS[.f]]` diurai `dateutil.parser.parse` (`"10 am"` = 10:00), jadi `validate_update_after_submit` menolak
/// perubahan seperti upstream (`str(timedelta)` di pesan), tanpa menulis.
#[tokio::test]
async fn time_non_iso() {
    let mut ctx = db_ctx!();
    let err = simpan_submitted(&mut ctx, "start_time", json!("10 am")).await;
    assert_eq!(err.exc, ExcType::UpdateAfterSubmitError, "{err:?}");
    assert!(
        err.message
            .ends_with("from <strong>23:59:59.999999</strong> to <strong>10:00:00</strong>"),
        "{}",
        err.message
    );
    seed_2_utuh(&mut ctx).await;
}

/// `validate.rs:cast_datetime` (dulu D-4 S-DOC-15): Datetime ISO ber-zona menjadi datetime aware; `!=` dengan nilai
/// DB naif benar dan pesan memakai `str(dt)`.
#[tokio::test]
async fn datetime_berzona() {
    let mut ctx = db_ctx!();
    let err = simpan_submitted(&mut ctx, "posting_dt", json!("2026-12-01T10:00:00+07:00")).await;
    assert_eq!(err.exc, ExcType::UpdateAfterSubmitError, "{err:?}");
    assert!(
        err.message.ends_with(
            "from <strong>2026-12-02 09:00:00.000001</strong> to <strong>2026-12-01 10:00:00+07:00</strong>"
        ),
        "{}",
        err.message
    );
    seed_2_utuh(&mut ctx).await;
}

/// `serialize.rs:cint_exact` lewat insert (STUB S-DOC-20): Int float >= 2^63 (literal int besar tidak bisa
/// dibedakan) dicapai `validate_length` -> `get_valid_dict` sebelum `db_insert`. Cabang float
/// `validate.rs:int_abs_exceeds` sendiri hanya untuk field Long Int (Int sudah di-`cint_exact` di `get_valid_dict`),
/// dan fixture v4 tidak punya field Long Int: tidak terjangkau di sini.
#[tokio::test]
async fn int_float_besar() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-int", "title": "d4-paths-int", "count": 1e30}),
    )
    .await;
    assert_d4(&err, "nilai Int di luar i64 (int Python tak terbatas)");
    assert_eq!(title_count(&mut ctx, "KT Types", "d4-paths-int").await, 0);
}

/// `serialize.rs:cint_exact` (STUB S-DOC-20): `as_dict` field Int dengan teks di luar i64.
#[tokio::test]
async fn as_dict_int_teks_besar() {
    let mut ctx = db_ctx!();
    let doc =
        json!({"doctype": "KT Types", "title": "d4-paths-cint", "count": "99999999999999999999"});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "nilai Int di luar i64 (int Python tak terbatas)");
}

/// `serialize.rs:write_json_compact` (STUB S-DOC-20): field JSON berisi angka >= 2^63 yang di-parse sebagai float.
#[tokio::test]
async fn json_angka_besar() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-json", "title": "d4-paths-json",
            "json_data": {"n": 1e19}}),
    )
    .await;
    assert_d4(&err, "angka JSON di luar i64 untuk field JSON");
    assert_eq!(title_count(&mut ctx, "KT Types", "d4-paths-json").await, 0);
}

/// `naming/mod.rs:validate_name_value` (STUB S-DOC-20): nama int di luar i64 (int JSON u64) pada DocType
/// autoincrement; sequence tidak disentuh. Upstream mencapai `naming.py:validate_name` dengan int lewat
/// `Document.insert(set_name=...)` (`document.py` 985) dan `rename_doc.py:validate_rename` (389); keduanya belum punya
/// pemanggil Karat (insert autoincrement memakai `nextval` dan mengabaikan `name`), jadi fungsi dipanggil langsung.
#[tokio::test]
async fn nama_autoincrement_besar() {
    let mut ctx = db_ctx!();
    let seq = "SELECT `next_not_cached_value` AS v FROM `kt_autoinc_id_seq`";
    let before = karat_db::sql(&mut ctx.db, seq, &[]).await.unwrap();
    let meta = karat_meta::get_meta(&mut ctx, "KT AutoInc").await.unwrap();
    let name = Value::Json(json!(18_446_744_073_709_551_615_u64));
    let err = karat_doc::naming::validate_name_value(&mut ctx, &meta, &name)
        .await
        .unwrap_err();
    assert_d4(&err, "nama autoincrement di luar i64");
    let after = karat_db::sql(&mut ctx.db, seq, &[]).await.unwrap();
    assert_eq!(before, after);
}

/// `lifecycle.rs:check_if_latest` (STUB S-DOC-20): docstatus di luar i64 pada Single.
#[tokio::test]
async fn docstatus_single_besar() {
    let mut ctx = db_ctx!();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Single", "KT Single", false)
        .await
        .unwrap()
        .unwrap();
    let mut payload =
        karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    payload.insert("docstatus".into(), json!("99999999999999999999"));
    payload.insert("company_name".into(), json!("d4-paths-single"));
    let mut st = DocState::from_dict(&mut ctx, payload).await.unwrap();
    let err = lifecycle::save(&mut ctx, &mut st).await.unwrap_err();
    assert_d4(&err, "docstatus di luar i64 pada Single");
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `value` = 'd4-paths-single'",
        &[],
    )
    .await;
    assert_eq!(n, 0);
}

/// `lifecycle.rs:insert_with` (dulu STUB S-DOC-19, port M5 S14): user dengan `follow_created_documents` memanggil
/// `document_follow.py:_follow_document`; Administrator ditolak dengan toast `Administrator can't follow` tanpa
/// Document Follow (`model/document.py:insert` 763-765), insert tetap sukses.
#[tokio::test]
async fn follow_created_documents() {
    let mut ctx = db_ctx!();
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `follow_created_documents` = 1 WHERE `name` = 'Administrator'",
        &[],
    )
    .await
    .unwrap();
    let mut st = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Simple", "title": "d4-paths-follow"})),
    )
    .await
    .unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let toast = ctx.message_log.last().expect("toast follow");
    assert!(toast.alert, "{toast:?}");
    assert_eq!(toast.message, json!("Administrator can't follow"));
    let name = st.doc.get("name").cloned().unwrap();
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabDocument Follow` WHERE `ref_doctype` = 'KT Simple' AND `ref_docname` = ?",
        &[name],
    )
    .await;
    assert_eq!(n, 0);
}

/// `lifecycle.rs:db_set` (STUB S-DOC-12): `db_set` pada Single.
#[tokio::test]
async fn db_set_single() {
    let mut ctx = db_ctx!();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Single", "KT Single", false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let err = lifecycle::db_set(
        &mut ctx,
        &mut st,
        &[("company_name", Value::from("d4-paths-dbset"))],
        DbSetOpts::default(),
    )
    .await
    .unwrap_err();
    assert_d4(&err, "db_set Single KT Single");
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `value` = 'd4-paths-dbset'",
        &[],
    )
    .await;
    assert_eq!(n, 0);
}

/// `ops.rs:get_doc_for_update` (STUB S-HTTP-21): nama selain str/int.
#[tokio::test]
async fn get_doc_for_update_nama_bukan_str() {
    let mut ctx = db_ctx!();
    for (name, tp) in [(json!(1.5), "float"), (json!(["kt-m2-001"]), "list")] {
        let err = karat_doc::ops::get_doc_for_update(&mut ctx, "KT Simple", &name)
            .await
            .err()
            .unwrap();
        assert_d4(
            &err,
            &format!("get_doc for_update dengan nama bertipe {tp}"),
        );
    }
}

/// `ops.rs:run_method_on` (STUB S-HTTP-21): method `Document` whitelisted selain submit/cancel/discard.
#[tokio::test]
async fn run_method_lain() {
    let mut ctx = db_ctx!();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Simple", "kt-m2-001", false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let err = karat_doc::ops::run_method_on(&mut ctx, &mut st, "rename", Map::new())
        .await
        .err()
        .unwrap();
    assert_d4(&err, "run_method KT Simple.rename");
}

/// Modul DocType di luar pipeline request (`KARAT_APPS` tidak ada): `ops.rs:import_error` (STUB S-DOC-12),
/// `lib.rs:non_str_doctype`, `controller.rs:check_requested_name`. Di dalam pipeline jalur yang sama menjadi
/// `ImportError` seperti oracle; di luar pipeline fail-closed.
#[tokio::test]
async fn modul_di_luar_pipeline() {
    let mut ctx = db_ctx!();
    let err = karat_doc::ops::get_doc_for_update(&mut ctx, "KT Tidak Ada", &json!("x"))
        .await
        .err()
        .unwrap();
    assert_d4(
        &err,
        "modul DocType \"KT Tidak Ada\" di luar pipeline request",
    );
    let err = karat_doc::non_str_doctype(&mut ctx, &json!(null)).await;
    assert_d4(&err, "modul DocType None di luar pipeline request");
    let err = karat_doc::get_doc(&mut ctx, "KT Simple ", "kt-m2-001", false)
        .await
        .err()
        .unwrap();
    assert_d4(
        &err,
        "modul DocType \"KT Simple \" di luar pipeline request",
    );
}

/// `comment.rs:get_comments_from_parent` (STUB S-DOC-12): sejak Comment `Ported` penuh (S19 M5, `ca9e1a0`) sisa D-4
/// controller Comment adalah `_comments` dokumen rujukan berisi JSON sah yang bukan list dict
/// (`frappe/core/doctype/comment/comment.py:get_comments_from_parent`; upstream `AttributeError`/`TypeError` 500).
/// Kolom diubah di transaksi uji yang di-rollback saat `Ctx` di-drop.
#[tokio::test]
async fn comment_bertindak() {
    let mut ctx = db_ctx!();
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabKT Simple` SET `_comments` = ? WHERE `name` = ?",
        &[Value::from("{\"a\": 1}"), Value::from("kt-m2-001")],
    )
    .await
    .unwrap();
    let err = karat_doc::comment::get_comments_from_parent(
        &mut ctx,
        &Value::from("KT Simple"),
        &Value::from("kt-m2-001"),
    )
    .await
    .unwrap_err();
    assert_d4(&err, "Comment: _comments KT Simple bukan list dict (dict)");
}

/// `version.rs:VersionOnload` (STUB S-DOC-12): sejak S19 M5 `Version.onload` nyata untuk `data` tanpa item diff
/// HTML; item `changed` yang butuh `difflib.HtmlDiff.make_table` (teks bergaris baru atau > 80 karakter di kedua
/// sisi, `frappe/core/doctype/version/version.py:Version.onload`) tetap D-4 lewat dispatcher.
#[tokio::test]
async fn controller_internal_onload() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "Version", "ref_doctype": "KT Simple", "docname": "kt-m2-001",
        "data": "{\"changed\": [[\"title\", \"a\\nb\", \"c\"]]}"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::dispatch::run_method(&mut ctx, &mut st, Event::Onload)
        .await
        .unwrap_err();
    assert_d4(&err, "Version.onload (html_diffs)");
}

/// `lifecycle.rs:py_format_kwargs` (STUB S-DOC-12, `set_title_field`): field bersarang dan repr non-ASCII.
#[test]
fn format_title_field() {
    let values = obj(json!({"title": "é"}));
    // Format spec bersarang (`{` di dalam field), lalu atribut/item/format spec (`.`, `[`, `:`).
    for template in ["{a{b}}", "{title.upper}", "{title:>5}"] {
        let err = lifecycle::py_format_kwargs(template, &values).unwrap_err();
        assert_d4(&err, "set_title_field dengan format spec");
    }
    let err = lifecycle::py_format_kwargs("{title!r}", &values).unwrap_err();
    assert_d4(&err, "set_title_field dengan repr non-ASCII");
}

/// `validate.rs:py_datetime` (STUB S-DOC-22): datetime ber-offset pecahan detik (`datetime.fromisoformat`) tidak
/// diwakili `PyDatetime` (offset detik). Teks non-ISO kini diurai `dateutil` (dulu D-4 S-DOC-15).
#[test]
fn get_datetime_offset_pecahan_detik() {
    let err = karat_doc::validate::get_datetime(&Value::from("2026-12-07T10:00:00+05:30:15.5"))
        .unwrap_err();
    assert_d4(
        &err,
        "get_datetime ber-offset pecahan detik 2026-12-07 10:00:00+05:30:15.500000",
    );
    assert_eq!(
        karat_doc::validate::get_datetime(&Value::from("Dec 7 2026")).unwrap(),
        Some(karat_doc::validate::PyDatetime::Naive(
            time::PrimitiveDateTime::new(
                time::Date::from_calendar_date(2026, time::Month::December, 7).unwrap(),
                time::Time::MIDNIGHT
            )
        ))
    );
}

/// `file/ops.rs:setup_folder_path` (STUB S-DOC-12): folder yang dipindah butuh `rename_doc` File.
#[tokio::test]
async fn pindah_folder() {
    let mut ctx = db_ctx!();
    let err = karat_doc::file::ops::setup_folder_path(
        &mut ctx,
        &Value::from("Home/kt4-folder"),
        "Home/Attachments",
    )
    .await
    .unwrap_err();
    assert_d4(&err, "move_file folder (rename_doc File)");
}

/// `file/attach.rs` (M5 S9, S-DOC-17 dipecah): insert File untuk field Attach gagal -> `del
/// frappe.local.message_log[messages:]` lalu `doc.log_error("Error Attaching File")`
/// (`core/doctype/file/utils.py:attach_files_to_document`), simpan dokumen tetap berhasil. `tabError Log` MyISAM
/// bertahan lintas rollback, jadi barisnya dihapus di akhir uji.
#[tokio::test]
async fn attach_gagal() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "KT Attach", "title": "d4-paths-attach", "attach": "/files/d4-paths-tidak-ada.txt"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let messages = ctx.message_log.len();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let name = st.doc.get("name").cloned().unwrap();
    let where_ =
        "FROM `tabError Log` WHERE `reference_doctype` = 'KT Attach' AND `reference_name` = ?";
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT `method`, `error` {where_}"),
        std::slice::from_ref(&name),
    )
    .await
    .unwrap();
    karat_db::execute(
        &mut ctx.db,
        &format!("DELETE {where_}"),
        std::slice::from_ref(&name),
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        rows[0].get("method"),
        Some(&Value::from("Error Attaching File"))
    );
    assert!(
        rows[0].get("error").is_some_and(|v| !v.is_null()),
        "{rows:?}"
    );
    // Pesan validasi File dibuang (`del message_log[messages:]`), File tidak tersimpan.
    assert_eq!(ctx.message_log.len(), messages);
    let files = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabFile` WHERE `attached_to_doctype` = 'KT Attach' AND `attached_to_name` = ?",
        std::slice::from_ref(&name),
    )
    .await;
    assert_eq!(files, 0);
}

/// Hapus baris konfigurasi uji (commit).
async fn hapus_konfigurasi() {
    let mut ctx = ctx().await.unwrap();
    for sql in [
        "DELETE FROM `tabNotification` WHERE `name` = 'd4-paths-notification'",
        "DELETE FROM `tabMilestone Tracker` WHERE `name` = 'd4-paths-milestone'",
    ] {
        karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn tulis_konfigurasi(sql: &str) {
    let mut ctx = ctx().await.unwrap();
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

/// Pagar konfigurasi aktif (STUB S-DOC-08): `guard.rs:check_config` (simpan dan hapus), `dispatch.rs:after_hooks`
/// (Notification, lewat `db_set` yang tidak melewati `check_save`), dan `doc_events.rs:guarded` (Milestone Tracker,
/// handler `*` `on_change`). Baris konfigurasi di-commit (dibaca koneksi lepas) untuk KT Disable lalu dihapus.
#[tokio::test]
async fn konfigurasi_aktif() {
    if ctx().await.is_none() {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    }
    hapus_konfigurasi().await;
    let body = tokio::spawn(async {
        tulis_konfigurasi(
            "INSERT INTO `tabNotification` (`name`, `creation`, `modified`, `owner`, `modified_by`, `enabled`, \
             `subject`, `event`, `document_type`) VALUES ('d4-paths-notification', NOW(6), NOW(6), \
             'Administrator', 'Administrator', 1, 'd4-paths', 'Save', 'KT Disable')",
        )
        .await;
        let mut ctx = ctx().await.unwrap();
        let err = insert_err(
            &mut ctx,
            json!({"doctype": "KT Disable", "title": "d4-paths-config"}),
        )
        .await;
        assert_d4(&err, "simpan KT Disable dengan Notification aktif");
        assert_eq!(title_count(&mut ctx, "KT Disable", "d4-paths-config").await, 0);
        let err = delete_doc(
            &mut ctx,
            "KT Disable",
            &Value::from("kt-disable-1"),
            &DeleteOpts::default(),
        )
        .await
        .unwrap_err();
        assert_d4(&err, "simpan KT Disable dengan Notification aktif");
        let loaded = karat_doc::get_doc(&mut ctx, "KT Disable", "kt-disable-1", false)
            .await
            .unwrap()
            .expect("kt-disable-1 tidak terhapus");
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        let err = lifecycle::db_set(
            &mut ctx,
            &mut st,
            &[("title", Value::from("d4-paths-dbset"))],
            DbSetOpts::default(),
        )
        .await
        .unwrap_err();
        assert_d4(&err, "simpan KT Disable dengan Notification aktif");
        drop(ctx);
        hapus_konfigurasi().await;

        tulis_konfigurasi(
            "INSERT INTO `tabMilestone Tracker` (`name`, `creation`, `modified`, `owner`, `modified_by`, \
             `document_type`, `track_field`, `disabled`) VALUES ('d4-paths-milestone', NOW(6), NOW(6), \
             'Administrator', 'Administrator', 'KT Disable', 'title', 0)",
        )
        .await;
        let mut ctx = crate::ctx().await.unwrap();
        let loaded = karat_doc::get_doc(&mut ctx, "KT Disable", "kt-disable-1", false)
            .await
            .unwrap()
            .unwrap();
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        let err = lifecycle::db_set(
            &mut ctx,
            &mut st,
            &[("title", Value::from("d4-paths-dbset"))],
            DbSetOpts::default(),
        )
        .await
        .unwrap_err();
        assert_d4(&err, "simpan KT Disable dengan Milestone Tracker aktif");
    })
    .await;
    hapus_konfigurasi().await;
    if let Err(e) = body {
        std::panic::resume_unwind(e.into_panic());
    }
}
