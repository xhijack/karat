//! Child table terhadap MariaDB nyata (FR-DOC-6, M3-D7, DEV-25; tahap S8): `DocState::from_dict` dengan baris child,
//! insert baris (`child::insert_children`), muat ulang `ORDER BY idx` dengan aturan `append` (idx 0 -> posisinya),
//! `update_children` (`DELETE ... NOT IN`, UPDATE/INSERT, baris parsial, baris ber-name tak dikenal, `__islocal`
//! ber-name), dan DEV-25 (baris induk lain tidak dipindah). Semua tulisan di-rollback.
//!
//! Butuh DB pribadi berisi snapshot (`scripts/karat-env.sh`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_m3s08 KARAT_SITES_DIR=var/sites-karat_m3s08 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s08 cargo test -p karat-doc --test child_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_doc::{DocState, child};
use serde_json::{Value as Json, json};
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

fn obj(v: Json) -> serde_json::Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("bukan objek"),
    }
}

/// Langkah insert yang menyentuh child (urutan `Document.insert`), tanpa validasi lain: nama induk, default child,
/// nama child, parent ke child, timestamp, docstatus, `db_insert` induk lalu baris.
async fn insert(ctx: &mut Ctx, st: &mut DocState, ts: &str) {
    child::set_children_defaults(ctx, st).await.unwrap();
    let meta = st.metas.parent.clone();
    karat_doc::naming::set_new_name(ctx, &mut st.doc, &meta)
        .await
        .unwrap();
    child::set_new_name_in_children(ctx, st).await.unwrap();
    child::set_parent_in_children(st);
    for k in ["creation", "modified"] {
        st.doc.set(k, Value::from(ts));
    }
    st.doc.set("owner", Value::from("Administrator"));
    st.doc.set("modified_by", Value::from("Administrator"));
    child::set_children_user_and_timestamp(st);
    child::set_children_docstatus(st, 0);
    karat_doc::db::db_insert(ctx, &mut st.doc, &meta)
        .await
        .unwrap();
    child::insert_children(ctx, st).await.unwrap();
}

async fn rows(ctx: &mut Ctx, parent: &str) -> Vec<(String, i64, Option<String>, String)> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `idx`, `note`, `parent` FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `idx`, `note`",
        &[Value::from(parent)],
    )
    .await
    .unwrap();
    rows.into_iter()
        .map(|r| {
            (
                karat_doc::pyval::cstr(&r["name"]),
                match r["idx"] {
                    Value::Int(i) => i,
                    _ => -1,
                },
                karat_doc::pyval::as_str(&r["note"]).map(str::to_owned),
                karat_doc::pyval::cstr(&r["parent"]),
            )
        })
        .collect()
}

fn names(st: &DocState) -> Vec<String> {
    st.doc.children["items"]
        .iter()
        .map(|r| karat_doc::pyval::cstr(r.get("name").unwrap()))
        .collect()
}

