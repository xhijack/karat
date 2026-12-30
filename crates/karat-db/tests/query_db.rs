//! List query engine against a real MariaDB (FR-DB-1, FR-DB-3, FR-DB-5): the SQL from sea-query runs on the snapshot's
//! `tabKT Simple` table, including the `SET STATEMENT max_statement_time` prefix of `get_count`, `_assign` filters
//! with ESCAPE, and `_comment_count`.
//!
//! Needs a private DB that holds the snapshot (not `karat_dev`):
//!
//! ```text
//! KARAT_DB=karat_s7 KARAT_SITES_DIR=var/sites-s7 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s7 cargo test -p karat-db --test query_db
//! ```
//!
//! Writes only happen in test transactions that are rolled back. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use indexmap::IndexMap;
use karat_core::{BoxFuture, DocMeta, MetaRow, Tx, Value};
use karat_db::query::{
    CondPlan, CondRequest, DatabaseQuery, DocPlan, DocPlanRequest, ExecuteArgs, PermPlan,
    PermTable, PlanRequest, PlanType, QueryEnv, QueryError, QueryPermission, QueryResult,
    administrator_doc_plan, run_list,
};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

fn row(doctype: &str, pairs: &[(&str, Value)]) -> MetaRow {
    let mut v = IndexMap::new();
    for (k, val) in pairs {
        v.insert((*k).to_owned(), val.clone());
    }
    MetaRow::new(doctype, v)
}

/// Meta of KT Simple (fixture `karat_fixtures`), enough for the query engine.
fn kt_simple() -> DocMeta {
    let mut m = DocMeta::new("KT Simple");
    m.set_attr("sort_field", Value::from("creation"));
    m.set_attr("sort_order", Value::from("DESC"));
    for (f, ft, level) in [
        ("title", "Data", 0),
        ("qty", "Int", 0),
        ("rate", "Currency", 0),
        ("amount", "Currency", 0),
        ("status", "Select", 0),
        ("posting_date", "Date", 0),
        ("user", "Link", 0),
        ("notes", "Text Editor", 0),
        ("secret_note", "Data", 1),
    ] {
        m.fields.push(row(
            "DocField",
            &[
                ("fieldname", Value::from(f)),
                ("fieldtype", Value::from(ft)),
                ("permlevel", Value::Int(level)),
            ],
        ));
    }
    for level in [0, 1] {
        m.permissions.push(row(
            "DocPerm",
            &[
                ("role", Value::from("System Manager")),
                ("permlevel", Value::Int(level)),
                ("read", Value::Int(1)),
            ],
        ));
    }
    m
}

async fn tx() -> Option<Tx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    Some(Tx::new(site.pool.clone()))
}

async fn columns(tx: &mut Tx, doctype: &str) -> Vec<String> {
    karat_db::sql(
        tx,
        "SELECT `column_name` FROM `information_schema`.`columns` \
         WHERE `table_schema` = DATABASE() AND `table_name` = ? ORDER BY `ordinal_position`",
        &[Value::from(format!("tab{doctype}"))],
    )
    .await
    .unwrap()
    .into_iter()
    .filter_map(|r| {
        r.into_values()
            .next()
            .and_then(|v| v.as_str().map(str::to_owned))
    })
    .collect()
}

/// Test environment: hand-made meta, columns from `information_schema`, Administrator permissions
/// (`administrator_doc_plan`) if `admin`.
struct DbEnv {
    tx: Tx,
    metas: Vec<Arc<DocMeta>>,
    admin: bool,
}

impl QueryEnv for DbEnv {
    fn meta<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>> {
        Box::pin(async move { Ok(self.metas.iter().find(|m| m.name == doctype).cloned()) })
    }

    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>> {
        Box::pin(async move {
            let cols = columns(&mut self.tx, doctype).await;
            Ok((!cols.is_empty()).then(|| Arc::new(cols)))
        })
    }

    fn tx(&mut self) -> &mut Tx {
        &mut self.tx
    }

    fn session_user(&self) -> &str {
        "Administrator"
    }

    fn now(&self) -> QueryResult<time::PrimitiveDateTime> {
        Ok(time::PrimitiveDateTime::new(
            time::Date::from_calendar_date(2026, time::Month::December, 7).unwrap(),
            time::Time::MIDNIGHT,
        ))
    }

