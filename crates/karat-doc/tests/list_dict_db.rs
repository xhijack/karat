//! Nilai list/dict sebagai nilai kolom terhadap MariaDB nyata (K13, FR-DOC-1, FR-DOC-6; sisa S-DOC-07): upstream
//! meneruskan nilai apa adanya ke mysqlclient (`Document.db_insert`/`db_update`, `update_child_table`,
//! `update_single`). Yang diuji: list satu elemen tersimpan sebagai nilainya (`(5)` = `5`), list kosong 1064 dengan
//! log `Syntax error in query`, list banyak elemen 1241, dict `TypeError: dict can not be used as parameter`, nama
//! baris child list/dict di query DELETE pypika (1064 atau error `query % params`), dan Single. Pesan dibandingkan
//! dengan keluaran oracle (savedocs `research-s17-*` dan bench console di-rollback, 9 Desember 2026). Semua tulisan
//! di-rollback.
//!
//! Butuh DB pribadi berisi snapshot (`scripts/karat-env.sh`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_m3s17 KARAT_SITES_DIR=var/sites-karat_m3s17 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s17 cargo test -p karat-doc --test list_dict_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::await_holding_lock)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::{AsDict, DocState};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

/// Uji di file ini berjalan berurutan: semuanya menulis tabel yang sama (termasuk `tabSingles` KT Single) di
/// transaksi yang di-rollback.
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

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("bukan objek"),
    }
}

/// `str(e)` 1064 MariaDB dengan teks `near` (sebelum `repr`).
fn parse_error(near: &str, line: usize) -> String {
    let msg = format!(
        "You have an error in your SQL syntax; check the manual that corresponds to your MariaDB server version for the right syntax to use near '{near}' at line {line}"
    );
    let quote = if msg.contains('\'') && !msg.contains('"') {
        '"'
    } else {
        '\''
    };
    let body = if quote == '"' {
        msg.replace('\\', "\\\\")
    } else {
        msg.replace('\\', "\\\\").replace('\'', "\\'")
    };
    format!("(1064, {quote}{body}{quote})")
}

/// Simpan dokumen baru dari dict klien (`frappe.get_doc(dict).insert()` lewat `Document.save`).
async fn save_new(ctx: &mut Ctx, doc: Json) -> Result<DocState, FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    st.doc.set("name", Value::Null);
    karat_doc::save::save(ctx, &mut st).await?;
    Ok(st)
}

/// Muat ulang dari DB, ubah dict klien lewat `edit`, lalu `save()`.
async fn save_edited(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    edit: impl FnOnce(&mut Map<String, Json>),
) -> Result<DocState, FrappeError> {
    let loaded = karat_doc::get_doc(ctx, doctype, name, false)
        .await?
        .expect("dokumen ada");
    let mut payload = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true })?;
    payload.insert("__unsaved".into(), json!(1));
    edit(&mut payload);
    let mut st = DocState::from_dict(ctx, payload).await?;
    karat_doc::save::save(ctx, &mut st).await?;
    Ok(st)
}

async fn scalar(ctx: &mut Ctx, sql: &str, args: &[Value]) -> Vec<Value> {
    karat_db::sql(&mut ctx.db, sql, args)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.into_values().next().unwrap_or(Value::Null))
        .collect()
}

