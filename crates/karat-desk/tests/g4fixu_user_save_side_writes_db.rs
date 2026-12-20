//! K-M5-84 (G4-fix-u gelombang 5b; review G4 bagian 6 VP-1, VP-2, VP-SK-1; ADR 0003 "Perluasan K-M5-70"): tulisan
//! sampingan simpan User (Notification Settings `toggle_notifications`, DocShare `share_with_self` beserta Comment
//! "Shared", File `attach_files_to_document` atas `user_image`, dan Version `save_version`) dengan pagar S-DOC-08
//! berbasis konfigurasi diperiksa sebelum titik commit pertama jalur simpan User:
//!
//! 1. `User.validate` -> `check_enable_disable` -> `logout_user` (`frappe/core/doctype/user/user.py` 395-405 ->
//!    `frappe/sessions.py:delete_session`, commit `chain=True`);
//! 2. `User.on_update` -> `set_new_password` -> `_update_password` (407-412 -> `clear_sessions`) bersama field ber-track
//!    (`bio`);
//! 3. `User.on_update` dengan `user_type` berubah -> `clear_sessions(force=True)` (341-380);
//! 4. endpoint `update_password` (1130-1182) -> `_update_password` lalu `reset_user_data` -> `user_doc.save()`, jalur
//!    `old_password` dan `key` (termasuk pemakaian ulang kunci sesudah 501).
//!
//! Sapuan jalur simpan User umum menambah File dari Text Editor ber-gambar data URL (`run_validate` sesudah titik 1)
//! dan `savedocs` -> `get_docinfo` (D-4 S-DESK-09/S-DOC-10 sesudah simpan).
//!
//! Setiap kasus: 501 S-DOC-08 dan, sesudah rollback, `__Auth`, `tabSessions`, Activity Log, baris User (`modified`,
//! `user_type`, `bio`, `enabled`, `reset_password_key`), `tabHas Role`, Notification Settings, Version, dan File tidak
//! berubah. Kontrol tanpa konfigurasi berhasil seperti OE (`write/user/save_side_writes_guard_s_doc_08`). Baris
//! konfigurasi di-commit (pagar dibaca lewat koneksi lepas) dan dibuang; uji berjalan berurutan (A9, K-M5-9). Tanpa
//! `KARAT_TEST_SITES` uji dilewati.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_user_save_side_writes_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const SW_USER: &str = "g4fixu-sw@example.com";
const OLD_PW: &str = "Karat#Lama-Sandi-9";
const NEW_PW: &str = "Karat#Baru-Sandi-27";
const KEY: &str = "g4fixuswkey0123456789abcdef";
const CFG: &str = "g4fixu-sw-cfg";
const IMAGE: &str = "/files/g4fixu-sw-avatar.png";
/// Text Editor `email_signature` dengan gambar data URL (`_extract_images_from_text_editor` di `run_validate`).
const SIGNATURE: &str = r#"<p><img src="data:image/png;base64,iVBORw0KGgo="></p>"#;
const SESSIONS: i64 = 2;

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

/// Komposisi `karat serve`: jembatan `AuthEvents` (Activity Log) dan `frappe.local.login_manager` (syarat
/// `logout_user` di `check_enable_disable`).
fn install_request_parts(ctx: &mut Ctx) {
    let mut reg = Registry::new();
    reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
    karat_http::bridge::install(&reg, ctx);
    ctx.ext.insert(karat_auth::login::LoginManager::default());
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

fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Konfigurasi pagar S-DOC-08 yang diuji (semua sumber `GUARD_SQL` dibaca satu query per DocType).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Config {
    /// Notification atas DocShare (`share_with_self` -> `add_docshare` -> DocShare.save).
    NotificationDocShare,
    /// Notification atas Notification Settings (`toggle_notifications` -> Notification Settings.save).
    NotificationSettings,
    /// Notification atas Version (`save_version`, User `track_changes`).
    NotificationVersion,
    /// Sumber `GUARD_SQL` lain: Webhook atas DocShare.
    WebhookDocShare,
    /// Sumber `GUARD_SQL` lain: Server Script DocType Event atas Version.
    ServerScriptVersion,
    /// Notification atas File (`attach_files_to_document` atas `user_image`).
    NotificationFile,
}

impl Config {
    fn expect(self) -> &'static str {
        match self {
            Config::NotificationDocShare => "simpan DocShare dengan Notification aktif",
            Config::NotificationSettings => {
                "simpan Notification Settings dengan Notification aktif"
            }
            Config::NotificationVersion => "simpan Version dengan Notification aktif",
            Config::WebhookDocShare => "simpan DocShare dengan Webhook aktif",
            Config::ServerScriptVersion => "simpan Version dengan Server Script aktif",
            Config::NotificationFile => "simpan File dengan Notification aktif",
        }
    }
}

