//! Karat's `frappe.db` utilities (`karat_db::query::dbutil`, FR-DB-6, FR-DB-7, stage M2 S7) compared with the
//! oracle output on the same snapshot (`tests/data/dbutil.oracle.json`, generator
//! `tests/data/gen_dbutil_oracle.py`), plus the write paths (`set_value`, `set_single_value`, `delete`, savepoint)
//! in a test transaction that is rolled back.
//!
//! Needs a private DB with the snapshot (not `karat_dev`):
//!
//! ```text
//! KARAT_DB=karat_m2s07 KARAT_SITES_DIR=var/sites-karat_m2s07 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m2s07 cargo test -p karat-meta --test dbutil_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, FrappeError, RequestHead, SystemClock, Value};
use karat_db::query::QueryOutput;
use karat_db::query::dbutil::{
    self, OneValue, OrderBy, SetOpts, SingleFields, SingleOpts, Values, ValuesOpts,
};
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

/// Python type tag as in `gen_dbutil_oracle.py:tag`.
fn tag(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Int(i) => json!({ "int": i }),
        Value::Float(f) => json!({ "float": f }),
        Value::Str(s) => Json::String(s.clone()),
        Value::Date(_) => json!({ "date": v.to_json() }),
        Value::Datetime(_) => json!({ "datetime": v.to_json() }),
        Value::Time(d) => json!({ "timedelta_us": d.whole_microseconds() as i64 }),
        Value::Json(j) => j.clone(),
    }
}

fn tag_row(r: &karat_db::Row) -> Json {
    json!({ "dict": r.iter().map(|(k, v)| json!([k, tag(v)])).collect::<Vec<_>>() })
}

fn tag_output(o: &QueryOutput) -> Json {
    json!({ "list": match o {
        QueryOutput::Dicts(rows) => rows.iter().map(tag_row).collect::<Vec<_>>(),
        QueryOutput::Lists(rows) => rows
            .iter()
            .map(|r| json!({ "list": r.iter().map(tag).collect::<Vec<_>>() }))
            .collect(),
        QueryOutput::Pluck(vals) => vals.iter().map(tag).collect(),
    }})
}

fn tag_values(v: &Values) -> Json {
    match v {
        Values::None => Json::Null,
        Values::EmptyDict => json!({ "dict": [] }),
        Values::Rows(o) => tag_output(o),
    }
}

fn tag_one(v: Option<&OneValue>) -> Json {
    match v {
        None => Json::Null,
        Some(OneValue::Dict(r)) => tag_row(r),
        Some(OneValue::Tuple(t)) => json!({ "list": t.iter().map(tag).collect::<Vec<_>>() }),
        Some(OneValue::Scalar(s)) => tag(s),
    }
}

fn values_opts(a: &Json) -> ValuesOpts<'_> {
    let b = |k: &str| a.get(k).and_then(Json::as_bool).unwrap_or(false);
    ValuesOpts {
        ignore: b("ignore"),
        as_dict: b("as_dict"),
        order_by: match a.get("order_by").and_then(Json::as_str) {
            Some(s) => OrderBy::By(s),
            None => OrderBy::Default,
        },
        update: a.get("update"),
        pluck: b("pluck"),
        distinct: b("distinct"),
        ..ValuesOpts::default()
    }
}

