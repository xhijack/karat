//! Urutan hook lifecycle terhadap rekaman oracle (FR-DOC-1, FR-DOC-2, M3-D3; tahap S6, lifecycle.md 6.5).
//!
//! `tests/data/hook_order.oracle.txt` direkam `oracle/scripts/record_hook_order.sh` (bench console, di-rollback):
//! urutan `Document.run_method` untuk KT Simple insert/update dan KT Ref Doc (+ baris KT Ref Doc Item) insert,
//! tambah baris, submit, update after submit, cancel, insert draft, discard. Uji ini menjalankan operasi yang sama
//! lewat `karat_doc::lifecycle` dengan pencatat [`dispatch::set_tracer`] dan membandingkan baris per baris. KT Single
//! tidak direkam di oracle (data Single bersama); simpan Single dibandingkan dengan urutan `_save` KT Simple, yang
//! menurut source sama (`run_before_save_methods`/`run_post_save_methods` tidak membedakan Single), lalu isi
//! `tabSingles` diperiksa (`update_single`: DELETE lalu INSERT per field).
//!
//! Setelah itu jalur error transisi (`write/lifecycle/{submit_cancel,docstatus_errors,discard,uas_allowed}`) dijalankan
//! lewat API yang sama dan dibandingkan dengan respons oracle (self-check `--dump`, 8 Des 2026): `exc_type`, `str(e)`
//! (baris `exception`), dan msgprint beserta judulnya bila ada. Endpoint HTTP-nya (REST tulis S13, aksi `savedocs`
//! dan Desk `cancel`/`discard` S14) belum ada, jadi uji ini satu-satunya pembanding sampai gelombang 3.
//!
//! Cancel menjalankan `check_no_back_links_exist` nyata (S12, `backlinks`): KT Ref Doc tidak dirujuk dokumen lain.
//! Bagian hapus (S12, K6) memanggil `karat_doc::delete::delete_doc` untuk KT Simple dan KT Ref Doc yang sudah
//! cancelled; rekamannya juga memuat `Comment.*` (feed `Deleted`, insert internal lewat controller Comment sempit)
//! dan `Deleted Document.before_naming`/`autoname` (`set_new_name` di `db_insert`).
//!
//! Butuh DB pribadi berisi snapshot (`scripts/karat-env.sh`), bukan `karat_dev`; semua tulisan di-rollback:
//!
//! ```text
//! KARAT_DB=karat_m3s06 KARAT_SITES_DIR=var/sites-karat_m3s06 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s06 cargo test -p karat-doc --test hook_order
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::controller::Event;
use karat_doc::delete::{DeleteOpts, Deleted, delete_doc};
use karat_doc::{DocState, child, dispatch, lifecycle};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// `EXTRA` perekam oracle: bagian hapus juga mencatat Comment dan Deleted Document.
static EXTRA: AtomicBool = AtomicBool::new(false);

fn trace(doctype: &str, ev: Event) {
    let extra = EXTRA.load(Ordering::SeqCst) && matches!(doctype, "Comment" | "Deleted Document");
    if doctype.starts_with("KT ") || extra {
        TRACE
            .lock()
            .unwrap()
            .push(format!("{doctype}.{}", ev.as_str()));
    }
}

fn section(name: &str) {
    TRACE.lock().unwrap().push(format!("== {name}"));
}

fn take() -> Vec<String> {
    std::mem::take(&mut *TRACE.lock().unwrap())
}

fn oracle() -> Vec<String> {
    include_str!("data/hook_order.oracle.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// Baris rekaman satu bagian (tanpa judul `== <bagian>`).
fn oracle_section(all: &[String], name: &str) -> Vec<String> {
    let start = all
        .iter()
        .position(|l| *l == format!("== {name}"))
        .unwrap_or_else(|| panic!("bagian {name} tidak ada di rekaman"));
    all[start + 1..]
        .iter()
        .take_while(|l| !l.starts_with("== "))
        .cloned()
        .collect()
}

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
    // M5 S10 (M5-D9 a): `delete_doc` meng-enqueue `delete_dynamic_links` lewat `ctx.enqueue`; antrean uji Inline
    // berisi job karat-doc (tanpa antrean terpasang enqueue gagal bertipe).
    let mut jobs = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut jobs);
    karat_jobs::testing::install(&mut ctx, &jobs);
    Some(ctx)
}

async fn from_json(ctx: &mut Ctx, v: Json) -> DocState {
    let Json::Object(m) = v else {
        panic!("bukan objek")
    };
    DocState::from_dict(ctx, m).await.unwrap()
}

