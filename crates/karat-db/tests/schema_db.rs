//! Schema sync MariaDB (FR-DB-8, docs/m5/plan.md S12, M5-D10 a-b) dibandingkan dengan golden Frappe v16.63.1 yang
//! dibangkitkan `oracle/scripts/gen_get_definition.py` di oracle efemeral (image oracle yang sama):
//!
//! - `tests/data/get_definition.v16.63.1.json` (mode `unit`, tanpa DB): matriks `get_definition` 1.480 kasus, Link
//!   ber-`options`, `DbColumn.get_definition(for_modification)`, `frappe.db.escape`, `DbColumn.default_changed`,
//!   `validate_column_name`;
//! - `tests/data/get_definition.ddl.v16.63.1.json` (mode `ddl`, butuh DB): tabel probe dibuat dengan DDL
//!   `MariaDBTable.create` yang sama, lalu fase `validate(); sync(); commit()` Karat dibandingkan per fase dengan
//!   Frappe (DDL per `ALTER TABLE` sebagai himpunan klausa, galat, `message_log`, `information_schema` COLUMNS dan
//!   STATISTICS). Tabel probe ber-akhiran pid dibuang di akhir uji walau ada beda (K-M5-17).
//!
//! Uji DB butuh DB pribadi berisi snapshot (bukan `karat_dev`):
//!
//! ```text
//! KARAT_DB=karat_m5s12 KARAT_SITES_DIR=var/sites-karat_m5s12 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-db --test schema_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::tx::TxEvent;
use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_db::schema::describe::CurrentColumn;
use karat_db::schema::{
    ColumnSpec, DbTable, TableSpec, escape_default, get_definition, get_definition_resolved,
    validate_column_name,
};
use serde_json::Value as Json;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

fn data(name: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn s(v: &Json) -> Option<&str> {
    v.as_str()
}

fn opt_i64(v: Option<&Json>) -> Option<i64> {
    match v {
        None | Some(Json::Null) => None,
        Some(Json::Number(n)) => n.as_i64(),
        Some(Json::Bool(b)) => Some(i64::from(*b)),
        Some(Json::String(t)) => Some(karat_core::pystr::cint_str(t)),
        _ => None,
    }
}

fn opt_str(v: Option<&Json>) -> Option<String> {
    match v {
        None | Some(Json::Null) => None,
        Some(Json::String(t)) => Some(t.clone()),
        Some(other) => Some(other.to_string()),
    }
}

fn truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Json::String(t)) => !t.is_empty(),
        Some(_) => true,
    }
}

/// `DbColumn(...)` dari dict spesifikasi golden (atribut absen = None). Link ke `KT UUID` (autoname UUID di snapshot)
/// = `link_is_uuid`, seperti resolusi `karat_meta::schema::table_spec`.
fn column(spec: &Json) -> ColumnSpec {
    let options = opt_str(spec.get("options"));
    let fieldtype = opt_str(spec.get("fieldtype")).unwrap_or_default();
    ColumnSpec {
        fieldname: opt_str(spec.get("fieldname")).unwrap_or_else(|| "f".into()),
        link_is_uuid: fieldtype == "Link" && options.as_deref() == Some("KT UUID"),
        fieldtype,
        length: opt_i64(spec.get("length")),
        default: opt_str(spec.get("default")),
        search_index: truthy(spec.get("search_index")),
        options,
        unique: truthy(spec.get("unique")),
        precision: opt_str(spec.get("precision")),
        not_nullable: match spec.get("not_nullable") {
            None | Some(Json::Null) => None,
            v => Some(truthy(v)),
        },
    }
}

#[test]
fn golden_matriks_get_definition() {
    let g = data("get_definition.v16.63.1.json");
    let matrix = g["matrix"].as_array().unwrap();
    assert_eq!(matrix.len(), 1480);
    let mut beda = Vec::new();
    for case in matrix {
        let ft = case[0].as_str().unwrap();
        let length = opt_i64(case.get(1));
        let precision = case[2].as_str();
        let want = case[3].as_str();
        let got = get_definition(ft, precision, length, None);
        if got.as_deref() != want {
            beda.push(format!("{case}: Karat {got:?}"));
        }
    }
    assert!(beda.is_empty(), "{} beda:\n{}", beda.len(), beda.join("\n"));
}