/// One fixture case through Karat's `dbutil`: a tagged result or the error `{exc, msg}`.
async fn run_case(ctx: &mut Ctx, case: &Json) -> Json {
    let db_name = ctx.site.config.db_name().unwrap_or("").to_owned();
    let a = &case["args"];
    let mut log = Vec::new();
    let mut env = CtxEnv::new(ctx);
    let doctype = a.get("doctype").and_then(Json::as_str).unwrap_or("");
    let filters = a.get("filters").filter(|f| !f.is_null());
    let fieldname = a.get("fieldname").cloned().unwrap_or(json!("name"));
    let res: Result<Json, karat_db::query::QueryError> = match case["fn"].as_str().unwrap() {
        "get_value" => dbutil::get_value(
            &mut env,
            doctype,
            filters,
            &fieldname,
            &values_opts(a),
            &mut log,
        )
        .await
        .map(|v| tag_one(v.as_ref())),
        "get_values" => dbutil::get_values(
            &mut env,
            doctype,
            filters,
            &fieldname,
            &values_opts(a),
            &mut log,
        )
        .await
        .map(|v| tag_values(&v)),
        "get_values_from_single" => {
            let fields = match &a["fields"] {
                Json::Array(items) => SingleFields::List(items),
                _ => SingleFields::Star,
            };
            let opts = SingleOpts {
                as_dict: a["as_dict"].as_bool().unwrap_or(false),
                ..SingleOpts::default()
            };
            dbutil::get_values_from_single(&mut env, fields, filters, doctype, &opts, &mut log)
                .await
                .map(|v| tag_values(&v))
        }
        "get_singles_dict" => {
            let cast = a["cast"].as_bool().unwrap_or(false);
            dbutil::get_singles_dict(&mut env, doctype, cast, false, &mut log)
                .await
                .map(|r| tag_row(&r))
        }
        "get_single_value" => {
            let f = a["fieldname"].as_str().unwrap();
            dbutil::get_single_value(&mut env, doctype, f, true, &mut log)
                .await
                .map(|v| tag(&v))
        }
        "exists" => {
            let dn = a.get("dn").filter(|d| !d.is_null());
            dbutil::exists(&mut env, &a["dt"], dn, false, &mut log)
                .await
                .map(|v| tag_one(v.as_ref()))
        }
        "count" => {
            let distinct = a["distinct"].as_bool().unwrap_or(true);
            dbutil::count(&mut env, doctype, filters, distinct, false, &mut log)
                .await
                .map(|v| tag(&v))
        }
        "a_row_exists" => dbutil::a_row_exists(&mut env, doctype)
            .await
            .map(|b| json!({ "bool": b })),
        other => panic!("unknown function {other}"),
    };
    match res {
        Ok(v) => json!({ "res": v }),
        Err(e) => {
            let e = FrappeError::from(e);
            json!({ "err": { "exc": e.exc.name(), "msg": e.message.replace(&db_name, "<db>") } })
        }
    }
}

#[tokio::test]
async fn dbutil_matches_oracle() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/dbutil.oracle.json");
    let cases: Vec<Json> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut failures = Vec::new();
    for case in &cases {
        let got = run_case(&mut ctx, case).await;
        let want = match (case.get("res"), case.get("err")) {
            (Some(r), _) => json!({ "res": r }),
            (_, Some(e)) => json!({ "err": e }),
            _ => panic!("case without a result: {case}"),
        };
        if got != want {
            failures.push(format!(
                "{} {}\n  oracle: {want}\n  karat:  {got}",
                case["fn"], case["args"]
            ));
        }
    }
    ctx.db.rollback_and_chain().await.unwrap();
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

