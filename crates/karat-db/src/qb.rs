//! `sea-query` bridge (D-6, D5 SPEC): SQL with dynamic identifiers is built by `sea_query` and then run
//! through [`crate::sql`] in the request transaction. Values always become bind parameters (`?`) and are never
//! inserted into the SQL text (NFR-1). The caller must have matched identifiers (tables, columns) against meta
//! (FR-DB-4); sea-query quotes them with backticks.

use crate::{DbError, Result, Row, Tx};
use karat_core::Value;
use sea_query::{MysqlQueryBuilder, QueryStatementWriter};

/// MariaDB SQL text and bind parameters of one sea-query statement.
pub fn build<S: QueryStatementWriter>(stmt: &S) -> Result<(String, Vec<Value>)> {
    let (sql, values) = stmt.build(MysqlQueryBuilder);
    let params = values
        .0
        .into_iter()
        .map(to_value)
        .collect::<Result<Vec<_>>>()?;
    Ok((sql, params))
}

/// Run a sea-query SELECT in the request transaction.
pub async fn select<S: QueryStatementWriter>(tx: &mut Tx, stmt: &S) -> Result<Vec<Row>> {
    let (sql, params) = build(stmt)?;
    crate::sql(tx, &sql, &params).await
}

/// A sea-query bind value to a Karat [`Value`]. Variants outside the basic types (`with-*` features that Karat does
/// not use) are rejected, not silently converted.
fn to_value(v: sea_query::Value) -> Result<Value> {
    use sea_query::Value as Q;
    #[allow(unreachable_patterns)]
    let out = match v {
        Q::Bool(b) => b.map_or(Value::Null, |b| Value::Int(i64::from(b))),
        Q::TinyInt(i) => i.map_or(Value::Null, |i| Value::Int(i64::from(i))),
        Q::SmallInt(i) => i.map_or(Value::Null, |i| Value::Int(i64::from(i))),
        Q::Int(i) => i.map_or(Value::Null, |i| Value::Int(i64::from(i))),
        Q::BigInt(i) => i.map_or(Value::Null, Value::Int),
        Q::TinyUnsigned(i) => i.map_or(Value::Null, |i| Value::Int(i64::from(i))),
        Q::SmallUnsigned(i) => i.map_or(Value::Null, |i| Value::Int(i64::from(i))),
        Q::Unsigned(i) => i.map_or(Value::Null, |i| Value::Int(i64::from(i))),
        // Integers 2^63..2^64-1 from a filter (`Json::Number` u64): pypika writes them as integer literals and MariaDB
        // compares them numerically, so they are bound as `BIGINT UNSIGNED` through
        // `Value::Json(Number)` ([`crate::bind_value`], QRY-5).
        Q::BigUnsigned(i) => match i {
            None => Value::Null,
            Some(u) => match i64::try_from(u) {
                Ok(i) => Value::Int(i),
                Err(_) => Value::Json(serde_json::Value::from(u)),
            },
        },
        Q::Float(f) => f.map_or(Value::Null, |f| Value::Float(f64::from(f))),
        Q::Double(f) => f.map_or(Value::Null, Value::Float),
        Q::String(s) => s.map_or(Value::Null, Value::Str),
        Q::Char(c) => c.map_or(Value::Null, |c| Value::Str(c.to_string())),
        other => return Err(DbError::UnsupportedBind(format!("{other:?}"))),
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{Alias, Asterisk, Expr, ExprTrait, Order, Query};

    #[test]
    fn select_child_meta() {
        let stmt = Query::select()
            .column(Asterisk)
            .from(Alias::new("tabDocField"))
            .and_where(Expr::col("parent").eq("KT Simple"))
            .and_where(Expr::col("parenttype").eq("DocType"))
            .order_by("idx", Order::Asc)
            .to_owned();
        let (sql, params) = build(&stmt).unwrap();
        assert_eq!(
            sql,
            "SELECT * FROM `tabDocField` WHERE `parent` = ? AND `parenttype` = ? ORDER BY `idx` ASC"
        );
        assert_eq!(params, [Value::from("KT Simple"), Value::from("DocType")]);
    }

    /// QRY-5: values 2^63..2^64-1 are no longer rejected with `UnsupportedBind`.
    #[test]
    fn big_unsigned_outside_i64() {
        let stmt = Query::select()
            .column("qty")
            .from(Alias::new("tabKT Simple"))
            .and_where(Expr::col("qty").lt(9_223_372_036_854_775_808u64))
            .and_where(Expr::col("qty").ne(5u64))
            .to_owned();
        let (_, params) = build(&stmt).unwrap();
        assert_eq!(
            params,
            [
                Value::Json(serde_json::json!(9_223_372_036_854_775_808u64)),
                Value::Int(5)
            ]
        );
    }

    #[test]
    fn identifiers_are_quoted() {
        let stmt = Query::select()
            .column("creation")
            .from(Alias::new("tabA`b"))
            .order_by("creation", Order::Desc)
            .limit(1)
            .to_owned();
        let (sql, params) = build(&stmt).unwrap();
        assert_eq!(
            sql,
            "SELECT `creation` FROM `tabA``b` ORDER BY `creation` DESC LIMIT ?"
        );
        assert_eq!(params, [Value::Int(1)]);
    }
}