#[test]
fn golden_link_options() {
    let g = data("get_definition.v16.63.1.json");
    for case in g["links"].as_array().unwrap() {
        let options = case[0].as_str();
        let length = opt_i64(case.get(1));
        let want = case[2].as_str();
        // Resolusi `frappe.db.exists("DocType", options) and get_meta(options).autoname == "UUID"` milik pemanggil
        // (karat-meta); collation tabDocType tidak peka huruf, jadi `kt uuid` juga UUID.
        let uuid = options.is_some_and(|o| o.eq_ignore_ascii_case("KT UUID"));
        let got = get_definition_resolved("Link", None, length, uuid);
        assert_eq!(got.as_deref(), want, "{case}");
        if !uuid {
            assert_eq!(
                get_definition("Link", None, length, options).as_deref(),
                want,
                "{case}"
            );
        }
    }
}

#[test]
fn golden_dbcolumn_get_definition() {
    let g = data("get_definition.v16.63.1.json");
    let mut beda = Vec::new();
    for case in g["columns"].as_array().unwrap() {
        let col = column(&case[0]);
        let (want, want_mod) = (case[1].as_str(), case[2].as_str());
        let (got, got_mod) = (col.definition(false), col.definition(true));
        if got.as_deref() != want || got_mod.as_deref() != want_mod {
            beda.push(format!("{case}: Karat {got:?} / {got_mod:?}"));
        }
    }
    assert!(beda.is_empty(), "{} beda:\n{}", beda.len(), beda.join("\n"));
}

#[test]
fn golden_escape() {
    let g = data("get_definition.v16.63.1.json");
    for case in g["escape"].as_array().unwrap() {
        assert_eq!(
            escape_default(case[0].as_str().unwrap()),
            case[1].as_str().unwrap(),
            "{case}"
        );
    }
}

#[test]
fn golden_default_changed() {
    let g = data("get_definition.v16.63.1.json");
    let mut beda = Vec::new();
    for case in g["default_changed"].as_array().unwrap() {
        let col = ColumnSpec {
            fieldname: "f".into(),
            fieldtype: case[0].as_str().unwrap().into(),
            default: opt_str(case.get(1)),
            ..ColumnSpec::default()
        };
        let cur = &case[2];
        let current = CurrentColumn {
            name: "f".into(),
            column_type: cur["type"].as_str().unwrap().into(),
            default: opt_str(cur.get("default")),
            not_nullable: truthy(cur.get("not_nullable")),
            ..CurrentColumn::default()
        };
        let want = &case[3];
        let ok = match col.default_changed(&current) {
            Ok(changed) => want.get("changed").and_then(Json::as_bool) == Some(changed),
            Err(e) => {
                want.get("exc").and_then(s) == Some(e.exc.name())
                    && want.get("message").and_then(s) == Some(e.message.as_str())
            }
        };
        if !ok {
            beda.push(format!("{case}: Karat {:?}", col.default_changed(&current)));
        }
    }
    assert!(beda.is_empty(), "{} beda:\n{}", beda.len(), beda.join("\n"));
}

