//! K-M5-45 (a) (G3-fix-u): `run_doc_method` v1 (`frappe/handler.py:run_doc_method` 296-352) passes arguments to
//! whitelisted methods of the controller (`Role.replicate_role`, `core/doctype/role/role.py` 91-116) and of
//! `Document` (`Document.add_comment`, `model/document.py` 2065-2087), with the same guards as upstream: `read`
//! permission on the document first, `is_whitelisted` on the controller class attribute (the `CONTROLLER_ATTRS`
//! rows of Role/User), `validate_argument_types` (`utils/typing_validations.py:transform_parameter_types`), then
//! CPython binding.
//!
//! All writes are in test transactions that are rolled back (the shared cache is only dropped, never filled from an
//! uncommitted transaction; rule A9, K-M5-9). Without `KARAT_TEST_SITES` the tests are skipped.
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

/// The tests in this file insert a Role with the same name; they run in order.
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
        panic!("form must be an object")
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

/// `replicate_role` through v1: dict `args` -> `**args` (new Role + copies of Custom DocPerm), then upstream's
/// order of checks for wrong arguments. Old code: every path is a 501 (S-HTTP-21 a, Role not in
/// `CONTROLLER_ATTRS`).
#[tokio::test]
async fn g3fixu_replicate_role_v1_forwards_arguments() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User", "POST").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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

    // `transform_parameter_types` first (annotation `str`, pydantic without number coercion), in annotation order.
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
    // CPython binding: an unknown key before a missing required argument.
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
    // `args` that is not a dict -> one positional argument (`cur_role`).
    let res = run_doc_method(&mut ctx, role_form(json!("KT User"))).await;
    assert_eq!(
        err_of(res),
        (
            ExcType::TypeError,
            "Role.replicate_role() missing 1 required positional argument: 'new_role'".into()
        )
    );
    // Without `args`: the positional None fails type validation.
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
    // `self`/`method` in the dict collide with the positional parameters of `Document.run_method`.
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

/// Guards: a function of the Role class that is not whitelisted (403, controller module), an attribute
/// that does not exist (`AttributeError`), a user without read permission on Role (403 before the method), and
/// `only_for("System Manager")` is still inside the method. GET is allowed as upstream (document methods use the
/// default HTTP methods).
#[tokio::test]
async fn g3fixu_replicate_role_permission_guard() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User", "POST").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
    // K-M5-45 (c): CPython 3.14 suggestions over the public `dir(doc)` (class methods, `Document` methods, fields).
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

    // user_limited (KT User) has no read permission on Role: 403 before the arguments are checked.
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

    // GET: `is_valid_http_method` allows it (default methods), the method runs; the caller rolls back the transaction.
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

/// `Document.add_comment` through v1 (request 2 of handoff-s19): dict -> kwargs, non-dict -> positional
/// `comment_type`, type validation `str | None` (type names observed in the oracle image), unknown key `TypeError`.
#[tokio::test]
async fn g3fixu_add_comment_v1() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User", "POST").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
    // Not a dict: positional `comment_type`, `content = text or comment_type`.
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