#[tokio::test]
async fn insert_muat_update_dan_dev25() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let ts = "2026-12-08 10:00:00.000001";
    // Insert A: idx klien dipertahankan, idx kosong -> posisi, name klien ditimpa hash.
    let mut a = DocState::from_dict(
        &mut ctx,
        obj(
            json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-a", "items": [
                {"note": "a"},
                {"note": "b", "idx": 7},
                {"note": "c", "name": "klien-c", "parentfield": "bogus", "owner": "u@x"},
            ]}),
        ),
    )
    .await
    .unwrap();
    let rows_a = &a.doc.children["items"];
    assert!(child::is_new(&rows_a[0]) && !child::is_new(&rows_a[2]));
    assert_eq!(rows_a[2].get("parentfield"), Some(&Value::from("items")));
    insert(&mut ctx, &mut a, ts).await;
    let a_name = a.doc.name().unwrap().to_owned();
    let rows_a = &a.doc.children["items"];
    assert_eq!(rows_a[0].get("__unsaved"), Some(&Value::Int(1)));
    assert!(
        rows_a[2].get("__unsaved").is_none(),
        "baris ber-name bukan baris baru"
    );
    assert_eq!(rows_a[2].get("owner"), Some(&Value::from("u@x")));
    assert_ne!(rows_a[2].get("name"), Some(&Value::from("klien-c")));
    let db_a = rows(&mut ctx, &a_name).await;
    let got: Vec<(i64, Option<&str>)> = db_a.iter().map(|r| (r.1, r.2.as_deref())).collect();
    assert_eq!(got, vec![(1, Some("a")), (3, Some("c")), (7, Some("b"))]);

    // idx 0 di DB dibaca sebagai posisinya (urutan `ORDER BY idx`).
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabKT Ref Doc Item` SET `idx` = 0 WHERE `parent` = ? AND `note` = 'b'",
        &[Value::from(a_name.as_str())],
    )
    .await
    .unwrap();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Ref Doc", &a_name, true)
        .await
        .unwrap()
        .unwrap();
    let got: Vec<(Value, Value)> = loaded.doc.children["items"]
        .iter()
        .map(|r| {
            (
                r.get("note").cloned().unwrap(),
                r.get("idx").cloned().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (Value::from("b"), Value::Int(1)),
            (Value::from("a"), Value::Int(1)),
            (Value::from("c"), Value::Int(3)),
        ]
    );
    assert!(
        loaded.doc.children["items"]
            .iter()
            .all(|r| r.get("parent") == Some(&Value::from(a_name.as_str())) && !child::is_new(r))
    );

    // Induk B dengan satu baris.
    let mut b = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-b", "items": [{"note": "milik-b"}]})),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut b, ts).await;
    let b_name = b.doc.name().unwrap().to_owned();
    let rb = names(&b)[0].clone();

    // Update A: c (parsial) dulu, a diubah, b dihapus, baris baru, hantu, `__islocal` ber-name, baris milik B.
    let ra = names(&a);
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let items = json!([
        {"name": ra[2], "idx": 1},
        {"name": ra[0], "note": "a2", "idx": 2},
        {"note": "baru"},
        {"name": "e2e-child-db-hantu", "note": "hantu"},
        {"name": "e2e-child-db-lokal", "__islocal": 1, "note": "lokal"},
        {"name": rb, "note": "diambil-a"},
    ]);
    child::set_table(
        &mut st.doc,
        &st.metas,
        "items",
        karat_doc::pyval::from_json(&items),
    )
    .unwrap();
    child::set_children_defaults(&mut ctx, &mut st)
        .await
        .unwrap();
    child::set_parent_in_children(&mut st);
    child::set_name_in_children(&mut ctx, &mut st)
        .await
        .unwrap();
    st.doc
        .set("modified", Value::from("2026-12-08 11:00:00.000001"));
    child::set_children_user_and_timestamp(&mut st);
    child::update_children(&mut ctx, &mut st).await.unwrap();
    let rows_st = &st.doc.children["items"];
    assert_eq!(rows_st[2].get("__unsaved"), Some(&Value::Int(1)));
    assert_eq!(rows_st[4].get("__unsaved"), Some(&Value::Int(1)));
    assert!(rows_st[0].get("__unsaved").is_none());
    assert_eq!(
        rows_st[0]
            .get("creation")
            .map(karat_doc::pyval::cstr)
            .as_deref(),
        Some(ts),
        "creation induk"
    );

    let db_a = rows(&mut ctx, &a_name).await;
    let got: Vec<(&str, i64, Option<&str>)> = db_a
        .iter()
        .map(|r| (r.0.as_str(), r.1, r.2.as_deref()))
        .collect();
    let baru = karat_doc::pyval::cstr(rows_st[2].get("name").unwrap());
    assert_eq!(
        got,
        vec![
            (ra[2].as_str(), 1, None),
            (ra[0].as_str(), 2, Some("a2")),
            (baru.as_str(), 3, Some("baru")),
            ("e2e-child-db-lokal", 5, Some("lokal")),
        ],
        "c parsial mengosongkan note, b dihapus, hantu dan baris B tidak tersimpan"
    );
    // DEV-25: baris B tetap milik B, isinya tidak berubah.
    let db_b = rows(&mut ctx, &b_name).await;
    assert_eq!(db_b.len(), 1);
    assert_eq!(
        (db_b[0].0.as_str(), db_b[0].2.as_deref()),
        (rb.as_str(), Some("milik-b"))
    );

    // Tabel kosong menghapus semua baris induk ini saja.
    child::set_table(&mut st.doc, &st.metas, "items", Value::Null).unwrap();
    child::update_children(&mut ctx, &mut st).await.unwrap();
    assert!(rows(&mut ctx, &a_name).await.is_empty());
    assert_eq!(rows(&mut ctx, &b_name).await.len(), 1);

    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn from_dict_bentuk_salah_dan_doctype_bukan_string() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let err = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Ref Doc", "title": "x", "items": [{"note": "a"}, 5]})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err.exception_line(),
        "TypeError: 'int' object does not support item assignment"
    );
    let err = DocState::from_dict(&mut ctx, obj(json!({"doctype": "KT Ref Doc", "items": 5})))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValueError);
    // Tanpa pipeline request (ServerPaths) modul tidak bisa di-resolve: D-4; bentuk unhashable/float tetap nyata.
    for (doctype, want) in [
        (
            json!(["a"]),
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')",
        ),
        (
            json!({"a": 1}),
            "TypeError: cannot use 'dict' as a dict key (unhashable type: 'dict')",
        ),
        (json!(1.5), "ValueError: Unsupported filters type: float"),
    ] {
        let err = DocState::from_dict(&mut ctx, obj(json!({"doctype": doctype})))
            .await
            .unwrap_err();
        assert_eq!(err.exception_line(), want);
    }
    let err = DocState::from_dict(&mut ctx, obj(json!({"doctype": 5})))
        .await
        .unwrap_err();
    assert_eq!(err.http_status_code(), 501);
    ctx.db.rollback_and_chain().await.unwrap();
}