/// `validate_column_name` versi ASCII (plan bagian 3.2 S12, sampai tabel Unicode S13): nama ASCII sama persis
/// dengan Frappe; nama yang memuat karakter non-ASCII selalu ditolak Karat (fail-closed) walau Frappe menerima huruf
/// Unicode.
#[test]
fn golden_validate_column_name() {
    let g = data("get_definition.v16.63.1.json");
    for case in g["validate_column_name"].as_array().unwrap() {
        let name = case[0].as_str().unwrap();
        let got = validate_column_name(name);
        if !name.is_ascii() {
            assert!(got.is_err(), "{case}: versi ASCII menolak non-ASCII");
            continue;
        }
        match (&case[1], got) {
            (Json::Null, Ok(_)) => {}
            (want, Err(e)) if !want.is_null() => {
                assert_eq!(want["exc"].as_str(), Some(e.exc.name()), "{case}");
                assert_eq!(want["message"].as_str(), Some(e.message.as_str()), "{case}");
            }
            (want, got) => panic!("{name}: Frappe {want}, Karat {got:?}"),
        }
    }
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

/// `ALTER TABLE <t> a, b` -> (`ALTER TABLE <t>`, klausa terurut). Klausa `DROP INDEX x, ADD UNIQUE INDEX ...` ikut
/// terpecah; perbandingan himpunan tetap setara karena kedua sisi dipecah sama.
fn normalize_ddl(sql: &str) -> String {
    let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(rest) = sql.strip_prefix("ALTER TABLE `") else {
        return sql;
    };
    let Some((table, clauses)) = rest.split_once("` ") else {
        return sql;
    };
    let mut parts: Vec<&str> = clauses.split(", ").collect();
    parts.sort_unstable();
    format!("ALTER TABLE `{table}` {}", parts.join(" | "))
}

async fn schema_dump(ctx: &mut Ctx, table: &str) -> Json {
    let cols = karat_db::sql(
        &mut ctx.db,
        "select column_name, ordinal_position, column_default, is_nullable, column_type, column_key, extra, \
         is_generated, collation_name from information_schema.columns \
         where table_schema = database() and table_name = ? order by ordinal_position",
        &[Value::from(table)],
    )
    .await
    .unwrap();
    let stats = karat_db::sql(
        &mut ctx.db,
        "select index_name, seq_in_index, column_name, non_unique, index_type from information_schema.statistics \
         where table_schema = database() and table_name = ? order by index_name, seq_in_index",
        &[Value::from(table)],
    )
    .await
    .unwrap();
    let rows = |rows: Vec<karat_db::Row>| -> Json {
        Json::Array(
            rows.into_iter()
                .map(|r| {
                    Json::Array(
                        r.into_values()
                            .map(|v| match v {
                                Value::Null => Json::Null,
                                Value::Int(i) => Json::from(i),
                                Value::Str(t) => Json::String(t),
                                other => Json::String(format!("{other:?}")),
                            })
                            .collect(),
                    )
                })
                .collect(),
        )
    };
    let mut out = serde_json::Map::new();
    out.insert("columns".into(), rows(cols));
    out.insert("statistics".into(), rows(stats));
    Json::Object(out)
}

/// Satu fase golden di sisi Karat: `setup_sql`, lalu badan `updatedb` (`validate`, `alter`, commit) dengan
/// `DbTable` dari spesifikasi fase; galat di-rollback seperti generator.
async fn run_phase(ctx: &mut Ctx, phase: &Json, sub: &dyn Fn(&str) -> String) -> Json {
    for q in phase["setup_sql"].as_array().into_iter().flatten() {
        karat_db::execute(&mut ctx.db, &sub(q.as_str().unwrap()), &[])
            .await
            .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    ctx.message_log.clear();
    let fields: Vec<ColumnSpec> = phase["fields"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| {
            !karat_core::model::is_no_value_fieldtype(f["fieldtype"].as_str().unwrap())
                && !truthy(f.get("is_virtual"))
        })
        .map(column)
        .collect();
    let spec = TableSpec {
        doctype: sub(phase["doctype"].as_str().unwrap()),
        istable: false,
        track_seen: truthy(phase.get("track_seen")),
        is_virtual: false,
        sort_field: opt_str(phase.get("sort_field")),
        autoname: Some("hash".into()),
        fields,
    };
    let mut table = DbTable::new(spec, false);
    ctx.db.start_recording();
    let res: Result<(), FrappeError> = async {
        table.validate(ctx).await?;
        table.alter(ctx).await?;
        ctx.db
            .commit_and_chain()
            .await
            .map_err(karat_db::DbError::from)?;
        Ok(())
    }
    .await;
    let events = ctx.db.stop_recording();
    let error = match res {
        Ok(()) => Json::Null,
        Err(e) => {
            ctx.db.rollback_and_chain().await.unwrap();
            // `FrappeError::throw` tanpa Ctx (`validate_column_name`): pesannya masuk `message_log` saat lapisan HTTP
            // menangani error; di sini dimasukkan langsung supaya urutannya sama dengan Frappe.
            if let Some(m) = e.pending_message.clone() {
                ctx.message_log.push(*m);
            }
            serde_json::json!({"exc": e.exc.name(), "message": e.message})
        }
    };
    let ddl: Vec<Json> = events
        .iter()
        .filter_map(|e| match e {
            TxEvent::Statement { sql, write: true } if sql.starts_with("ALTER") => {
                Some(Json::String(normalize_ddl(sql)))
            }
            _ => None,
        })
        .collect();
    let messages: Vec<Json> = ctx
        .message_log
        .drain(..)
        .map(|m| {
            let j = m.to_json();
            serde_json::json!({"message": j.get("message"), "title": j.get("title")})
        })
        .collect();
    let schema = schema_dump(ctx, &format!("tab{}", table.doctype)).await;
    serde_json::json!({"error": error, "ddl": ddl, "messages": messages, "schema": schema})
}

/// Hasil golden fase dalam bentuk yang sama dengan [`run_phase`] (DDL dinormalkan, pesan hanya `message`/`title`).
fn expected(result: &Json, sub: &dyn Fn(&str) -> String) -> Json {
    let ddl: Vec<Json> = result["ddl"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| Json::String(normalize_ddl(&sub(q.as_str().unwrap()))))
        .collect();
    let messages: Vec<Json> = result["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let msg = m.get("message").and_then(Json::as_str).map(sub);
            let title = m.get("title").cloned().filter(|t| !t.is_null());
            serde_json::json!({"message": msg, "title": title})
        })
        .collect();
    let error = match &result["error"] {
        Json::Null => Json::Null,
        e => serde_json::json!({
            "exc": e["exc"],
            "message": sub(e["message"].as_str().unwrap_or_default()),
        }),
    };
    serde_json::json!({"error": error, "ddl": ddl, "messages": messages, "schema": result["schema"]})
}

#[tokio::test]
async fn ddl_fase_sama_dengan_frappe() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let g = data("get_definition.ddl.v16.63.1.json");
    let pid = std::process::id();
    let creates = g["creates"].as_object().unwrap();
    let names: Vec<(String, String)> = creates
        .keys()
        .map(|dt| (dt.clone(), format!("{dt} {pid}")))
        .collect();
    // Nama terpanjang dulu supaya `Karat Schema Probe Err` tidak terganti sebagian oleh `Karat Schema Probe`.
    let mut order = names.clone();
    order.sort_by_key(|(dt, _)| std::cmp::Reverse(dt.len()));
    let sub = move |t: &str| -> String {
        let mut out = t.to_owned();
        let mut marks = Vec::new();
        for (i, (dt, _)) in order.iter().enumerate() {
            let mark = format!("\u{1}{i}\u{1}");
            out = out.replace(dt.as_str(), &mark);
            marks.push(mark);
        }
        for (mark, (_, local)) in marks.iter().zip(order.iter()) {
            out = out.replace(mark.as_str(), local);
        }
        out
    };
    for (_, local) in &names {
        karat_db::execute(
            &mut ctx.db,
            &format!("DROP TABLE IF EXISTS `tab{local}`"),
            &[],
        )
        .await
        .unwrap();
    }
    let mut beda: Vec<String> = Vec::new();
    for (dt, create) in creates {
        for q in create["ddl"].as_array().unwrap() {
            karat_db::execute(&mut ctx.db, &sub(q.as_str().unwrap()), &[])
                .await
                .unwrap();
        }
        let local = format!("tab{dt} {pid}");
        let got = schema_dump(&mut ctx, &local).await;
        if got != create["schema"] {
            beda.push(format!("create {dt}: skema beda"));
        }
    }
    for list in ["phases", "err_phases"] {
        for phase in g[list].as_array().unwrap() {
            let got = run_phase(&mut ctx, phase, &sub).await;
            let want = expected(&phase["result"], &sub);
            for key in ["error", "ddl", "messages", "schema"] {
                if got[key] != want[key] {
                    beda.push(format!(
                        "{} {key}:\n  Frappe {}\n  Karat  {}",
                        phase["name"], want[key], got[key]
                    ));
                }
            }
        }
    }
    for (_, local) in &names {
        karat_db::execute(
            &mut ctx.db,
            &format!("DROP TABLE IF EXISTS `tab{local}`"),
            &[],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    assert!(beda.is_empty(), "{} beda:\n{}", beda.len(), beda.join("\n"));
}

/// `sql_ddl` (M5-D10 b): commit transaksi berjalan lebih dulu (tulisan sebelumnya tidak ikut rollback), DDL tercatat
/// sebagai statement tulis sesudah `Commit` + `Begin`, dan statement sesudah DDL tetap di dalam transaksi yang bisa
/// di-rollback (mysqlclient `autocommit=False`).
#[tokio::test]
async fn sql_ddl_commit_lalu_ddl_lalu_transaksi_baru() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let table = format!("karat_s12_ddl_probe_{}", std::process::id());
    karat_db::execute(
        &mut ctx.db,
        &format!("create table if not exists `{table}` (id int primary key)"),
        &[],
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    ctx.db.start_recording();
    karat_db::execute(
        &mut ctx.db,
        &format!("insert into `{table}` values (1)"),
        &[],
    )
    .await
    .unwrap();
    karat_db::schema::sql_ddl(
        &mut ctx,
        &format!("alter table `{table}` add column `x` int"),
    )
    .await
    .unwrap();
    karat_db::execute(
        &mut ctx.db,
        &format!("insert into `{table}` values (2, 0)"),
        &[],
    )
    .await
    .unwrap();
    let events = ctx.db.stop_recording();
    ctx.db.rollback_and_chain().await.unwrap();
    let ids: Vec<i64> = karat_db::sql(
        &mut ctx.db,
        &format!("select id from `{table}` order by id"),
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| karat_core::meta::value_cint(r.get("id")))
    .collect();
    karat_db::execute(&mut ctx.db, &format!("drop table `{table}`"), &[])
        .await
        .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    let kinds: Vec<String> = events
        .iter()
        .map(|e| match e {
            TxEvent::Begin => "begin".to_owned(),
            TxEvent::Commit => "commit".to_owned(),
            TxEvent::Rollback => "rollback".to_owned(),
            TxEvent::Statement { sql, .. } => {
                sql.split_whitespace().next().unwrap_or("").to_lowercase()
            }
            TxEvent::Detached { .. } => "detached".to_owned(),
        })
        .collect();
    assert_eq!(
        kinds,
        ["begin", "insert", "commit", "begin", "alter", "insert"]
    );
    assert_eq!(
        ids,
        [1],
        "insert sebelum DDL ter-commit, insert sesudah DDL di-rollback"
    );
}

/// `run_alter`: galat selain 1062/1292 diteruskan sebagai exception mysqlclient (500), `BEGIN` tetap dikirim lagi.
#[tokio::test]
async fn run_alter_galat_lain_diteruskan() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let table = DbTable::new(
        TableSpec {
            doctype: format!("Karat S12 Tidak Ada {}", std::process::id()),
            ..TableSpec::default()
        },
        false,
    );
    let err = table
        .run_alter(&mut ctx, &["ADD COLUMN `x` int".to_owned()])
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ProgrammingError);
    assert!(err.message.starts_with("(1146, "), "{}", err.message);
    assert!(karat_db::sql(&mut ctx.db, "select 1", &[]).await.is_ok());
    ctx.db.rollback_and_chain().await.unwrap();
}
