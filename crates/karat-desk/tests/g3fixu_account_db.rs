//! G3B-1 dan sapuan K-M5-52 (G3-fix-u, review G3): endpoint akun `frappe.core.doctype.user.user` dengan Email Account
//! keluar yang disisipkan uji (fixture v5 tidak punya; K-M5-52 tanpa fixture v6).
//!
//! - `reset_password` (`user.py:reset_password` 1415-1442, CWE-204): D-4 S-AUTH-13 diperiksa sebelum `get_user_doc`,
//!   jadi status dan pesan sama untuk user aktif, tidak ada, nonaktif, dan Administrator (tanpa enumerasi).
//! - `update_password` dengan `key`: D-4 S-DOC-08 (User Type non-standar, `reset_user_data` -> simpan User) jatuh
//!   sebelum commit tengah `clear_sessions` `_update_password`.
//!
//! Baris Email Account penanda disisipkan di transaksi uji tanpa commit: bila handler meng-commit di tengah, baris itu
//! tetap ada sesudah rollback. Tanpa `KARAT_TEST_SITES` uji dilewati.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g3fixu_account_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::{DocState, lifecycle};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const MARKER: &str = "g3fixu-outgoing-desk";

/// Uji di berkas ini menyisipkan baris bernama sama; dijalankan berurutan.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn new_ctx(user: &str, user_type: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some(user_type.into()));
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    Some(ctx)
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> Result<Option<Json>, FrappeError> {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get(method).unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form harus objek")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next())
        .map(|v| karat_core::meta::value_cint(Some(v)))
        .unwrap_or_default()
}

async fn insert_marker(ctx: &mut Ctx) {
    exec(
        ctx,
        "INSERT INTO `tabEmail Account` (`name`, `email_id`, `default_outgoing`, `enable_outgoing`, \
         `awaiting_password`) VALUES (?, 'g3fixu-desk@example.com', 1, 1, 0)",
        &[Value::from(MARKER)],
    )
    .await;
}

async fn marker_count(ctx: &mut Ctx) -> i64 {
    count(
        ctx,
        "SELECT COUNT(*) FROM `tabEmail Account` WHERE `name` = ?",
        &[Value::from(MARKER)],
    )
    .await
}