    fn first_day_of_week(&self) -> time::Weekday {
        time::Weekday::Sunday
    }

    fn perm(&mut self) -> Option<&mut dyn QueryPermission> {
        if self.admin { Some(self) } else { None }
    }
}

impl QueryPermission for DbEnv {
    fn user(&self) -> &str {
        "Administrator"
    }

    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>> {
        Box::pin(async move {
            Ok(PermPlan {
                user: "Administrator".into(),
                doctype: req.doctype.into(),
                parent_doctype: None,
                has_select: true,
                permission_doctype: req.doctype.into(),
                permission_table: PermTable::Own,
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            })
        })
    }

    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>> {
        Box::pin(async move {
            let meta = self
                .metas
                .iter()
                .find(|m| m.name == req.doctype)
                .unwrap()
                .clone();
            Ok(Arc::new(administrator_doc_plan(&meta, req.doctype)))
        })
    }

    fn conditions<'a>(&'a mut self, _req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>> {
        Box::pin(async move { Ok(CondPlan::Unrestricted) })
    }
}

fn names(rows: &[karat_db::Row]) -> Vec<String> {
    rows.iter()
        .map(|r| r["name"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn args(pairs: Json) -> ExecuteArgs {
    let Json::Object(m) = pairs else {
        panic!("not an object")
    };
    ExecuteArgs::from_kwargs(m).unwrap()
}

#[tokio::test]
async fn list_queries_against_mariadb() {
    let Some(tx) = tx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut env = DbEnv {
        tx,
        metas: vec![Arc::new(kt_simple())],
        admin: true,
    };
    let dq = DatabaseQuery {
        doctype: "KT Simple",
    };

    // Body of the Desk list view (HAR), narrowed to the seed.
    let rows = dq
        .execute_dicts(
            &mut env,
            &args(json!({
                "fields": ["`tabKT Simple`.`name`", "`tabKT Simple`.`title`", "`tabKT Simple`.`rate`"],
                "filters": [["KT Simple", "name", "like", "kt-simple-seed-%"]],
                "order_by": "`tabKT Simple`.`creation` desc",
                "start": 0,
                "page_length": 20,
                "with_comment_count": "1",
            })),
        )
        .await
        .unwrap();
    assert_eq!(
        names(&rows),
        ["kt-simple-seed-3", "kt-simple-seed-2", "kt-simple-seed-1"]
    );
    assert_eq!(
        rows[0].keys().collect::<Vec<_>>(),
        ["name", "title", "rate", "_comment_count"]
    );
    assert_eq!(rows[0]["rate"], Value::Float(3000.5));

    // compat IFNULL, between on creation (Datetime extended to the end of the day), is not set.
    let rows = dq
        .execute_dicts(
            &mut env,
            &args(json!({
                "fields": ["name"],
                "filters": [
                    ["name", "like", "kt-simple-seed-%"],
                    ["title", "!=", "Beta"],
                    ["creation", "between", ["2026-12-07", "2026-12-07"]],
                    ["user", "is", "not set"],
                    ["status", "not in", [null, "Closed"]],
                ],
                "order_by": "name asc",
            })),
        )
        .await
        .unwrap();
    assert_eq!(names(&rows), ["kt-simple-seed-1", "kt-simple-seed-3"]);

    // `_assign`/`_comments` are set in the test transaction: LIKE with ESCAPE and `_comment_count`.
    karat_db::execute(
        &mut env.tx,
        "UPDATE `tabKT Simple` SET `_assign` = ?, `_comments` = ? WHERE `name` = ?",
        &[
            Value::from("[\"Administrator\"]"),
            Value::from("[{\"comment\": \"a\"}, {\"comment\": \"b\"}]"),
            Value::from("kt-simple-seed-1"),
        ],
    )
    .await
    .unwrap();
    let rows = dq
        .execute_dicts(
            &mut env,
            &args(json!({
                "fields": ["name", "_assign"],
                // Fixture v4 (G1): `kt4-simple-tag-1` also has Administrator in `_assign`; limited to the v1 seed rows.
                "filters": {"_assign": "Administrator", "name": ["like", "kt-simple-seed-%"]},
                "with_comment_count": 1,
            })),
        )
        .await
        .unwrap();
    assert_eq!(names(&rows), ["kt-simple-seed-1"]);
    assert_eq!(rows[0]["_comment_count"], Value::Int(2));
    let rows = dq
        .execute_dicts(
            &mut env,
            &args(json!({
                "fields": ["name"],
                "filters": [["name", "like", "kt-simple-seed-%"], ["_assign", "not in", ["Administrator"]]],
            })),
        )
        .await
        .unwrap();
    assert_eq!(names(&rows), ["kt-simple-seed-3", "kt-simple-seed-2"]);

    // `get_count`: COUNT(*) subquery with MariaDB's time limit prefix.
    let partial = dq
        .get_query(
            &mut env,
            &args(json!({
                "fields": ["`tabKT Simple`.name"],
                "filters": [["name", "like", "kt-simple-seed-%"]],
                "order_by": null,
                "limit": 1001,
            })),
        )
        .await
        .unwrap()
        .unwrap();
    let (sql, params) = karat_db::qb::build(&partial.count_statement()).unwrap();
    let timed = format!("SET STATEMENT max_statement_time=1 FOR {sql}");
    let rows = karat_db::sql(&mut env.tx, &timed, &params).await.unwrap();
    assert_eq!(rows[0].values().next(), Some(&Value::Int(3)));

    // `frappe.get_all` without permissions (used by `add_user_info`).
    env.admin = false;
    let rows = run_list(
        &mut env,
        "KT Simple",
        ExecuteArgs::new()
            .set(
                "filters",
                json!({"name": ["in", ["kt-simple-seed-2", "x"]]}),
            )
            .set("fields", json!(["name", "qty"])),
    )
    .await
    .unwrap();
    assert_eq!(names(&rows), ["kt-simple-seed-2"]);
    assert_eq!(rows[0]["qty"], Value::Int(2));

    env.tx.rollback_and_chain().await.unwrap();
}

/// The nodes from a nested set operator also count as filter values: the query is rejected while it is being built,
/// before all of its conditions contain every node.
#[tokio::test]
async fn nested_set_nodes_are_counted() {
    let Some(tx) = tx().await else {
        return;
    };
    let mut env = DbEnv {
        tx,
        metas: vec![Arc::new(DocMeta::new("KT Tree"))],
        admin: true,
    };
    let values = |n: i64| {
        let of = |i: i64| format!("('karat-uji-{i}', {}, {})", 1_000_000 + i, 2_000_000 - i);
        (0..=n).map(of).collect::<Vec<_>>().join(", ")
    };
    karat_db::execute(
        &mut env.tx,
        &format!(
            "INSERT INTO `tabKT Tree` (`name`, `lft`, `rgt`) VALUES {}",
            values(200)
        ),
        &[],
    )
    .await
    .unwrap();
    let dq = DatabaseQuery { doctype: "KT Tree" };
    let list = |n: usize| {
        args(json!({
            "fields": ["name"],
            "filters": vec![json!(["name", "descendants of", "karat-uji-0"]); n],
        }))
    };
    let rows = dq.execute_dicts(&mut env, &list(3)).await.unwrap();
    assert_eq!(rows.len(), 200);
    // 200 nodes per condition.
    assert!(dq.get_query(&mut env, &list(300)).await.is_ok());
    let e = dq.get_query(&mut env, &list(400)).await.unwrap_err();
    assert!(
        matches!(&e, QueryError::Limit(e) if e.http_status_code() == 417),
        "{e:?}"
    );
    env.tx.rollback_and_chain().await.unwrap();
}

/// Child queries for the same Table field overwrite each other: only the last one runs, at the position of the first
/// key.
#[tokio::test]
async fn repeated_child_query_runs_once() {
    let Some(tx) = tx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut parent = DocMeta::new("KT Parent");
    for (f, ft, options) in [
        ("title", "Data", ""),
        ("items", "Table", "KT Child"),
        ("more_items", "Table", "KT Child"),
    ] {
        parent.fields.push(row(
            "DocField",
            &[
                ("fieldname", Value::from(f)),
                ("fieldtype", Value::from(ft)),
                ("options", Value::from(options)),
            ],
        ));
    }
    let mut child = DocMeta::new("KT Child");
    child.set_attr("istable", Value::Int(1));
    let mut env = DbEnv {
        tx,
        metas: vec![Arc::new(parent), Arc::new(child)],
        admin: true,
    };
    for sql in [
        "INSERT INTO `tabKT Parent` (`name`, `creation`) VALUES ('karat-uji-anak', NOW(6))",
        "INSERT INTO `tabKT Child` (`name`, `idx`, `parent`, `parenttype`, `parentfield`) VALUES \
         ('karat-uji-anak-1', 1, 'karat-uji-anak', 'KT Parent', 'items')",
    ] {
        karat_db::execute(&mut env.tx, sql, &[]).await.unwrap();
    }
    let run = |fields: Json| {
        args(json!({
            "fields": fields, "filters": {"name": "karat-uji-anak"}, "ignore_permissions": true,
        }))
    };
    let dq = DatabaseQuery {
        doctype: "KT Parent",
    };
    let count = "SHOW SESSION STATUS LIKE 'Com_stmt_execute'";
    let mut executed = Vec::new();
    for repeat in [1, 50] {
        let mut fields = vec![json!("name")];
        fields.extend((0..repeat).map(|_| json!({"items": ["idx"]})));
        fields.push(json!({"more_items": ["idx"]}));
        fields.push(json!({"items": ["name"]}));
        let mut at = Vec::new();
        let mut rows = Vec::new();
        for step in 0..2 {
            let status = karat_db::sql(&mut env.tx, count, &[]).await.unwrap();
            at.push(status[0]["Value"].as_str().unwrap().parse::<i64>().unwrap());
            if step == 0 {
                rows = dq
                    .execute_dicts(&mut env, &run(json!(fields)))
                    .await
                    .unwrap();
            }
        }
        executed.push(at[1] - at[0]);
        assert_eq!(
            serde_json::to_string(
                &rows[0]
                    .iter()
                    .map(|(k, v)| (k, v.to_json()))
                    .collect::<Vec<_>>()
            )
            .unwrap(),
            r#"[["name","karat-uji-anak"],["items",[{"name":"karat-uji-anak-1"}]],["more_items",[]]]"#
        );
    }
    assert_eq!(executed[0], executed[1]);
    env.tx.rollback_and_chain().await.unwrap();
}

/// M2-D8: the text of the 1054 imitation (`table_columns` allowlist) equals the MariaDB 11.8 text if the same SQL is
/// sent to the server, for every clause and for which column is reported if there are several unknown columns.
#[tokio::test]
async fn emulated_1054_matches_server() {
    use karat_db::query::ast::{Dir, Join, JoinKind, Select, Selected, TableRef, Term};
    use karat_db::query::mysqldb::{TableColumns, check_columns};

    let Some(tx) = tx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut env = DbEnv {
        tx,
        metas: vec![Arc::new(kt_simple())],
        admin: false,
    };
    let mut cols = TableColumns::new();
    cols.insert(
        "tabKT Simple".into(),
        Arc::new(columns(&mut env.tx, "KT Simple").await),
    );
    cols.insert(
        "tab_User_1".into(),
        Arc::new(columns(&mut env.tx, "User").await),
    );

    // Compare the imitation with the server error for the same SQL.
    async fn same(env: &mut DbEnv, q: &Select, cols: &TableColumns, label: &str) {
        let mimic = check_columns(q, cols).map_err(karat_core::FrappeError::from);
        let (sql, params) = karat_db::qb::build(&q.statement()).unwrap();
        let server = karat_db::sql(&mut env.tx, &sql, &params)
            .await
            .map(|_| ())
            .map_err(karat_core::FrappeError::from);
        assert_eq!(
            mimic.as_ref().map_err(|e| e.exception_line()),
            server.as_ref().map_err(|e| e.exception_line()),
            "{label}: {sql}"
        );
    }

    let main = TableRef::doctype("KT Simple");
    let user = TableRef::aliased("User", "tab_User_1");
    let col = |n: &str| Term::col(&main, n);
    let base = || {
        let mut q = Select::new("KT Simple");
        q.select.push(Selected {
            term: Term::col(&main, "name"),
            alias: Some("n".into()),
        });
        q
    };

    // One clause per case, then combinations for the reporting order.
    let mut q = base();
    q.select.push(Selected {
        term: col("nopeS1"),
        alias: None,
    });
    q.select.push(Selected {
        term: col("nopeS2"),
        alias: None,
    });
    q.wheres.push(col("nopeW").eq(Term::val(1)));
    q.order_by.push((col("nopeO"), Dir::Desc));
    q.group_by.push(col("nopeG"));
    same(
        &mut env,
        &q,
        &cols,
        "SELECT two columns + WHERE + ORDER + GROUP",
    )
    .await;
    q.select.truncate(1);
    same(&mut env, &q, &cols, "WHERE + ORDER + GROUP").await;
    q.wheres = vec![
        col("title").if_null(Term::val("")).eq(Term::val("x")),
        col("nopeW1").eq(Term::val(1)),
        col("nopeW2").eq(Term::val(2)),
    ];
    same(&mut env, &q, &cols, "second and third WHERE").await;
    q.wheres.clear();
    same(&mut env, &q, &cols, "ORDER BY before GROUP BY").await;
    q.order_by = vec![
        (Term::bare("n"), Dir::Asc),
        (Term::bare("TITLE"), Dir::Desc),
    ];
    same(
        &mut env,
        &q,
        &cols,
        "alias and column that differ in letter case in ORDER BY",
    )
    .await;
    q.group_by = vec![Term::bare("nopeBare")];
    same(&mut env, &q, &cols, "GROUP BY without a table").await;
    q.group_by.clear();
    same(&mut env, &q, &cols, "all columns exist").await;

    // Aliased link join: columns are reported as `table.column`, WHERE before ON, ON before ORDER BY.
    let mut q = base();
    q.joins.push(Join {
        kind: JoinKind::Left,
        table: user.clone(),
        on: Term::col(&user, "name").eq(col("nopeON")),
    });
    q.wheres.push(Term::col(&user, "nopeX").eq(Term::val(1)));
    q.order_by.push((col("nopeO"), Dir::Asc));
    same(&mut env, &q, &cols, "join: WHERE + ON + ORDER").await;
    q.wheres.clear();
    same(&mut env, &q, &cols, "join: ON + ORDER").await;
    q.joins[0].on = Term::col(&user, "name").eq(col("user"));
    same(&mut env, &q, &cols, "join: ORDER").await;
    q.select.push(Selected {
        term: Term::col(&user, "nopeSel"),
        alias: None,
    });
    same(&mut env, &q, &cols, "join: SELECT alias column").await;

    // Column of another table without a join (`` `tabUser`.`name` `` in a KT Simple filter).
    let mut q = base();
    q.wheres
        .push(Term::col(&TableRef::doctype("User"), "name").eq(Term::val("x")));
    same(&mut env, &q, &cols, "foreign table in WHERE").await;

    env.tx.rollback_and_chain().await.unwrap();
}

/// Review M2 finding QRY2-2: `database/mariadb/mysqlclient.py:CONVERSION_MAP` `FIELD_TYPE.DATETIME: get_datetime`, and
/// `utils/data.py:get_datetime` -> `is_invalid_date_string` (text that starts with `0001-01-01`/`0000-00-00`) -> None.
/// Oracle (`bench console`, SELECT only):
/// `frappe.db.sql("select cast('0001-01-01 00:00:00' as datetime) v, cast('0001-01-01 10:00:00' as datetime(6)) w,
/// cast('0001-01-01' as date) d, cast('0001-01-02 00:00:00' as datetime) x, timestamp('0001-01-01') t", as_dict=1)`
/// -> v, w, t None; d date(1,1,1); x datetime(1,1,2). DATE and TIME do not go through get_datetime.
#[tokio::test]
async fn datetime_0001_01_01_becomes_null() {
    let Some(mut tx) = tx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let rows = karat_db::sql(
        &mut tx,
        "SELECT CAST('0001-01-01 00:00:00' AS DATETIME) v, CAST('0001-01-01 10:00:00' AS DATETIME(6)) w, \
         CAST('0001-01-01' AS DATE) d, CAST('0001-01-02 00:00:00' AS DATETIME) x, TIMESTAMP('0001-01-01') t, \
         CAST('0002-01-01 00:00:00' AS DATETIME) y",
        &[],
    )
    .await
    .unwrap();
    let r = &rows[0];
    assert_eq!(r.get("v"), Some(&Value::Null));
    assert_eq!(r.get("w"), Some(&Value::Null));
    assert_eq!(r.get("t"), Some(&Value::Null));
    assert!(matches!(r.get("d"), Some(Value::Date(_))), "{r:?}");
    assert!(matches!(r.get("x"), Some(Value::Datetime(_))), "{r:?}");
    assert!(matches!(r.get("y"), Some(Value::Datetime(_))), "{r:?}");
}
