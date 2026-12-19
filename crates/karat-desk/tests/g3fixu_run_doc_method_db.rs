//! K-M5-45 (a) (G3-fix-u): `run_doc_method` v1 (`frappe/handler.py:run_doc_method` 296-352) meneruskan argumen ke
//! method whitelisted controller (`Role.replicate_role`, `core/doctype/role/role.py` 91-116) dan `Document`
//! (`Document.add_comment`, `model/document.py` 2065-2087), dengan pagar yang sama seperti upstream: izin `read`
//! dokumen lebih dulu, `is_whitelisted` atas atribut kelas controller (baris `CONTROLLER_ATTRS` Role/User),
//! `validate_argument_types` (`utils/typing_validations.py:transform_parameter_types`), lalu binding CPython.
//!
//! Semua tulisan di transaksi uji yang di-rollback (cache bersama hanya dibuang, tidak pernah diisi dari transaksi yang
//! belum commit; aturan A9, K-M5-9). Tanpa `KARAT_TEST_SITES` uji dilewati.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g3fixu_run_doc_method_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const NEW_ROLE: &str = "G3fixu KT Salinan";

/// Uji di berkas ini menyisipkan Role bernama sama; dijalankan berurutan.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn new_ctx(user: &str, user_type: &str, http: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test(http, "/api/method/run_doc_method", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some(user_type.into()));
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    Some(ctx)
}

async fn run_doc_method(ctx: &mut Ctx, form: Json) -> Result<Option<Json>, FrappeError> {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("run_doc_method").unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form harus objek")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next())
        .map(|v| karat_core::meta::value_cint(Some(v)))
        .unwrap_or_default()
}

fn role_form(args: Json) -> Json {
    json!({ "dt": "Role", "dn": "KT User", "method": "replicate_role", "args": args })
}

fn err_of(res: Result<Option<Json>, FrappeError>) -> (ExcType, String) {
    let e = res.unwrap_err();
    (e.exc, e.message)
}

