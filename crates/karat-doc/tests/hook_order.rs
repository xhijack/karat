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
//! Cancel dijalankan dengan `flags.ignore_links`: `check_no_back_links_exist` (S12) belum ada dan sementara D-4
//! (S-DOC-04); flag itu tidak mengubah urutan `run_method`.
//!
//! Butuh DB pribadi berisi snapshot (`scripts/karat-env.sh`), bukan `karat_dev`; semua tulisan di-rollback:
//!
//! ```text
//! KARAT_DB=karat_m3s06 KARAT_SITES_DIR=var/sites-karat_m3s06 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s06 cargo test -p karat-doc --test hook_order
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_doc::controller::Event;
use karat_doc::{DocState, child, dispatch, lifecycle};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn trace(doctype: &str, ev: Event) {
    if doctype.starts_with("KT ") {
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
    doc.flags.ignore_links = true;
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

    ctx.db.rollback_and_chain().await.unwrap();
}