async fn clear_config(c: &mut Ctx) {
    for sql in [
        "DELETE FROM `tabNotification` WHERE `name` = ?",
        "DELETE FROM `tabWebhook` WHERE `name` = ?",
        "DELETE FROM `tabServer Script` WHERE `name` = ?",
    ] {
        exec(c, sql, &[Value::from(CFG)]).await;
    }
}

async fn set_config(config: Option<Config>) {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    clear_config(&mut c).await;
    let notification = |dt: &'static str| (dt, "Save");
    let row = match config {
        None => None,
        Some(Config::NotificationDocShare) => Some(notification("DocShare")),
        Some(Config::NotificationSettings) => Some(notification("Notification Settings")),
        Some(Config::NotificationVersion) => Some(("Version", "New")),
        Some(Config::NotificationFile) => Some(("File", "New")),
        Some(Config::WebhookDocShare) => {
            exec(
                &mut c,
                "INSERT INTO `tabWebhook` (`name`, `enabled`, `webhook_doctype`, `webhook_docevent`, `request_url`) \
                 VALUES (?, 1, 'DocShare', 'on_update', 'http://127.0.0.1:9/g4fixu')",
                &[Value::from(CFG)],
            )
            .await;
            None
        }
        Some(Config::ServerScriptVersion) => {
            exec(
                &mut c,
                "INSERT INTO `tabServer Script` (`name`, `script_type`, `reference_doctype`, `doctype_event`, \
                 `disabled`, `script`) VALUES (?, 'DocType Event', 'Version', 'Before Insert', 0, 'pass')",
                &[Value::from(CFG)],
            )
            .await;
            None
        }
    };
    if let Some((doctype, event)) = row {
        exec(
            &mut c,
            "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, `subject`) \
             VALUES (?, 1, 'System Notification', ?, ?, 'g4fixu-sw')",
            &[Value::from(CFG), Value::from(event), Value::from(doctype)],
        )
        .await;
    }
    c.db.commit_and_chain().await.unwrap();
}

