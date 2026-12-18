//! Uji DB controller User (M5 S17, syarat selesai plan 3.2 S17): username retry, nonaktifkan User bersesi (J1), eskalasi
//! role lewat simpan diri sendiri ditolak (J20), dan `active_sessions` User lain kosong (J21). Jalan hanya dengan
//! `KARAT_TEST_SITES` (DB pribadi). Cache Redis bersama hanya dibuang, tidak pernah ditulis (aturan A9, K-M5-9).
//! Uji yang memanggil `delete_session` (commit di tengah, seperti upstream) memakai User buangan yang dibersihkan
//! sebelum dan sesudah uji.

use super::*;
use crate::lifecycle;
use karat_auth::login::LoginManager;
use karat_core::ExcType;
use serde_json::json;

/// Uji di modul ini saling mengunci `tabUser` (indeks unik `username`, gap lock insert), jadi dijalankan berurutan.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Ctx atas DB pribadi (`KARAT_TEST_SITES`) sebagai `user`; None = dilewati.
async fn db_ctx(user: &str, user_type: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.ok()?;
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .ok()?;
    let mut ctx = Ctx::new(
        site,
        karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
        std::sync::Arc::new(karat_core::SystemClock),
        ss,
    );
    ctx.set_user(user, Some(user_type.into()));
    // `on_update` meng-enqueue `create_contact` sesudah commit; antrean uji Inline tanpa handler cukup karena uji
    // yang meng-commit memeriksa DB sebelum commit atau membersihkan Contact-nya.
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    Some(ctx)
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next())
        .map(|v| karat_core::meta::value_cint(Some(v)))
        .unwrap_or_default()
}

async fn value(ctx: &mut Ctx, sql: &str, params: &[Value]) -> Value {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next().cloned())
        .unwrap_or(Value::Null)
}

fn obj(v: Json) -> serde_json::Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => serde_json::Map::new(),
    }
}

