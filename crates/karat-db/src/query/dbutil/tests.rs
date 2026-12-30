//! Unit tests of the `frappe.db` utilities without a DB (the pure part). The behaviour against the DB snapshot is
//! compared with the oracle in `crates/karat-meta/tests/dbutil_db.rs` (fixture `tests/data/dbutil.oracle.json`).

#![allow(clippy::unwrap_used)]

use super::super::testenv::TestEnv;
use super::*;
use serde_json::json;

#[test]
fn python_ne_for_single_filter() {
    assert!(!py_ne(Some(&Value::Int(1)), &json!(1)));
    assert!(!py_ne(Some(&Value::Int(1)), &json!(1.0)));
    assert!(!py_ne(Some(&Value::Int(1)), &json!(true)));
    assert!(py_ne(Some(&Value::Int(1)), &json!("1")));
    assert!(!py_ne(Some(&Value::Float(1234.5)), &json!(1234.5)));
    assert!(!py_ne(None, &json!(null)));
    assert!(!py_ne(Some(&Value::Null), &json!(null)));
    assert!(py_ne(None, &json!("")));
    assert!(!py_ne(Some(&Value::from("PT")), &json!("PT")));
    // A cast date does not equal text.
    let d = time::Date::from_calendar_date(2026, time::Month::January, 1).unwrap();
    assert!(py_ne(Some(&Value::Date(d)), &json!("2026-01-01")));
}

#[test]
fn sbool_like_mysqlclient() {
    assert_eq!(sbool_value(&Value::from("True")), Value::Int(1));
    assert_eq!(sbool_value(&Value::from("0")), Value::Int(0));
    assert_eq!(sbool_value(&Value::from("x")), Value::from("x"));
    assert_eq!(sbool_value(&Value::Int(5)), Value::Int(5));
}

#[tokio::test]
async fn update_dict_modified_last_or_overwritten() {
    let mut env = TestEnv::new(Vec::new());
    let opts = SetOpts::default();
    let d = update_dict(&mut env, &[("title".into(), Value::from("x"))], &opts).unwrap();
    let keys: Vec<&str> = d.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["title", "modified", "modified_by"]);
    assert_eq!(d[1].1, Value::from("2026-12-07 00:00:00.000000"));
    assert_eq!(d[2].1, Value::from("Administrator"));
    // A requested `modified` is overwritten in place.
    let d = update_dict(
        &mut env,
        &[
            ("modified".into(), Value::from("lama")),
            ("qty".into(), Value::Int(1)),
        ],
        &SetOpts {
            modified: Some("2026-01-01 00:00:00"),
            modified_by: Some("u@x"),
            update_modified: true,
        },
    )
    .unwrap();
    assert_eq!(
        d,
        vec![
            ("modified".into(), Value::from("2026-01-01 00:00:00")),
            ("qty".into(), Value::Int(1)),
            ("modified_by".into(), Value::from("u@x")),
        ]
    );
    let d = update_dict(
        &mut env,
        &[("qty".into(), Value::Int(1))],
        &SetOpts {
            update_modified: false,
            ..SetOpts::default()
        },
    )
    .unwrap();
    assert_eq!(d.len(), 1);
}

#[test]
fn set_columns_checked_before_where() {
    let cols = vec!["name".to_owned(), "title".to_owned()];
    assert!(check_set_columns(Some(&cols), &[("TITLE".into(), Value::Null)]).is_ok());
    let e = FrappeError::from(
        check_set_columns(Some(&cols), &[("nope".into(), Value::Null)]).unwrap_err(),
    );
    assert_eq!(
        e.exception_line(),
        "MySQLdb.OperationalError: (1054, \"Unknown column 'nope' in 'SET'\")"
    );
    // Missing table: left to MariaDB (1146).
    assert!(check_set_columns(None, &[("nope".into(), Value::Null)]).is_ok());
}

#[tokio::test]
async fn lenient_gives_empty_meta() {
    let mut env = TestEnv::new(Vec::new());
    let mut l = Lenient { inner: &mut env };
    let m = l.meta("Singles").await.unwrap().unwrap();
    assert_eq!(m.name, "Singles");
    assert!(m.fields.is_empty());
    assert!(l.perm().is_none());
}

#[tokio::test]
async fn invalid_doctype_and_ignore() {
    let mut env = TestEnv::new(Vec::new());
    let mut log = Vec::new();
    // `frappe.qb.DocType("KT.Simple")` -> "Invalid DocType" (swallowed by `ignore`).
    let opts = ValuesOpts {
        ignore: true,
        ..ValuesOpts::default()
    };
    let v = get_values(
        &mut env,
        "KT.Simple",
        Some(&json!("x")),
        &json!("name"),
        &opts,
        &mut log,
    )
    .await
    .unwrap();
    assert_eq!(v, Values::None);
    let e = get_values(
        &mut env,
        "KT.Simple",
        Some(&json!("x")),
        &json!("name"),
        &ValuesOpts::default(),
        &mut log,
    )
    .await
    .unwrap_err();
    assert_eq!(FrappeError::from(e).message, "Invalid DocType: KT.Simple");
    // List filters that are empty after `None` is dropped -> `{}` without a query; `get_value` -> None.
    let v = get_values(
        &mut env,
        "KT Simple",
        Some(&json!([null])),
        &json!("name"),
        &ValuesOpts::default(),
        &mut log,
    )
    .await
    .unwrap();
    assert_eq!(v, Values::EmptyDict);
    let one = get_value(
        &mut env,
        "KT Simple",
        Some(&json!([])),
        &json!("name"),
        &ValuesOpts::default(),
        &mut log,
    )
    .await
    .unwrap();
    assert!(one.is_none());
}

#[tokio::test]
async fn exists_dt_equals_dn_and_dict_without_doctype() {
    let mut env = TestEnv::new(Vec::new());
    let mut log = Vec::new();
    let v = exists(
        &mut env,
        &json!("KT Single"),
        Some(&json!("KT Single")),
        false,
        &mut log,
    )
    .await
    .unwrap();
    assert_eq!(v, Some(OneValue::Scalar(Value::from("KT Single"))));
    let e = exists(&mut env, &json!({"name": "x"}), None, false, &mut log)
        .await
        .unwrap_err();
    let e = FrappeError::from(e);
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::KeyError, "'doctype'")
    );
}

#[tokio::test]
async fn value_cache_cleared_by_commit() {
    let mut env = TestEnv::new(Vec::new());
    env.tx()
        .value_cache_mut()
        .insert(cache_key("single", &["X", "f"]), Value::Int(1));
    env.tx().commit_and_chain().await.unwrap();
    assert!(env.tx().value_cache().is_empty());
    assert!(matches!(
        env.tx().savepoint("a b").await,
        Err(sqlx::Error::InvalidArgument(_))
    ));
}