async fn cleanup() {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        "DELETE FROM `tabUser Social Login` WHERE `parent` = ?",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `tabComment` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabSessions` WHERE `user` = ?",
        "DELETE FROM `tabActivity Log` WHERE `user` = ?",
        "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
        "DELETE FROM `tabPermission Log` WHERE `for_doctype` = 'User' AND `for_document` = ?",
        "DELETE FROM `tabFile` WHERE `attached_to_doctype` = 'User' AND `attached_to_name` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        exec(&mut c, sql, &[Value::from(SW_USER)]).await;
    }
    clear_config(&mut c).await;
    c.db.commit_and_chain().await.unwrap();
}

/// Titik commit yang diuji.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Point {
    /// `frappe.client.set_value` User `enabled=0` (titik 1).
    Disable,
    /// `frappe.client.set_value` User `{new_password, bio}` (titik 2, koreksi skeptis VP-2 butir 4).
    NewPasswordBio,
    /// `frappe.client.set_value` User Website User `roles` -> System User (titik 3, VP-SK-1).
    UserTypeRoles,
    /// `frappe.client.set_value` User `{enabled: 0, user_image}` (titik 1, File `attach_files_to_document`).
    DisableUserImage,
    /// `frappe.client.set_value` User `{enabled: 0, email_signature}` berisi gambar data URL (titik 1, File
    /// `_extract_images_from_text_editor` di `run_validate`; sapuan jalur simpan User umum).
    DisableSignatureImage,
    /// Endpoint `update_password` dengan `old_password` (user sesi, VP-1 butir 1).
    EndpointOldPassword,
    /// Endpoint `update_password` dengan `key` (Guest, VP-1 butir 3).
    EndpointKey,
}

impl Point {
    /// `cint(User.enabled)` sesudah simpan: Notification Settings diatur berlawanan supaya `toggle_notifications`
    /// menyimpan.
    fn final_enabled(self) -> i64 {
        match self {
            Point::Disable | Point::DisableUserImage | Point::DisableSignatureImage => 0,
            _ => 1,
        }
    }

    fn with_role(self) -> bool {
        self != Point::UserTypeRoles
    }
}

/// User uji (role KT User kecuali titik 3), sandi `OLD_PW`, `reset_password_key` = sha256(`KEY`) yang belum
/// kedaluwarsa, dan `SESSIONS` baris `tabSessions`. Notification Settings `enabled` berlawanan dengan nilai akhir
/// hanya untuk konfigurasi Notification Settings (supaya `toggle_notifications` menyimpan); selain itu sama dengan nilai
/// User sebelum simpan, jadi Version Notification Settings tidak ikut tertulis di `validate` dan menutupi titik commit
/// yang diuji.
async fn setup(point: Point, config: Option<Config>) {
    cleanup().await;
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let mut doc = json!({"doctype": "User", "email": SW_USER, "first_name": "G4fixu SW",
        "send_welcome_email": 0, "new_password": OLD_PW});
    if point.with_role() {
        doc["roles"] = json!([{"role": "KT User"}]);
    }
    let Json::Object(doc) = doc else {
        unreachable!()
    };
    let mut st = karat_doc::DocState::from_dict(&mut ctx, doc).await.unwrap();
    karat_doc::lifecycle::insert(&mut ctx, &mut st)
        .await
        .unwrap();
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `reset_password_key` = ?, `last_reset_password_key_generated_on` = '2099-01-01 00:00:00', \
         `logout_all_sessions` = 1 WHERE `name` = ?",
        &[Value::from(sha256_hex(KEY).as_str()), Value::from(SW_USER)],
    )
    .await;
    exec(
        &mut ctx,
        "UPDATE `tabNotification Settings` SET `enabled` = ? WHERE `name` = ?",
        &[
            Value::Int(if config == Some(Config::NotificationSettings) {
                1 - point.final_enabled()
            } else {
                1
            }),
            Value::from(SW_USER),
        ],
    )
    .await;
    for i in 0..SESSIONS {
        exec(
            &mut ctx,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', NOW(6), 'Active')",
            &[Value::from(SW_USER), Value::from(format!("g4fixuswsid{i}"))],
        )
        .await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// Keadaan yang tidak boleh berubah oleh request yang dijawab 501 (dibaca dari koneksi baru, jadi hanya yang
/// ter-commit).
async fn snapshot() -> Vec<(&'static str, String)> {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    let queries: [(&'static str, &str); 10] = [
        (
            "__Auth",
            "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        ),
        (
            "tabSessions",
            "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
        ),
        (
            "Activity Log",
            "SELECT COUNT(*) FROM `tabActivity Log` WHERE `user` = ?",
        ),
        (
            "tabUser",
            "SELECT CONCAT_WS('|', `modified`, `user_type`, IFNULL(`bio`, ''), `enabled`, \
             IFNULL(`reset_password_key`, ''), IFNULL(`user_image`, '')) FROM `tabUser` WHERE `name` = ?",
        ),
        (
            "tabHas Role",
            "SELECT COUNT(*) FROM `tabHas Role` WHERE `parent` = ?",
        ),
        (
            "Notification Settings",
            "SELECT CONCAT_WS('|', `enabled`, `modified`) FROM `tabNotification Settings` WHERE `name` = ?",
        ),
        (
            "Version",
            "SELECT COUNT(*) FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
        ),
        (
            "DocShare",
            "SELECT CONCAT_WS('|', COUNT(*), MAX(`modified`)) FROM `tabDocShare` WHERE `share_doctype` = 'User' \
             AND `share_name` = ?",
        ),
        (
            "Comment",
            "SELECT COUNT(*) FROM `tabComment` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        ),
        (
            "File",
            "SELECT COUNT(*) FROM `tabFile` WHERE `attached_to_doctype` = 'User' AND `attached_to_name` = ?",
        ),
    ];
    let mut out = Vec::new();
    for (label, sql) in queries {
        let rows = karat_db::sql(&mut c.db, sql, &[Value::from(SW_USER)])
            .await
            .unwrap();
        let v = rows
            .first()
            .and_then(|r| r.values().next().cloned())
            .map(|v| format!("{v:?}"))
            .unwrap_or_else(|| "-".into());
        out.push((label, v));
    }
    out
}

/// Jalankan titik `point` seperti request HTTP (rollback sesudahnya, seperti pipeline untuk jawaban galat).
async fn run(point: Point) -> Result<Option<Json>, FrappeError> {
    let (user, user_type) = match point {
        Point::EndpointOldPassword => (SW_USER, "System User"),
        Point::EndpointKey => ("Guest", "Website User"),
        _ => ("Administrator", "System User"),
    };
    let mut ctx = new_ctx(user, user_type).await.unwrap();
    install_request_parts(&mut ctx);
    let set_value = |fields: Json| json!({"doctype": "User", "name": SW_USER, "fieldname": fields});
    let (method, form) = match point {
        Point::Disable => ("frappe.client.set_value", set_value(json!({"enabled": 0}))),
        Point::NewPasswordBio => (
            "frappe.client.set_value",
            set_value(json!({"new_password": NEW_PW, "bio": "g4fixu bio"})),
        ),
        Point::UserTypeRoles => (
            "frappe.client.set_value",
            set_value(json!({"roles": [{"role": "KT User"}]})),
        ),
        Point::DisableUserImage => (
            "frappe.client.set_value",
            set_value(json!({"enabled": 0, "user_image": IMAGE})),
        ),
        Point::DisableSignatureImage => (
            "frappe.client.set_value",
            set_value(json!({"enabled": 0, "email_signature": SIGNATURE})),
        ),
        Point::EndpointOldPassword => (
            "frappe.core.doctype.user.user.update_password",
            json!({"new_password": NEW_PW, "old_password": OLD_PW, "logout_all_sessions": 0}),
        ),
        Point::EndpointKey => (
            "frappe.core.doctype.user.user.update_password",
            json!({"new_password": NEW_PW, "key": KEY}),
        ),
    };
    let res = call(&mut ctx, method, form).await;
    if res.is_err() {
        ctx.db.rollback_and_chain().await.unwrap();
    } else {
        ctx.db.commit_and_chain().await.unwrap();
    }
    res
}

/// Konfigurasi yang memicu tulisan sampingan di titik itu.
fn configs_for(point: Point) -> Vec<Config> {
    let mut out = vec![
        Config::NotificationDocShare,
        Config::NotificationSettings,
        Config::NotificationVersion,
        Config::WebhookDocShare,
        Config::ServerScriptVersion,
    ];
    if matches!(
        point,
        Point::DisableUserImage | Point::DisableSignatureImage
    ) {
        out = vec![Config::NotificationFile];
    }
    out
}

const POINTS: [Point; 7] = [
    Point::Disable,
    Point::NewPasswordBio,
    Point::UserTypeRoles,
    Point::DisableUserImage,
    Point::DisableSignatureImage,
    Point::EndpointOldPassword,
    Point::EndpointKey,
];

/// VP-1, VP-2, VP-SK-1 (K-M5-84): setiap titik commit x setiap konfigurasi -> 501 S-DOC-08 tanpa perubahan yang
/// ter-commit. Jalur `key`: pemakaian ulang kunci sesudah 501 juga 501 tanpa perubahan. Kode lama: sesi terhapus,
/// sandi berganti, Activity Log `logout_feed`, dan baris User/Has Role ter-commit sebelum D-4.
#[tokio::test]
async fn g4fixu_simpan_user_tulisan_sampingan_sebelum_commit() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    }
    let mut failures = Vec::new();
    for point in POINTS {
        for config in configs_for(point) {
            setup(point, Some(config)).await;
            set_config(Some(config)).await;
            let before = snapshot().await;
            let attempts = if point == Point::EndpointKey { 2 } else { 1 };
            for attempt in 1..=attempts {
                let res = run(point).await;
                match &res {
                    Err(e)
                        if e.exc == ExcType::NotImplementedError
                            && e.message.contains(config.expect()) => {}
                    other => failures.push(format!(
                        "{point:?} {config:?} percobaan {attempt}: jawaban {other:?}, harap {}",
                        config.expect()
                    )),
                }
                let after = snapshot().await;
                for ((label, b), (_, a)) in before.iter().zip(&after) {
                    if a != b {
                        failures.push(format!(
                            "{point:?} {config:?} percobaan {attempt}: {label} berubah sesudah 501 ({b} -> {a})"
                        ));
                    }
                }
            }
            set_config(None).await;
        }
    }
    cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Kontrol tanpa konfigurasi: setiap titik berhasil seperti OE (`write/user/save_side_writes_guard_s_doc_08`) dan
/// commit tengahnya tetap terjadi (upstream ditiru: sesi terhapus, sandi berganti, `user_type` berganti).
#[tokio::test]
async fn g4fixu_simpan_user_tanpa_konfigurasi_tetap_berhasil() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    }
    let mut failures = Vec::new();
    // `DisableSignatureImage` tanpa konfigurasi menulis berkas gambar ke direktori site; titik 1 sudah dicakup
    // `Disable`.
    for point in POINTS
        .into_iter()
        .filter(|p| *p != Point::DisableSignatureImage)
    {
        setup(point, None).await;
        set_config(None).await;
        let before = snapshot().await;
        let res = run(point).await;
        let after = snapshot().await;
        if let Err(e) = &res {
            failures.push(format!("{point:?}: {e:?}"));
            continue;
        }
        let get = |snap: &[(&'static str, String)], label: &str| {
            snap.iter()
                .find(|(l, _)| *l == label)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let changed = |label: &str| get(&before, label) != get(&after, label);
        let ok = match point {
            Point::Disable | Point::DisableUserImage | Point::DisableSignatureImage => {
                get(&after, "tabSessions") == format!("{:?}", Value::Int(0)) && changed("tabUser")
            }
            Point::NewPasswordBio => changed("__Auth") && changed("tabUser"),
            Point::UserTypeRoles => changed("tabHas Role") && changed("tabUser"),
            Point::EndpointOldPassword | Point::EndpointKey => changed("__Auth"),
        };
        if !ok {
            failures.push(format!(
                "{point:?}: efek tidak terjadi {before:?} -> {after:?}"
            ));
        }
    }
    cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Comment tipe `Comment` atas user uji, isinya dibaca `get_docinfo` lewat `frappe.utils.markdown` sesudah simpan.
async fn set_comment(content: Option<&str>) {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    exec(
        &mut c,
        "DELETE FROM `tabComment` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        &[Value::from(SW_USER)],
    )
    .await;
    if let Some(content) = content {
        exec(
            &mut c,
            "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `modified_by`, `comment_type`, \
             `reference_doctype`, `reference_name`, `content`, `comment_email`, `comment_by`) \
             VALUES ('g4fixu-sw-cmt', NOW(6), NOW(6), 'Administrator', 'Administrator', 'Comment', 'User', ?, ?, \
             'Administrator', 'Administrator')",
            &[Value::from(SW_USER), Value::from(content)],
        )
        .await;
    }
    c.db.commit_and_chain().await.unwrap();
}

/// `frappe.desk.form.save.savedocs` User `enabled=0` oleh Administrator (dokumen dimuat lalu dikirim balik seperti
/// form Desk), rollback bila galat.
async fn savedocs_disable() -> Result<Option<Json>, FrappeError> {
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    install_request_parts(&mut ctx);
    let loaded = karat_doc::get_doc(&mut ctx, "User", SW_USER, false)
        .await
        .unwrap()
        .unwrap();
    let mut doc = karat_doc::as_dict(
        &loaded.doc,
        &loaded.metas,
        karat_doc::AsDict { no_nulls: true },
    )
    .unwrap();
    doc.insert("enabled".into(), json!(0));
    ctx.db.rollback_and_chain().await.unwrap();
    let form = json!({"doc": Json::Object(doc).to_string(), "action": "Save"});
    let res = call(&mut ctx, "frappe.desk.form.save.savedocs", form).await;
    if res.is_err() {
        ctx.db.rollback_and_chain().await.unwrap();
    } else {
        ctx.db.commit_and_chain().await.unwrap();
    }
    res
}

/// Sapuan jalur simpan User umum (K-M5-84): `savedocs` memanggil `send_updated_docs` -> `get_docinfo` SESUDAH simpan,
/// jadi D-4 S-DESK-09 (Comment markdown di luar subset, di sini tabel) jatuh sesudah commit `logout_user` titik 1.
/// Kode lama: 501 tetapi sesi sudah terhapus dan Activity Log `logout_feed` ter-commit. Kontrol dengan komentar teks
/// polos: simpan berhasil dan sesi terhapus seperti upstream.
#[tokio::test]
async fn g4fixu_savedocs_user_docinfo_d4_sebelum_commit() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    }
    let mut failures = Vec::new();
    setup(Point::Disable, None).await;
    set_config(None).await;
    set_comment(Some("a | b\n--- | ---\n1 | 2")).await;
    let before = snapshot().await;
    match savedocs_disable().await {
        Err(e) if e.exc == ExcType::NotImplementedError && e.message.contains("(tabel)") => {}
        other => failures.push(format!(
            "tabel: jawaban {other:?}, harap 501 S-DESK-09 (tabel)"
        )),
    }
    let after = snapshot().await;
    for ((label, b), (_, a)) in before.iter().zip(&after) {
        if a != b {
            failures.push(format!("tabel: {label} berubah sesudah 501 ({b} -> {a})"));
        }
    }
    set_comment(Some("teks biasa [1]")).await;
    match savedocs_disable().await {
        Ok(_) => {
            let after = snapshot().await;
            let sessions = after
                .iter()
                .find(|(l, _)| *l == "tabSessions")
                .map(|(_, v)| v.clone());
            if sessions != Some(format!("{:?}", Value::Int(0))) {
                failures.push(format!("kontrol: sesi tidak terhapus {after:?}"));
            }
        }
        Err(e) => failures.push(format!("kontrol: {e:?}")),
    }
    cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}
