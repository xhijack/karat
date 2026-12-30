//! M6 S9 phase 1: the checks of `doctype_validate.rs` that read the DB, namely the child table options
//! (`core/doctype/doctype/doctype.py:validate_fields.check_child_table_option` 1775-1812), duplicate values before
//! `unique` (`check_unique_and_text`), and `validate_route_conflict` (`desk/utils.py`). Other messages are unit tested
//! in their module.
//!
//! All writes are rolled back. Without `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s09 cargo test -p karat-doc --test m6s09_validate_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, DocMeta, ExcType, FrappeError, MetaRow, RequestHead, SystemClock, Value};
use karat_doc::doctype_validate::{validate_fields, validate_route_conflict};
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

macro_rules! db_ctx {
    () => {
        match ctx().await {
            Some(c) => c,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

async fn meta(ctx: &mut Ctx, doctype: &str) -> DocMeta {
    (*karat_meta::get_meta(ctx, doctype).await.unwrap()).clone()
}

/// Add a field `ft` with `options` to the meta (not saved yet).
fn append_field(meta: &mut DocMeta, fieldname: &str, ft: &str, options: &str) {
    let mut row = MetaRow::new("DocField", Default::default());
    for (k, v) in [
        ("fieldname", fieldname),
        ("label", fieldname),
        ("fieldtype", ft),
        ("options", options),
        ("parent", &meta.name.clone()),
    ] {
        row.set(k, Value::from(v));
    }
    row.set("idx", Value::Int(meta.fields.len() as i64 + 1));
    meta.fields.push(row);
}

fn assert_error(e: &FrappeError, exc: ExcType, message: &str, title: Option<&str>, ctx: &Ctx) {
    assert_eq!(e.exc, exc, "{e:?}");
    assert_eq!(e.message, message);
    if let Some(title) = title {
        let log = format!("{:?}", ctx.message_log);
        assert!(log.contains(title), "{log}");
    }
}

/// The four messages of `check_child_table_option` with their titles, and `in_fixtures`, which skips them.
#[tokio::test]
async fn child_table_options() {
    let mut ctx = db_ctx!();
    let mut m = meta(&mut ctx, "KT Child").await;
    append_field(&mut m, "baris", "Table", "KT Child");
    let e = validate_fields(&mut ctx, &mut m).await.unwrap_err();
    assert_error(
        &e,
        ExcType::ValidationError,
        "Child Table <strong>KT Child</strong> cannot have a Table field <strong>baris</strong>",
        Some("Invalid Field Type"),
        &ctx,
    );

    let mut m = meta(&mut ctx, "KT Simple").await;
    append_field(&mut m, "baris", "Table", "KT Public");
    let e = validate_fields(&mut ctx, &mut m).await.unwrap_err();
    assert_error(
        &e,
        ExcType::ValidationError,
        "Option <strong>KT Public</strong> for field <strong>baris</strong> is not a child table",
        Some("Invalid Option"),
        &ctx,
    );
    ctx.flags.in_fixtures = true;
    validate_fields(&mut ctx, &mut m).await.unwrap();
    ctx.flags.in_fixtures = false;

    // Virtual parent, regular child.
    let mut m = meta(&mut ctx, "KT Simple").await;
    m.attrs.insert("is_virtual".into(), Value::Int(1));
    append_field(&mut m, "baris", "Table", "KT Child");
    let e = validate_fields(&mut ctx, &mut m).await.unwrap_err();
    assert_error(
        &e,
        ExcType::ValidationError,
        "Child Table <strong>KT Child</strong> for field <strong>baris</strong> must be virtual",
        Some("Invalid Option"),
        &ctx,
    );

    // Regular parent, virtual child: only a field marked `is_virtual` is accepted.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabDocType` SET `is_virtual` = 1 WHERE `name` = 'KT Child'",
        &[],
    )
    .await
    .unwrap();
    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Child")
        .await
        .unwrap();
    let mut m = meta(&mut ctx, "KT Simple").await;
    append_field(&mut m, "baris", "Table", "KT Child");
    let e = validate_fields(&mut ctx, &mut m).await.unwrap_err();
    assert_error(
        &e,
        ExcType::ValidationError,
        "Field <strong>baris</strong> must be a virtual field to support virtual doctype.",
        Some("Virtual tables must be virtual fields"),
        &ctx,
    );
    m.fields
        .last_mut()
        .unwrap()
        .set("is_virtual", Value::Int(1));
    validate_fields(&mut ctx, &mut m).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Child")
        .await
        .unwrap();
}

/// `unique` on a column with duplicate content: `NonUniqueError`. A column without duplicate values is accepted.
#[tokio::test]
async fn unique_checks_duplicate_values() {
    let mut ctx = db_ctx!();
    let mut m = meta(&mut ctx, "KT Customize").await;
    let code = m
        .fields
        .iter_mut()
        .find(|f| f.fieldname() == Some("code"))
        .unwrap();
    code.set("unique", Value::Int(1));
    let label = code.get_str("label").unwrap().to_owned();
    let e = validate_fields(&mut ctx, &mut m).await.unwrap_err();
    assert_error(
        &e,
        ExcType::NonUniqueError,
        &format!(
            "KT Customize: Field '{label}' cannot be set as Unique as it has non-unique values"
        ),
        None,
        &ctx,
    );
    // Empty values do not count as duplicates.
    karat_db::execute(&mut ctx.db, "UPDATE `tabKT Customize` SET `code` = ''", &[])
        .await
        .unwrap();
    validate_fields(&mut ctx, &mut m).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// A slug already used by a Page, Workspace, or another DocType: `NameError` with one message; `in_migrate` skips it.
#[tokio::test]
async fn names_clashing_with_route() {
    let mut ctx = db_ctx!();
    validate_route_conflict(&mut ctx, "DocType", "KT Simple")
        .await
        .unwrap();
    let e = validate_route_conflict(&mut ctx, "DocType", "kt simple")
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::NameError, "{e:?}");
    let log = format!("{:?}", ctx.message_log);
    assert_eq!(
        log.matches("Name already taken, please set a new name")
            .count(),
        1,
        "{log}"
    );
    assert!(
        validate_route_conflict(&mut ctx, "Workspace", "KT Simple")
            .await
            .is_err()
    );
    ctx.flags.in_migrate = true;
    validate_route_conflict(&mut ctx, "DocType", "kt simple")
        .await
        .unwrap();
}