/// `replicate_role` lewat v1: dict `args` -> `**args` (Role baru + salinan Custom DocPerm), lalu urutan pemeriksaan
/// upstream untuk argumen yang salah. Kode lama: semua jalur 501 (S-HTTP-21 a, Role tidak di `CONTROLLER_ATTRS`).
#[tokio::test]
async fn g3fixu_replicate_role_v1_meneruskan_argumen() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User", "POST").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let perms_before = count(
        &mut ctx,
        "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `role` = 'KT User'",
        &[],
    )
    .await;
    let out = run_doc_method(
        &mut ctx,
        role_form(json!(format!(
            "{{\"cur_role\": \"KT User\", \"new_role\": \"{NEW_ROLE}\"}}"
        ))),
    )
    .await;
    let role_rows = count(
        &mut ctx,
        "SELECT COUNT(*) FROM `tabRole` WHERE `name` = ?",
        &[Value::from(NEW_ROLE)],
    )
    .await;
    let copies = count(
        &mut ctx,
        "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `role` = ?",
        &[Value::from(NEW_ROLE)],
    )
    .await;
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(out.unwrap(), Some(json!(NEW_ROLE)));
    assert_eq!(role_rows, 1);
    assert!(perms_before > 0);
    assert!(copies >= perms_before, "{copies} < {perms_before}");

    // `transform_parameter_types` lebih dulu (anotasi `str`, pydantic tanpa koersi angka), urutan anotasi.
    let res = run_doc_method(
        &mut ctx,
        role_form(json!("{\"new_role\": 5, \"cur_role\": [1]}")),
    )
    .await;
    assert_eq!(
        err_of(res),
        (
            ExcType::FrappeTypeError,
            "Argument 'cur_role' in 'frappe.core.doctype.role.role.Role.replicate_role' should be of type 'str' but \
             got 'list' instead."
                .into()
        )
    );
    // Binding CPython: key tak dikenal sebelum argumen wajib yang hilang.
    let res = run_doc_method(
        &mut ctx,
        role_form(json!("{\"zz\": 1, \"cur_role\": \"KT User\"}")),
    )
    .await;
    assert_eq!(
        err_of(res),
        (
            ExcType::TypeError,
            "Role.replicate_role() got an unexpected keyword argument 'zz'".into()
        )
    );
    // `args` bukan dict -> satu argumen posisional (`cur_role`).
    let res = run_doc_method(&mut ctx, role_form(json!("KT User"))).await;
    assert_eq!(
        err_of(res),
        (
            ExcType::TypeError,
            "Role.replicate_role() missing 1 required positional argument: 'new_role'".into()
        )
    );
    // Tanpa `args`: None posisional gagal di validasi tipe.
    let res = run_doc_method(
        &mut ctx,
        json!({ "dt": "Role", "dn": "KT User", "method": "replicate_role" }),
    )
    .await;
    assert_eq!(
        err_of(res),
        (
            ExcType::FrappeTypeError,
            "Argument 'cur_role' in 'frappe.core.doctype.role.role.Role.replicate_role' should be of type 'str' but \
             got 'NoneType' instead."
                .into()
        )
    );
    // `self`/`method` di dict bentrok dengan parameter posisional `Document.run_method`.
    let res = run_doc_method(&mut ctx, role_form(json!("{\"method\": \"x\"}"))).await;
    assert_eq!(
        err_of(res),
        (
            ExcType::TypeError,
            "Document.run_method() got multiple values for argument 'method'".into()
        )
    );
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabRole` WHERE `name` = ?",
            &[Value::from(NEW_ROLE)]
        )
        .await,
        0
    );
}

/// Pagar keamanan: fungsi kelas Role yang tidak di-whitelist (403, modul controller), atribut yang tidak ada
/// (`AttributeError`), user tanpa izin baca Role (403 sebelum method), dan `only_for("System Manager")` tetap di
/// dalam method. GET diizinkan seperti upstream (method dokumen memakai metode HTTP bawaan).
#[tokio::test]
async fn g3fixu_replicate_role_pagar_izin() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User", "POST").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let res = run_doc_method(
        &mut ctx,
        json!({ "dt": "Role", "dn": "KT User", "method": "remove_roles" }),
    )
    .await;
    let (exc, msg) = err_of(res);
    assert_eq!(exc, ExcType::PermissionError);
    assert!(
        msg.contains("frappe.core.doctype.role.role.remove_roles"),
        "{msg}"
    );
    let res = run_doc_method(
        &mut ctx,
        json!({ "dt": "Role", "dn": "KT User", "method": "nope" }),
    )
    .await;
    assert_eq!(
        err_of(res),
        (
            ExcType::AttributeError,
            "'Role' object has no attribute 'nope'".into()
        )
    );
    // K-M5-45 (c): saran CPython 3.14 atas `dir(doc)` publik (method kelas, method `Document`, field).
    for (method, hint) in [
        ("replicate_rol", "replicate_role"),
        ("nope_method", "run_method"),
        ("role_nam", "role_name"),
    ] {
        let res = run_doc_method(
            &mut ctx,
            json!({ "dt": "Role", "dn": "KT User", "method": method }),
        )
        .await;
        assert_eq!(
            err_of(res),
            (
                ExcType::AttributeError,
                format!("'Role' object has no attribute '{method}'. Did you mean: '{hint}'?")
            )
        );
    }
    ctx.db.rollback_and_chain().await.unwrap();

    // user_limited (KT User) tidak punya izin baca Role: 403 sebelum argumen diperiksa.
    let mut limited = new_ctx("user_limited@example.com", "System User", "POST")
        .await
        .unwrap();
    let res = run_doc_method(
        &mut limited,
        role_form(json!(format!(
            "{{\"cur_role\": \"KT User\", \"new_role\": \"{NEW_ROLE}\"}}"
        ))),
    )
    .await;
    assert_eq!(err_of(res).0, ExcType::PermissionError);
    limited.db.rollback_and_chain().await.unwrap();

    // GET: `is_valid_http_method` mengizinkan (metode bawaan), method berjalan; transaksi di-rollback pemanggil.
    let mut get = new_ctx("Administrator", "System User", "GET")
        .await
        .unwrap();
    let out = run_doc_method(
        &mut get,
        role_form(json!(format!(
            "{{\"cur_role\": \"KT User\", \"new_role\": \"{NEW_ROLE}\"}}"
        ))),
    )
    .await;
    get.db.rollback_and_chain().await.unwrap();
    assert_eq!(out.unwrap(), Some(json!(NEW_ROLE)));
}

/// `Document.add_comment` lewat v1 (permintaan 2 handoff-s19): dict -> kwargs, bukan dict -> `comment_type`
/// posisional, validasi tipe `str | None` (nama tipe diamati di image oracle), key tak dikenal `TypeError`.
#[tokio::test]
async fn g3fixu_add_comment_v1() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User", "POST").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let form = |args: Json| json!({ "dt": "KT Timeline", "dn": "kt5-timeline-2", "method": "add_comment", "args": args });
    let out = run_doc_method(
        &mut ctx,
        form(json!("{\"text\": \"g3fixu [1] C:\\\\data\"}")),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(out["doctype"], json!("Comment"));
    assert_eq!(out["comment_type"], json!("Comment"));
    assert_eq!(out["reference_doctype"], json!("KT Timeline"));
    assert_eq!(out["reference_name"], json!("kt5-timeline-2"));
    assert_eq!(out["content"], json!("g3fixu [1] C:\\data"));
    assert_eq!(out["comment_email"], json!("Administrator"));
    // Bukan dict: `comment_type` posisional, `content = text or comment_type`.
    let out = run_doc_method(&mut ctx, form(json!("Like")))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out["comment_type"], json!("Like"));
    assert_eq!(out["content"], json!("Like"));
    let res = run_doc_method(&mut ctx, form(json!("{\"text\": 5}"))).await;
    assert_eq!(
        err_of(res),
        (
            ExcType::FrappeTypeError,
            "Argument 'text' in 'frappe.model.document.Document.add_comment' should be of type 'str | None' but got \
             'int' instead."
                .into()
        )
    );
    let res = run_doc_method(&mut ctx, form(json!("{\"x\": 1}"))).await;
    assert_eq!(
        err_of(res),
        (
            ExcType::TypeError,
            "Document.add_comment() got an unexpected keyword argument 'x'".into()
        )
    );
    ctx.db.rollback_and_chain().await.unwrap();
}
