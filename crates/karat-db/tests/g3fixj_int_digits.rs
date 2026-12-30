//! G3A-1 (review G3 item A6, K-M5-47): an Int/Check default of more than 4,300 digits follows `cint` of the oracle's
//! Python 3.14 (`frappe/utils/data.py:cint`: `int(s)` rejects > `sys.int_info.default_max_str_digits` digits,
//! `int(float(s))` = inf -> `OverflowError` -> 0), so `DbColumn.get_definition` (`frappe/database/schema.py` 230-231)
//! writes `DEFAULT 0` and the DDL succeeds; exactly 4,300 digits are still written in full and MariaDB rejects them
//! (1067) like the G2B-1 golden test (`tests/schema_db.rs`). Proof on the upstream side: review-g3, verification table
//! G3A-1 (OE `custom_v81_bigint int(11) NO DEFAULT 0`, oracle interpreter `cint('1'*4301)` 0).
//!
//! ```text
//! cargo test -p karat-db --test g3fixj_int_digits
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g33 cargo test -p karat-db --test g3fixj_int_digits
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock};
use karat_db::schema::ColumnSpec;
use karat_db::schema::describe::CurrentColumn;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

fn spec(ft: &str, default: &str) -> ColumnSpec {
    ColumnSpec {
        fieldname: "f".into(),
        fieldtype: ft.into(),
        default: Some(default.into()),
        ..ColumnSpec::default()
    }
}

fn ones(n: usize) -> String {
    "1".repeat(n)
}

#[test]
fn default_definition_over_4300_digits() {
    let cases: Vec<(&str, String, String)> = vec![
        ("Int", ones(4301), "int(11) NOT NULL DEFAULT 0".into()),
        ("Check", ones(4301), "tinyint(4) NOT NULL DEFAULT 0".into()),
        (
            "Int",
            format!("-{}", ones(4301)),
            "int(11) NOT NULL DEFAULT 0".into(),
        ),
        (
            "Int",
            format!("{}1", "1_".repeat(4300)),
            "int(11) NOT NULL DEFAULT 0".into(),
        ),
        (
            "Int",
            format!("{}7", "0".repeat(4300)),
            "int(11) NOT NULL DEFAULT 7".into(),
        ),
        (
            "Int",
            ones(4300),
            format!("int(11) NOT NULL DEFAULT {}", ones(4300)),
        ),
        (
            "Check",
            ones(4300),
            format!("tinyint(4) NOT NULL DEFAULT {}", ones(4300)),
        ),
    ];
    for (ft, default, want) in cases {
        let col = spec(ft, &default);
        for for_modification in [false, true] {
            assert_eq!(
                col.definition(for_modification).as_deref(),
                Some(want.as_str()),
                "{ft} {} digit",
                default.len()
            );
        }
    }
    // `default_changed`: `cint` of both sides = 0, so a `DEFAULT 0` column is not changed again on every sync.
    let current = CurrentColumn {
        name: "f".into(),
        column_type: "int(11)".into(),
        default: Some("0".into()),
        not_nullable: true,
        ..CurrentColumn::default()
    };
    assert!(!spec("Int", &ones(4301)).default_changed(&current).unwrap());
    assert!(spec("Int", &ones(4300)).default_changed(&current).unwrap());
}

async fn ctx() -> Option<Ctx> {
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
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

/// Real DDL: a column with a 4,301-digit default is created with `DEFAULT 0`; MariaDB rejects 4,300 digits with 1067.
/// The probe table with a pid suffix is always dropped.
#[tokio::test]
async fn default_ddl_over_4300_digits() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let table = format!("karat_g3fixj_int_{}", std::process::id());
    let ok_def = spec("Int", &ones(4301)).definition(false).unwrap();
    let created = karat_db::schema::sql_ddl(
        &mut ctx,
        &format!("create table `{table}` (`id` int primary key, `a` {ok_def})"),
    )
    .await;
    let bad_def = spec("Int", &ones(4300)).definition(false).unwrap();
    let altered = karat_db::schema::sql_ddl_raw(
        &mut ctx,
        &format!("alter table `{table}` add column `b` {bad_def}"),
    )
    .await;
    let rows = karat_db::sql(
        &mut ctx.db,
        "select column_name as c, column_default as d from information_schema.columns \
         where table_schema = database() and table_name = ? order by ordinal_position",
        &[table.clone().into()],
    )
    .await
    .unwrap();
    let cols: Vec<(String, String)> = rows
        .iter()
        .map(|r| {
            let text = |k: &str| {
                r.get(k)
                    .and_then(karat_core::Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            (text("c"), text("d"))
        })
        .collect();
    let _ = karat_db::schema::sql_ddl(&mut ctx, &format!("drop table if exists `{table}`")).await;
    created.unwrap();
    assert_eq!(
        cols,
        [("id".into(), String::new()), ("a".into(), "0".into())]
    );
    let err = altered
        .expect_err("4,300 digits must be rejected by MariaDB")
        .to_string();
    assert!(
        err.contains("1067") || err.contains("Invalid default value"),
        "{err}"
    );
}
