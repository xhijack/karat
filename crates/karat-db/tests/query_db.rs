//! Mesin query list terhadap MariaDB nyata (FR-DB-1, FR-DB-3, FR-DB-5): SQL hasil sea-query dijalankan di
//! tabel `tabKT Simple` snapshot, termasuk prefiks `SET STATEMENT max_statement_time` `get_count`, filter
//! `_assign` ber-ESCAPE, dan `_comment_count`.
//!
//! Butuh DB pribadi berisi snapshot (bukan `karat_dev`):
//!
//! ```text
//! KARAT_DB=karat_s7 KARAT_SITES_DIR=var/sites-s7 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s7 cargo test -p karat-db --test query_db
//! ```
//!
//! Tulisan hanya di transaksi uji yang di-rollback. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use indexmap::IndexMap;
use karat_core::{BoxFuture, DocMeta, MetaRow, Tx, Value};
use karat_db::query::{
    CondPlan, CondRequest, DatabaseQuery, DocPlan, DocPlanRequest, ExecuteArgs, PermPlan,
    PermTable, PlanRequest, PlanType, QueryEnv, QueryPermission, QueryResult,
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

/// Meta KT Simple (fixture `karat_fixtures`) yang cukup untuk mesin query.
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

/// Lingkungan uji: meta buatan tangan, kolom dari `information_schema`, permission Administrator
/// (`administrator_doc_plan`) bila `admin`.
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
        panic!("bukan objek")
    };
    ExecuteArgs::from_kwargs(m).unwrap()
}

#[tokio::test]
async fn query_list_terhadap_mariadb() {
    let Some(tx) = tx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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

    // Body list view Desk (HAR) dipersempit ke seed.
    let rows = dq
        .execute(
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

    // IFNULL compat, between creation (Datetime diperluas ke akhir hari), is not set.
    let rows = dq
        .execute(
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

    // `_assign`/`_comments` diisi di transaksi uji: LIKE ber-ESCAPE dan `_comment_count`.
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
        .execute(
            &mut env,
            &args(json!({
                "fields": ["name", "_assign"],
                "filters": {"_assign": "Administrator"},
                "with_comment_count": 1,
            })),
        )
        .await
        .unwrap();
    assert_eq!(names(&rows), ["kt-simple-seed-1"]);
    assert_eq!(rows[0]["_comment_count"], Value::Int(2));
    let rows = dq
        .execute(
            &mut env,
            &args(json!({
                "fields": ["name"],
                "filters": [["name", "like", "kt-simple-seed-%"], ["_assign", "not in", ["Administrator"]]],
            })),
        )
        .await
        .unwrap();
    assert_eq!(names(&rows), ["kt-simple-seed-3", "kt-simple-seed-2"]);

    // `get_count`: subquery COUNT(*) dengan prefiks batas waktu MariaDB.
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

    // `frappe.get_all` tanpa permission (dipakai `add_user_info`).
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
