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
    /// Notification atas Activity Log (event New): pagar insert Activity Log `logout_feed`/`login_feed`.
    NotificationActivityLog,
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
            Config::NotificationActivityLog => {
                exec(
                    &mut c,
                    "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, \
                     `subject`) VALUES (?, 1, 'System Notification', 'New', 'Activity Log', 'g4fixu')",
                    &[Value::from(NOTIF_USER)],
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

const UP_USER: &str = "g4fixu-up@example.com";
const UP_KEY: &str = "g4fixukey0123456789abcdef";

fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn up_cleanup() {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabSessions` WHERE `user` = ?",
        "DELETE FROM `tabActivity Log` WHERE `user` = ?",
        "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        exec(&mut c, sql, &[Value::from(UP_USER)]).await;
    }
    c.db.commit_and_chain().await.unwrap();
}

/// User uji dengan sandi, `reset_password_key` = sha256(`UP_KEY`) yang belum kedaluwarsa, dan `sessions` baris
/// `tabSessions`; mengembalikan hash `__Auth` sandi.
async fn up_setup(sessions: usize) -> Value {
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let doc = json!({"doctype": "User", "email": UP_USER, "first_name": "G4fixu UP",
        "send_welcome_email": 0, "new_password": "Karat#Lama-Sandi-9"});
    let Json::Object(doc) = doc else {
        unreachable!()
    };
    let mut st = karat_doc::DocState::from_dict(&mut ctx, doc).await.unwrap();
    karat_doc::lifecycle::insert(&mut ctx, &mut st)
        .await
        .unwrap();
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `reset_password_key` = ?, `last_reset_password_key_generated_on` = '2099-01-01 00:00:00' \
         WHERE `name` = ?",
        &[Value::from(sha256_hex(UP_KEY).as_str()), Value::from(UP_USER)],
    )
    .await;
    for i in 0..sessions {
        exec(
            &mut ctx,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', NOW(6), 'Active')",
            &[Value::from(UP_USER), Value::from(format!("g4fixuupsid{i}"))],
        )
        .await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        &[Value::from(UP_USER)],
    )
    .await
    .unwrap();
    rows.first()
        .and_then(|r| r.get("password").cloned())
        .unwrap()
}

/// G4B-2 (a) (K-M5-69) dan K-M5-63 b: `update_password` dengan `key` (Guest, `logout_all_sessions` 0 dan System
/// Settings `logout_on_password_reset` 1 bawaan fixture). Pagar simpan User (`reset_user_data`) dan pagar insert
/// Activity Log (`login_as` -> `login_feed` sesudah commit `Session.start`) jatuh sebelum `_update_password`: sesudah
/// 501 dan rollback, `__Auth` dan `tabSessions` tidak berubah dan tidak ada Activity Log. Kode lama: sesi lama
/// terhapus dan sandi ter-commit oleh `clear_sessions` sebelum D-4 simpan User; dengan pagar Activity Log tanpa sesi
/// lama, sandi dan sesi baru ter-commit `Session.start` sebelum D-4 `login_feed` (sesi yatim).
#[tokio::test]
async fn g4fixu_update_password_pagar_s_doc_08_sebelum_commit() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    }
    let mut failures = Vec::new();
    for (config, sessions, expect) in [
        (
            Config::NotificationUser,
            2,
            "simpan User dengan Notification aktif",
        ),
        (
            Config::NotificationActivityLog,
            0,
            "simpan Activity Log dengan Notification aktif",
        ),
    ] {
        up_cleanup().await;
        let hash_before = up_setup(sessions).await;
        set_config(config, true).await;
        let mut ctx = new_ctx("Guest", "Website User").await.unwrap();
        // Komposisi `karat serve`: jembatan AuthEvents (Activity Log) dan `frappe.local.login_manager`.
        let mut reg = Registry::new();
        reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
        karat_http::bridge::install(&reg, &mut ctx);
        ctx.ext.insert(karat_auth::login::LoginManager::default());
        let res = call(
            &mut ctx,
            "frappe.core.doctype.user.user.update_password",
            json!({ "new_password": "Karat#Baru-Sandi-27", "key": UP_KEY }),
        )
        .await;
        ctx.db.rollback_and_chain().await.unwrap();
        set_config(config, false).await;
        let mut c = new_ctx("Administrator", "System User").await.unwrap();
        let sessions_after = count(
            &mut c,
            "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
            &[Value::from(UP_USER)],
        )
        .await;
        let same_hash = count(
            &mut c,
            "SELECT COUNT(*) FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? \
             AND `fieldname` = 'password' AND `password` = ?",
            &[Value::from(UP_USER), hash_before],
        )
        .await;
        let logs = count(
            &mut c,
            "SELECT COUNT(*) FROM `tabActivity Log` WHERE `user` = ?",
            &[Value::from(UP_USER)],
        )
        .await;
        match &res {
            Err(e) if e.exc == ExcType::NotImplementedError && e.message.contains(expect) => {}
            other => failures.push(format!("{config:?}: jawaban {other:?}, harap {expect}")),
        }
        if sessions_after != sessions as i64 {
            failures.push(format!(
                "{config:?}: sesi {sessions_after}, harap {sessions} (commit tengah sebelum D-4)"
            ));
        }
        if same_hash != 1 {
            failures.push(format!("{config:?}: sandi berganti sebelum D-4"));
        }
        if logs != 0 {
            failures.push(format!("{config:?}: Activity Log ter-commit ({logs})"));
        }
    }
    up_cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}

const ERRLOG: &str = "g4fixu-errlog-1";
const ERRLOG_COMMENT: &str = "g4fixu-errlog-c1";

async fn errlog_cleanup(c: &mut Ctx) {
    exec(
        c,
        "DELETE FROM `tabComment` WHERE `name` = ?",
        &[Value::from(ERRLOG_COMMENT)],
    )
    .await;
    exec(
        c,
        "DELETE FROM `tabError Log` WHERE `name` = ?",
        &[Value::from(ERRLOG)],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
}

/// K-M5-63 b: `getdoc` Error Log yang belum dilihat. `ErrorLog.onload` meng-commit `seen=1`; D-4 markdown Comment
/// (S-DESK-09, tabel markdown2) di `get_docinfo` kini diperiksa sebelum commit itu, jadi `seen` tetap 0 sesudah 501.
/// Kontrol tanpa Comment: `getdoc` lulus dan `seen=1` ter-commit seperti upstream. Kode lama: `seen=1` ter-commit
/// lalu 501.
#[tokio::test]
async fn g4fixu_getdoc_error_log_d4_sebelum_commit_seen() {
    let _serial = SERIAL.lock().await;
    let Some(mut c) = new_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    errlog_cleanup(&mut c).await;
    exec(
        &mut c,
        "INSERT INTO `tabError Log` (`name`, `creation`, `modified`, `owner`, `modified_by`, `method`, `error`, \
         `seen`) VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', 'g4fixu', 'g4fixu', 0)",
        &[Value::from(ERRLOG)],
    )
    .await;
    exec(
        &mut c,
        "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `modified_by`, `comment_type`, \
         `reference_doctype`, `reference_name`, `content`, `comment_email`, `comment_by`) VALUES (?, NOW(6), \
         NOW(6), 'Administrator', 'Administrator', 'Comment', 'Error Log', ?, ?, 'Administrator', 'Administrator')",
        &[
            Value::from(ERRLOG_COMMENT),
            Value::from(ERRLOG),
            Value::from("a | b\n--- | ---"),
        ],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
    let seen_sql = "SELECT `seen` FROM `tabError Log` WHERE `name` = ?";

    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let res = call(
        &mut ctx,
        "frappe.desk.form.load.getdoc",
        json!({ "doctype": "Error Log", "name": ERRLOG }),
    )
    .await;
    ctx.db.rollback_and_chain().await.unwrap();
    let seen_after_d4 = count(&mut c, seen_sql, &[Value::from(ERRLOG)]).await;

    exec(
        &mut c,
        "DELETE FROM `tabComment` WHERE `name` = ?",
        &[Value::from(ERRLOG_COMMENT)],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let control = call(
        &mut ctx,
        "frappe.desk.form.load.getdoc",
        json!({ "doctype": "Error Log", "name": ERRLOG }),
    )
    .await;
    ctx.db.rollback_and_chain().await.unwrap();
    let seen_after_control = count(&mut c, seen_sql, &[Value::from(ERRLOG)]).await;
    errlog_cleanup(&mut c).await;

    let err = res.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(err.message.contains("tabel"), "{}", err.message);
    assert_eq!(seen_after_d4, 0, "seen=1 ter-commit sebelum D-4");
    assert!(control.is_ok(), "{control:?}");
    assert_eq!(seen_after_control, 1, "onload tidak meng-commit seen=1");
}

/// K-M5-72 (G4A-2): `sign_up` Guest (`user.py:sign_up` 1321-1366). Fixture `disable_signup` 1 -> 417 ValidationError
/// "Sign Up is disabled" tanpa User baru; signup aktif (Website Settings diubah di transaksi uji, `singles::get`
/// membaca transaksi yang punya tulisan) -> D-4 S-HTTP-02, juga tanpa User baru. Kode lama: method tidak terdaftar.
#[tokio::test]
async fn g4fixu_sign_up_disable_signup() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let email = "g4fixu-signup@example.com";
    let form = json!({ "email": email, "full_name": "G4fixu Signup", "redirect_to": "" });
    let user_sql = "SELECT COUNT(*) FROM `tabUser` WHERE `name` = ? OR `email` = ?";
    let params = [Value::from(email), Value::from(email)];

    let err = call(
        &mut ctx,
        "frappe.core.doctype.user.user.sign_up",
        form.clone(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err:?}");
    assert_eq!(err.message, "Sign Up is disabled");
    assert_eq!(count(&mut ctx, user_sql, &params).await, 0);
    ctx.db.rollback_and_chain().await.unwrap();

    exec(
        &mut ctx,
        "UPDATE `tabSingles` SET `value` = '0' WHERE `doctype` = 'Website Settings' AND `field` = 'disable_signup'",
        &[],
    )
    .await;
    let err = call(&mut ctx, "frappe.core.doctype.user.user.sign_up", form)
        .await
        .unwrap_err();
    assert_eq!(count(&mut ctx, user_sql, &params).await, 0);
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(err.message.contains("sign_up"), "{}", err.message);
}