async fn purge_marker(ctx: &mut Ctx) {
    exec(
        ctx,
        "DELETE FROM `tabEmail Account` WHERE `name` = ?",
        &[Value::from(MARKER)],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
}

/// G3B-1: dengan Email Account keluar, `reset_password` sebagai Guest menjawab D-4 yang sama untuk user aktif
/// (`user_limited`), user yang tidak ada, user nonaktif (`user_disabled`), dan Administrator; `reset_password_key`
/// user aktif tidak disentuh. Kode lama: user aktif 501, sisanya 200 generik (enumerasi).
#[tokio::test]
async fn g3fixu_reset_password_tanpa_enumerasi() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    purge_marker(&mut ctx).await;
    insert_marker(&mut ctx).await;
    let key_sql = "SELECT COUNT(*) FROM `tabUser` WHERE `name` = 'user_limited@example.com' \
                   AND IFNULL(`reset_password_key`, '') = ''";
    assert_eq!(count(&mut ctx, key_sql, &[]).await, 1);
    let mut answers = Vec::new();
    for user in [
        "user_limited@example.com",
        "g3fixu-tidak-ada@example.com",
        "user_disabled@example.com",
        "Administrator",
    ] {
        let err = call(
            &mut ctx,
            "frappe.core.doctype.user.user.reset_password",
            json!({ "user": user }),
        )
        .await
        .unwrap_err();
        answers.push((user, err.exc, err.message.clone()));
        assert_eq!(count(&mut ctx, key_sql, &[]).await, 1, "{user}");
    }
    ctx.db.rollback_and_chain().await.unwrap();
    for (user, exc, message) in &answers {
        assert_eq!(*exc, ExcType::NotImplementedError, "{user}");
        assert_eq!(message, &answers[0].2, "{user}: pesan beda (enumerasi)");
    }
    assert!(
        answers[0].2.contains("Email Account keluar"),
        "{}",
        answers[0].2
    );
    assert_eq!(marker_count(&mut ctx).await, 0);

    // Kontrol: tanpa Email Account keluar user yang tidak ada mendapat jawaban generik.
    let res = call(
        &mut ctx,
        "frappe.core.doctype.user.user.reset_password",
        json!({ "user": "g3fixu-tidak-ada@example.com" }),
    )
    .await
    .unwrap();
    assert_eq!(res, None);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `sha256_hash(key)` (`frappe/utils/data.py`).
fn sha256_hex(text: &str) -> String {
    use std::fmt::Write as _;
    let digest = <sha2::Sha256 as sha2::Digest>::digest(text.as_bytes());
    digest.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Sapuan K-M5-52: `update_password` (`user.py` 1128-1182) dengan `key` untuk User ber-User Type non-standar.
/// `reset_user_data` menyimpan User dan `set_system_user` menjawab D-4 S-DOC-08; D-4 itu kini diperiksa sebelum
/// `_update_password` -> `clear_sessions` (commit per sesi). Sesudah 501 dan rollback: sesi ter-commit tetap,
/// `__Auth` tetap, penanda tidak ter-commit.
#[tokio::test]
async fn g3fixu_update_password_user_type_d4_sebelum_commit() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "g3fixu-ut-desk@example.com";
    let user_type = "G3fixu Tipe";
    let cleanup = |name: &'static str, user_type: &'static str| async move {
        let mut c = new_ctx("Administrator", "System User").await.unwrap();
        for (sql, v) in [
            ("DELETE FROM `tabHas Role` WHERE `parent` = ?", name),
            (
                "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
                name,
            ),
            (
                "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
                name,
            ),
            ("DELETE FROM `tabSessions` WHERE `user` = ?", name),
            ("DELETE FROM `tabActivity Log` WHERE `user` = ?", name),
            ("DELETE FROM `tabDefaultValue` WHERE `parent` = ?", name),
            (
                "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
                name,
            ),
            ("DELETE FROM `tabUser` WHERE `name` = ?", name),
            ("DELETE FROM `tabUser Type` WHERE `name` = ?", user_type),
            ("DELETE FROM `tabEmail Account` WHERE `name` = ?", MARKER),
        ] {
            exec(&mut c, sql, &[Value::from(v)]).await;
        }
        c.db.commit_and_chain().await.unwrap();
    };
    cleanup(name, user_type).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "G3fixu UT",
        "send_welcome_email": 0, "new_password": "Karat#Lama-Sandi-9"});
    let Json::Object(doc) = doc else {
        unreachable!()
    };
    let mut st = DocState::from_dict(&mut ctx, doc).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let key = "g3fixukey0123456789";
    exec(
        &mut ctx,
        "INSERT INTO `tabUser Type` (`name`, `is_standard`) VALUES (?, 0)",
        &[Value::from(user_type)],
    )
    .await;
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `user_type` = ?, `reset_password_key` = ?, \
         `last_reset_password_key_generated_on` = '2099-01-01 00:00:00' WHERE `name` = ?",
        &[
            Value::from(user_type),
            Value::from(sha256_hex(key).as_str()),
            Value::from(name),
        ],
    )
    .await;
    exec(
        &mut ctx,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
         VALUES (?, 'g3fixuutsid1', '{}', NOW(6), 'Active')",
        &[Value::from(name)],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
    let hash_sql = "SELECT COUNT(*) FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? \
                    AND `fieldname` = 'password' AND `password` = ?";
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    let hash_before = rows
        .first()
        .and_then(|r| r.get("password").cloned())
        .unwrap();

    ctx.set_user("Guest", Some("Website User".into()));
    insert_marker(&mut ctx).await;
    let err = call(
        &mut ctx,
        "frappe.core.doctype.user.user.update_password",
        json!({ "new_password": "Karat#Baru-Sandi-27", "key": key, "logout_all_sessions": 1 }),
    )
    .await
    .unwrap_err();
    ctx.db.rollback_and_chain().await.unwrap();
    let sessions = count(
        &mut ctx,
        "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
        &[Value::from(name)],
    )
    .await;
    let same_hash = count(&mut ctx, hash_sql, &[Value::from(name), hash_before]).await;
    let marker = marker_count(&mut ctx).await;
    cleanup(name, user_type).await;
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(
        err.message.contains("User Type non-standar"),
        "{}",
        err.message
    );
    assert_eq!(marker, 0, "commit tengah sebelum D-4");
    assert_eq!(sessions, 1, "sesi terhapus sebelum D-4");
    assert_eq!(same_hash, 1, "sandi berganti sebelum D-4");
}