/// Hapus jejak User buangan lewat SQL (hapus User sendiri D-4, baris registri S-DOC-21).
async fn purge_user(ctx: &mut Ctx, name: &str) {
    let p = [Value::from(name)];
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'User'",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabSessions` WHERE `user` = ?",
        "DELETE FROM `tabActivity Log` WHERE `user` = ?",
        "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        karat_db::execute(&mut ctx.db, sql, &p).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// Insert minimal: nama dari email (strip, lower), username dari `scrub(first_name)`, `full_name`, User tanpa role ->
/// Website User, DocShare ke diri sendiri (read/write/share), Notification Settings, `active_sessions` terhitung
/// kosong (User lain), dan tanpa akun email keluar `send_welcome_email` berakhir di alert + Error Log "Unable to send
/// new password notification" (`send_password_notification`). Transaksi di-rollback.
#[tokio::test]
async fn insert_minimal_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    // `tabError Log` MyISAM (M5-D5 b): baris Error Log tidak ikut rollback, jadi dibersihkan sebelum dan sesudah.
    let error_logs =
        "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'User' AND `reference_name` = ?";
    let p = [Value::from("s17-insert-min@example.com")];
    karat_db::execute(&mut ctx.db, error_logs, &p)
        .await
        .unwrap();
    let doc = json!({"doctype": "User", "email": "  S17-Insert-Min@Example.com ",
        "first_name": "S17 Insert"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let name = "s17-insert-min@example.com";
    assert_eq!(doc_name(&st), name);
    assert_eq!(doc_str(&st, "email").as_deref(), Some(name));
    assert_eq!(doc_str(&st, "full_name").as_deref(), Some("S17 Insert"));
    assert_eq!(doc_str(&st, "user_type").as_deref(), Some("Website User"));
    let username = doc_str(&st, "username").unwrap_or_default();
    assert!(username.starts_with("s17_insert"), "{username}");
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ? \
             AND `user` = `share_name` AND `read` = 1 AND `write` = 1 AND `share` = 1",
            &p
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabNotification Settings` WHERE `name` = ?",
            &p
        )
        .await,
        1
    );
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `username` FROM `tabUser` WHERE `name` = ?",
            &p
        )
        .await,
        Value::from(username.as_str())
    );
    assert_eq!(
        st.doc.children.get("active_sessions").map(Vec::len),
        Some(0)
    );
    let welcome = karat_core::meta::value_cint(st.doc.get("send_welcome_email"));
    if welcome == 1
        && !update::outgoing_email_account_exists(&mut ctx)
            .await
            .unwrap()
    {
        assert_eq!(
            count(
                &mut ctx,
                "SELECT COUNT(*) FROM `tabError Log` WHERE `reference_doctype` = 'User' \
                 AND `reference_name` = ? AND `method` = 'Unable to send new password notification'",
                &p
            )
            .await,
            1
        );
        // `reset_password` menulis kunci reset (hash sha256) sebelum email gagal.
        let key = value(
            &mut ctx,
            "SELECT `reset_password_key` FROM `tabUser` WHERE `name` = ?",
            &p,
        )
        .await;
        assert_eq!(crate::pyval::cstr(&key).len(), 64);
    }
    ctx.db.rollback_and_chain().await.unwrap();
    karat_db::execute(&mut ctx.db, error_logs, &p)
        .await
        .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

/// `User.db_insert` (892-910): username dari `first_name` yang bertabrakan saat `INSERT` (balapan dengan insert lain
/// sesudah `validate_username`) dinaikkan ke `base-1` lewat savepoint `user_username`; tanpa flag
/// `username_from_first_name` `UniqueValidationError` diteruskan. Transaksi di-rollback.
#[tokio::test]
async fn username_retry_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabUser` (`name`, `email`, `first_name`, `username`, `creation`, `modified`, \
         `owner`, `modified_by`) VALUES ('s17-race-a@example.com', 's17-race-a@example.com', 'Race', \
         's17race', NOW(6), NOW(6), 'Administrator', 'Administrator')",
        &[],
    )
    .await
    .unwrap();
    let build = |name: &str| {
        json!({"doctype": "User", "name": name, "email": name, "first_name": "Race",
            "username": "s17race", "creation": "2026-12-15 00:00:00",
            "modified": "2026-12-15 00:00:00", "owner": "Administrator",
            "modified_by": "Administrator", "docstatus": 0, "idx": 0})
    };
    // Tanpa flag: galat unik diteruskan.
    let mut plain = DocState::from_dict(&mut ctx, obj(build("s17-race-b@example.com")))
        .await
        .unwrap();
    ctx.db.savepoint("s17_plain").await.unwrap();
    let err = UserController
        .db_insert(&mut ctx, &mut plain, false)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::UniqueValidationError, "{err:?}");
    assert!(
        integrity_part_mentions_username(&err.message),
        "{}",
        err.message
    );
    ctx.db.rollback_to("s17_plain").await.unwrap();
    // Dengan flag: percobaan kedua `s17race-1`.
    let mut st = DocState::from_dict(&mut ctx, obj(build("s17-race-c@example.com")))
        .await
        .unwrap();
    st.doc.set(USERNAME_FROM_FIRST_NAME_KEY, Value::Int(1));
    let before = ctx.message_log.len();
    UserController
        .db_insert(&mut ctx, &mut st, false)
        .await
        .unwrap();
    assert_eq!(doc_str(&st, "username").as_deref(), Some("s17race-1"));
    assert_eq!(ctx.message_log.len(), before);
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `username` FROM `tabUser` WHERE `name` = 's17-race-c@example.com'",
            &[]
        )
        .await,
        Value::from("s17race-1")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// J1 (`check_enable_disable`): menonaktifkan User lain saat ada login manager memanggil `logout(user=...)` ->