/// Write paths in a test transaction that is rolled back: `set_single_value`, `set_value`, `delete`, savepoint, and
/// `value_cache`.
#[tokio::test]
async fn write_and_savepoint_rolled_back() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let site = ctx.site.clone();
    let mut log = Vec::new();
    {
        let mut env = CtxEnv::new(&mut ctx);
        // Cached get_single_value: the old value stays until the cache is cleared.
        let before =
            dbutil::get_single_value(&mut env, "KT Single", "company_name", true, &mut log)
                .await
                .unwrap();
        assert_eq!(before, Value::from("PT Karat Fixture"));
        dbutil::set_single_value(
            &mut env,
            &site,
            "KT Single",
            &[
                ("company_name".into(), Value::from("PT Ubah")),
                ("enabled".into(), Value::from("false")),
            ],
            &SetOpts {
                modified: Some("2026-12-08 01:02:03.000004"),
                ..SetOpts::default()
            },
            &mut log,
        )
        .await
        .unwrap();
        let raw = dbutil::get_singles_dict(&mut env, "KT Single", false, false, &mut log)
            .await
            .unwrap();
        assert_eq!(raw.get("company_name"), Some(&Value::from("PT Ubah")));
        assert_eq!(raw.get("enabled"), Some(&Value::from("0")));
        assert_eq!(
            raw.get("modified"),
            Some(&Value::from("2026-12-08 01:02:03.000004"))
        );
        assert_eq!(raw.get("modified_by"), Some(&Value::from("Administrator")));
        // `value_cache` still holds the old value (the same upstream: set_single_value does not touch it).
        let cached =
            dbutil::get_single_value(&mut env, "KT Single", "company_name", true, &mut log)
                .await
                .unwrap();
        assert_eq!(cached, Value::from("PT Karat Fixture"));
        let fresh =
            dbutil::get_single_value(&mut env, "KT Single", "company_name", false, &mut log)
                .await
                .unwrap();
        assert_eq!(fresh, Value::from("PT Ubah"));

        // Ordinary set_value + savepoint.
        env_tx(&mut env).savepoint("sp_s7").await.unwrap();
        dbutil::set_value(
            &mut env,
            &site,
            "KT Simple",
            Some(&json!("kt-simple-seed-1")),
            &[("title".into(), Value::from("Diubah"))],
            &SetOpts {
                update_modified: false,
                ..SetOpts::default()
            },
            &mut log,
        )
        .await
        .unwrap();
        let t = dbutil::get_value(
            &mut env,
            "KT Simple",
            Some(&json!("kt-simple-seed-1")),
            &json!("title"),
            &ValuesOpts::default(),
            &mut log,
        )
        .await
        .unwrap();
        assert_eq!(t, Some(OneValue::Scalar(Value::from("Diubah"))));
        env_tx(&mut env).rollback_to("sp_s7").await.unwrap();
        env_tx(&mut env).release_savepoint("sp_s7").await.unwrap();
        let t = dbutil::get_value(
            &mut env,
            "KT Simple",
            Some(&json!("kt-simple-seed-1")),
            &json!("title"),
            &ValuesOpts::default(),
            &mut log,
        )
        .await
        .unwrap();
        assert_eq!(t, Some(OneValue::Scalar(Value::from("Alpha"))));

        // Unknown SET column: imitated 1054 'SET'; filter on an unknown column: 'WHERE'.
        let e = dbutil::set_value(
            &mut env,
            &site,
            "KT Simple",
            Some(&json!({"nope2": 1})),
            &[("nope1".into(), Value::Int(1))],
            &SetOpts::default(),
            &mut log,
        )
        .await
        .unwrap_err();
        assert_eq!(
            FrappeError::from(e).exception_line(),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'nope1' in 'SET'\")"
        );
        let e = dbutil::delete(&mut env, "KT Simple", Some(&json!({"nope2": 1})), &mut log)
            .await
            .unwrap_err();
        assert_eq!(
            FrappeError::from(e).exception_line(),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'nope2' in 'WHERE'\")"
        );
        let n = dbutil::delete(
            &mut env,
            "KT Simple",
            Some(&json!([["name", "like", "kt-m2-00%"]])),
            &mut log,
        )
        .await
        .unwrap();
        assert_eq!(n, 9);
        let c = dbutil::count(
            &mut env,
            "KT Simple",
            Some(&json!([["name", "like", "kt-m2-%"]])),
            true,
            false,
            &mut log,
        )
        .await
        .unwrap();
        assert_eq!(c, Value::Int(31));
        // Single through set_value (dn None): goes to set_single_value; not a Single: no effect.
        dbutil::set_value(
            &mut env,
            &site,
            "KT Single",
            None,
            &[("max_items".into(), Value::Int(7))],
            &SetOpts::default(),
            &mut log,
        )
        .await
        .unwrap();
        let m = dbutil::get_single_value(&mut env, "KT Single", "max_items", false, &mut log)
            .await
            .unwrap();
        assert_eq!(m, Value::Int(7));
        dbutil::set_value(
            &mut env,
            &site,
            "KT Simple",
            None,
            &[("title".into(), Value::from("x"))],
            &SetOpts::default(),
            &mut log,
        )
        .await
        .unwrap();
    }
    ctx.db.rollback_and_chain().await.unwrap();
    assert!(ctx.db.value_cache().is_empty());
    let mut env = CtxEnv::new(&mut ctx);
    let v = dbutil::get_single_value(&mut env, "KT Single", "company_name", true, &mut log)
        .await
        .unwrap();
    assert_eq!(v, Value::from("PT Karat Fixture"));
    env_tx(&mut env).rollback_and_chain().await.unwrap();
}

fn env_tx<'a>(env: &'a mut CtxEnv<'_>) -> &'a mut karat_core::Tx {
    use karat_db::query::QueryEnv;
    env.tx()
}
