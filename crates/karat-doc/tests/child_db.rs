//! Child tables against a real MariaDB (FR-DOC-6, M3-D7, DEV-25; stage S8): `DocState::from_dict` with child rows,
//! inserting rows (`child::insert_children`), reloading with `ORDER BY idx` and the `append` rules (idx 0 -> its
//! position), `update_children` (`DELETE ... NOT IN`, UPDATE/INSERT, partial rows, rows with an unknown name,
//! `__islocal` with a name), and DEV-25 (rows of another parent are not moved). Since K2/K3 (handoff-keputusan, U5):
//! `_save_passwords` does not touch the `__Auth` of foreign child rows (synthetic child meta with a Password through
//! `Metas::set_meta`), the original parent that is already submitted does not change, and a save without a child that
//! has a Password adds no queries. All writes are rolled back.
//!
//! Needs a private DB with the snapshot (`scripts/karat-env.sh`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_m3s08 KARAT_SITES_DIR=var/sites-karat_m3s08 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s08 cargo test -p karat-doc --test child_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::await_holding_lock)]

use karat_core::tx::TxEvent;
use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_doc::{DocState, child};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

/// The tests in this file run in order: all of them write `tabKT Ref Doc`/`tabKT Ref Doc Item` in a transaction that is
/// rolled back, and gap locks on the `parent` index (`FOR UPDATE` in `get_doc`, row INSERT) between concurrent
/// transactions end in 1213. Every test uses a tokio runtime on its own thread, so waiting for the std lock does not
/// block its holder.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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

fn obj(v: Json) -> serde_json::Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

/// The insert steps that touch children (order of `Document.insert`), without other validation: parent name, child
/// defaults, child names, parent into the children, timestamps, docstatus, `db_insert` of the parent and then the rows.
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
    child::set_children_docstatus(st, Value::Int(0));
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
async fn insert_load_update_and_dev25() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = serial();
    let ts = "2026-12-08 10:00:00.000001";
    // Insert A: the client's idx is kept, empty idx -> position, the client's name is overwritten by a hash.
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
        "a row with a name is not a new row"
    );
    assert_eq!(rows_a[2].get("owner"), Some(&Value::from("u@x")));
    assert_ne!(rows_a[2].get("name"), Some(&Value::from("klien-c")));
    let db_a = rows(&mut ctx, &a_name).await;
    let got: Vec<(i64, Option<&str>)> = db_a.iter().map(|r| (r.1, r.2.as_deref())).collect();
    assert_eq!(got, vec![(1, Some("a")), (3, Some("c")), (7, Some("b"))]);

    // idx 0 in the DB reads as its position (order `ORDER BY idx`).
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

    // Parent B with one row.
    let mut b = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-b", "items": [{"note": "milik-b"}]})),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut b, ts).await;
    let b_name = b.doc.name().unwrap().to_owned();
    let rb = names(&b)[0].clone();

    // Update A: c (partial) first, a changed, b deleted, a new row, a ghost, `__islocal` with a name, a row that
    // belongs to B.
    let ra = names(&a);
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let items = json!([
        {"name": ra[2], "idx": 1},
        {"name": ra[0], "note": "a2", "idx": 2},
        {"note": "baru"},
        {"name": "e2e-child-db-hantu", "note": "hantu"},
        {"name": "e2e-child-db-lokal", "__islocal": 1, "note": "local"},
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
        "parent creation"
    );

    let db_a = rows(&mut ctx, &a_name).await;
    let got: Vec<(&str, i64, Option<&str>)> = db_a
        .iter()
        .map(|r| (r.0.as_str(), r.1, r.2.as_deref()))
        .collect();
    let new = karat_doc::pyval::cstr(rows_st[2].get("name").unwrap());
    assert_eq!(
        got,
        vec![
            (ra[2].as_str(), 1, None),
            (ra[0].as_str(), 2, Some("a2")),
            (new.as_str(), 3, Some("baru")),
            ("e2e-child-db-lokal", 5, Some("local")),
        ],
        "a partial c clears note, b is deleted, the phantom row and row B are not stored"
    );
    // DEV-25: B's row still belongs to B, its content does not change.
    let db_b = rows(&mut ctx, &b_name).await;
    assert_eq!(db_b.len(), 1);
    assert_eq!(
        (db_b[0].0.as_str(), db_b[0].2.as_deref()),
        (rb.as_str(), Some("milik-b"))
    );

    // An empty table deletes all rows of this parent only.
    child::set_table(&mut st.doc, &st.metas, "items", Value::Null).unwrap();
    child::update_children(&mut ctx, &mut st).await.unwrap();
    assert!(rows(&mut ctx, &a_name).await.is_empty());
    assert_eq!(rows(&mut ctx, &b_name).await.len(), 1);

    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn from_dict_wrong_shape_and_non_string_doctype() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = serial();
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
    // Without the request pipeline (ServerPaths) the module cannot be resolved: D-4; the unhashable/float shapes are
    // still real.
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

/// `__Auth.password` of one KT Ref Doc Item row (`fieldname` `note`), None when there is none.
async fn auth(ctx: &mut Ctx, name: &str) -> Option<String> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'KT Ref Doc Item' AND `name` = ? AND `fieldname` = 'note'",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    rows.first()
        .and_then(|r| karat_doc::pyval::as_str(&r["password"]).map(str::to_owned))
}

