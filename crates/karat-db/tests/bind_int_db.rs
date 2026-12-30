//! The type of integer parameters that Karat binds, against a real MariaDB (review finding L1c-42): mysqlclient renders
//! a Python `int` as a text literal, and MariaDB gives a literal of up to 9 characters (including the minus sign) the
//! `int` handler, anything longer `bigint` (`Item_int::type_handler`). That type name appears in MariaDB error messages
//! (4078 `Cannot cast 'int' as 'uuid'`, `Illegal parameter data types uuid and int`), so the binary parameter must have
//! the same type.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-db --test bind_int_db
//! ```
//!
//! The writes always fail (no row is stored) and the transaction is rolled back. Without `KARAT_TEST_SITES` the tests
//! are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Tx, Value};
use std::path::PathBuf;

const SITE: &str = "karat.localhost";

async fn tx() -> Option<Tx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    Some(Tx::new(site.pool.clone()))
}

/// Oracle literal values (MariaDB 11.8, `INSERT INTO tabKT UUID (name) VALUES (<literal>)`, observed 11 Dec 2026):
/// 5, -5, 999999999, -99999999 -> `int`; 1000000000, -999999999, 2147483647 -> `bigint`.
#[tokio::test]
async fn int_parameter_type_like_mysqlclient_literal() {
    let Some(mut tx) = tx().await else {
        return;
    };
    let cases = [
        (5, "int"),
        (-5, "int"),
        (0, "int"),
        (999_999_999, "int"),
        (-99_999_999, "int"),
        (1_000_000_000, "bigint"),
        (-999_999_999, "bigint"),
        (2_147_483_647, "bigint"),
        (i64::MAX, "bigint"),
    ];
    for (v, ty) in cases {
        let e = karat_db::execute(
            &mut tx,
            "insert into `tabKT UUID` (`name`, `title`) values (?, ?)",
            &[Value::Int(v), Value::from("x")],
        )
        .await
        .unwrap_err();
        let msg = e.to_string();
        assert!(
            msg.contains(&format!("Cannot cast '{ty}' as 'uuid'")),
            "{v}: {msg}"
        );
        let e = karat_db::sql(
            &mut tx,
            "select `name` from `tabKT UUID` where `name` = ?",
            &[Value::Int(v)],
        )
        .await
        .unwrap_err();
        let msg = e.to_string();
        assert!(
            msg.contains(&format!(
                "Illegal parameter data types uuid and {ty} for operation '='"
            )),
            "{v}: {msg}"
        );
    }
    tx.rollback_and_chain().await.unwrap();
}