#[tokio::test]
async fn urutan_hook_sama_dengan_oracle() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    assert!(dispatch::set_tracer(trace));
    let ctx = &mut ctx;

    section("kt_simple_insert");
    let mut simple = from_json(ctx, json!({"doctype": "KT Simple", "title": "e2e-hook-1"})).await;
    lifecycle::insert(ctx, &mut simple).await.unwrap();

    section("kt_simple_update");
    simple.doc.set("title", Value::from("e2e-hook-1b"));
    lifecycle::save(ctx, &mut simple).await.unwrap();

    section("kt_ref_doc_insert");
    let mut doc = from_json(
        ctx,
        json!({"doctype": "KT Ref Doc", "title": "e2e-hook-2", "items": [{"note": "a"}, {"note": "b"}]}),
    )
    .await;
    lifecycle::insert(ctx, &mut doc).await.unwrap();

    section("kt_ref_doc_update_add_row");
    let metas = doc.metas.clone();
    child::append(
        &mut doc.doc,
        &metas,
        "items",
        Value::Json(json!({"note": "c"})),
    )
    .unwrap();
    lifecycle::save(ctx, &mut doc).await.unwrap();
    assert_eq!(doc.doc.children["items"].len(), 3);

    section("kt_ref_doc_submit");
    lifecycle::submit(ctx, &mut doc).await.unwrap();

    section("kt_ref_doc_update_after_submit");
    lifecycle::save(ctx, &mut doc).await.unwrap();

    section("kt_ref_doc_cancel");
    lifecycle::cancel(ctx, &mut doc).await.unwrap();
    let name = doc.doc.name().unwrap().to_owned();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `docstatus` FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `idx`",
        &[Value::from(name.as_str())],
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r["docstatus"] == Value::Int(2)));

    section("kt_ref_doc_draft_insert");
    let mut draft = from_json(ctx, json!({"doctype": "KT Ref Doc", "title": "e2e-hook-3"})).await;
    lifecycle::insert(ctx, &mut draft).await.unwrap();

    section("kt_ref_doc_discard");
    lifecycle::discard(ctx, &mut draft).await.unwrap();

    EXTRA.store(true, Ordering::SeqCst);
    let strict = DeleteOpts {
        ignore_missing: false,
        ..DeleteOpts::default()
    };

    section("kt_simple_delete");
    let simple_name = simple.doc.get("name").cloned().unwrap();
    let res = delete_doc(ctx, "KT Simple", &simple_name, &strict).await;
    assert_eq!(res.unwrap(), Deleted::Done);

    section("kt_ref_doc_delete_cancelled");
    let res = delete_doc(ctx, "KT Ref Doc", &Value::from(name.as_str()), &strict).await;
    assert_eq!(res.unwrap(), Deleted::Done);
    EXTRA.store(false, Ordering::SeqCst);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabKT Ref Doc Item` WHERE `parent` = ?",
        &[Value::from(name.as_str())],
    )
    .await
    .unwrap();
    assert!(rows.is_empty(), "baris child ikut terhapus");

    let got = take();
    let want = oracle();
    assert_eq!(
        got, want,
        "urutan run_method Karat berbeda dari rekaman oracle"
    );

    // KT Single: urutan `_save` sama dengan KT Simple update.
    let loaded = karat_doc::get_doc(ctx, "KT Single", "KT Single", true)
        .await
        .unwrap()
        .unwrap();
    let mut single = DocState::from_loaded(loaded.doc, loaded.metas);
    single
        .doc
        .set("company_name", Value::from("e2e-hook-single"));
    lifecycle::save(ctx, &mut single).await.unwrap();
    let want_single: Vec<String> = oracle_section(&want, "kt_simple_update")
        .iter()
        .map(|l| l.replace("KT Simple.", "KT Single."))
        .collect();
    assert_eq!(take(), want_single);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = 'KT Single' ORDER BY `field`",
        &[],
    )
    .await
    .unwrap();
    let get = |f: &str| {
        rows.iter()
            .find(|r| r["field"] == Value::from(f))
            .map(|r| r["value"].clone())
    };
    assert_eq!(get("company_name"), Some(Value::from("e2e-hook-single")));
    assert_eq!(get("name"), Some(Value::from("KT Single")));
    assert!(
        get("doctype").is_none(),
        "doctype tidak ditulis sebagai field"
    );

    error_paths(ctx).await;
    take();

    ctx.db.rollback_and_chain().await.unwrap();
}

/// Hasil insert per nilai `docstatus`: `docstatus` tersimpan, atau `(exc_type, str(e))`.
type DocstatusOutcome = Result<i64, (ExcType, &'static str)>;

/// Dokumen dari DB (`frappe.get_doc(doctype, name)`) siap disimpan.
async fn loaded(ctx: &mut Ctx, doctype: &str, name: &str) -> DocState {
    let l = karat_doc::get_doc(ctx, doctype, name, false)
        .await
        .unwrap()
        .unwrap();
    DocState::from_loaded(l.doc, l.metas)
}

/// `exc_type`, `str(e)`, dan judul msgprint (None: tanpa `_server_messages`) seperti respons oracle.
fn expect_err(ctx: &mut Ctx, e: &FrappeError, exc: ExcType, message: &str, title: Option<&str>) {
    assert_eq!((e.exc, e.message.as_str()), (exc, message));
    let titles: Vec<String> = ctx
        .message_log
        .drain(..)
        .chain(e.pending_message.as_deref().cloned())
        .map(|m| {
            assert_eq!(m.message, Json::String(message.to_owned()), "{message}");
            m.title
        })
        .collect();
    assert_eq!(
        titles,
        title.map(str::to_owned).into_iter().collect::<Vec<_>>(),
        "{message}"
    );
}

/// Jalur error transisi `docstatus`, konflik `modified`, discard, dan update after submit (M3-D6, lifecycle.md 2.6-2.11).
async fn error_paths(ctx: &mut Ctx) {
    ctx.set_user("user_limited@example.com", Some("System User".into()));
    ctx.message_log.clear();

    // write/lifecycle/submit_cancel: draft, modified basi, submit, UAS, transisi ilegal, cancel.
    let mut doc = from_json(
        ctx,
        json!({"doctype": "KT Ref Doc", "title": "e2e-life-sc", "items": []}),
    )
    .await;
    lifecycle::insert(ctx, &mut doc).await.unwrap();
    let name = doc.doc.name().unwrap().to_owned();

    let mut stale = loaded(ctx, "KT Ref Doc", &name).await;
    stale
        .doc
        .set("modified", Value::from("2020-01-01 00:00:00.000000"));
    let e = lifecycle::save(ctx, &mut stale).await.unwrap_err();
    let msg = format!(
        "Error: {name} (KT Ref Doc) has been modified after you have opened it. Please refresh to get the latest document."
    );
    expect_err(
        ctx,
        &e,
        ExcType::TimestampMismatchError,
        &msg,
        Some("Message"),
    );

    let mut sub = loaded(ctx, "KT Ref Doc", &name).await;
    lifecycle::submit(ctx, &mut sub).await.unwrap();
    assert_eq!(sub.doc.get("docstatus"), Some(&Value::Int(1)));

    let mut uas = loaded(ctx, "KT Ref Doc", &name).await;
    uas.doc.set("title", Value::from("e2e-life-sc-ubah"));
    let e = lifecycle::save(ctx, &mut uas).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::UpdateAfterSubmitError,
        " Not allowed to change <strong>Title</strong> after submission from <strong>e2e-life-sc</strong> to <strong>e2e-life-sc-ubah</strong>",
        Some("Cannot Update After Submit"),
    );

    let mut back = loaded(ctx, "KT Ref Doc", &name).await;
    back.doc.set("docstatus", Value::Int(0));
    let e = lifecycle::save(ctx, &mut back).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::DocstatusTransitionError,
        "Cannot change docstatus from 1 (Submitted) to 0 (Draft)",
        None,
    );

    // write/lifecycle/discard: discard dokumen submitted.
    let mut dis = loaded(ctx, "KT Ref Doc", &name).await;
    let e = lifecycle::discard(ctx, &mut dis).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::ValidationError,
        "('Only draft documents can be discarded', 1)",
        None,
    );

    let mut can = loaded(ctx, "KT Ref Doc", &name).await;
    lifecycle::cancel(ctx, &mut can).await.unwrap();
    for _ in 0..2 {
        // Cancel lagi dan Save docstatus 2 pada dokumen cancelled.
        let mut again = loaded(ctx, "KT Ref Doc", &name).await;
        let e = lifecycle::cancel(ctx, &mut again).await.unwrap_err();
        expect_err(
            ctx,
            &e,
            ExcType::ValidationError,
            "Cannot edit cancelled document",
            None,
        );
    }
    let mut dis = loaded(ctx, "KT Ref Doc", &name).await;
    let e = lifecycle::discard(ctx, &mut dis).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::ValidationError,
        "('Only draft documents can be discarded', 2)",
        None,
    );

    // write/lifecycle/docstatus_errors: `DocStatus(value or 0)` dengan semantik int() Python saat insert.
    let cases: [(Json, DocstatusOutcome); 8] = [
        (
            json!(2),
            Err((
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)",
            )),
        ),
        (
            json!("abc"),
            Err((
                ExcType::ValueError,
                "invalid literal for int() with base 10: 'abc'",
            )),
        ),
        (
            json!(3),
            Err((ExcType::ValidationError, "('Invalid docstatus', 3)")),
        ),
        (
            json!(-1),
            Err((ExcType::ValidationError, "('Invalid docstatus', -1)")),
        ),
        (
            json!("1.0"),
            Err((
                ExcType::ValueError,
                "invalid literal for int() with base 10: '1.0'",
            )),
        ),
        (
            json!([1]),
            Err((
                ExcType::TypeError,
                "int() argument must be a string, a bytes-like object or a real number, not 'list'",
            )),
        ),
        (json!(" 1 "), Ok(1)),
        (json!(0.9), Ok(0)),
    ];
    for (i, (ds, want)) in cases.into_iter().enumerate() {
        let mut d = from_json(
            ctx,
            json!({"doctype": "KT Ref Doc", "title": format!("e2e-life-ds-{i}"), "docstatus": ds, "items": []}),
        )
        .await;
        match (lifecycle::insert(ctx, &mut d).await, want) {
            (Ok(()), Ok(ds)) => assert_eq!(d.doc.get("docstatus"), Some(&Value::Int(ds))),
            (Err(e), Err((exc, msg))) => expect_err(ctx, &e, exc, msg, None),
            (got, want) => panic!("docstatus kasus {i}: {got:?} != {want:?}"),
        }
    }

    // write/lifecycle/uas_allowed: KT Validate (allow_on_submit `remarks` dan `KT Validate Row.note`).
    ctx.set_user("Administrator", Some("System User".into()));
    let mut v = from_json(
        ctx,
        json!({
            "doctype": "KT Validate", "title": "e2e-life-uas", "posting_date": "2026-12-01",
            "posting_dt": "2026-12-01 10:00:00", "start_time": "10:00:00", "qty": 1.5, "remarks": "awal",
            "items": [{"item": "satu", "qty": 2, "note": "n1"}]
        }),
    )
    .await;
    lifecycle::submit(ctx, &mut v).await.unwrap();
    let vname = v.doc.name().unwrap().to_owned();

    // Update yang lolos (`remarks`, `items[0].note`) menulis Version child table: D-4 sampai S11 (STUB S-DOC-04),
    // jadi hanya diuji skenario `uas_allowed`. Jalur error di bawah berhenti sebelum `save_version`.

    let uas_err = " Not allowed to change <strong>Qty</strong> after submission from <strong>1.5</strong> to <strong>2.5</strong>";
    let mut st = loaded(ctx, "KT Validate", &vname).await;
    st.doc.set("qty", Value::Float(2.5));
    let e = lifecycle::save(ctx, &mut st).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::UpdateAfterSubmitError,
        uas_err,
        Some("Cannot Update After Submit"),
    );

    let mut st = loaded(ctx, "KT Validate", &vname).await;
    st.doc.children.get_mut("items").unwrap()[0].set("item", Value::from("dua"));
    let e = lifecycle::save(ctx, &mut st).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::UpdateAfterSubmitError,
        "Row #1: Not allowed to change <strong>Item</strong> after submission from <strong>satu</strong> to <strong>dua</strong>",
        Some("Cannot Update After Submit"),
    );

    let mut st = loaded(ctx, "KT Validate", &vname).await;
    let metas = st.metas.clone();
    child::append(
        &mut st.doc,
        &metas,
        "items",
        Value::Json(json!({"item": "tiga"})),
    )
    .unwrap();
    let e = lifecycle::save(ctx, &mut st).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::UpdateAfterSubmitError,
        " Not allowed to change <strong>Items</strong> after submission from <strong>1</strong> to <strong>2</strong>",
        Some("Cannot Update After Submit"),
    );

    let mut st = loaded(ctx, "KT Validate", &vname).await;
    st.doc.children.get_mut("items").unwrap()[0].set("qty", Value::Null);
    let e = lifecycle::save(ctx, &mut st).await.unwrap_err();
    expect_err(
        ctx,
        &e,
        ExcType::UpdateAfterSubmitError,
        "Row #1: Not allowed to change <strong>Qty</strong> after submission from <strong>2</strong> to <strong>0</strong>",
        Some("Cannot Update After Submit"),
    );
}