async fn set_auth(ctx: &mut Ctx, name: &str, token: &str) {
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
         VALUES ('KT Ref Doc Item', ?, 'note', ?, 1)",
        &[Value::from(name), Value::from(token)],
    )
    .await
    .unwrap();
}

/// Reload the parent, then replace the `items` table (like `savedocs`/REST sending the rows), ready for
/// `lifecycle::save`.
async fn loaded_with_items(ctx: &mut Ctx, name: &str, items: &Json) -> DocState {
    let loaded = karat_doc::get_doc(ctx, "KT Ref Doc", name, true)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    child::set_table(
        &mut st.doc,
        &st.metas,
        "items",
        karat_doc::pyval::from_json(items),
    )
    .unwrap();
    st
}

/// The recorded statements of the request transaction.
fn statements(events: &[TxEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            TxEvent::Statement { sql, .. } => Some(sql.clone()),
            _ => None,
        })
        .collect()
}

/// K2/K3 (U5, DEV-25): `_save_passwords` of child rows (`model/document.py:_save_passwords` 3475-3496, `_validate`
/// :1095) neither writes nor deletes the `__Auth` of rows that belong to another parent or another Table field,
/// including `__islocal` rows whose client-sent `name` collides and names that differ in letter case (collation
/// `utf8mb4_unicode_ci`). The asterisks in memory are still set as upstream. Synthetic child meta:
/// `KT Ref Doc Item.note` (Data, varchar 140) becomes a Password in memory.
#[tokio::test]
async fn auth_of_foreign_child_row_untouched() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = serial();
    let ts = "2026-12-08 12:00:00.000001";
    let mut b = DocState::from_dict(
        &mut ctx,
        obj(
            json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-auth-b",
                   "items": [{"note": "b1"}, {"note": "b2"}, {"note": "b3"}]}),
        ),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut b, ts).await;
    let rb = names(&b);
    let mut a = DocState::from_dict(
        &mut ctx,
        obj(
            json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-auth-a",
                   "items": [{"note": "a1"}, {"note": "a2"}]}),
        ),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut a, ts).await;
    let a_name = a.doc.name().unwrap().to_owned();
    let ra = names(&a);
    // A row that belongs to another Table field in parent A (different `parentfield`).
    let another = "e2e-child-db-auth-lain";
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabKT Ref Doc Item` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `docstatus`, `note`) \
         VALUES (?, ?, 'KT Ref Doc', 'items_lain', 1, 0, 'lain')",
        &[Value::from(another), Value::from(a_name.as_str())],
    )
    .await
    .unwrap();
    for n in rb.iter().chain(&ra).chain([&another.to_owned()]) {
        set_auth(&mut ctx, n, &format!("token-{n}")).await;
    }

    let big = rb[0].to_uppercase();
    assert_ne!(big, rb[0], "the hash name contains letters");
    let items = json!([
        {"name": ra[0], "note": "rahasia-a"},
        {"name": ra[1], "note": ""},
        {"name": rb[0], "note": "curi-b1"},
        {"name": rb[1], "note": ""},
        {"name": rb[2], "__islocal": 1, "note": "lokal-b3"},
        {"name": big, "note": "huruf-besar"},
        {"name": another, "note": "field-lain"},
        {"note": "baru"},
    ]);
    let mut st = loaded_with_items(&mut ctx, &a_name, &items).await;
    let mut item = (**st.metas.meta_of("KT Ref Doc Item").unwrap()).clone();
    for f in &mut item.fields {
        if f.get_str("fieldname") == Some("note") {
            f.values
                .insert("fieldtype".to_owned(), Value::from("Password"));
        }
    }
    st.metas.set_meta(Arc::new(item));
    ctx.db.start_recording();
    karat_doc::lifecycle::save(&mut ctx, &mut st).await.unwrap();
    let sqls = statements(&ctx.db.stop_recording());

    // Asterisks in memory for all non-empty values, including foreign rows (the same response as the oracle).
    let notes: Vec<Value> = st.doc.children["items"]
        .iter()
        .map(|r| r.get("note").cloned().unwrap_or(Value::Null))
        .collect();
    let stars = |n: usize| Value::from("*".repeat(n).as_str());
    assert_eq!(
        notes,
        vec![
            stars(9),
            Value::from(""),
            stars(7),
            Value::from(""),
            stars(8),
            stars(11),
            stars(10),
            stars(4),
        ]
    );
    // `__Auth` of the foreign rows does not change: a non-empty value is not overwritten, an empty value does not
    // delete, a colliding `__islocal` (then renamed by the hash retry of `db_insert`) and names that differ in letter
    // case do not write.
    for n in [&rb[0], &rb[1], &rb[2]] {
        assert_eq!(
            auth(&mut ctx, n).await.as_deref(),
            Some(format!("token-{n}").as_str()),
            "__Auth of row B {n}"
        );
    }
    assert_eq!(
        auth(&mut ctx, another).await.as_deref(),
        Some(format!("token-{another}").as_str()),
        "__Auth of a row of another Table field"
    );
    // A's own rows stay as upstream: non-empty -> a new Fernet token, empty -> deleted.
    let own = auth(&mut ctx, &ra[0]).await.unwrap();
    assert!(own.starts_with("gAAAAA"), "token Fernet: {own}");
    assert_eq!(auth(&mut ctx, &ra[1]).await, None);
    let new = karat_doc::pyval::cstr(st.doc.children["items"][7].get("name").unwrap());
    assert!(auth(&mut ctx, &new).await.unwrap().starts_with("gAAAAA"));
    let local = karat_doc::pyval::cstr(st.doc.children["items"][4].get("name").unwrap());
    assert_ne!(local, rb[2], "the db_insert hash retry gives a new name");
    assert_eq!(auth(&mut ctx, &local).await, None);
    // The foreign rows stay with their original parent (DEV-25).
    let db_b = rows(&mut ctx, b.doc.name().unwrap()).await;
    let got: Vec<(&str, Option<&str>)> = db_b
        .iter()
        .map(|r| (r.0.as_str(), r.2.as_deref()))
        .collect();
    let mut want = vec![
        (rb[0].as_str(), Some("b1")),
        (rb[1].as_str(), Some("b2")),
        (rb[2].as_str(), Some("b3")),
    ];
    want.sort_by_key(|w| w.1);
    assert_eq!(got, want);
    // One guard query per Table field, repeated as long as there are new mappings: (1) rb0, rb1, rb2, others; (2) the
    // name of rb0 in different letter case; (3) nothing found.
    let guard: Vec<&String> = sqls
        .iter()
        .filter(|s| s.starts_with("SELECT FIELD(`name`"))
        .collect();
    assert_eq!(guard.len(), 3, "{guard:#?}");
    ctx.db.rollback_and_chain().await.unwrap();
}

/// K2: saving a DocType whose children have no Password field adds no queries (no guard query and no
/// `__Auth` statement).
#[tokio::test]
async fn child_without_password_adds_no_query() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = serial();
    let ts = "2026-12-08 12:30:00.000001";
    let mut a = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-tanpa-pw", "items": [{"note": "x"}]})),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut a, ts).await;
    let a_name = a.doc.name().unwrap().to_owned();
    let ra = names(&a);
    let items = json!([{"name": ra[0], "note": "y"}, {"note": "z"}]);
    let mut st = loaded_with_items(&mut ctx, &a_name, &items).await;
    ctx.db.start_recording();
    karat_doc::lifecycle::save(&mut ctx, &mut st).await.unwrap();
    let sqls = statements(&ctx.db.stop_recording());
    assert!(
        !sqls
            .iter()
            .any(|s| s.contains("FIELD(`name`") || s.contains("`__Auth`")),
        "{sqls:#?}"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// K3 (DEV-25): an original parent with `docstatus` 1. After another parent is saved with a row of the original parent
/// (value changed), the row stays with the original parent, its content and `docstatus` do not change, and it is not
/// stored under the parent that was saved. Upstream (`update_child_table` -> `db_update` `WHERE name=%s`) moves it and
/// bypasses the immutability of a submitted document.
#[tokio::test]
async fn submitted_original_parent_unchanged() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = serial();
    let ts = "2026-12-08 13:00:00.000001";
    let mut b = DocState::from_dict(
        &mut ctx,
        obj(
            json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-submit-b",
                   "items": [{"note": "b1"}, {"note": "b2"}]}),
        ),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut b, ts).await;
    let b_name = b.doc.name().unwrap().to_owned();
    let rb = names(&b);
    for table in ["tabKT Ref Doc", "tabKT Ref Doc Item"] {
        let col = if table == "tabKT Ref Doc" {
            "name"
        } else {
            "parent"
        };
        karat_db::execute(
            &mut ctx.db,
            &format!("UPDATE `{table}` SET `docstatus` = 1 WHERE `{col}` = ?"),
            &[Value::from(b_name.as_str())],
        )
        .await
        .unwrap();
    }
    let before = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `name`",
        &[Value::from(b_name.as_str())],
    )
    .await
    .unwrap();

    let mut a = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Ref Doc", "title": "e2e-child-db-submit-a", "items": [{"note": "a1"}]})),
    )
    .await
    .unwrap();
    insert(&mut ctx, &mut a, ts).await;
    let a_name = a.doc.name().unwrap().to_owned();
    let ra = names(&a);
    let items = json!([
        {"name": ra[0], "note": "a1"},
        {"name": rb[0], "note": "diambil-a", "docstatus": 0},
        {"name": rb[1], "note": "diambil-a-2"},
    ]);
    let mut st = loaded_with_items(&mut ctx, &a_name, &items).await;
    karat_doc::lifecycle::save(&mut ctx, &mut st).await.unwrap();

    let after = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `name`",
        &[Value::from(b_name.as_str())],
    )
    .await
    .unwrap();
    assert_eq!(
        after, before,
        "the row of the original parent (docstatus 1) is unchanged"
    );
    assert!(after.iter().all(|r| r["docstatus"] == Value::Int(1)));
    let db_a = rows(&mut ctx, &a_name).await;
    let got: Vec<&str> = db_a.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(got, vec![ra[0].as_str()], "row B is not stored in A");
    ctx.db.rollback_and_chain().await.unwrap();
}

/// L4-01: update after submit with a row of another submitted parent. The row is compared with
/// `frappe.get_doc(d.doctype, d.name)` (`model/document.py:_validate_update_after_submit`), so a foreign row is
/// compared with its DB content: identical values pass (the oracle then moves the row to this parent; Karat does not,
/// DEV-25: the row stays with the original parent and its content does not change), different values
/// UpdateAfterSubmitError, a `name` that is not in the DB DoesNotExistError.
#[tokio::test]
async fn uas_row_of_other_parent() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = serial();
    let mut submitted = Vec::new();
    for (title, row) in [
        (
            "e2e-child-db-uas-a",
            json!({"item": "satu", "qty": 1, "rate": 2, "note": "milik-a"}),
        ),
        (
            "e2e-child-db-uas-b",
            json!({"item": "dua", "qty": 3, "rate": 4, "note": "milik-b"}),
        ),
    ] {
        let mut st = DocState::from_dict(
            &mut ctx,
            obj(json!({
                "doctype": "KT Validate", "title": title, "posting_date": "2026-12-01",
                "posting_dt": "2026-12-01 10:00:00", "start_time": "10:00:00", "rate": 1, "items": [row]
            })),
        )
        .await
        .unwrap();
        karat_doc::lifecycle::submit(&mut ctx, &mut st)
            .await
            .unwrap();
        let ra = karat_doc::pyval::cstr(st.doc.children["items"][0].get("name").unwrap());
        submitted.push((st.doc.name().unwrap().to_owned(), ra));
    }
    let (a, ra) = submitted[0].clone();
    let (b, _) = submitted[1].clone();
    let row_sql = "SELECT `name`, `parent`, `item`, `qty`, `rate`, `note`, `docstatus` FROM `tabKT Validate Row` \
                   WHERE `parent` IN (?, ?) ORDER BY `parent`, `idx`";
    let args = [Value::from(a.as_str()), Value::from(b.as_str())];
    let initial = karat_db::sql(&mut ctx.db, row_sql, &args).await.unwrap();

    async fn uas(ctx: &mut Ctx, b: &str, items: Json) -> karat_core::FrappeResult<()> {
        let loaded = karat_doc::get_doc(ctx, "KT Validate", b, false)
            .await?
            .unwrap();
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        child::set_table(
            &mut st.doc,
            &st.metas,
            "items",
            karat_doc::pyval::from_json(&items),
        )?;
        st.action = Some(karat_doc::Action::UpdateAfterSubmit);
        karat_doc::lifecycle::save(ctx, &mut st).await
    }

    // A value that differs from the DB of row A -> UpdateAfterSubmitError (before L4-01: DoesNotExistError).
    let e = uas(
        &mut ctx,
        &b,
        json!([{"name": ra, "item": "satu", "qty": 5, "rate": 2, "note": "milik-a"}]),
    )
    .await
    .unwrap_err();
    assert_eq!(e.exc, ExcType::UpdateAfterSubmitError);
    assert_eq!(
        e.message,
        "Row #1: Not allowed to change <strong>Qty</strong> after submission from <strong>1</strong> to \
         <strong>5</strong>"
    );
    // A `name` that is not in the DB.
    let e = uas(
        &mut ctx,
        &b,
        json!([{"name": "e2e-child-db-uas-tidak-ada", "item": "satu", "qty": 1}]),
    )
    .await
    .unwrap_err();
    assert_eq!(e.exc, ExcType::DoesNotExistError);
    assert_eq!(
        e.message,
        "KT Validate Row e2e-child-db-uas-tidak-ada not found"
    );
    // Identical values (the allow_on_submit field `note` may differ) -> passes; row A does not change (DEV-25).
    uas(
        &mut ctx,
        &b,
        json!([{"name": ra, "item": "satu", "qty": 1, "rate": 2, "note": "diubah-b"}]),
    )
    .await
    .unwrap();
    let ending = karat_db::sql(&mut ctx.db, row_sql, &args).await.unwrap();
    let a_before: Vec<_> = initial
        .iter()
        .filter(|r| r["parent"] == Value::from(a.as_str()))
        .collect();
    let a_after: Vec<_> = ending
        .iter()
        .filter(|r| r["parent"] == Value::from(a.as_str()))
        .collect();
    assert_eq!(a_after, a_before, "the rows of parent A are unchanged");
    assert!(
        ending.iter().all(
            |r| r["name"] != Value::from(ra.as_str()) || r["parent"] == Value::from(a.as_str())
        ),
        "row A does not move to B"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}
