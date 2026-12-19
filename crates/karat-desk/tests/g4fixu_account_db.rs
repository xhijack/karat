//! G4B-1 dan G4B-2 (a) (G4-fix-u, K-M5-69, K-M5-70, review G4): endpoint akun `frappe.core.doctype.user.user` dengan
//! pagar S-DOC-08 berbasis konfigurasi yang disisipkan uji (fixture v5 tidak punya; K-M5-64 tanpa fixture v6).
//!
//! - `reset_password` (`user.py:reset_password` 1415-1442, CWE-204): pagar `db_set` User (Notification atas User) dan
//!   pagar insert Error Log (Notification standar "Error Log" yang di-enable, User Type non-standar) diperiksa sebelum
//!   `get_user_doc`, jadi status dan pesan sama untuk user aktif, tidak ada, nonaktif, dan Administrator.
//! - `update_password` (`user.py:update_password` 1128-1182): pagar simpan User (`reset_user_data`) dan insert Activity
//!   Log (`login_as` -> `login_feed`) diperiksa sebelum `_update_password` -> `clear_sessions` (commit per sesi).
//!
//! Baris konfigurasi di-commit (pagar dibaca lewat koneksi lepas) dan dibuang di akhir setiap uji; uji berjalan
//! berurutan (A9, K-M5-9). Tanpa `KARAT_TEST_SITES` uji dilewati.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_account_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const NOTIF_USER: &str = "g4fixu-notif-user";
const USER_TYPE: &str = "G4fixu Tipe";

/// Uji di berkas ini menyisipkan dan menghapus baris konfigurasi bersama; dijalankan berurutan.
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

/// Konfigurasi pagar S-DOC-08 yang diuji.
#[derive(Debug, Clone, Copy)]
enum Config {
    /// Notification atas User (event Save, System Notification): pagar `db_set` User.
    NotificationUser,
    /// Notification standar fixture "Error Log" yang di-enable: pagar insert Error Log.
    NotificationErrorLog,
    /// User Type non-standar: pagar insert Error Log (sumber `GUARD_SQL` tanpa parameter DocType).
    UserType,
}

async fn set_config(config: Config, on: bool) {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    exec(
        &mut c,
        "DELETE FROM `tabNotification` WHERE `name` = ?",
        &[Value::from(NOTIF_USER)],
    )
    .await;
    exec(
        &mut c,
        "DELETE FROM `tabUser Type` WHERE `name` = ?",
        &[Value::from(USER_TYPE)],
    )
    .await;
    exec(
        &mut c,
        "UPDATE `tabNotification` SET `enabled` = 0 WHERE `name` = 'Error Log'",
        &[],
    )
    .await;
    if on {
        match config {
            Config::NotificationUser => {
                exec(
                    &mut c,
                    "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, \
                     `subject`) VALUES (?, 1, 'System Notification', 'Save', 'User', 'g4fixu')",
                    &[Value::from(NOTIF_USER)],
                )
                .await;
            }
            Config::NotificationErrorLog => {
                exec(
                    &mut c,
                    "UPDATE `tabNotification` SET `enabled` = 1 WHERE `name` = 'Error Log'",
                    &[],
                )
                .await;
            }
            Config::UserType => {
                exec(
                    &mut c,
                    "INSERT INTO `tabUser Type` (`name`, `is_standard`) VALUES (?, 0)",
                    &[Value::from(USER_TYPE)],
                )
                .await;
            }
        }
    }
    c.db.commit_and_chain().await.unwrap();
}

/// G4B-1: untuk setiap konfigurasi, `reset_password` Guest menjawab D-4 yang sama untuk user aktif (`user_limited`),
/// user yang tidak ada, user nonaktif (`user_disabled`), dan Administrator; `reset_password_key` user aktif dan
/// jumlah Error Log tidak berubah. Kode lama: user aktif 501, sisanya 200 generik (enumerasi).
#[tokio::test]
async fn g4fixu_reset_password_tanpa_enumerasi_pagar_s_doc_08() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    }
    let key_sql = "SELECT COUNT(*) FROM `tabUser` WHERE `name` = 'user_limited@example.com' \
                   AND IFNULL(`reset_password_key`, '') = ''";
    let log_sql = "SELECT COUNT(*) FROM `tabError Log`";
    let mut failures = Vec::new();
    for (config, expect) in [
        (
            Config::NotificationUser,
            "simpan User dengan Notification aktif",
        ),
        (
            Config::NotificationErrorLog,
            "simpan Error Log dengan Notification aktif",
        ),
        (Config::UserType, "simpan Error Log dengan User Type aktif"),
    ] {
        set_config(config, true).await;
        // Site baru per konfigurasi: cache pagar (L1 ber-epoch) belum terisi.
        let mut ctx = new_ctx("Guest", "Website User").await.unwrap();
        let logs_before = count(&mut ctx, log_sql, &[]).await;
        let mut answers = Vec::new();
        for user in [
            "user_limited@example.com",
            "g4fixu-tidak-ada@example.com",
            "user_disabled@example.com",
            "Administrator",
        ] {
            let res = call(
                &mut ctx,
                "frappe.core.doctype.user.user.reset_password",
                json!({ "user": user }),
            )
            .await;
            let key_clean = count(&mut ctx, key_sql, &[]).await;
            let logs = count(&mut ctx, log_sql, &[]).await;
            ctx.db.rollback_and_chain().await.unwrap();
            answers.push((user, res.map_err(|e| (e.exc, e.message)), key_clean, logs));
        }
        set_config(config, false).await;
        for (user, res, key_clean, logs) in &answers {
            if res != &answers[0].1 {
                failures.push(format!("{config:?} {user}: {res:?} != {:?}", answers[0].1));
            }
            if *key_clean != 1 {
                failures.push(format!("{config:?} {user}: reset_password_key tertulis"));
            }
            if *logs != logs_before {
                failures.push(format!("{config:?} {user}: Error Log bertambah"));
            }
        }
        match &answers[0].1 {
            Err((ExcType::NotImplementedError, msg)) if msg.contains(expect) => {}
            other => failures.push(format!("{config:?}: jawaban {other:?}, harap {expect}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");

    // Kontrol: tanpa konfigurasi, user yang tidak ada dan user aktif mendapat jawaban generik (None).
    let mut ctx = new_ctx("Guest", "Website User").await.unwrap();
    for user in ["g4fixu-tidak-ada@example.com", "user_limited@example.com"] {
        let res = call(
            &mut ctx,
            "frappe.core.doctype.user.user.reset_password",
            json!({ "user": user }),
        )
        .await
        .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        assert_eq!(res, None, "{user}");
    }
}