/// `clear_sessions(user)` (`force=False`, tetapi offset `simultaneous_sessions` hanya untuk user sesi sendiri
/// (`sessions.py:get_sessions_to_clear` 78-81), jadi semua sesi User lain dihapus dan di-commit oleh `delete_session` di
/// tengah simpan), lalu `toggle_notifications` mematikan Notification Settings. Tanpa login manager (job) sesi tidak disentuh. User buangan dibersihkan sebelum dan sesudah uji.
#[tokio::test]
async fn disable_user_with_sessions_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "s17-disable-db@example.com";
    purge_user(&mut ctx, name).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "S17 Disable",
        "send_welcome_email": 0, "simultaneous_sessions": 1});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    for (i, sid) in ["s17sid1", "s17sid2", "s17sid3"].iter().enumerate() {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', DATE_SUB(NOW(6), INTERVAL ? MINUTE), 'Active')",
            &[Value::from(name), Value::from(*sid), Value::Int(i as i64)],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    let p = [Value::from(name)];
    let sessions = "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?";

    // Tanpa login manager: sesi tetap.
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc.set("enabled", Value::Int(0));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(count(&mut ctx, sessions, &p).await, 3);
    ctx.db.rollback_and_chain().await.unwrap();

    // Dengan login manager: `clear_sessions` menghapus semua sesi dan sudah di-commit sebelum simpan selesai.
    ctx.ext.insert(LoginManager {
        user: Some("Administrator".into()),
        ..LoginManager::default()
    });
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc.set("enabled", Value::Int(0));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `enabled` FROM `tabNotification Settings` WHERE `name` = ?",
            &p
        )
        .await,
        Value::Int(0)
    );
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(count(&mut ctx, sessions, &p).await, 0);
    // Simpan di-rollback: User tetap aktif.
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `enabled` FROM `tabUser` WHERE `name` = ?",
            &p
        )
        .await,
        Value::Int(1)
    );
    purge_user(&mut ctx, name).await;
}

/// J20: User tanpa akses permlevel 1 (`user_limited`, KT User) menyimpan dokumen User-nya sendiri (hak tulis lewat
/// DocShare `share_with_self`) dengan role System Manager ditambahkan: tabel `roles` (permlevel 1) dikembalikan ke
/// nilai sebelum simpan (`reset_values_if_no_permlevel_access`), jadi tidak ada eskalasi. Transaksi di-rollback.
#[tokio::test]
async fn self_save_role_escalation_ditolak_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("user_limited@example.com", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "user_limited@example.com";
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let roles_before: Vec<String> = st
        .doc
        .children
        .get("roles")
        .map(|rows| rows.iter().filter_map(|r| row_str(r, "role")).collect())
        .unwrap_or_default();
    validate::append_roles(&mut st, &["System Manager".to_owned()]).unwrap();
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    let p = [Value::from(name)];
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'User' \
             AND `role` = 'System Manager'",
            &p
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'User'",
            &p
        )
        .await,
        i64::try_from(roles_before.len()).unwrap()
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// J21: dokumen User lain yang disimpan dari dict (tanpa `get_doc`) tetap membawa `active_sessions` kosong walau User
/// itu punya sesi (`cached_property` hanya untuk `frappe.session.user`). Transaksi di-rollback.
#[tokio::test]
async fn active_sessions_user_lain_kosong_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "s17-j21@example.com";
    let doc = json!({"doctype": "User", "email": name, "first_name": "S17 J21",
        "send_welcome_email": 0});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
         VALUES (?, 's17j21sid', '{}', NOW(6), 'Active')",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    // Klien mengirim dokumen utuh (`frappe.client.save`); baris virtual klien diabaikan saat simpan.
    let mut sent = crate::serialize::as_dict(&st.doc, &st.metas, Default::default()).unwrap();
    sent.insert("first_name".into(), json!("S17 J21b"));
    let mut again = DocState::from_dict(&mut ctx, sent).await.unwrap();
    lifecycle::save(&mut ctx, &mut again).await.unwrap();
    assert_eq!(
        again.doc.children.get("active_sessions").map(Vec::len),
        Some(0)
    );
    let d = crate::serialize::as_dict(&again.doc, &again.metas, Default::default()).unwrap();
    assert_eq!(d.get("active_sessions"), Some(&json!([])));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Job `create_contact` (`user.py` 1626-1689): Contact baru bernama `get_full_name` dengan email primer, telepon