#[tokio::test]
async fn kolom_induk_insert_dan_update() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let _serial = serial();
    let simple = |extra: Json| {
        let mut d = json!({"doctype": "KT Simple", "__islocal": 1, "name": "new-kt-simple-1",
                           "title": "research-s17-db"});
        d.as_object_mut().unwrap().extend(obj(extra).into_iter());
        d
    };

    // `[5]` -> `(5)`: tersimpan 5, dokumen di memori tetap `[5]` (respons savedocs `idx: [5]`).
    let st = save_new(&mut ctx, simple(json!({"idx": [5]})))
        .await
        .unwrap();
    assert_eq!(st.doc.get("idx"), Some(&Value::Json(json!([5]))));
    let name = st.doc.name().unwrap().to_owned();
    let idx = scalar(
        &mut ctx,
        "SELECT `idx` FROM `tabKT Simple` WHERE `name` = ?",
        &[Value::from(name.as_str())],
    )
    .await;
    assert_eq!(idx, [Value::Int(5)]);

    // Update `[[7]]` -> 7; `[]` -> 1064 UPDATE dengan log `Syntax error in query`.
    save_edited(&mut ctx, "KT Simple", &name, |p| {
        p.insert("idx".into(), json!([[7]]));
    })
    .await
    .unwrap();
    let idx = scalar(
        &mut ctx,
        "SELECT `idx` FROM `tabKT Simple` WHERE `name` = ?",
        &[Value::from(name.as_str())],
    )
    .await;
    assert_eq!(idx, [Value::Int(7)]);
    ctx.debug_log.clear();
    let e = save_edited(&mut ctx, "KT Simple", &name, |p| {
        p.insert("idx".into(), json!([]));
    })
    .await
    .unwrap_err();
    assert_eq!(e.exc, ExcType::ProgrammingError);
    assert_eq!(
        e.message,
        parse_error(
            // 77 byte + `...` (`%-.80T`); oracle `research-s17-v-u` berhenti di `status...`.
            "), `title`='research-s17-db', `qty`=0, `rate`=0.0e0, `amount`=0.0e0, `status`...",
            2
        )
    );
    assert_eq!(ctx.debug_log.len(), 1);
    assert!(ctx.debug_log[0].starts_with(
        "Syntax error in query:\nUPDATE `tabKT Simple`\n\t\t\t\tSET `owner`=%s, `creation`=%s, `modified`=%s, `modified_by`=%s, `docstatus`=%s, `idx`=%s, `title`=%s,"
    ));
    assert!(ctx.debug_log[0].ends_with(&format!(
        ", 0, [], 'research-s17-db', 0, 0.0, 0.0, 'Open', None, None, None, None, '{name}']"
    )));
    ctx.db.rollback_and_chain().await.unwrap();

    // Insert: list kosong (1064 baris 2, log INSERT), 1241, dict, dict di dalam list.
    ctx.debug_log.clear();
    let e = save_new(&mut ctx, simple(json!({"idx": []})))
        .await
        .unwrap_err();
    assert_eq!(
        e.message,
        parse_error(
            "), 'research-s17-db', 0, 0.0e0, 0.0e0, 'Open', NULL, NULL, NULL, NULL)",
            2
        )
    );
    assert_eq!(ctx.debug_log.len(), 1);
    assert!(ctx.debug_log[0].starts_with("Syntax error in query:\nINSERT INTO `tabKT Simple` (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `title`, `qty`, `rate`, `amount`, `status`, `posting_date`, `user`, `notes`, `secret_note`)\n\t\t\t\t\tVALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s) ['"));
    for (extra, want) in [
        (
            json!({"idx": [1, 2]}),
            "MySQLdb.OperationalError: (1241, 'Operand should contain 1 column(s)')",
        ),
        (
            json!({"notes": {"a": 1}}),
            "TypeError: dict can not be used as parameter",
        ),
        (
            json!({"secret_note": {"a": 1}}),
            "TypeError: dict can not be used as parameter",
        ),
        (
            json!({"idx": [{"k": 1}]}),
            "TypeError: dict can not be used as parameter",
        ),
        // `literal()` dict mendahului parse list kosong.
        (
            json!({"idx": [], "notes": {"a": 1}}),
            "TypeError: dict can not be used as parameter",
        ),
    ] {
        let e = save_new(&mut ctx, simple(extra.clone())).await.unwrap_err();
        assert_eq!(e.exception_line(), want, "{extra}");
        assert_eq!(e.http_status_code(), 500);
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn baris_child_insert_dan_delete() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let _serial = serial();
    let row = |i: i64, extra: Json| {
        let mut r = json!({"doctype": "KT Ref Doc Item", "name": format!("new-kt-ref-doc-item-{i}"),
                           "__islocal": 1, "parentfield": "items", "parenttype": "KT Ref Doc", "idx": i,
                           "note": format!("n{i}")});
        r.as_object_mut().unwrap().extend(obj(extra).into_iter());
        r
    };
    let refdoc = |rows: Json| {
        json!({"doctype": "KT Ref Doc", "__islocal": 1, "name": "new-kt-ref-doc-1",
               "title": "research-s17-db", "items": rows})
    };

    // Insert: baris `idx: [4]` tersimpan 4, `idx: []` (falsy) diberi nomor oleh `set_new_name`/`_set_idx`.
    let st = save_new(
        &mut ctx,
        refdoc(json!([row(1, json!({})), row(2, json!({"idx": [4]}))])),
    )
    .await
    .unwrap();
    let parent = st.doc.name().unwrap().to_owned();
    let stored = scalar(
        &mut ctx,
        "SELECT `idx` FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `note`",
        &[Value::from(parent.as_str())],
    )
    .await;
    assert_eq!(stored, [Value::Int(1), Value::Int(4)]);
    for (extra, want) in [
        (
            json!({"note": {"a": 1}}),
            "TypeError: dict can not be used as parameter",
        ),
        (
            json!({"idx": [1, 2]}),
            "MySQLdb.OperationalError: (1241, 'Operand should contain 1 column(s)')",
        ),
    ] {
        let e = save_new(&mut ctx, refdoc(json!([row(1, extra.clone())])))
            .await
            .unwrap_err();
        assert_eq!(e.exception_line(), want, "{extra}");
    }

    // Update: nama baris list/dict di `existing_row_names`.
    let names: Vec<String> = st.doc.children["items"]
        .iter()
        .map(|r| karat_doc::pyval::cstr(r.get("name").unwrap()))
        .collect();
    let (n0, n1) = (names[0].clone(), names[1].clone());
    let edit_name = |v: Json| {
        move |p: &mut Map<String, Json>| {
            p["items"][0]["name"] = v;
        }
    };
    ctx.debug_log.clear();
    let e = save_edited(&mut ctx, "KT Ref Doc", &parent, edit_name(json!([n0])))
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::ProgrammingError);
    assert_eq!(e.message, parse_error(&format!("['{n0}'],'{n1}')"), 1));
    assert_eq!(
        ctx.debug_log,
        [format!(
            "Syntax error in query:\nDELETE FROM `tabKT Ref Doc Item` WHERE `parent`=%(param1)s AND `parenttype`=%(param2)s AND `parentfield`=%(param3)s AND `name` NOT IN ([%(param4)s],%(param5)s) {{'param1': '{parent}', 'param2': 'KT Ref Doc', 'param3': 'items', 'param4': '{n0}', 'param5': '{n1}'}}"
        )]
    );
    let e = save_edited(
        &mut ctx,
        "KT Ref Doc",
        &parent,
        edit_name(json!({"a": "%(param1)s"})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        e.message,
        parse_error(&format!("'a': ''{parent}''}},'{n1}')"), 1)
    );
    ctx.debug_log.clear();
    let e = save_edited(
        &mut ctx,
        "KT Ref Doc",
        &parent,
        edit_name(json!({"a": "50%"})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        e.exception_line(),
        "MySQLdb.ProgrammingError: not enough arguments for format string"
    );
    assert!(ctx.debug_log.is_empty());
    let e = save_edited(
        &mut ctx,
        "KT Ref Doc",
        &parent,
        edit_name(json!({"a": "%(zz)s"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.exception_line(), "KeyError: b'zz'");

    // Tidak ada yang berubah oleh update yang gagal.
    let stored = scalar(
        &mut ctx,
        "SELECT `name` FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `idx`",
        &[Value::from(parent.as_str())],
    )
    .await;
    assert_eq!(stored, [Value::from(n0.as_str()), Value::from(n1.as_str())]);

    // `[]` falsy: baris lama dihapus, baris diinsert ulang dengan nama hash baru.
    let st = save_edited(&mut ctx, "KT Ref Doc", &parent, edit_name(json!([])))
        .await
        .unwrap();
    let renamed = karat_doc::pyval::cstr(st.doc.children["items"][0].get("name").unwrap());
    assert_ne!(renamed, n0);
    let stored = scalar(
        &mut ctx,
        "SELECT `name` FROM `tabKT Ref Doc Item` WHERE `parent` = ? ORDER BY `idx`",
        &[Value::from(parent.as_str())],
    )
    .await;
    assert_eq!(
        stored,
        [Value::from(renamed.as_str()), Value::from(n1.as_str())]
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

async fn single_idx(ctx: &mut Ctx) -> Vec<Value> {
    scalar(
        ctx,
        "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `field` = 'idx'",
        &[],
    )
    .await
}

#[tokio::test]
async fn single_per_field() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let _serial = serial();
    let before = single_idx(&mut ctx).await;
    // Sukses (oracle bench console, di-rollback): `[3]` -> '3', `['a']` -> 'a', `[None]` -> NULL, `[1.5]` ->
    // '1.5', `[True]` -> '1', `[[7]]` -> '7'.
    for (v, want) in [
        (json!([3]), Value::from("3")),
        (json!(["a"]), Value::from("a")),
        (json!([null]), Value::Null),
        (json!([1.5]), Value::from("1.5")),
        (json!([true]), Value::from("1")),
        (json!([[7]]), Value::from("7")),
    ] {
        let st = save_edited(&mut ctx, "KT Single", "KT Single", |p| {
            p.insert("idx".into(), v.clone());
        })
        .await
        .unwrap();
        assert_eq!(st.doc.get("idx"), Some(&Value::Json(v.clone())));
        assert_eq!(single_idx(&mut ctx).await, [want], "{v}");
        ctx.db.rollback_and_chain().await.unwrap();
    }
    // Gagal per field: idx (field ke-7) sebelum company_name.
    ctx.debug_log.clear();
    let e = save_edited(&mut ctx, "KT Single", "KT Single", |p| {
        p.insert("idx".into(), json!([]));
        p.insert("company_name".into(), json!("\u{e9}\u{1F600}\u{1}'q"));
    })
    .await
    .unwrap_err();
    assert_eq!(e.message, parse_error("))", 2));
    assert_eq!(
        ctx.debug_log,
        [
            "Syntax error in query:\ninsert into `tabSingles` (doctype, field, value)\n\t\t\t\t\tvalues (%s, %s, %s) ('KT Single', 'idx', [])"
        ]
    );
    ctx.db.rollback_and_chain().await.unwrap();
    for (field, v, want) in [
        (
            "idx",
            json!([1, 2]),
            "MySQLdb.OperationalError: (1241, 'Operand should contain 1 column(s)')",
        ),
        (
            "company_name",
            json!({"a": 1}),
            "TypeError: dict can not be used as parameter",
        ),
        (
            "start_date",
            json!({"a": 1}),
            "TypeError: dict can not be used as parameter",
        ),
        (
            "idx",
            json!({"k": 1}),
            "TypeError: dict can not be used as parameter",
        ),
        (
            "idx",
            json!([{"k": 1}]),
            "TypeError: dict can not be used as parameter",
        ),
    ] {
        let e = save_edited(&mut ctx, "KT Single", "KT Single", |p| {
            p.insert(field.into(), v.clone());
        })
        .await
        .unwrap_err();
        assert_eq!(e.exception_line(), want, "{field} {v}");
        ctx.db.rollback_and_chain().await.unwrap();
    }
    // Setelah rollback `tabSingles` KT Single utuh.
    assert_eq!(single_idx(&mut ctx).await, before);
}