/// (`is_primary_phone`) dan ponsel (`is_primary_mobile_no`), `user` tertaut, `full_name`/`email_id`/`phone`/`mobile_no`
/// dari `validate`; panggilan kedua memakai Contact yang sama (`get_contact_name`) tanpa baris ganda. Transaksi
/// di-rollback.
#[tokio::test]
async fn create_contact_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "s17-contact-db@example.com";
    let doc = json!({"doctype": "User", "email": name, "first_name": "S17",
        "last_name": "Kontak Db", "phone": "+62 811 1000", "mobile_no": "0812 2000",
        "send_welcome_email": 0});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let mut user = serde_json::Map::new();
    for f in update::CONTACT_FIELDS {
        user.insert(
            f.into(),
            st.doc.get(f).cloned().unwrap_or(Value::Null).to_json(),
        );
    }
    crate::contact::create_contact(&mut ctx, &user, false, true)
        .await
        .unwrap();
    let contact = crate::contact::get_contact_name(&mut ctx, &Value::from(name))
        .await
        .unwrap()
        .unwrap();
    assert!(contact.starts_with("S17 Kontak Db"), "{contact}");
    let p = [Value::from(contact.as_str())];
    let row = karat_db::sql(
        &mut ctx.db,
        "SELECT `user`, `full_name`, `email_id`, `phone`, `mobile_no` FROM `tabContact` WHERE `name` = ?",
        &p,
    )
    .await
    .unwrap();
    let row = row.first().unwrap();
    assert_eq!(row.get("user"), Some(&Value::from(name)));
    assert_eq!(row.get("full_name"), Some(&Value::from("S17 Kontak Db")));
    assert_eq!(row.get("email_id"), Some(&Value::from(name)));
    assert_eq!(row.get("phone"), Some(&Value::from("+62 811 1000")));
    assert_eq!(row.get("mobile_no"), Some(&Value::from("0812 2000")));
    let phones = "SELECT COUNT(*) FROM `tabContact Phone` WHERE `parent` = ?";
    assert_eq!(count(&mut ctx, phones, &p).await, 2);
    crate::contact::create_contact(&mut ctx, &user, false, true)
        .await
        .unwrap();
    assert_eq!(count(&mut ctx, phones, &p).await, 2);
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabContact Email` WHERE `parent` = ?",
            &p
        )
        .await,
        1
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Muat dokumen untuk disimpan ulang.
async fn load_st(ctx: &mut Ctx, doctype: &str, name: &str) -> DocState {
    let loaded = crate::load::get_doc(ctx, doctype, name, false)
        .await
        .unwrap()
        .unwrap();
    DocState::from_loaded(loaded.doc, loaded.metas)
}

/// Insert Role lalu User tanpa email sambutan yang memegang role itu.
async fn role_and_user(ctx: &mut Ctx, role: &str, desk_access: i64, email: &str) {
    let doc = json!({"doctype": "Role", "role_name": role, "desk_access": desk_access});
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
    let doc = json!({"doctype": "User", "email": email, "first_name": "S17 Role",
        "send_welcome_email": 0, "roles": [{"role": role}]});
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
}

/// Role (`role.py`): `disable_role` membuang Has Role role itu (semua `parenttype`), role standar tidak bisa
/// dinonaktifkan, dan Has Role yang di-insert sendiri dengan pasangan `(parent, role)` yang sudah ada ditolak
/// (`has_role.py:before_insert`). Transaksi di-rollback.
#[tokio::test]
async fn role_disable_dan_has_role_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let role = "S17 Role Disable";
    role_and_user(&mut ctx, role, 1, "s17-role-dis@example.com").await;
    let p = [Value::from(role)];
    let has_role = "SELECT COUNT(*) FROM `tabHas Role` WHERE `role` = ?";
    assert_eq!(count(&mut ctx, has_role, &p).await, 1);
    let user_type = "SELECT `user_type` FROM `tabUser` WHERE `name` = 's17-role-dis@example.com'";
    assert_eq!(
        value(&mut ctx, user_type, &[]).await,
        Value::from("System User")
    );

    let mut st = load_st(&mut ctx, "Role", role).await;
    st.doc.set("disabled", Value::Int(1));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(count(&mut ctx, has_role, &p).await, 0);

    let mut sm = load_st(&mut ctx, "Role", "System Manager").await;
    sm.doc.set("disabled", Value::Int(1));
    let err = lifecycle::save(&mut ctx, &mut sm).await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert_eq!(err.message, "Standard roles cannot be disabled");

    let doc = json!({"doctype": "Has Role", "parent": "Administrator", "parenttype": "User",
        "parentfield": "roles", "role": "System Manager"});
    let mut hr = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = lifecycle::insert(&mut ctx, &mut hr).await.unwrap_err();
    assert_eq!(
        err.message,
        "User 'Administrator' already has the role 'System Manager'"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Role `on_update` -> `update_user_type_on_change`: mencabut `desk_access` role satu-satunya membuat pemegangnya
/// Website User. Transaksi di-rollback.
#[tokio::test]
async fn role_desk_access_change_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let role = "S17 Role Desk";
    role_and_user(&mut ctx, role, 1, "s17-role-desk@example.com").await;
    let user_type = "SELECT `user_type` FROM `tabUser` WHERE `name` = 's17-role-desk@example.com'";
    assert_eq!(
        value(&mut ctx, user_type, &[]).await,
        Value::from("System User")
    );
    let mut st = load_st(&mut ctx, "Role", role).await;
    st.doc.set("desk_access", Value::Int(0));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(
        value(&mut ctx, user_type, &[]).await,
        Value::from("Website User")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `replicate_role(cur_role, new_role)`: role baru + salinan Custom DocPerm setiap aturan `get_all_perms(cur_role)`;
/// role yang sudah ada -> `errprint` dan hasil None. Transaksi di-rollback.
#[tokio::test]
async fn replicate_role_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let expected = karat_perm::perm_list::get_all_perms(&mut ctx, "KT User")
        .await
        .unwrap()
        .len();
    assert!(expected > 0);
    let out = crate::role::replicate_role(&mut ctx, "KT User", "S17 KT Copy")
        .await
        .unwrap();
    assert_eq!(out.as_deref(), Some("S17 KT Copy"));
    let copies = "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `role` = 'S17 KT Copy'";
    assert_eq!(count(&mut ctx, copies, &[]).await as usize, expected);
    let again = crate::role::replicate_role(&mut ctx, "KT User", "S17 KT Copy")
        .await
        .unwrap();
    assert_eq!(again, None);
    assert_eq!(
        ctx.error_log.last().map(String::as_str),
        Some("Role S17 KT Copy already exist.")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

tokio::task_local! {
    /// Rekaman urutan hook milik task uji [`hook_order_user_db`] (tracer global dipanggil juga oleh uji lain yang
    /// berjalan paralel di biner ini; hanya event dari task ini yang dicatat).
    static HOOKS: std::cell::RefCell<Vec<String>>;
}

fn hook_tracer(doctype: &str, ev: crate::controller::Event) {
    if doctype != "Version" {
        let _ = HOOKS.try_with(|h| h.borrow_mut().push(format!("{doctype}.{}", ev.as_str())));
    }
}

fn hook_section(name: &str) {
    let _ = HOOKS.try_with(|h| h.borrow_mut().push(format!("== {name}")));
}

/// Syarat selesai plan bagian 3.2 S17: urutan `run_method` insert dan simpan User (semua DocType kecuali Version)
/// sama dengan rekaman OE `hook_order_user.oracle.txt` (`oracle/scripts/record_hook_order_user.sh`, operasi yang sama
/// di `bench console`, di-rollback). Transaksi di-rollback.
#[tokio::test]
async fn hook_order_user_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    crate::dispatch::set_tracer(hook_tracer);
    let got = HOOKS
        .scope(std::cell::RefCell::new(Vec::new()), async move {
            hook_section("user_insert");
            let doc = json!({"doctype": "User", "email": "research-m5-s17-hook@example.com",
                "first_name": "Research S17 Hook", "send_welcome_email": 0,
                "roles": [{"role": "KT User"}]});
            let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
            lifecycle::insert(&mut ctx, &mut st).await.unwrap();

            hook_section("user_update_add_role");
            validate::append_roles(&mut st, &["KT Custom Role".to_owned()]).unwrap();
            lifecycle::save(&mut ctx, &mut st).await.unwrap();

            hook_section("user_update_disable");
            st.doc.set("enabled", Value::Int(0));
            lifecycle::save(&mut ctx, &mut st).await.unwrap();
            ctx.db.rollback_and_chain().await.unwrap();
            HOOKS.with(|h| h.borrow().clone())
        })
        .await;
    let (want, outside) = oracle_hook_lines(include_str!("hook_order_user.oracle.txt"));
    assert_eq!(
        outside,
        vec!["User.validate_share"; 3],
        "method di luar Event muncul di rekaman OE"
    );
    assert_eq!(got, want, "urutan hook User berbeda dari rekaman OE");
}

/// Baris rekaman OE dipisah menjadi (baris yang bisa diamati tracer, baris method di luar [`Event`]). Tracer
/// `dispatch::set_tracer` hanya melihat event lifecycle; `DocShare.validate` upstream memanggil
/// `get_doc().run_method("validate_share", self)` (`share/doctype/docshare/docshare.py:validate`), yang di Karat
/// dievaluasi langsung oleh `docshare.rs:run_validate_share` (User tanpa method `validate_share` dan tanpa
/// `doc_events`, jadi tanpa efek) di luar dispatch. Uji memastikan hanya baris itu yang dibuang.
fn oracle_hook_lines(raw: &str) -> (Vec<&str>, Vec<&str>) {
    raw.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .partition(|l| {
            l.starts_with("== ")
                || l.rsplit_once('.').is_some_and(|(_, m)| {
                    crate::controller::Event::ALL
                        .iter()
                        .any(|e| e.as_str() == m)
                })
        })
}

#[test]
fn oracle_hook_lines_memisah_method_di_luar_event() {
    let (obs, outside) =
        oracle_hook_lines("# k\n== a\nDocShare.validate\nUser.validate_share\nUser.on_change\n");
    assert_eq!(obs, vec!["== a", "DocShare.validate", "User.on_change"]);
    assert_eq!(outside, vec!["User.validate_share"]);
}

/// Baris Email Account keluar penanda (`default_outgoing=1`, `enable_outgoing=1`, `awaiting_password=0`) yang
/// disisipkan di transaksi uji TANPA commit: bila jalur simpan meng-commit di tengah, baris ini ikut ter-commit dan
/// tetap ada sesudah rollback. Jadi "tidak ada baris sesudah rollback" = tidak ada commit tengah sebelum D-4.
const G3FIXU_EMAIL_ACCOUNT: &str = "g3fixu-outgoing-db";

async fn insert_outgoing_email_account(ctx: &mut Ctx) {
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabEmail Account` (`name`, `email_id`, `default_outgoing`, `enable_outgoing`, \
         `awaiting_password`) VALUES (?, 'g3fixu-out@example.com', 1, 1, 0)",
        &[Value::from(G3FIXU_EMAIL_ACCOUNT)],
    )
    .await
    .unwrap();
}

async fn purge_email_account(ctx: &mut Ctx) {
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabEmail Account` WHERE `name` = ?",
        &[Value::from(G3FIXU_EMAIL_ACCOUNT)],
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

/// User buangan ber-password dengan tiga sesi ter-commit (pola `disable_user_with_sessions_db`).
async fn g3fixu_user_with_sessions(ctx: &mut Ctx, name: &str) {
    purge_user(ctx, name).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "G3fixu Pwd",
        "send_welcome_email": 0, "simultaneous_sessions": 3, "new_password": "Karat#Lama-Sandi-9"});
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
    for (i, sid) in ["g3usid1", "g3usid2", "g3usid3"].iter().enumerate() {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', DATE_SUB(NOW(6), INTERVAL ? MINUTE), 'Active')",
            &[Value::from(name), Value::from(*sid), Value::Int(i as i64)],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn auth_hash(ctx: &mut Ctx, name: &str) -> Value {
    value(
        ctx,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        &[Value::from(name)],
    )
    .await
}

/// G3B-2 (review G3, K-M5-52): simpan User dengan `new_password` saat Email Account keluar ada menjawab D-4 Security
/// Alert SEBELUM commit tengah apa pun. Tiga jalur: (a) Administrator mengganti sandi User lain dengan
/// `logout_all_sessions=1` (`_update_password` -> `clear_sessions` commit per sesi); (b) simpan gabungan `enabled=0` +
/// `new_password` dengan login manager (`check_enable_disable` -> `logout_user` commit); (c) User mengganti sandinya
/// sendiri (`frappe.client.set_value` -> simpan) dengan `logout_all_sessions=1`. Sesudah 501 dan rollback: `__Auth`
/// tetap, tiga sesi tetap, dan baris Email Account penanda (tidak pernah di-commit uji) tidak ada. Dengan kode lama
/// (D-4 di akhir `set_new_password`) sesi terhapus dan penanda ter-commit.
#[tokio::test]
async fn g3fixu_security_alert_d4_sebelum_commit_tengah_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "g3fixu-pwd-db@example.com";
    purge_email_account(&mut ctx).await;
    g3fixu_user_with_sessions(&mut ctx, name).await;
    let p = [Value::from(name)];
    let sessions = "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?";
    let marker = "SELECT COUNT(*) FROM `tabEmail Account` WHERE `name` = ?";
    let mp = [Value::from(G3FIXU_EMAIL_ACCOUNT)];
    let hash_before = auth_hash(&mut ctx, name).await;
    assert_ne!(hash_before, Value::Null);
    assert_eq!(count(&mut ctx, sessions, &p).await, 3);

    for case in [
        "admin_logout_all",
        "disable_plus_password",
        "self_logout_all",
    ] {
        if case == "self_logout_all" {
            ctx.set_user(name, Some("Website User".into()));
        } else {
            ctx.set_user("Administrator", Some("System User".into()));
        }
        if case == "disable_plus_password" {
            ctx.ext.insert(LoginManager {
                user: Some("Administrator".into()),
                ..LoginManager::default()
            });
        }
        insert_outgoing_email_account(&mut ctx).await;
        let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
            .await
            .unwrap()
            .unwrap();
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        st.doc
            .set("new_password", Value::from("Karat#Baru-Sandi-27"));
        st.doc.set("logout_all_sessions", Value::Int(1));
        if case == "disable_plus_password" {
            st.doc.set("enabled", Value::Int(0));
        }
        st.flags.ignore_permissions = true;
        let err = lifecycle::save(&mut ctx, &mut st).await.unwrap_err();
        assert_eq!(err.exc, ExcType::NotImplementedError, "{case}: {err:?}");
        assert!(
            err.message.contains("Security Alert"),
            "{case}: {}",
            err.message
        );
        ctx.db.rollback_and_chain().await.unwrap();
        ctx.ext.remove::<LoginManager>();
        assert_eq!(
            count(&mut ctx, marker, &mp).await,
            0,
            "{case}: commit tengah sebelum D-4"
        );
        assert_eq!(
            count(&mut ctx, sessions, &p).await,
            3,
            "{case}: sesi terhapus"
        );
        assert_eq!(
            auth_hash(&mut ctx, name).await,
            hash_before,
            "{case}: sandi berganti"
        );
        purge_email_account(&mut ctx).await;
    }

    // Kontrol: tanpa Email Account keluar simpan yang sama lulus (sandi berganti, sesi dibuang).
    ctx.set_user("Administrator", Some("System User".into()));
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc
        .set("new_password", Value::from("Karat#Baru-Sandi-27"));
    st.doc.set("logout_all_sessions", Value::Int(1));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_ne!(auth_hash(&mut ctx, name).await, hash_before);
    assert_eq!(count(&mut ctx, sessions, &p).await, 0);
    ctx.db.rollback_and_chain().await.unwrap();
    purge_user(&mut ctx, name).await;
}

/// K-M5-52 (sapuan G3-fix-u): insert User ber-`new_password` dan `send_welcome_email` saat Email Account keluar ada
/// menjawab D-4 email selamat datang sebelum `_update_password` (yang meng-commit bila tabSessions masih memuat
/// sesi bernama user itu). Sesi yatim disisipkan dan di-commit lebih dulu; sesudah 501 dan rollback sesi tetap dan
/// penanda tidak ter-commit.
#[tokio::test]
async fn g3fixu_welcome_d4_sebelum_commit_tengah_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let name = "g3fixu-welcome-db@example.com";
    purge_email_account(&mut ctx).await;
    purge_user(&mut ctx, name).await;
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
         VALUES (?, 'g3uwsid1', '{}', NOW(6), 'Active')",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    insert_outgoing_email_account(&mut ctx).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "G3fixu Welcome",
        "send_welcome_email": 1, "new_password": "Karat#Baru-Sandi-27", "logout_all_sessions": 1});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = lifecycle::insert(&mut ctx, &mut st).await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(err.message.contains("selamat datang"), "{}", err.message);
    ctx.db.rollback_and_chain().await.unwrap();
    let p = [Value::from(name)];
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabEmail Account` WHERE `name` = ?",
            &[Value::from(G3FIXU_EMAIL_ACCOUNT)]
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
            &p
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabUser` WHERE `name` = ?",
            &p
        )
        .await,
        0
    );
    purge_email_account(&mut ctx).await;
    purge_user(&mut ctx, name).await;
}
